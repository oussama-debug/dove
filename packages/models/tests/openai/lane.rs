//! One lane's conversation followed act by act, with no socket and a clock the test moves.

use std::sync::Arc;
use std::time::{Duration, Instant};

use anyhow::{Result, bail};
use dove_contract::live::{
    CallId, LaneId, NotSent, Observation, Outcome, Refusal, RequestId, ScreenVersion,
};
use dove_contract::run::Instruction;
use dove_models::openai::{
    Act, FIRST_PAUSE, Kind, Lane, MOST_PAUSE, MOST_REFUSED, MOST_RETRIES, Operation, Phase,
    REOPEN_AFTER, Retry, Settings, Trouble,
};
use dove_runtime::board::{Thought, Turn};
use dove_runtime::shell::Job;
use serde_json::{Value, json};

use crate::stream::{call, completed, said, turned_away};
use crate::wire::settings;

fn job(turn: Turn) -> Job {
    Job {
        lane: LaneId::FRONT,
        request: RequestId::FIRST,
        turn,
        screen: Arc::new(Observation::empty()),
    }
}

fn begin() -> Result<Turn> {
    Ok(Turn::Begin {
        words: Arc::new(Instruction::try_from("save the list".to_owned())?),
    })
}

fn results(id: &str) -> Result<Turn> {
    Ok(Turn::Results {
        outcomes: vec![(
            CallId::try_from(id)?,
            Outcome::Done {
                seen: ScreenVersion::NONE,
            },
        )],
    })
}

/// What one act sent, read back.
fn sent(act: Option<&Act>) -> Result<Value> {
    let Some(Act::Send(text)) = act else {
        bail!("not a send: {act:?}");
    };
    Ok(serde_json::from_str(text)?)
}

/// A lane that asked, connected, and got `resp_1` with one call.
fn answered(settings: &Settings, now: Instant) -> Result<Lane> {
    let mut lane = Lane::default();
    lane.start(settings, &job(begin()?), None, now);
    lane.connected(now);
    lane.heard(settings, &call("call_1", "press", r#"{"element":4}"#));
    lane.heard(settings, &completed("resp_1"));
    Ok(lane)
}

#[test]
fn a_new_lane_connects_then_asks_and_hears_each_call_at_once() -> Result<()> {
    let settings = settings(Vec::new());
    let now = Instant::now();
    let mut lane = Lane::default();
    let acts = lane.start(&settings, &job(begin()?), None, now);
    assert_eq!(acts.first(), Some(&Act::Reconnect));
    let first = sent(acts.get(1))?;
    assert!(first.get("previous_response_id").is_none());
    assert_eq!(lane.phase(), Phase::Waiting);
    lane.connected(now);
    assert_eq!(lane.phase(), Phase::Waiting);

    let acts = lane.heard(&settings, &call("call_1", "press", r#"{"element":4}"#));
    assert!(matches!(acts.as_slice(), [Act::Think(Thought::Call(_))]));
    let acts = lane.heard(&settings, &completed("resp_1"));
    assert!(
        matches!(acts.as_slice(), [Act::Spent(_), Act::Done]),
        "{acts:?}"
    );
    assert_eq!(lane.phase(), Phase::Idle);
    Ok(())
}

#[test]
fn results_go_on_from_the_last_response_on_the_same_connection() -> Result<()> {
    let settings = settings(Vec::new());
    let mut lane = answered(&settings, Instant::now())?;
    let acts = lane.start(&settings, &job(results("call_1")?), None, Instant::now());
    let [send] = acts.as_slice() else {
        bail!("not one act: {acts:?}");
    };
    let next = sent(Some(send))?;
    assert_eq!(next["previous_response_id"], json!("resp_1"));
    assert_eq!(next["input"][0]["call_id"], json!("call_1"));
    let words = lane.heard(&settings, &said("Saved."));
    assert_eq!(words, vec![Act::Think(Thought::Said("Saved.".into()))]);
    Ok(())
}

#[test]
fn a_new_request_starts_a_new_chain_on_the_same_connection() -> Result<()> {
    let settings = settings(Vec::new());
    let mut lane = answered(&settings, Instant::now())?;
    let acts = lane.start(&settings, &job(begin()?), None, Instant::now());
    let [send] = acts.as_slice() else {
        bail!("not one act: {acts:?}");
    };
    assert!(sent(Some(send))?.get("previous_response_id").is_none());
    Ok(())
}

#[test]
fn calls_the_contract_refuses_are_answered_at_once_a_few_times_in_a_row() -> Result<()> {
    let settings = settings(Vec::new());
    let mut lane = Lane::default();
    lane.start(&settings, &job(begin()?), None, Instant::now());
    lane.connected(Instant::now());
    for round in 0..=MOST_REFUSED {
        let id = format!("call_{round}");
        assert_eq!(lane.heard(&settings, &call(&id, "Press", "{}")), Vec::new());
        let acts = lane.heard(&settings, &completed(&format!("resp_{round}")));
        if round == MOST_REFUSED {
            assert!(
                matches!(acts.as_slice(), [Act::Spent(_), Act::Failed(None)]),
                "{acts:?}"
            );
            assert_eq!(lane.phase(), Phase::Idle);
            return Ok(());
        }
        let continued = sent(acts.get(1))?;
        assert_eq!(
            continued["previous_response_id"],
            json!(format!("resp_{round}"))
        );
        assert_eq!(
            continued["input"][0]["output"],
            json!(r#"{"invalid":"name"}"#)
        );
        assert_eq!(lane.phase(), Phase::Waiting);
    }
    bail!("never gave up")
}

#[test]
fn a_failed_response_forgets_the_chain_and_keeps_the_connection() -> Result<()> {
    let settings = settings(Vec::new());
    let mut lane = answered(&settings, Instant::now())?;
    lane.start(&settings, &job(results("call_1")?), None, Instant::now());
    let failed = json!({ "type": "response.failed", "response": { "id": "resp_2", "error": { "code": "server_error", "message": "made-up" } } });
    let acts = lane.heard(&settings, &failed.to_string());
    let [Act::Failed(Some(fault))] = acts.as_slice() else {
        bail!("not failed: {acts:?}");
    };
    assert_eq!(fault.kind, Kind::Unexpected);
    assert_eq!((lane.phase(), lane.previous()), (Phase::Idle, None));
    let again = lane.start(&settings, &job(begin()?), None, Instant::now());
    assert!(matches!(again.as_slice(), [Act::Send(_)]), "{again:?}");
    Ok(())
}

#[test]
fn an_expired_chain_or_a_broken_connection_opens_a_new_one_next_turn() -> Result<()> {
    let settings = settings(Vec::new());
    let expired = r#"{"type":"error","status":400,"error":{"type":"invalid_request_error","code":"previous_response_not_found","message":"made-up"}}"#;
    let mut lane = answered(&settings, Instant::now())?;
    lane.start(&settings, &job(results("call_1")?), None, Instant::now());
    let acts = lane.heard(&settings, expired);
    assert!(matches!(acts.as_slice(), [Act::Failed(Some(fault))] if fault.kind == Kind::Expired));
    assert_eq!(lane.phase(), Phase::Closed);
    let again = lane.start(&settings, &job(begin()?), None, Instant::now());
    assert_eq!(again.first(), Some(&Act::Reconnect));

    let mut lane = answered(&settings, Instant::now())?;
    let acts = lane.broken(Trouble::Lost, Operation::Create);
    assert!(
        matches!(acts.as_slice(), [Act::Failed(Some(fault))] if fault.kind == Kind::Unreachable)
    );
    let unchained = lane.start(&settings, &job(results("call_1")?), None, Instant::now());
    assert_eq!(unchained, vec![Act::Failed(None)]);

    let mut lane = answered(&settings, Instant::now())?;
    lane.lost();
    assert_eq!((lane.phase(), lane.previous()), (Phase::Closed, None));
    let again = lane.start(&settings, &job(begin()?), None, Instant::now());
    assert_eq!(again.first(), Some(&Act::Reconnect));
    Ok(())
}

#[test]
fn an_old_connection_is_replaced_only_when_a_request_begins() -> Result<()> {
    let settings = settings(Vec::new());
    let opened = Instant::now();
    let later = opened + REOPEN_AFTER + Duration::from_secs(60);
    let mut lane = answered(&settings, opened)?;
    let results = lane.start(&settings, &job(results("call_1")?), None, later);
    assert!(matches!(results.as_slice(), [Act::Send(_)]), "{results:?}");
    lane.heard(&settings, &completed("resp_2"));
    let begins = lane.start(&settings, &job(begin()?), None, later);
    assert_eq!(begins.first(), Some(&Act::Reconnect));
    Ok(())
}

#[test]
fn what_cannot_be_read_closes_the_connection_and_stray_messages_are_ignored() -> Result<()> {
    let settings = settings(Vec::new());
    let mut lane = answered(&settings, Instant::now())?;
    assert_eq!(lane.heard(&settings, &said("late words")), Vec::new());
    lane.start(&settings, &job(results("call_1")?), None, Instant::now());
    let acts = lane.heard(&settings, "not json");
    assert!(
        matches!(acts.as_slice(), [Act::Failed(Some(fault))] if fault.kind == Kind::Unexpected)
    );
    assert_eq!(lane.phase(), Phase::Closed);
    Ok(())
}

#[test]
fn a_picture_goes_with_the_words_and_with_results_only_after_a_surprise() -> Result<()> {
    let with = |outcome| -> Result<bool> {
        Ok(Lane::wants_picture(&Turn::Results {
            outcomes: vec![(CallId::try_from("call_1")?, outcome)],
        }))
    };
    assert!(Lane::wants_picture(&begin()?));
    assert!(with(Outcome::NotSent(NotSent::Changed))?);
    assert!(with(Outcome::NotSent(NotSent::Gone))?);
    assert!(with(Outcome::Unanswered)?);
    assert!(!with(Outcome::Done {
        seen: ScreenVersion::NONE
    })?);
    assert!(!with(Outcome::NotSent(NotSent::TimedOut))?);
    assert!(!with(Outcome::Refused(Refusal::Secret))?);
    Ok(())
}

/// A lane whose first request was sent on an open connection.
fn asking(settings: &Settings) -> Result<(Lane, Value)> {
    let mut lane = Lane::default();
    let acts = lane.start(settings, &job(begin()?), None, Instant::now());
    lane.connected(Instant::now());
    let first = sent(acts.get(1))?;
    Ok((lane, first))
}

#[test]
fn a_request_turned_away_before_it_started_is_sent_again_twice_then_given_up() -> Result<()> {
    let settings = settings(Vec::new());
    let (mut lane, first) = asking(&settings)?;
    let acts = lane.heard(
        &settings,
        &turned_away(429, "rate_limit_exceeded", Some("3")),
    );
    let [Act::Wait(pause), again] = acts.as_slice() else {
        bail!("not sent again: {acts:?}");
    };
    assert_eq!(*pause, Duration::from_secs(3));
    assert_eq!(sent(Some(again))?, first);

    let acts = lane.heard(&settings, &turned_away(503, "server_is_overloaded", None));
    assert!(
        matches!(acts.as_slice(), [Act::Wait(pause), Act::Send(_)] if *pause == FIRST_PAUSE * 2),
        "{acts:?}"
    );

    let acts = lane.heard(&settings, &turned_away(429, "rate_limit_exceeded", None));
    let [Act::Failed(Some(fault))] = acts.as_slice() else {
        bail!("not given up: {acts:?}");
    };
    assert_eq!(
        (fault.kind, fault.retry),
        (Kind::RateLimited, Retry::Exhausted)
    );
    assert_eq!(MOST_RETRIES, 2);
    Ok(())
}

#[test]
fn a_request_is_never_sent_again_once_its_response_began() -> Result<()> {
    let settings = settings(Vec::new());
    let (mut lane, _) = asking(&settings)?;
    let created = json!({ "type": "response.created", "response": { "id": "resp_1", "status": "in_progress" } });
    assert_eq!(lane.heard(&settings, &created.to_string()), Vec::new());
    let acts = lane.heard(&settings, &turned_away(429, "rate_limit_exceeded", None));
    assert!(
        matches!(acts.as_slice(), [Act::Failed(Some(f))] if f.retry == Retry::Temporary),
        "{acts:?}"
    );

    let (mut lane, _) = asking(&settings)?;
    lane.heard(&settings, &call("call_1", "press", r#"{"element":4}"#));
    let acts = lane.heard(&settings, &turned_away(500, "server_error", None));
    assert!(
        matches!(acts.as_slice(), [Act::Failed(Some(_))]),
        "{acts:?}"
    );
    Ok(())
}

#[test]
fn results_permanent_faults_and_long_waits_are_not_tried_again() -> Result<()> {
    let settings = settings(Vec::new());
    let mut lane = answered(&settings, Instant::now())?;
    lane.start(&settings, &job(results("call_1")?), None, Instant::now());
    let acts = lane.heard(&settings, &turned_away(429, "rate_limit_exceeded", None));
    assert!(
        matches!(acts.as_slice(), [Act::Failed(Some(_))]),
        "chained: {acts:?}"
    );

    let (mut lane, _) = asking(&settings)?;
    let acts = lane.heard(&settings, &turned_away(400, "invalid_value", None));
    assert!(
        matches!(acts.as_slice(), [Act::Failed(Some(f))] if f.retry == Retry::Permanent),
        "{acts:?}"
    );

    let (mut lane, _) = asking(&settings)?;
    let too_long = (MOST_PAUSE + Duration::from_secs(1)).as_secs().to_string();
    let acts = lane.heard(
        &settings,
        &turned_away(429, "rate_limit_exceeded", Some(&too_long)),
    );
    let [Act::Failed(Some(fault))] = acts.as_slice() else {
        bail!("waited too long: {acts:?}");
    };
    assert_eq!(fault.retry_after, Some(MOST_PAUSE + Duration::from_secs(1)));
    Ok(())
}

#[test]
fn a_connection_that_could_not_open_is_dialled_again_for_the_same_request() -> Result<()> {
    let settings = settings(Vec::new());
    let mut lane = Lane::default();
    let acts = lane.start(&settings, &job(begin()?), None, Instant::now());
    let first = sent(acts.get(1))?;
    let acts = lane.broken(Trouble::NotConnected, Operation::Connect);
    let [Act::Wait(pause), Act::Reconnect, again] = acts.as_slice() else {
        bail!("not dialled again: {acts:?}");
    };
    assert_eq!((*pause, sent(Some(again))?), (FIRST_PAUSE, first));
    let acts = lane.broken(Trouble::Lost, Operation::Create);
    assert!(
        matches!(acts.as_slice(), [Act::Failed(Some(f))] if f.kind == Kind::Unreachable),
        "{acts:?}"
    );
    Ok(())
}
