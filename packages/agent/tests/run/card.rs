//! Holding an approval card stops its time while the person reads it. It never answers the card, and
//! a held card still runs out five minutes after it was asked.

use std::time::Duration;

use anyhow::Result;
use dove_contract::run::{PauseReason, RunCommand, RunEvent, Settlement};
use dove_contract::value::ApprovalId;

use crate::fake::{Rig, rules};
use crate::{approval, count, run_id, showing};

/// The fake clock's wall time, which stays put while its deadlines move on.
const NOW: u32 = 1_800_000_000;

fn asked() -> Result<(Rig, ApprovalId)> {
    let mut rig = Rig::new(showing(&["Send"], true)?, rules()?);
    rig.typed("press Send")?;
    let id = approval(&rig)?;
    Ok((rig, id))
}

fn hold(rig: &mut Rig, approval: ApprovalId, held: bool) {
    rig.command(RunCommand::Hold { approval, held });
}

/// What the card heard since the ask: its new times, and how it settled.
fn since_asked(rig: &Rig) -> Vec<RunEvent> {
    rig.events()
        .into_iter()
        .skip_while(|event| !matches!(event, RunEvent::ApprovalNeeded { .. }))
        .skip(1)
        .collect()
}

#[test]
fn a_held_card_waits_and_runs_on_with_the_time_it_had_left() -> Result<()> {
    let (mut rig, id) = asked()?;
    let run = run_id(&rig)?;
    rig.wait(20_000);
    hold(&mut rig, id, true);
    rig.wait(100_000);
    hold(&mut rig, id, false);
    rig.wait(39_000);
    let timed = |expires_at_unix_s, held_s| RunEvent::ApprovalTimed {
        run,
        approval: id,
        expires_at_unix_s,
        held_s,
    };
    assert_eq!(
        since_asked(&rig),
        [timed(NOW + 280, Some(40)), timed(NOW + 40, None)],
        "the engine says each new time, and the card is still open"
    );
    rig.wait(1_000);
    assert_eq!(
        since_asked(&rig)[2..],
        [
            RunEvent::ApprovalSettled {
                run,
                approval: id,
                settlement: Settlement::Expired,
            },
            RunEvent::Paused {
                run,
                reason: PauseReason::ApprovalExpired {},
            },
        ]
    );
    assert_eq!(count(&rig, "press"), 0, "running out means no");
    Ok(())
}

#[test]
fn a_held_card_still_runs_out_five_minutes_after_it_was_asked() -> Result<()> {
    let (mut rig, id) = asked()?;
    hold(&mut rig, id, true);
    rig.wait(299_000);
    assert_eq!(since_asked(&rig).len(), 1, "still open after 4:59");
    rig.wait(1_000);
    assert!(
        since_asked(&rig).iter().any(|event| matches!(
            event,
            RunEvent::ApprovalSettled {
                settlement: Settlement::Expired,
                ..
            }
        )),
        "{:?}",
        since_asked(&rig)
    );
    hold(&mut rig, id, false);
    rig.command(RunCommand::Approve { approval: id });
    assert_eq!(
        count(&rig, "press"),
        0,
        "a hold never allows, and a card that ran out takes no yes"
    );
    Ok(())
}

#[test]
fn letting_go_near_the_end_keeps_the_five_minutes() -> Result<()> {
    let (mut rig, id) = asked()?;
    let run = run_id(&rig)?;
    hold(&mut rig, id, true);
    rig.wait(280_000);
    hold(&mut rig, id, false);
    assert_eq!(
        since_asked(&rig).last(),
        Some(&RunEvent::ApprovalTimed {
            run,
            approval: id,
            expires_at_unix_s: NOW + 20,
            held_s: None,
        })
    );
    Ok(())
}

#[test]
fn a_hold_for_another_card_or_said_twice_changes_nothing() -> Result<()> {
    let (mut rig, id) = asked()?;
    hold(&mut rig, ApprovalId::new(uuid::Uuid::nil()), true);
    hold(&mut rig, id, false);
    hold(&mut rig, id, true);
    hold(&mut rig, id, true);
    assert_eq!(since_asked(&rig).len(), 1, "{:?}", since_asked(&rig));
    Ok(())
}

/// The card's minute is over, but the tick that would settle it has not come yet.
fn past_the_deadline(rig: &Rig) {
    rig.world().now.0 += Duration::from_secs(61);
}

fn expired(rig: &Rig) -> bool {
    since_asked(rig).iter().any(|event| {
        matches!(
            event,
            RunEvent::ApprovalSettled {
                settlement: Settlement::Expired,
                ..
            }
        )
    })
}

#[test]
fn a_hold_that_comes_after_the_deadline_lets_the_card_run_out() -> Result<()> {
    let (mut rig, id) = asked()?;
    past_the_deadline(&rig);
    hold(&mut rig, id, true);
    rig.tick();
    assert!(expired(&rig), "{:?}", since_asked(&rig));
    assert!(
        !since_asked(&rig)
            .iter()
            .any(|event| matches!(event, RunEvent::ApprovalTimed { .. })),
        "{:?}",
        since_asked(&rig)
    );
    Ok(())
}

#[test]
fn a_yes_that_comes_after_the_deadline_is_a_no() -> Result<()> {
    let (mut rig, id) = asked()?;
    past_the_deadline(&rig);
    rig.command(RunCommand::Approve { approval: id });
    rig.tick();
    assert!(expired(&rig), "{:?}", since_asked(&rig));
    assert_eq!(count(&rig, "press"), 0, "{:?}", rig.log());
    Ok(())
}
