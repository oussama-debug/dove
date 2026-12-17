use anyhow::Result;
use dove_contract::live::{LaneId, Outcome, RequestId, ScreenVersion};
use dove_runtime::board::{Effect, Finish, Input, MOST_TURNS, Turn};
use dove_runtime::clock::Mark;

use crate::support::{Bench, acts, finish, marks, results, thinks};

const FRONT: LaneId = LaneId::FRONT;
const FIRST: RequestId = RequestId::FIRST;
const DONE: Outcome = Outcome::Done {
    seen: ScreenVersion::NONE,
};

#[test]
fn a_call_runs_the_moment_it_is_complete_while_the_planner_goes_on() -> Result<()> {
    let mut bench = Bench::new();
    bench.ask("open the report")?;
    let effects = bench.call(FRONT, FIRST, "a")?;
    assert_eq!(acts(&effects), ["a"]);
    assert_eq!(marks(&effects), [Mark::FirstCall]);
    assert_eq!(thinks(&effects), 0);
    Ok(())
}

#[test]
fn calls_run_one_at_a_time_in_the_order_they_came() -> Result<()> {
    let mut bench = Bench::new();
    bench.ask("open the report")?;
    bench.call(FRONT, FIRST, "a")?;
    let second = bench.call(FRONT, FIRST, "b")?;
    assert!(acts(&second).is_empty());
    assert!(marks(&second).is_empty(), "only the first call is marked");
    let after_first = bench.acted(FRONT, FIRST, "a", DONE)?;
    assert_eq!(acts(&after_first), ["b"]);
    Ok(())
}

#[test]
fn a_call_given_twice_runs_once() -> Result<()> {
    let mut bench = Bench::new();
    bench.ask("open the report")?;
    bench.call(FRONT, FIRST, "a")?;
    bench.acted(FRONT, FIRST, "a", DONE)?;
    assert!(acts(&bench.call(FRONT, FIRST, "a")?).is_empty());
    Ok(())
}

#[test]
fn outcomes_go_back_once_the_turn_and_its_acts_are_over() -> Result<()> {
    let mut bench = Bench::new();
    bench.ask("open the report")?;
    bench.call(FRONT, FIRST, "a")?;
    assert_eq!(
        thinks(&bench.end_turn(FRONT, FIRST)),
        0,
        "an act still runs"
    );
    let effects = bench.acted(FRONT, FIRST, "a", DONE)?;
    let results = effects.iter().find_map(|effect| match effect {
        Effect::Think {
            turn: Turn::Results { outcomes },
            ..
        } => Some(outcomes.clone()),
        Effect::Think { .. }
        | Effect::Act { .. }
        | Effect::Cancel { .. }
        | Effect::Seen { .. }
        | Effect::Wake { .. }
        | Effect::Mark { .. }
        | Effect::Report(_) => None,
    });
    let results = results.unwrap_or_default();
    assert_eq!(results.len(), 1);
    assert_eq!(results.first().map(|(id, _)| id.as_str()), Some("a"));
    Ok(())
}

#[test]
fn a_turn_with_nothing_to_do_finishes_the_request() -> Result<()> {
    let mut bench = Bench::new();
    bench.ask("what time is it")?;
    let effects = bench.end_turn(FRONT, FIRST);
    assert_eq!(finish(&effects), Some(Finish::Done));
    assert!(effects.contains(&Effect::Cancel { lane: FRONT }));
    assert_eq!(marks(&effects), [Mark::Finished]);
    Ok(())
}

#[test]
fn a_failed_turn_ends_the_request_and_drops_its_act() -> Result<()> {
    let mut bench = Bench::new();
    bench.ask("open the report")?;
    bench.call(FRONT, FIRST, "a")?;
    let effects = bench.step(Input::TurnEnded {
        lane: FRONT,
        request: FIRST,
        failed: true,
    });
    assert_eq!(finish(&effects), Some(Finish::Failed));
    assert!(effects.contains(&Effect::Cancel { lane: FRONT }));
    Ok(())
}

#[test]
fn what_comes_late_for_a_finished_request_changes_nothing() -> Result<()> {
    let mut bench = Bench::new();
    bench.ask("open the report")?;
    bench.call(FRONT, FIRST, "a")?;
    let at = bench.now;
    bench.step(Input::StopAll { at });
    assert!(
        bench.acted(FRONT, FIRST, "a", DONE)?.is_empty(),
        "not even what the screen showed is marked"
    );
    assert!(bench.call(FRONT, FIRST, "b")?.is_empty());
    assert!(bench.end_turn(FRONT, FIRST).is_empty());
    Ok(())
}

#[test]
fn a_planner_that_never_stops_calling_is_ended() -> Result<()> {
    let mut bench = Bench::new();
    bench.ask("keep going")?;
    let mut last = Vec::new();
    for turn in 0..MOST_TURNS {
        let id = format!("call-{turn}");
        bench.call(FRONT, FIRST, &id)?;
        bench.end_turn(FRONT, FIRST);
        last = bench.acted(FRONT, FIRST, &id, DONE)?;
    }
    assert_eq!(finish(&last), Some(Finish::TooLong));
    Ok(())
}

#[test]
fn a_turn_whose_only_call_was_made_before_gets_it_back_as_invalid() -> Result<()> {
    let mut bench = Bench::new();
    bench.ask("open the report")?;
    bench.call(FRONT, FIRST, "a")?;
    bench.end_turn(FRONT, FIRST);
    bench.acted(FRONT, FIRST, "a", DONE)?;

    let again = bench.call(FRONT, FIRST, "a")?;
    assert!(acts(&again).is_empty(), "a call is never run twice");
    let effects = bench.end_turn(FRONT, FIRST);
    assert_eq!(finish(&effects), None);
    assert_eq!(
        results(&effects),
        Some(vec![("a".to_owned(), Outcome::Invalid)])
    );
    Ok(())
}

#[test]
fn a_call_the_planner_could_not_read_is_answered_in_its_place() -> Result<()> {
    let mut bench = Bench::new();
    bench.ask("open the report")?;
    bench.call(FRONT, FIRST, "a")?;
    bench.refuse(FRONT, FIRST, "b")?;
    bench.call(FRONT, FIRST, "c")?;
    bench.end_turn(FRONT, FIRST);
    assert_eq!(acts(&bench.acted(FRONT, FIRST, "a", DONE)?), ["c"]);
    let effects = bench.acted(FRONT, FIRST, "c", DONE)?;
    let order: Vec<(String, Outcome)> = ["a", "b", "c"]
        .iter()
        .zip([DONE, Outcome::Invalid, DONE])
        .map(|(id, outcome)| ((*id).to_owned(), outcome))
        .collect();
    assert_eq!(results(&effects), Some(order));
    Ok(())
}

#[test]
fn a_turn_of_only_unreadable_calls_is_not_done() -> Result<()> {
    let mut bench = Bench::new();
    bench.ask("open the report")?;
    bench.refuse(FRONT, FIRST, "b")?;
    let effects = bench.end_turn(FRONT, FIRST);
    assert_eq!(finish(&effects), None);
    assert_eq!(thinks(&effects), 1);
    Ok(())
}
