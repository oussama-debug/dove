use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Duration;

use anyhow::{Result, ensure};
use dove_contract::live::{Observation, Outcome, ScreenVersion, ToolCall};
use dove_contract::run::Instruction;
use dove_runtime::board::{Finish, Report};
use dove_runtime::clock::Mark;
use dove_runtime::shell::{Coordinator, Handle, Job, Mind, Settings, Thoughts, TurnFailed, start};
use tokio::sync::{mpsc, watch};
use tokio::time::Instant;

use crate::fakes::{Hand, Known, Planner, advance, call, paused, until};

const THINK: Duration = Duration::from_millis(600);
const ACT: Duration = Duration::from_millis(150);

struct Rig {
    handle: Handle,
    reports: mpsc::Receiver<Report>,
    coordinator: Coordinator<Planner, Hand>,
    dropped: Arc<AtomicBool>,
    screen: Arc<watch::Sender<Arc<Observation>>>,
    given: Arc<AtomicU64>,
}

fn rig(act: Duration, calls: Vec<ToolCall>) -> Rig {
    let (screen, seen) = watch::channel(Arc::new(Observation::empty()));
    let screen = Arc::new(screen);
    let dropped = Arc::new(AtomicBool::new(false));
    let given = Arc::new(AtomicU64::new(u64::MAX));
    let planner = Planner {
        think: THINK,
        calls,
    };
    let hand = Hand {
        act,
        screen: Arc::clone(&screen),
        dropped: Arc::clone(&dropped),
        given: Arc::clone(&given),
    };
    let (handle, reports, coordinator) = start(planner, hand, seen, Settings::default());
    Rig {
        handle,
        reports,
        coordinator,
        dropped,
        screen,
        given,
    }
}

fn words(text: &str) -> Result<Instruction> {
    Ok(Instruction::try_from(text.to_owned())?)
}

fn finished(report: &Report) -> bool {
    matches!(report, Report::Finished { .. })
}

fn finish_of(reports: &[Report]) -> Option<Finish> {
    reports.iter().find_map(|report| match report {
        Report::Finished { finish, .. } => Some(*finish),
        Report::Asked { .. }
        | Report::Queued { .. }
        | Report::Started { .. }
        | Report::Said { .. }
        | Report::Acted { .. }
        | Report::Marked { .. }
        | Report::Dropped { .. } => None,
    })
}

fn marks(reports: &[Report]) -> Vec<Mark> {
    reports
        .iter()
        .filter_map(|report| match report {
            Report::Marked { mark, .. } => Some(*mark),
            Report::Asked { .. }
            | Report::Queued { .. }
            | Report::Started { .. }
            | Report::Said { .. }
            | Report::Acted { .. }
            | Report::Finished { .. }
            | Report::Dropped { .. } => None,
        })
        .collect()
}

#[test]
fn a_typed_request_thinks_acts_sees_and_finishes() -> Result<()> {
    paused()?.block_on(async {
        let Rig {
            handle,
            mut reports,
            coordinator,
            ..
        } = rig(ACT, vec![call("a")?]);
        tokio::spawn(coordinator.run());
        let begun = Instant::now();
        handle
            .ask(words("open the report")?, begun.into_std())
            .await?;

        let read = until(&mut reports, finished).await;
        let took = begun.elapsed();
        ensure!(finish_of(&read) == Some(Finish::Done), "{read:?}");
        ensure!(
            marks(&read)
                == [
                    Mark::Asked,
                    Mark::FirstCall,
                    Mark::ActSent,
                    Mark::Observed,
                    Mark::Finished
                ],
            "{read:?}"
        );
        let expected = THINK + ACT + THINK;
        ensure!(
            took >= expected && took < expected + Duration::from_millis(5),
            "one turn, one act, one more turn: {took:?}"
        );
        Ok(())
    })
}

#[test]
fn two_requests_take_as_long_as_one() -> Result<()> {
    paused()?.block_on(async {
        let Rig {
            handle,
            mut reports,
            coordinator,
            ..
        } = rig(ACT, vec![call("a")?]);
        tokio::spawn(coordinator.run());
        let begun = Instant::now();
        handle
            .ask(words("open the report")?, begun.into_std())
            .await?;
        handle
            .ask(words("play the next song")?, begun.into_std())
            .await?;

        let mut done = 0;
        while done < 2 {
            let read = until(&mut reports, finished).await;
            ensure!(finish_of(&read) == Some(Finish::Done), "{read:?}");
            done += 1;
        }
        let took = begun.elapsed();
        ensure!(
            took < THINK + ACT + THINK + Duration::from_millis(5),
            "the lanes waited on each other: {took:?}"
        );
        Ok(())
    })
}

#[test]
fn stop_ends_a_long_act_at_once_and_drops_it() -> Result<()> {
    paused()?.block_on(async {
        let Rig {
            handle,
            mut reports,
            coordinator,
            dropped,
            ..
        } = rig(Duration::from_secs(8), vec![call("a")?]);
        tokio::spawn(coordinator.run());
        handle
            .ask(words("open the report")?, Instant::now().into_std())
            .await?;
        until(&mut reports, |report| {
            matches!(
                report,
                Report::Marked {
                    mark: Mark::ActSent,
                    ..
                }
            )
        })
        .await;

        handle.stop_all(Instant::now().into_std()).await?;
        let ending = until(&mut reports, finished);
        let read = tokio::time::timeout(Duration::from_millis(50), ending).await?;
        ensure!(finish_of(&read) == Some(Finish::Stopped), "{read:?}");
        tokio::task::yield_now().await;
        ensure!(dropped.load(Ordering::SeqCst), "the act was left running");
        Ok(())
    })
}

#[test]
fn hands_that_never_answer_count_as_sent_and_unanswered() -> Result<()> {
    paused()?.block_on(async {
        let Rig {
            handle,
            mut reports,
            coordinator,
            ..
        } = rig(Duration::from_secs(60), vec![call("a")?]);
        tokio::spawn(coordinator.run());
        let begun = Instant::now();
        handle
            .ask(words("open the report")?, begun.into_std())
            .await?;

        let read = until(&mut reports, |report| {
            matches!(report, Report::Acted { .. })
        })
        .await;
        let outcome = read.iter().find_map(|report| match report {
            Report::Acted { outcome, .. } => Some(*outcome),
            Report::Asked { .. }
            | Report::Queued { .. }
            | Report::Started { .. }
            | Report::Said { .. }
            | Report::Finished { .. }
            | Report::Marked { .. }
            | Report::Dropped { .. } => None,
        });
        ensure!(outcome == Some(Outcome::Unanswered), "{read:?}");
        let ceiling = THINK + Settings::default().act_ceiling;
        ensure!(begun.elapsed() < ceiling + Duration::from_millis(5));
        Ok(())
    })
}

#[test]
fn the_runtime_ends_when_its_last_handle_is_gone() -> Result<()> {
    paused()?.block_on(async {
        let Rig {
            handle,
            reports,
            coordinator,
            ..
        } = rig(ACT, Vec::new());
        let running = tokio::spawn(coordinator.run());
        handle
            .ask(words("what time is it")?, Instant::now().into_std())
            .await?;
        drop(handle);
        tokio::time::timeout(Duration::from_secs(5), running).await??;
        drop(reports);
        Ok(())
    })
}

#[test]
fn a_call_is_carried_out_on_the_screen_the_planner_saw() -> Result<()> {
    paused()?.block_on(async {
        let Rig {
            handle,
            mut reports,
            coordinator,
            screen,
            given,
            ..
        } = rig(ACT, vec![call("a")?]);
        tokio::spawn(coordinator.run());
        handle
            .ask(words("open the report")?, Instant::now().into_std())
            .await?;
        tokio::time::sleep(THINK / 2).await;
        advance(&screen);

        let read = until(&mut reports, finished).await;
        ensure!(finish_of(&read) == Some(Finish::Done), "{read:?}");
        ensure!(
            given.load(Ordering::SeqCst) == ScreenVersion::NONE.get(),
            "the act was given a screen the planner never saw"
        );
        Ok(())
    })
}

#[test]
fn a_reader_that_falls_behind_still_hears_every_request_end() -> Result<()> {
    paused()?.block_on(async {
        let Rig {
            handle,
            mut reports,
            coordinator,
            ..
        } = rig(ACT, Vec::new());
        let running = tokio::spawn(coordinator.run());
        let asked = 600;
        let asking = tokio::spawn(async move {
            for _ in 0..asked {
                handle
                    .ask(words("what time is it")?, Instant::now().into_std())
                    .await?;
            }
            anyhow::Ok(())
        });
        tokio::time::sleep(Duration::from_secs(60)).await;

        let (mut ends, mut lost) = (0, 0);
        while let Some(report) = reports.recv().await {
            match report {
                Report::Finished { .. } => ends += 1,
                Report::Dropped { count } => lost += count,
                Report::Asked { .. }
                | Report::Queued { .. }
                | Report::Started { .. }
                | Report::Said { .. }
                | Report::Acted { .. }
                | Report::Marked { .. } => {}
            }
        }
        asking.await??;
        running.await?;
        ensure!(lost > 0, "the reader never fell behind");
        ensure!(
            ends == asked,
            "{ends} of {asked} requests were heard ending"
        );
        Ok(())
    })
}

/// Gives up its turn in the worst way.
struct Broken;

impl Mind for Broken {
    async fn think(&self, _job: Job, _thoughts: Thoughts) -> Result<(), TurnFailed> {
        std::panic::resume_unwind(Box::new("the planner broke"))
    }
}

#[test]
fn a_planner_that_breaks_ends_its_request_as_failed() -> Result<()> {
    paused()?.block_on(async {
        let (screen, seen) = watch::channel(Arc::new(Observation::empty()));
        let hand = Hand {
            act: ACT,
            screen: Arc::new(screen),
            dropped: Arc::new(AtomicBool::new(false)),
            given: Arc::new(AtomicU64::new(0)),
        };
        let (handle, mut reports, coordinator) = start(Broken, hand, seen, Settings::default());
        tokio::spawn(coordinator.run());
        handle
            .ask(words("open the report")?, Instant::now().into_std())
            .await?;
        let ending = until(&mut reports, finished);
        let read = tokio::time::timeout(Duration::from_secs(5), ending).await?;
        ensure!(finish_of(&read) == Some(Finish::Failed), "{read:?}");
        Ok(())
    })
}

#[test]
fn a_known_command_acts_once_its_words_stay_120_ms_on_the_screen_they_were_heard_on() -> Result<()>
{
    paused()?.block_on(async {
        let Rig {
            handle,
            mut reports,
            coordinator,
            screen,
            given,
            ..
        } = rig(ACT, Vec::new());
        let heard_on = advance(&screen);
        tokio::spawn(coordinator.with_reflex(Arc::new(Known)).run());
        let stable = Instant::now();
        handle.heard(words("quick")?, stable.into_std()).await?;

        let read = until(&mut reports, finished).await;
        ensure!(finish_of(&read) == Some(Finish::Done), "{read:?}");
        ensure!(
            marks(&read) == [Mark::Asked, Mark::ActSent, Mark::Observed, Mark::Finished],
            "{read:?}"
        );
        let sent = read.iter().find_map(|report| match report {
            Report::Marked {
                mark: Mark::ActSent,
                at,
                ..
            } => Some(*at),
            Report::Marked { .. }
            | Report::Asked { .. }
            | Report::Queued { .. }
            | Report::Started { .. }
            | Report::Said { .. }
            | Report::Acted { .. }
            | Report::Finished { .. }
            | Report::Dropped { .. } => None,
        });
        ensure!(
            sent == Some(stable.into_std() + Duration::from_millis(120)),
            "{sent:?}"
        );
        ensure!(given.load(Ordering::SeqCst) == heard_on.get());
        Ok(())
    })
}

#[test]
fn newer_words_cancel_a_known_command_before_it_acts() -> Result<()> {
    paused()?.block_on(async {
        let Rig {
            handle,
            mut reports,
            coordinator,
            given,
            ..
        } = rig(ACT, Vec::new());
        tokio::spawn(coordinator.with_reflex(Arc::new(Known)).run());
        let stable = Instant::now();
        handle.heard(words("quick")?, stable.into_std()).await?;
        tokio::time::sleep(Duration::from_millis(50)).await;
        handle
            .heard(words("quick and more")?, Instant::now().into_std())
            .await?;
        tokio::time::sleep(Duration::from_secs(1)).await;
        ensure!(reports.try_recv().is_err(), "something ran");
        ensure!(given.load(Ordering::SeqCst) == u64::MAX);
        Ok(())
    })
}
