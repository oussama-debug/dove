//! The planner run by the real runtime, with a scripted connection on its own thread in place of the
//! network. The server messages are written after the API reference's examples.

use std::collections::VecDeque;
use std::future::{self, Future};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use anyhow::{Result, bail};
use dove_contract::live::{DisplayId, Frame, LaneId, Observation, Outcome, ToolCall};
use dove_contract::run::Instruction;
use dove_contract::value::ApiKey;
use dove_contract::value::Rect;
use dove_models::openai::{
    BRIEF, Dial, FIRST_PAUSE, Kind, Link, OpenAiMind, Operation, Options, Retry, Trouble, refusal,
};
use dove_runtime::board::{Finish, Report};
use dove_runtime::shell::{Handle, Hands, Job, Mind, Settings, Thoughts, TurnFailed, start};
use dove_tools::registry::Tools;
use serde_json::{Value, json};
use tokio::sync::{mpsc, watch};

use crate::stream::{call, completed, said, turned_away};

#[derive(Default)]
struct Script {
    /// One batch of server messages for each request sent, in order.
    replies: VecDeque<Vec<String>>,
    sent: Vec<Value>,
    dials: u32,
    closed: u32,
    /// Each dial takes the next of these, if any, as its answer.
    refusals: VecDeque<Trouble>,
    /// The server closes each connection once it has answered a request.
    hang_up: bool,
}

type Shared = Arc<Mutex<Script>>;

fn lock(script: &Shared) -> MutexGuard<'_, Script> {
    script.lock().unwrap_or_else(PoisonError::into_inner)
}

struct Scripted {
    script: Shared,
    inbox: VecDeque<String>,
    answered: bool,
}

impl Link for Scripted {
    fn send(&mut self, text: &str) -> Result<(), Trouble> {
        let mut script = lock(&self.script);
        script
            .sent
            .push(serde_json::from_str(text).map_err(|_| Trouble::Garbled)?);
        self.inbox
            .extend(script.replies.pop_front().unwrap_or_default());
        self.answered = true;
        Ok(())
    }

    fn receive(&mut self, wait: Duration) -> Result<Option<String>, Trouble> {
        let next = self.inbox.pop_front();
        if next.is_none() {
            if self.answered && lock(&self.script).hang_up {
                return Err(Trouble::Lost);
            }
            thread::sleep(wait);
        }
        Ok(next)
    }
}

impl Drop for Scripted {
    fn drop(&mut self) {
        lock(&self.script).closed += 1;
    }
}

fn dial(script: &Shared) -> Box<Dial> {
    let script = Arc::clone(script);
    Box::new(move |_key: &ApiKey| {
        let mut held = lock(&script);
        held.dials += 1;
        if let Some(trouble) = held.refusals.pop_front() {
            return Err(trouble);
        }
        let link = Scripted {
            script: Arc::clone(&script),
            inbox: VecDeque::new(),
            answered: false,
        };
        Ok(Box::new(link) as Box<dyn Link>)
    })
}

/// The runtime takes its planner by value; the test keeps a share to read what it spent.
struct Planner(Arc<OpenAiMind>);

impl Mind for Planner {
    fn think(
        &self,
        job: Job,
        thoughts: Thoughts,
    ) -> impl Future<Output = Result<(), TurnFailed>> + Send {
        let mind = Arc::clone(&self.0);
        async move { mind.think(job, thoughts).await }
    }
}

struct Hand;

impl Hands for Hand {
    fn act(
        &self,
        _lane: LaneId,
        _call: &ToolCall,
        screen: Arc<Observation>,
    ) -> impl Future<Output = Outcome> + Send {
        future::ready(Outcome::Done {
            seen: screen.version,
        })
    }
}

struct Rig {
    mind: Arc<OpenAiMind>,
    handle: Handle,
    reports: mpsc::Receiver<Report>,
}

fn rig(script: &Shared, picture: Option<Arc<Frame>>) -> Result<Rig> {
    let key = ApiKey::try_from("made-up-key-0123456789".to_owned())?;
    let (_frames, frames) = watch::channel(picture);
    let mind = Arc::new(OpenAiMind::with_dial(
        key,
        Options::default(),
        &Tools::built_in(),
        frames,
        dial(script),
    )?);
    let (_screen, screen) = watch::channel(Arc::new(Observation::empty()));
    let (handle, reports, coordinator) = start(
        Planner(Arc::clone(&mind)),
        Hand,
        screen,
        Settings::default(),
    );
    tokio::spawn(coordinator.run());
    Ok(Rig {
        mind,
        handle,
        reports,
    })
}

fn run<F: Future<Output = Result<()>>>(test: F) -> Result<()> {
    tokio::runtime::Builder::new_current_thread()
        .enable_time()
        .build()?
        .block_on(test)
}

/// The reports up to the request's end.
async fn finished(reports: &mut mpsc::Receiver<Report>) -> Result<(Vec<Report>, Finish)> {
    let mut seen = Vec::new();
    let waiting = async {
        while let Some(report) = reports.recv().await {
            if let Report::Finished { finish, .. } = report {
                return Some(finish);
            }
            seen.push(report);
        }
        None
    };
    match tokio::time::timeout(Duration::from_secs(5), waiting).await {
        Ok(Some(finish)) => Ok((seen, finish)),
        Ok(None) | Err(_) => bail!("the request never finished"),
    }
}

async fn until(script: &Shared, done: impl Fn(&Script) -> bool) -> Result<()> {
    for _ in 0..250 {
        if done(&lock(script)) {
            return Ok(());
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    let held = lock(script);
    bail!(
        "the script never got there: {} dials, {} closed, {} sent",
        held.dials,
        held.closed,
        held.sent.len()
    )
}

fn frame() -> Frame {
    Frame {
        display: DisplayId::new(1),
        number: 1,
        taken: Instant::now(),
        area: Rect {
            x_pt: 0,
            y_pt: 0,
            width_pt: 2,
            height_pt: 2,
        },
        width_px: 2,
        height_px: 2,
        jpeg: Box::new([0xFF; 3]),
    }
}

fn ask(text: &str) -> Result<Instruction> {
    Ok(Instruction::try_from(text.to_owned())?)
}

fn batch(messages: &[String]) -> Vec<String> {
    messages.to_vec()
}

#[test]
fn a_request_runs_turn_by_turn_on_one_connection_chained_by_response() -> Result<()> {
    let script = Shared::default();
    lock(&script).replies = VecDeque::from([
        batch(&[
            call("call_1", "press", r#"{"element":4}"#),
            completed("resp_1"),
        ]),
        batch(&[said("Saved."), completed("resp_2")]),
    ]);
    run(async {
        let mut rig = rig(&script, Some(Arc::new(frame())))?;
        rig.handle
            .ask(ask("save the list")?, Instant::now())
            .await?;
        let (reports, finish) = finished(&mut rig.reports).await?;
        assert_eq!(finish, Finish::Done);
        assert!(reports.iter().any(|r| matches!(
            r,
            Report::Acted {
                outcome: Outcome::Done { .. },
                ..
            }
        )));
        assert!(
            reports
                .iter()
                .any(|r| matches!(r, Report::Said { words, .. } if words.as_str() == "Saved."))
        );
        // Each response reported 10 tokens in and 2 out at the standard tier: 20 millionths each.
        assert_eq!(rig.mind.spent().micros(), 40);
        Ok(())
    })?;
    let held = lock(&script);
    assert_eq!(held.dials, 1);
    let [first, second] = held.sent.as_slice() else {
        bail!("not two requests: {:?}", held.sent.len());
    };
    assert_eq!(first["instructions"], json!(BRIEF));
    assert_eq!(first["tools"].as_array().map(Vec::len), Some(6));
    assert_eq!(first["store"], json!(false));
    let picture = json!({ "type": "input_image", "image_url": "data:image/jpeg;base64,////", "detail": "original" });
    assert_eq!(first["input"][0]["content"][1], picture);
    assert!(second["input"][1]["content"].get(1).is_none());
    assert_eq!(second["previous_response_id"], json!("resp_1"));
    assert_eq!(
        second["input"][0],
        json!({ "type": "function_call_output", "call_id": "call_1", "output": "{\"done\":true,\"screen\":0}" })
    );
    Ok(())
}

#[test]
fn stopping_a_lane_mid_response_closes_its_connection_and_forgets_the_chain() -> Result<()> {
    let script = Shared::default();
    lock(&script).replies =
        VecDeque::from([Vec::new(), batch(&[said("Hello."), completed("resp_9")])]);
    run(async {
        let mut rig = rig(&script, None)?;
        rig.handle.ask(ask("wait")?, Instant::now()).await?;
        until(&script, |s| s.sent.len() == 1).await?;
        rig.handle.stop_all(Instant::now()).await?;
        let (_, finish) = finished(&mut rig.reports).await?;
        assert_eq!(finish, Finish::Stopped);
        until(&script, |s| s.closed == 1).await?;
        rig.handle.ask(ask("say hello")?, Instant::now()).await?;
        let (_, finish) = finished(&mut rig.reports).await?;
        assert_eq!(finish, Finish::Done);
        Ok(())
    })?;
    let held = lock(&script);
    assert_eq!(held.dials, 2);
    let Some(second) = held.sent.get(1) else {
        bail!("no second request");
    };
    assert!(second.get("previous_response_id").is_none());
    Ok(())
}

#[test]
fn a_refused_key_fails_the_turn_and_says_why() -> Result<()> {
    let script = Shared::default();
    lock(&script).refusals = VecDeque::from([Trouble::Refused(refusal(401, None, None))]);
    run(async {
        let mut rig = rig(&script, None)?;
        rig.handle.ask(ask("anything")?, Instant::now()).await?;
        let (_, finish) = finished(&mut rig.reports).await?;
        assert_eq!(finish, Finish::Failed);
        let Some(fault) = rig.mind.last_fault() else {
            bail!("no fault kept");
        };
        assert_eq!(
            (fault.kind, fault.operation, fault.status),
            (Kind::KeyRefused, Operation::Connect, Some(401))
        );
        assert_eq!(rig.mind.spent().micros(), 0);
        Ok(())
    })?;
    let held = lock(&script);
    assert!(held.sent.is_empty());
    assert_eq!(held.dials, 1);
    Ok(())
}

#[test]
fn a_connection_the_server_closed_between_turns_is_opened_again() -> Result<()> {
    let script = Shared::default();
    {
        let mut held = lock(&script);
        held.replies = VecDeque::from([
            batch(&[said("One."), completed("resp_1")]),
            batch(&[said("Two."), completed("resp_2")]),
        ]);
        held.hang_up = true;
    }
    run(async {
        let mut rig = rig(&script, None)?;
        for words in ["first", "second"] {
            rig.handle.ask(ask(words)?, Instant::now()).await?;
            let (_, finish) = finished(&mut rig.reports).await?;
            assert_eq!(finish, Finish::Done, "{words}");
            until(&script, |s| s.closed == s.dials).await?;
        }
        Ok(())
    })?;
    assert_eq!(lock(&script).dials, 2);
    Ok(())
}

fn too_busy(retry_after: &str) -> Trouble {
    let body = br#"{"error":{"type":"rate_limit_error","code":"rate_limit_exceeded","message":"made-up","param":null}}"#;
    Trouble::Refused(refusal(429, Some(retry_after), Some(body)))
}

#[test]
fn a_busy_server_is_asked_again_after_the_wait_it_named() -> Result<()> {
    let script = Shared::default();
    {
        let mut held = lock(&script);
        held.refusals = VecDeque::from([too_busy("1")]);
        held.replies = VecDeque::from([batch(&[said("Hello."), completed("resp_1")])]);
    }
    run(async {
        let mut rig = rig(&script, None)?;
        let asked = Instant::now();
        rig.handle.ask(ask("say hello")?, asked).await?;
        let (_, finish) = finished(&mut rig.reports).await?;
        assert_eq!(finish, Finish::Done);
        assert!(asked.elapsed() >= Duration::from_secs(1));
        Ok(())
    })?;
    let held = lock(&script);
    assert_eq!((held.dials, held.sent.len()), (2, 1));
    Ok(())
}

#[test]
fn a_temporary_failure_after_the_response_began_is_not_retried() -> Result<()> {
    let script = Shared::default();
    lock(&script).replies = VecDeque::from([batch(&[
        call("call_1", "press", r#"{"element":4}"#),
        turned_away(429, "rate_limit_exceeded", None),
    ])]);
    run(async {
        let mut rig = rig(&script, None)?;
        rig.handle
            .ask(ask("save the list")?, Instant::now())
            .await?;
        let (_, finish) = finished(&mut rig.reports).await?;
        assert_eq!(finish, Finish::Failed);
        let Some(fault) = rig.mind.last_fault() else {
            bail!("no fault kept");
        };
        assert_eq!(
            (fault.kind, fault.retry),
            (Kind::RateLimited, Retry::Temporary)
        );
        tokio::time::sleep(FIRST_PAUSE * 2).await;
        Ok(())
    })?;
    let held = lock(&script);
    assert_eq!((held.dials, held.sent.len()), (1, 1));
    Ok(())
}

#[test]
fn stopping_a_lane_while_it_waits_to_retry_stops_the_retry() -> Result<()> {
    let script = Shared::default();
    lock(&script).refusals = VecDeque::from([too_busy("1")]);
    run(async {
        let mut rig = rig(&script, None)?;
        rig.handle.ask(ask("say hello")?, Instant::now()).await?;
        until(&script, |s| s.dials == 1).await?;
        rig.handle.stop_all(Instant::now()).await?;
        let (_, finish) = finished(&mut rig.reports).await?;
        assert_eq!(finish, Finish::Stopped);
        tokio::time::sleep(Duration::from_millis(1_500)).await;
        Ok(())
    })?;
    let held = lock(&script);
    assert_eq!((held.dials, held.sent.len()), (1, 0));
    Ok(())
}
