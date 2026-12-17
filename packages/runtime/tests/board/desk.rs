use std::time::Duration;

use anyhow::{Context, Result};
use dove_contract::live::{LANES, LaneId, RequestId};
use dove_runtime::board::{Effect, Finish, Input, MOST_QUEUED, Report};
use dove_runtime::clock::Mark;

use crate::support::{Bench, finish, marks, started, thinks};

#[test]
fn a_request_starts_in_the_front_lane_and_the_planner_begins() -> Result<()> {
    let mut bench = Bench::new();
    let effects = bench.ask("open the report")?;
    assert_eq!(started(&effects), [(RequestId::FIRST, LaneId::FRONT)]);
    assert_eq!(marks(&effects), [Mark::Asked]);
    assert_eq!(thinks(&effects), 1);
    Ok(())
}

#[test]
fn requests_run_side_by_side_then_wait_their_turn() -> Result<()> {
    let mut bench = Bench::new();
    let mut lanes = Vec::new();
    for _ in 0..LANES {
        lanes.extend(started(&bench.ask("do something")?));
    }
    let used: Vec<LaneId> = lanes.iter().map(|&(_, lane)| lane).collect();
    assert_eq!(used, LaneId::all().collect::<Vec<_>>());

    let waiting = bench.ask("one more")?;
    assert!(started(&waiting).is_empty());
    let queued = RequestId::FIRST.next().next().next().next();
    assert!(waiting.contains(&Effect::Report(Report::Queued {
        request: queued,
        ahead: 0
    })));

    let effects = bench.end_turn(LaneId::FRONT, RequestId::FIRST);
    assert_eq!(finish(&effects), Some(Finish::Done));
    assert_eq!(started(&effects), [(queued, LaneId::FRONT)]);
    Ok(())
}

#[test]
fn a_full_queue_turns_a_request_away() -> Result<()> {
    let mut bench = Bench::new();
    for _ in 0..LANES + MOST_QUEUED {
        bench.ask("do something")?;
    }
    assert_eq!(finish(&bench.ask("too many")?), Some(Finish::QueueFull));
    Ok(())
}

#[test]
fn stop_ends_every_lane_and_the_queue_at_once() -> Result<()> {
    let mut bench = Bench::new();
    for _ in 0..=LANES {
        bench.ask("do something")?;
    }
    let pressed = bench.now;
    bench.now += Duration::from_millis(3);
    let effects = bench.step(Input::StopAll { at: pressed });

    let stopped = effects
        .iter()
        .filter(|effect| {
            matches!(
                effect,
                Effect::Report(Report::Finished {
                    finish: Finish::Stopped,
                    ..
                })
            )
        })
        .count();
    assert_eq!(stopped, LANES + 1);
    let cancels = effects
        .iter()
        .filter(|effect| matches!(effect, Effect::Cancel { .. }))
        .count();
    assert_eq!(cancels, LANES);
    assert_eq!(started(&effects), [], "nothing waiting starts after a stop");

    let asked_at = effects.iter().find_map(|effect| match effect {
        Effect::Report(Report::Marked {
            mark: Mark::StopAsked,
            at,
            ..
        }) => Some(*at),
        Effect::Report(_)
        | Effect::Think { .. }
        | Effect::Act { .. }
        | Effect::Cancel { .. }
        | Effect::Seen { .. }
        | Effect::Wake { .. }
        | Effect::Mark { .. } => None,
    });
    assert_eq!(asked_at, Some(pressed), "the stop is timed from the key");
    Ok(())
}

#[test]
fn stopping_one_request_leaves_the_others_running() -> Result<()> {
    let mut bench = Bench::new();
    for _ in 0..LANES + 2 {
        bench.ask("do something")?;
    }
    let second = RequestId::FIRST.next();
    let at = bench.now;
    let effects = bench.step(Input::Stop {
        request: second,
        at,
    });
    assert_eq!(finished(&effects), [(second, Finish::Stopped)]);
    let second_lane = lane(1)?;
    let cancel = effects
        .iter()
        .position(|effect| *effect == Effect::Cancel { lane: second_lane });
    let stopped = effects.iter().position(|effect| {
        *effect
            == Effect::Mark {
                request: second,
                mark: Mark::Stopped,
            }
    });
    assert!(cancel.is_some() && cancel < stopped, "{effects:?}");
    let waiting = (0..LANES).fold(RequestId::FIRST, |request, _| request.next());
    assert_eq!(started(&effects), [(waiting, second_lane)]);

    let last = waiting.next();
    let effects = bench.step(Input::Stop { request: last, at });
    assert_eq!(finished(&effects), [(last, Finish::Stopped)]);
    assert_eq!(marks(&effects), [Mark::StopAsked, Mark::Stopped]);
    assert!(
        !effects
            .iter()
            .any(|effect| matches!(effect, Effect::Cancel { .. }))
    );

    assert_eq!(bench.step(Input::Stop { request: last, at }), []);
    Ok(())
}

fn lane(index: usize) -> Result<LaneId> {
    LaneId::new(index).context("lane")
}

fn finished(effects: &[Effect]) -> Vec<(RequestId, Finish)> {
    effects
        .iter()
        .filter_map(|effect| match effect {
            Effect::Report(Report::Finished { request, finish }) => Some((*request, *finish)),
            Effect::Report(_)
            | Effect::Think { .. }
            | Effect::Act { .. }
            | Effect::Cancel { .. }
            | Effect::Seen { .. }
            | Effect::Wake { .. }
            | Effect::Mark { .. } => None,
        })
        .collect()
}
