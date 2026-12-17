//! An item the model picked by number is pressed as it was read: no read comes between, since a
//! new read of a window voids the ids of the one before.

use anyhow::{Context, Result};
use dove_agent::ports::{CallId, Effect, Element, Said, Scroll, Seen, Step, Target};
use dove_contract::run::{Role, RunCommand, RunEvent};

use crate::fake::{Rig, World, app, element, rules};

/// Jotter is in front showing the links "Save" and "Later", and acting changes it.
fn desk(second: Role) -> Result<World> {
    let jotter = app("com.example.jotter", "Jotter")?;
    Ok(World {
        installed: vec![jotter.clone()],
        front: Some(jotter),
        seen: Some(Seen {
            elements: vec![element(1, Role::Link, "Save"), element(2, second, "Later")],
            whole: true,
            lists: Vec::new(),
        }),
        changes: true,
        ..World::default()
    })
}

fn press(number: u32) -> Step {
    Step::Press {
        target: Target::Element(number),
        effect: Effect::Plain,
    }
}

fn planned(world: World, steps: Vec<Step>) -> Result<Rig> {
    let mut rig = Rig::thinking(world, rules()?);
    rig.typed("do it")?;
    rig.said(Said::Ready);
    rig.said(Said::Plan {
        call: CallId::new("c1".to_owned()),
        steps,
    });
    Ok(rig)
}

/// The log from the plan on: what the run did with the items it was given.
fn after_plan(rig: &Rig) -> Vec<String> {
    rig.log()
        .into_iter()
        .skip_while(|line| !line.starts_with("model words"))
        .skip(1)
        .collect()
}

fn read_before(rig: &Rig, pressed: &str) -> bool {
    after_plan(rig)
        .iter()
        .take_while(|line| *line != pressed)
        .any(|line| line.starts_with("visible") || line.starts_with("menus"))
}

#[test]
fn a_picked_item_is_pressed_with_no_read_before_it() -> Result<()> {
    let mut rig = planned(desk(Role::Link)?, vec![press(1)])?;
    rig.wait(2_100);
    let log = after_plan(&rig);
    assert!(log.iter().any(|line| line == "press Save"), "{log:?}");
    assert!(!read_before(&rig, "press Save"), "{log:?}");
    Ok(())
}

#[test]
fn a_later_step_in_the_same_plan_presses_its_picked_item() -> Result<()> {
    let mut rig = planned(desk(Role::Link)?, vec![press(1), press(2)])?;
    rig.wait(2_100);
    let log = after_plan(&rig);
    assert!(log.iter().any(|line| line == "press Later"), "{log:?}");
    assert!(!read_before(&rig, "press Later"), "{log:?}");
    Ok(())
}

#[test]
fn a_picked_item_after_a_row_proven_selected_is_still_pressed() -> Result<()> {
    let mut world = desk(Role::Link)?;
    world.seen = Some(Seen {
        elements: vec![
            Element {
                selected: Some(false),
                ..element(1, Role::Row, "Save")
            },
            element(2, Role::Link, "Later"),
        ],
        whole: true,
        lists: Vec::new(),
    });
    world.selects = Some("Save".to_owned());
    let mut rig = planned(world, vec![press(1), press(2)])?;
    rig.wait(2_100);
    let log = after_plan(&rig);
    assert!(log.iter().any(|line| line == "press Later"), "{log:?}");
    Ok(())
}

/// A scroll proven by looking leaves the ids live, yet a picked item it moved is refused as changed,
/// as the real check by position does: it is never pressed where it no longer is.
#[test]
fn a_picked_item_a_scroll_moved_is_refused_as_changed_and_not_pressed() -> Result<()> {
    let mut world = desk(Role::Link)?;
    world.changes = false;
    world.scrolled_by = -30;
    let mut rig = planned(world, vec![Step::Scroll(Scroll::Down), press(2)])?;
    rig.wait(2_100);
    let log = after_plan(&rig);
    assert!(log.iter().any(|line| line == "moved Later"), "{log:?}");
    assert!(!log.iter().any(|line| line == "press Later"), "{log:?}");
    assert!(!read_before(&rig, "moved Later"), "{log:?}");
    Ok(())
}

#[test]
fn a_picked_item_behind_a_card_is_pressed_once_approved() -> Result<()> {
    let mut rig = planned(desk(Role::Button)?, vec![press(1), press(2)])?;
    rig.wait(2_100);
    let approval = rig
        .events()
        .iter()
        .find_map(|event| {
            if let RunEvent::ApprovalNeeded { approval, .. } = event {
                Some(approval.id)
            } else {
                None
            }
        })
        .context("no approval asked")?;
    rig.command(RunCommand::Approve { approval });
    rig.wait(2_100);
    let log = after_plan(&rig);
    assert!(log.iter().any(|line| line == "press Later"), "{log:?}");
    assert!(!read_before(&rig, "press Later"), "{log:?}");
    Ok(())
}

#[test]
fn a_picked_item_is_pressed_after_a_pause() -> Result<()> {
    let mut rig = planned(desk(Role::Link)?, vec![press(1)])?;
    let run = rig
        .events()
        .iter()
        .find_map(|event| {
            if let RunEvent::Started { run } = event {
                Some(*run)
            } else {
                None
            }
        })
        .context("no run started")?;
    rig.command(RunCommand::Pause { run });
    rig.wait(500);
    rig.command(RunCommand::Resume { run });
    rig.wait(2_100);
    let log = after_plan(&rig);
    assert!(log.iter().any(|line| line == "press Save"), "{log:?}");
    assert!(!read_before(&rig, "press Save"), "{log:?}");
    Ok(())
}
