use std::time::Duration;

use anyhow::Result;
use dove_contract::live::{LaneId, Outcome, RequestId, ScreenVersion};
use dove_runtime::board::{Care, Effect, Finish, Report};
use dove_runtime::clock::Mark;

use crate::support::{Bench, HEARD_ON, acts, finish, started, thinks};

const fn ms(millis: u64) -> Duration {
    Duration::from_millis(millis)
}

fn asked(effects: &[Effect]) -> usize {
    effects
        .iter()
        .filter(|effect| matches!(effect, Effect::Report(Report::Asked { .. })))
        .count()
}

fn wakes(effects: &[Effect]) -> usize {
    effects
        .iter()
        .filter(|effect| matches!(effect, Effect::Wake { .. }))
        .count()
}

#[test]
fn a_harmless_command_waits_120_ms_and_a_careful_one_450_ms() {
    assert_eq!(Care::Harmless.wait(), ms(120));
    assert_eq!(Care::Careful.wait(), ms(450));
}

#[test]
fn a_command_runs_once_its_words_stay_the_same_for_its_care_time() -> Result<()> {
    for (words, care) in [("quick", ms(120)), ("slow", ms(450))] {
        let mut bench = Bench::with_reflex();
        let stable = bench.now;
        let effects = bench.heard(words, stable)?;
        assert!(acts(&effects).is_empty(), "{words}");
        assert!(
            effects.contains(&Effect::Wake { at: stable + care }),
            "{words}"
        );

        bench.now = stable + care - ms(1);
        assert!(acts(&bench.wake()).is_empty(), "{words}");

        bench.now = stable + care;
        let effects = bench.wake();
        assert_eq!(acts(&effects), ["reflex-1"], "{words}");
        assert_eq!(started(&effects), [(RequestId::FIRST, LaneId::FRONT)]);
        assert_eq!(thinks(&effects), 0);
        assert!(effects.contains(&Effect::Report(Report::Marked {
            request: RequestId::FIRST,
            mark: Mark::Asked,
            at: stable,
        })));
    }
    Ok(())
}

#[test]
fn the_command_acts_on_the_screen_its_words_were_heard_on() -> Result<()> {
    let mut bench = Bench::with_reflex();
    let stable = bench.now;
    bench.heard("quick", stable)?;
    bench.now += ms(120);
    let effects = bench.wake();
    let seen = effects.iter().position(|effect| {
        matches!(effect, Effect::Seen { lane, screen } if *lane == LaneId::FRONT && screen.version == HEARD_ON)
    });
    let act = effects
        .iter()
        .position(|effect| matches!(effect, Effect::Act { .. }));
    assert!(seen.is_some() && seen < act, "{effects:?}");
    assert_ne!(HEARD_ON, ScreenVersion::NONE);
    Ok(())
}

#[test]
fn words_stable_for_long_enough_already_act_at_once() -> Result<()> {
    let mut bench = Bench::with_reflex();
    let stable = bench.now;
    bench.now += ms(200);
    let effects = bench.heard("quick", stable)?;
    assert_eq!(acts(&effects), ["reflex-1"]);
    assert_eq!(wakes(&effects), 0);
    Ok(())
}

#[test]
fn a_command_fires_once_and_never_twice_for_the_same_words() -> Result<()> {
    let mut bench = Bench::with_reflex();
    let stable = bench.now;
    bench.heard("quick", stable)?;
    bench.now += ms(120);
    assert_eq!(acts(&bench.wake()), ["reflex-1"]);

    bench.now += ms(300);
    assert!(acts(&bench.wake()).is_empty());
    assert!(acts(&bench.heard("quick", stable)?).is_empty());
    assert!(acts(&bench.heard("quick", bench.now)?).is_empty());
    let last = bench.ask("quick")?;
    assert!(acts(&last).is_empty());
    assert_eq!((asked(&last), thinks(&last)), (0, 0));

    let next = bench.now;
    bench.heard("quick", next)?;
    bench.now += ms(120);
    assert_eq!(acts(&bench.wake()), ["reflex-2"]);
    Ok(())
}

#[test]
fn newer_words_cancel_a_pending_command() -> Result<()> {
    let mut bench = Bench::with_reflex();
    let stable = bench.now;
    bench.heard("quick", stable)?;
    bench.now += ms(50);
    bench.heard("quick and more", bench.now)?;
    bench.now = stable + ms(120);
    assert!(acts(&bench.wake()).is_empty());
    bench.now = stable + ms(600);
    assert!(acts(&bench.wake()).is_empty());

    let last = bench.ask("quick and more")?;
    assert!(acts(&last).is_empty());
    assert_eq!(thinks(&last), 1);
    Ok(())
}

#[test]
fn newer_words_with_another_command_wait_their_own_care_time() -> Result<()> {
    let mut bench = Bench::with_reflex();
    let first = bench.now;
    bench.heard("quick", first)?;
    let second = first + ms(50);
    bench.now = second;
    bench.heard("slow", second)?;
    bench.now = first + ms(120);
    assert!(acts(&bench.wake()).is_empty());
    bench.now = second + ms(450);
    assert_eq!(acts(&bench.wake()), ["reflex-1"]);
    Ok(())
}

#[test]
fn the_same_words_heard_again_keep_their_first_stable_time() -> Result<()> {
    let mut bench = Bench::with_reflex();
    let stable = bench.now;
    bench.heard("slow", stable)?;
    bench.now += ms(300);
    bench.heard("slow", bench.now)?;
    bench.now = stable + ms(450);
    assert_eq!(acts(&bench.wake()), ["reflex-1"]);
    Ok(())
}

#[test]
fn a_reflex_request_ends_with_its_one_outcome_and_no_planner() -> Result<()> {
    let mut bench = Bench::with_reflex();
    let stable = bench.now;
    bench.heard("quick", stable)?;
    bench.now += ms(120);
    bench.wake();
    let effects = bench.acted(
        LaneId::FRONT,
        RequestId::FIRST,
        "reflex-1",
        Outcome::Done {
            seen: HEARD_ON.next(),
        },
    )?;
    assert_eq!(finish(&effects), Some(Finish::Done));
    assert_eq!(thinks(&effects), 0);
    Ok(())
}

#[test]
fn final_words_the_reflex_knows_act_at_once_without_a_planner() -> Result<()> {
    let mut bench = Bench::with_reflex();
    let stable = bench.now;
    bench.heard("slow", stable)?;
    bench.now += ms(100);
    let effects = bench.ask("slow")?;
    assert_eq!(acts(&effects), ["reflex-1"]);
    assert_eq!((asked(&effects), thinks(&effects)), (1, 0));
    Ok(())
}

#[test]
fn words_the_reflex_does_not_know_wait_for_the_final_words() -> Result<()> {
    let mut bench = Bench::with_reflex();
    let effects = bench.heard("open the report", bench.now)?;
    assert!(effects.is_empty(), "{effects:?}");
    bench.now += ms(1000);
    assert!(bench.wake().is_empty());
    assert_eq!(thinks(&bench.ask("open the report")?), 1);
    Ok(())
}

#[test]
fn without_a_reflex_heard_words_do_nothing() -> Result<()> {
    let mut bench = Bench::new();
    let stable = bench.now;
    bench.now += ms(1000);
    assert!(bench.heard("quick", stable)?.is_empty());
    assert_eq!(thinks(&bench.ask("quick")?), 1);
    Ok(())
}

#[test]
fn stop_ends_the_persons_newest_request_only() -> Result<()> {
    let mut bench = Bench::with_reflex();
    bench.ask("do one thing")?;
    bench.ask("do another")?;
    let stable = bench.now;
    bench.heard("halt", stable)?;
    bench.now += ms(120);
    let effects = bench.wake();
    let newest = RequestId::FIRST.next();
    assert!(effects.contains(&Effect::Report(Report::Finished {
        request: newest,
        finish: Finish::Stopped,
    })));
    assert_eq!(finish(&effects), Some(Finish::Stopped));
    assert!(effects.contains(&Effect::Report(Report::Marked {
        request: newest,
        mark: Mark::StopAsked,
        at: stable,
    })));
    let finished = effects
        .iter()
        .filter(|effect| matches!(effect, Effect::Report(Report::Finished { .. })))
        .count();
    assert_eq!(finished, 1);

    let last = bench.ask("halt")?;
    assert_eq!((asked(&last), thinks(&last)), (0, 0));
    Ok(())
}

#[test]
fn a_command_with_every_lane_busy_goes_to_the_queue_with_its_final_words() -> Result<()> {
    let mut bench = Bench::with_reflex();
    for _ in LaneId::all() {
        bench.ask("do something")?;
    }
    let stable = bench.now;
    bench.heard("quick", stable)?;
    bench.now += ms(120);
    assert!(acts(&bench.wake()).is_empty());
    bench.end_turn(LaneId::FRONT, RequestId::FIRST);
    bench.now += ms(500);
    assert!(acts(&bench.wake()).is_empty(), "acted late");
    for _ in 0..LaneId::all().count() {
        bench.ask("fill the lane again")?;
    }
    let last = bench.ask("quick")?;
    assert!(
        last.iter()
            .any(|effect| matches!(effect, Effect::Report(Report::Queued { .. })))
    );
    Ok(())
}

#[test]
fn final_words_that_mean_something_else_go_to_the_planner() -> Result<()> {
    let mut bench = Bench::with_reflex();
    let stable = bench.now;
    bench.heard("quick", stable)?;
    bench.now += ms(120);
    assert_eq!(acts(&bench.wake()), ["reflex-1"]);
    let last = bench.ask("quick, then send it")?;
    assert!(acts(&last).is_empty());
    assert_eq!((asked(&last), thinks(&last)), (1, 1));

    let mut bench = Bench::with_reflex();
    bench.heard("quick", bench.now)?;
    bench.now += ms(60);
    let last = bench.ask("slow")?;
    assert!(acts(&last).is_empty(), "{last:?}");
    assert_eq!(thinks(&last), 1);
    Ok(())
}

#[test]
fn after_one_command_the_rest_of_the_words_wait_for_the_final_words() -> Result<()> {
    let mut bench = Bench::with_reflex();
    let stable = bench.now;
    bench.heard("quick", stable)?;
    bench.now += ms(120);
    assert_eq!(acts(&bench.wake()), ["reflex-1"]);
    let later = bench.now;
    assert!(acts(&bench.heard("slow", later)?).is_empty());
    bench.now = later + ms(450);
    assert!(acts(&bench.wake()).is_empty());
    Ok(())
}

#[test]
fn final_words_for_a_pending_command_with_every_lane_busy_are_queued() -> Result<()> {
    let mut bench = Bench::with_reflex();
    for _ in LaneId::all() {
        bench.ask("do something")?;
    }
    bench.heard("quick", bench.now)?;
    bench.now += ms(60);
    let last = bench.ask("quick")?;
    assert!(acts(&last).is_empty());
    assert!(
        last.iter()
            .any(|effect| matches!(effect, Effect::Report(Report::Queued { .. })))
    );
    Ok(())
}
