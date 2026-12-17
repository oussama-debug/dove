//! A press on a row or tab that read as not selected is proven only when that same item reads as
//! selected; any other change in the app proves nothing about it, and ends the wait at once with
//! what changed, never as done. A scroll is proven by a notice of
//! change, or by what is shown having moved. Typing into a password field is proven by the length
//! the field reads back, and what was typed is never shown.

use std::ops::Range;

use anyhow::{Context, Result};
use dove_agent::ports::{
    CallId, Effect, Element, ElementId, ElementKind, Entry, ReadError, Said, Scroll, Seen, Step,
    Target, Text,
};
use dove_agent::run::Event;
use dove_contract::app::FreeChoice;
use dove_contract::run::{Role, RunCommand, RunEvent};
use dove_contract::value::{RunId, WindowId};

use crate::fake::{Rig, World, app, element, rules};
use crate::{approval, ending};

fn item(id: u64, role: Role, label: &str, selected: Option<bool>) -> Element {
    Element {
        selected,
        ..element(id, role, label)
    }
}

/// Atlas is in front showing the rows "Inbox" and "Drafts"; a press changes it and selects `selects`.
fn mail(inbox: Option<bool>, selects: Option<&str>) -> Result<World> {
    Ok(World {
        front: Some(app("com.example.atlas", "Atlas")?),
        seen: Some(Seen {
            elements: vec![
                item(1, Role::Row, "Inbox", inbox),
                item(2, Role::Row, "Drafts", Some(false)),
            ],
            whole: true,
            lists: Vec::new(),
        }),
        changes: true,
        selects: selects.map(str::to_owned),
        ..World::default()
    })
}

fn pressed(world: World) -> Result<String> {
    let mut rig = Rig::new(world, rules()?);
    rig.typed("press Inbox")?;
    rig.wait(5_000);
    Ok(ending(&rig))
}

#[test]
fn a_row_that_reads_selected_after_the_press_is_proven() -> Result<()> {
    let ending = pressed(mail(Some(false), Some("Inbox"))?)?;
    assert!(
        ending.contains("\"kind\":\"seen\",\"what\":\"Pressed “inbox”\""),
        "{ending}"
    );
    Ok(())
}

#[test]
fn a_row_that_stays_unselected_is_unproven_though_the_app_changed() -> Result<()> {
    let ending = pressed(mail(Some(false), None)?)?;
    assert!(ending.contains("NotSeen"), "{ending}");
    assert!(ending.contains("was not seen selected"), "{ending}");
    Ok(())
}

#[test]
fn another_row_becoming_selected_proves_nothing() -> Result<()> {
    let ending = pressed(mail(Some(false), Some("Drafts"))?)?;
    assert!(ending.contains("was not seen selected"), "{ending}");
    Ok(())
}

#[test]
fn a_row_the_person_selects_after_the_press_proves_nothing() -> Result<()> {
    let mut rig = Rig::new(mail(Some(false), None)?, rules()?);
    rig.typed("press Inbox")?;
    rig.take_over();
    rig.world().seen = Some(Seen {
        elements: vec![item(1, Role::Row, "Inbox", Some(true))],
        whole: true,
        lists: Vec::new(),
    });
    rig.wait(5_000);
    let ended = ending(&rig);
    assert!(ended.contains("was not seen selected"), "{ended}");
    Ok(())
}

#[test]
fn a_row_with_no_selection_read_keeps_the_change_as_proof() -> Result<()> {
    let ending = pressed(mail(None, None)?)?;
    assert!(
        ending.contains("\"kind\":\"seen\",\"what\":\"Atlas changed right after\""),
        "{ending}"
    );
    Ok(())
}

#[test]
fn a_row_already_selected_keeps_the_change_as_proof() -> Result<()> {
    let ending = pressed(mail(Some(true), None)?)?;
    assert!(
        ending.contains("\"kind\":\"seen\",\"what\":\"Atlas changed right after\""),
        "{ending}"
    );
    Ok(())
}

#[test]
fn an_approved_row_that_becomes_selected_still_cannot_tell_whether_it_worked() -> Result<()> {
    let world = World {
        seen: Some(Seen {
            elements: vec![item(1, Role::Row, "Delete draft", Some(false))],
            whole: true,
            lists: Vec::new(),
        }),
        selects: Some("Delete draft".to_owned()),
        ..mail(None, None)?
    };
    let mut rig = Rig::new(world, rules()?);
    rig.typed("press Delete draft")?;
    rig.command(RunCommand::Approve {
        approval: approval(&rig)?,
    });
    rig.wait(5_000);
    assert!(
        ending(&rig).contains("can't tell whether it worked"),
        "{}",
        ending(&rig)
    );
    Ok(())
}

/// The model presses item 1 of `world` and `then` happens; the log 0.7 s later, well before the 2 s
/// proof limit and with time for the quiet wait before the new screen is read.
fn model_pressed(world: World, then: impl FnOnce(&mut Rig)) -> Result<Rig> {
    let mut rig = Rig::thinking(world, rules()?);
    rig.typed("open the first one")?;
    rig.said(Said::Ready);
    rig.said(Said::Plan {
        call: CallId::new("c1".to_owned()),
        steps: vec![Step::Press {
            target: Target::Element(1),
            effect: Effect::Plain,
        }],
    });
    rig.wait(10);
    then(&mut rig);
    rig.wait(690);
    Ok(rig)
}

fn settled(rig: &Rig, start: &str) -> bool {
    rig.log().iter().any(|line| line.starts_with(start))
}

#[test]
fn a_row_the_press_relabels_is_answered_at_once_as_changed_and_not_selected() -> Result<()> {
    let world = World {
        relabels: Some("Inbox, opened".to_owned()),
        changes: false,
        ..mail(Some(false), None)?
    };
    let rig = model_pressed(world, |_| ())?;
    assert!(
        settled(
            &rig,
            "settle c1 Unconfirmed { at: 0, change: ItemChanged } with screen"
        ),
        "{:?}",
        rig.log()
    );
    Ok(())
}

#[test]
fn a_row_the_press_takes_away_is_answered_at_once_as_gone_and_not_selected() -> Result<()> {
    let world = World {
        drops: true,
        changes: false,
        ..mail(Some(false), None)?
    };
    let rig = model_pressed(world, |_| ())?;
    assert!(
        settled(
            &rig,
            "settle c1 Unconfirmed { at: 0, change: ItemGone } with screen"
        ),
        "{:?}",
        rig.log()
    );
    Ok(())
}

#[test]
fn a_press_that_changes_the_window_but_not_the_row_waits_the_limit_and_says_what_changed()
-> Result<()> {
    let mut rig = model_pressed(mail(Some(false), None)?, |_| ())?;
    assert!(!settled(&rig, "settle c1"), "{:?}", rig.log());
    rig.wait(2_500);
    assert!(
        settled(
            &rig,
            "settle c1 Unconfirmed { at: 0, change: WindowChanged } with screen"
        ),
        "{:?}",
        rig.log()
    );
    assert!(!settled(&rig, "settle c1 Done"), "{:?}", rig.log());
    Ok(())
}

#[test]
fn a_selection_that_lands_after_its_notice_is_proven() -> Result<()> {
    let select = |rig: &mut Rig| {
        rig.wait(90);
        if let Some(seen) = rig.world().seen.as_mut() {
            for shown in &mut seen.elements {
                if shown.target.label.as_deref() == Some("Inbox") {
                    shown.selected = Some(true);
                }
            }
        }
    };
    let mut rig = model_pressed(mail(Some(false), None)?, select)?;
    rig.wait(2_500);
    assert!(settled(&rig, "settle c1 Done"), "{:?}", rig.log());
    assert!(!settled(&rig, "settle c1 Unconfirmed"), "{:?}", rig.log());
    Ok(())
}

#[test]
fn a_row_that_reads_selected_with_its_notice_is_still_proven() -> Result<()> {
    let mut rig = model_pressed(mail(Some(false), Some("Inbox"))?, |_| ())?;
    rig.wait(2_500);
    assert!(settled(&rig, "settle c1 Done"), "{:?}", rig.log());
    assert!(!settled(&rig, "settle c1 Unconfirmed"), "{:?}", rig.log());
    Ok(())
}

#[test]
fn a_press_with_no_change_anywhere_ends_at_the_shorter_wait_and_is_not_seen() -> Result<()> {
    let world = World {
        changes: false,
        ..mail(Some(false), None)?
    };
    let mut rig = model_pressed(world, |_| ())?;
    rig.wait(500);
    assert!(
        settled(
            &rig,
            "settle c1 Failed { at: 0, why: Unanswered } with screen"
        ),
        "{:?}",
        rig.log()
    );
    Ok(())
}

/// No words went in yet, so a field that never got the keyboard is a miss, never a step that may
/// have happened.
#[test]
fn a_field_whose_window_changes_while_the_keyboard_stays_away_is_a_miss() -> Result<()> {
    let world = World {
        seen: Some(Seen {
            elements: vec![element(5, Role::TextField, "Message")],
            whole: true,
            lists: Vec::new(),
        }),
        focus_elsewhere: true,
        ..mail(None, None)?
    };
    let mut rig = model_pressed(world, Rig::change)?;
    rig.wait(2_500);
    assert!(
        settled(&rig, "settle c1 Failed { at: 0, why: Changed } with screen"),
        "{:?}",
        rig.log()
    );
    assert!(!settled(&rig, "settle c1 Unconfirmed"), "{:?}", rig.log());
    Ok(())
}

/// The model plans `steps` as call `call`, and the run waits `ms`.
fn planned(rig: &mut Rig, call: &str, steps: Vec<Step>, ms: u64) {
    rig.said(Said::Plan {
        call: CallId::new(call.to_owned()),
        steps,
    });
    rig.wait(ms);
}

fn press(number: u32) -> Vec<Step> {
    vec![Step::Press {
        target: Target::Element(number),
        effect: Effect::Plain,
    }]
}

#[test]
fn a_done_after_a_press_not_confirmed_ends_not_seen_though_an_earlier_step_was() -> Result<()> {
    let mut rig = Rig::thinking(mail(Some(false), Some("Drafts"))?, rules()?);
    rig.typed("open drafts then inbox")?;
    rig.said(Said::Ready);
    planned(&mut rig, "c1", press(2), 2_500);
    assert!(settled(&rig, "settle c1 Done"), "{:?}", rig.log());
    rig.world().relabels = Some("Inbox, opened".to_owned());
    planned(&mut rig, "c2", press(1), 700);
    assert!(settled(&rig, "settle c2 Unconfirmed"), "{:?}", rig.log());
    rig.said(Said::Done {
        summary: Text::new("Opened".to_owned()),
    });
    let ended = ending(&rig);
    assert!(ended.contains("NotSeen"), "{ended}");
    assert!(ended.contains("the item changed"), "{ended}");
    Ok(())
}

#[test]
fn a_step_seen_after_a_press_not_confirmed_lifts_it() -> Result<()> {
    let world = World {
        relabels: Some("Inbox, opened".to_owned()),
        ..mail(Some(false), None)?
    };
    let mut rig = Rig::thinking(world, rules()?);
    rig.typed("open inbox then drafts")?;
    rig.said(Said::Ready);
    planned(&mut rig, "c1", press(1), 700);
    assert!(settled(&rig, "settle c1 Unconfirmed"), "{:?}", rig.log());
    rig.world().selects = Some("Drafts".to_owned());
    planned(&mut rig, "c2", press(2), 2_500);
    assert!(settled(&rig, "settle c2 Done"), "{:?}", rig.log());
    rig.said(Said::Done {
        summary: Text::new("Opened".to_owned()),
    });
    let ended = ending(&rig);
    assert!(ended.contains("check: Seen"), "{ended}");
    Ok(())
}

#[test]
fn typing_into_a_field_that_goes_away_is_answered_at_once_as_gone() -> Result<()> {
    let world = World {
        seen: Some(Seen {
            elements: vec![element(5, Role::TextField, "Message")],
            whole: true,
            lists: Vec::new(),
        }),
        vanishes: true,
        ..mail(None, None)?
    };
    let mut rig = Rig::thinking(world, rules()?);
    rig.typed("write hi")?;
    rig.said(Said::Ready);
    rig.said(Said::Plan {
        call: CallId::new("c1".to_owned()),
        steps: vec![Step::Type {
            target: Entry::Target(Target::Element(1)),
            words: Text::new("hi".to_owned()),
        }],
    });
    rig.wait(900);
    assert!(
        settled(
            &rig,
            "settle c1 Unconfirmed { at: 0, change: ItemGone } with screen"
        ),
        "{:?}",
        rig.log()
    );
    Ok(())
}

/// Atlas shows "Save" above "Later" and sends no notice when scrolled; a scroll moves both by `by`
/// points.
fn page(by: i32) -> Result<World> {
    Ok(World {
        front: Some(app("com.example.atlas", "Atlas")?),
        seen: Some(Seen {
            elements: vec![element(1, Role::Link, "Save"), at(2, "Later", 40)],
            whole: true,
            lists: Vec::new(),
        }),
        scrolled_by: by,
        ..World::default()
    })
}

fn at(id: u64, label: &str, top: i32) -> Element {
    let mut link = element(id, Role::Link, label);
    link.target.bounds.y_pt = top;
    link
}

fn scrolled(world: World) -> Result<Rig> {
    scrolled_with(world, "scroll down")
}

fn scrolled_with(world: World, words: &str) -> Result<Rig> {
    let mut rig = Rig::new(world, rules()?);
    rig.typed(words)?;
    rig.wait(6_000);
    Ok(rig)
}

fn proven(rig: &Rig) -> bool {
    ending(rig).contains("\"kind\":\"seen\",\"what\":\"Scrolled down\"")
}

fn unseen(rig: &Rig) -> bool {
    ending(rig).contains("No change was seen after: Scrolled down")
}

#[test]
fn a_scroll_that_moves_what_is_shown_is_proven_with_no_notice() -> Result<()> {
    let rig = scrolled(page(-30)?)?;
    assert!(proven(&rig), "{}", ending(&rig));
    Ok(())
}

#[test]
fn a_long_page_that_moves_up_as_items_leave_and_enter_is_proven() -> Result<()> {
    let mut world = page(-100)?;
    world.seen = Some(Seen {
        elements: (0_u16..520)
            .map(|n| at(u64::from(n), &format!("Item {n}"), i32::from(n) * 20))
            .collect(),
        whole: true,
        lists: Vec::new(),
    });
    world.scroll_hides = 5;
    world.scroll_shows = (0..5)
        .map(|n| at(600 + n, &format!("New {n}"), 10_300))
        .collect();
    let rig = scrolled(world)?;
    assert!(proven(&rig), "{}", ending(&rig));
    Ok(())
}

#[test]
fn a_scroll_that_only_shows_one_more_element_is_unproven() -> Result<()> {
    let mut world = page(0)?;
    world.scroll_shows = vec![at(3, "More", 80)];
    let rig = scrolled(world)?;
    assert!(unseen(&rig), "{}", ending(&rig));
    Ok(())
}

#[test]
fn a_scroll_after_which_one_element_moved_is_unproven() -> Result<()> {
    let mut world = page(0)?;
    world.scroll_hides = 1;
    world.scroll_shows = vec![at(1, "Save", -30)];
    let rig = scrolled(world)?;
    assert!(unseen(&rig), "{}", ending(&rig));
    Ok(())
}

#[test]
fn a_scroll_down_after_which_what_is_shown_moved_down_is_unproven() -> Result<()> {
    let rig = scrolled(page(30)?)?;
    assert!(unseen(&rig), "{}", ending(&rig));
    Ok(())
}

#[test]
fn a_scroll_after_which_another_window_shows_is_unproven() -> Result<()> {
    let mut world = page(0)?;
    world.scroll_hides = 2;
    world.scroll_shows = [at(1, "Save", -30), at(2, "Later", 10)]
        .into_iter()
        .map(|link| Element {
            window: WindowId::new(2),
            ..link
        })
        .collect();
    let rig = scrolled(world)?;
    assert!(unseen(&rig), "{}", ending(&rig));
    Ok(())
}

#[test]
fn a_scroll_that_moves_one_point_is_looked_at_and_unproven() -> Result<()> {
    let rig = scrolled(page(-1)?)?;
    assert!(unseen(&rig), "{}", ending(&rig));
    let looks = rig.world().looks;
    assert!(looks >= 2, "{:?}", rig.log());
    Ok(())
}

#[test]
fn a_proof_by_looking_looks_at_most_four_times_a_second() -> Result<()> {
    let rig = scrolled(page(0)?)?;
    assert!(unseen(&rig), "{}", ending(&rig));
    let looks = rig.world().looks;
    assert!(looks <= 22, "{looks} looks: {:?}", rig.log());
    Ok(())
}

#[test]
fn a_failed_look_before_a_scroll_leaves_only_a_notice_as_proof() -> Result<()> {
    let mut world = page(-30)?;
    world.looks_fail_from = Some((1, ReadError::TimedOut));
    let rig = scrolled(world)?;
    assert!(unseen(&rig), "{}", ending(&rig));
    let looks = rig.world().looks;
    assert_eq!(looks, 1, "{:?}", rig.log());
    Ok(())
}

#[test]
fn a_failed_look_after_a_scroll_never_proves() -> Result<()> {
    let mut world = page(-30)?;
    world.looks_fail_from = Some((2, ReadError::TimedOut));
    let rig = scrolled(world)?;
    assert!(unseen(&rig), "{}", ending(&rig));
    Ok(())
}

#[test]
fn an_approved_scroll_that_moves_still_cannot_tell_whether_it_worked() -> Result<()> {
    let mut asking = rules()?;
    asking.acts.read_and_scroll = FreeChoice::Ask;
    let world = World {
        changes: true,
        ..page(-30)?
    };
    let mut rig = Rig::new(world, asking);
    rig.typed("scroll down")?;
    rig.command(RunCommand::Approve {
        approval: approval(&rig)?,
    });
    rig.wait(5_000);
    assert!(
        ending(&rig).contains("can't tell whether it worked"),
        "{}",
        ending(&rig)
    );
    let looks = rig.world().looks;
    assert_eq!(looks, 0, "{:?}", rig.log());
    Ok(())
}

#[test]
fn a_scroll_the_person_makes_while_taking_over_proves_nothing() -> Result<()> {
    let world = World {
        taken_at_look: Some(1),
        ..page(0)?
    };
    let mut rig = Rig::new(world, rules()?);
    rig.typed("scroll down")?;
    if let Some(seen) = rig.world().seen.as_mut() {
        for shown in &mut seen.elements {
            shown.target.bounds.y_pt -= 30;
        }
    }
    let run = started(&rig)?;
    rig.command(RunCommand::Resume { run });
    rig.wait(5_000);
    assert!(unseen(&rig), "{}", ending(&rig));
    Ok(())
}

#[test]
fn a_scroll_the_person_makes_during_a_plain_pause_proves_nothing() -> Result<()> {
    let mut rig = Rig::thinking(page(0)?, rules()?);
    rig.typed("do it")?;
    rig.said(Said::Ready);
    let run = started(&rig)?;
    rig.world().during_read = Some(Event::Command(RunCommand::Pause { run }));
    rig.said(Said::Plan {
        call: CallId::new("c1".to_owned()),
        steps: vec![Step::Scroll(Scroll::Down)],
    });
    if let Some(seen) = rig.world().seen.as_mut() {
        for shown in &mut seen.elements {
            shown.target.bounds.y_pt -= 30;
        }
    }
    rig.command(RunCommand::Resume { run });
    rig.wait(5_000);
    let log = rig.log();
    assert!(log.iter().any(|line| line == "scroll Down"), "{log:?}");
    assert!(
        !log.iter().any(|line| line.starts_with("settle c1 Done")),
        "{log:?}"
    );
    Ok(())
}

fn started(rig: &Rig) -> Result<RunId> {
    rig.events()
        .iter()
        .find_map(|event| {
            if let RunEvent::Started { run } = event {
                Some(*run)
            } else {
                None
            }
        })
        .context("no run started")
}

#[test]
fn a_scroll_up_after_which_what_is_shown_moved_down_is_proven() -> Result<()> {
    let rig = scrolled_with(page(30)?, "scroll up")?;
    assert!(
        ending(&rig).contains("\"kind\":\"seen\",\"what\":\"Scrolled up\""),
        "{}",
        ending(&rig)
    );
    Ok(())
}

#[test]
fn a_takeover_during_the_look_that_sees_movement_proves_nothing() -> Result<()> {
    let world = World {
        taken_at_look: Some(2),
        ..page(-30)?
    };
    let rig = scrolled(world)?;
    assert!(unseen(&rig), "{}", ending(&rig));
    Ok(())
}

#[test]
fn a_look_that_ends_after_the_proof_limit_proves_nothing() -> Result<()> {
    let world = World {
        look_ms: 2_500,
        ..page(-30)?
    };
    let rig = scrolled(world)?;
    assert!(unseen(&rig), "{}", ending(&rig));
    Ok(())
}

#[test]
fn a_scroll_the_person_makes_while_the_proof_is_paused_proves_nothing() -> Result<()> {
    let mut rig = Rig::new(page(0)?, rules()?);
    rig.typed("scroll down")?;
    let run = started(&rig)?;
    rig.command(RunCommand::Pause { run });
    if let Some(seen) = rig.world().seen.as_mut() {
        for shown in &mut seen.elements {
            shown.target.bounds.y_pt -= 30;
        }
    }
    rig.wait(500);
    rig.command(RunCommand::Resume { run });
    rig.wait(5_000);
    assert!(unseen(&rig), "{}", ending(&rig));
    Ok(())
}

#[test]
fn a_notice_while_the_proof_is_paused_proves_nothing() -> Result<()> {
    let world = World {
        looks_fail_from: Some((1, ReadError::TimedOut)),
        ..page(0)?
    };
    let mut rig = Rig::new(world, rules()?);
    rig.typed("scroll down")?;
    let run = started(&rig)?;
    rig.command(RunCommand::Pause { run });
    rig.change();
    rig.command(RunCommand::Resume { run });
    rig.wait(5_000);
    assert!(unseen(&rig), "{}", ending(&rig));
    Ok(())
}

/// Pauses the proof the rig waits on, lets `proves` make it hold, and waits a moment: whether the
/// step was done while paused, and whether it is done after the resume.
fn paused_then_resumed(rig: &mut Rig, proves: impl FnOnce(&mut World)) -> Result<(bool, bool)> {
    let run = started(rig)?;
    rig.command(RunCommand::Pause { run });
    let asked = rig.world().asked;
    proves(&mut rig.world());
    rig.wait(300);
    assert!(rig.wakes_later());
    assert_eq!(rig.world().asked, asked);
    let during = done(rig);
    rig.command(RunCommand::Resume { run });
    rig.wait(5_000);
    Ok((during, done(rig)))
}

fn done(rig: &Rig) -> bool {
    rig.events()
        .iter()
        .any(|event| matches!(event, RunEvent::StepFinished { .. }))
}

/// While paused the person may select the row themselves, so only a notice after the resume proves it.
/// The press sends no notice, so the proof still waits when the pause comes.
#[test]
fn a_row_selected_while_paused_proves_nothing() -> Result<()> {
    let world = World {
        changes: false,
        ..mail(Some(false), None)?
    };
    let mut rig = Rig::new(world, rules()?);
    rig.typed("press Inbox")?;
    let proven = paused_then_resumed(&mut rig, |world| {
        if let Some(seen) = world.seen.as_mut() {
            for shown in &mut seen.elements {
                shown.selected = Some(true);
            }
        }
    })?;
    assert_eq!(proven, (false, false));
    assert!(
        ending(&rig).contains("No change was seen after"),
        "{}",
        ending(&rig)
    );
    Ok(())
}

#[test]
fn text_that_lands_while_paused_is_not_proven_until_the_resume() -> Result<()> {
    let world = World {
        focused: Some(element(5, Role::TextField, "Body")),
        swallow: true,
        ..page(0)?
    };
    let mut rig = Rig::new(world, rules()?);
    rig.typed("type buy milk")?;
    let proven = paused_then_resumed(&mut rig, |world| world.typed = "buy milk".to_owned())?;
    assert_eq!(proven, (false, true));
    Ok(())
}

#[test]
fn a_field_that_gets_the_keyboard_while_paused_is_not_proven_until_the_resume() -> Result<()> {
    let field = element(1, Role::TextField, "Body");
    let world = World {
        seen: Some(Seen {
            elements: vec![field.clone()],
            whole: true,
            lists: Vec::new(),
        }),
        focus_elsewhere: true,
        changes: true,
        ..page(0)?
    };
    let mut rig = Rig::new(world, rules()?);
    rig.typed("press Body")?;
    let proven = paused_then_resumed(&mut rig, |world| {
        world.focused = Some(Element {
            id: ElementId::new(world.issued),
            ..field
        });
    })?;
    assert_eq!(proven, (false, true));
    Ok(())
}

#[test]
fn an_app_that_comes_to_the_front_while_paused_is_not_proven_until_the_resume() -> Result<()> {
    let world = World {
        installed: vec![app("com.example.jotter", "Jotter")?],
        slow_open: 1_000,
        ..page(0)?
    };
    let mut rig = Rig::new(world, rules()?);
    rig.typed("open Jotter")?;
    let proven = paused_then_resumed(&mut rig, |world| world.slow_open = 0)?;
    assert_eq!(proven, (false, true));
    Ok(())
}

/// Eight still toolbar items over these lines, 40 pt apart and moved by `by`.
fn toolbar_over(lines: Range<u16>, by: i32) -> Vec<Element> {
    let tools = (0..8).map(|n| at(100 + n, &format!("Tool {n}"), 0));
    let lines = lines.map(|n| {
        at(
            200 + u64::from(n),
            &format!("Line {n}"),
            100 + 40 * i32::from(n) + by,
        )
    });
    tools.chain(lines).collect()
}

/// A page scroll as wheels send it: most lines leave, a tenth stays paired, the toolbar stays still.
fn paged(after: Vec<Element>) -> Result<World> {
    let before = toolbar_over(0..20, 0);
    Ok(World {
        scroll_hides: before.len(),
        seen: Some(Seen {
            elements: before,
            whole: true,
            lists: Vec::new(),
        }),
        scroll_shows: after,
        ..page(0)?
    })
}

#[test]
fn a_page_scroll_that_keeps_a_tenth_of_the_lines_under_a_still_toolbar_is_proven() -> Result<()> {
    let rig = scrolled(paged(toolbar_over(18..38, -720))?)?;
    assert!(proven(&rig), "{}", ending(&rig));
    Ok(())
}

#[test]
fn a_page_scroll_that_pairs_only_still_items_is_unproven() -> Result<()> {
    let rig = scrolled(paged(toolbar_over(40..60, 0))?)?;
    assert!(unseen(&rig), "{}", ending(&rig));
    Ok(())
}

#[test]
fn a_scroll_whose_items_mostly_move_against_it_is_unproven() -> Result<()> {
    let before: Vec<Element> = (0_u16..5)
        .map(|n| at(u64::from(n), &format!("Row {n}"), 100 * i32::from(n)))
        .collect();
    let after = before
        .iter()
        .zip([-30, -30, 30, 30, 30])
        .map(|(row, by)| {
            let mut moved = row.clone();
            moved.target.bounds.y_pt += by;
            moved
        })
        .collect();
    let world = World {
        scroll_hides: before.len(),
        seen: Some(Seen {
            elements: before,
            whole: true,
            lists: Vec::new(),
        }),
        scroll_shows: after,
        ..page(0)?
    };
    let rig = scrolled(world)?;
    assert!(unseen(&rig), "{}", ending(&rig));
    Ok(())
}

#[test]
fn slow_looks_leave_a_quarter_second_between_them() -> Result<()> {
    let world = World {
        look_ms: 300,
        ..page(0)?
    };
    let rig = scrolled(world)?;
    assert!(unseen(&rig), "{}", ending(&rig));
    let looks = rig.world().looks;
    assert!(looks <= 11, "{looks} looks: {:?}", rig.log());
    Ok(())
}

#[test]
fn a_scroll_at_the_bottom_of_a_page_still_moving_is_unproven() -> Result<()> {
    let world = World {
        drift: -10,
        ..page(0)?
    };
    let rig = scrolled(world)?;
    assert!(unseen(&rig), "{}", ending(&rig));
    Ok(())
}

#[test]
fn a_jump_to_the_bottom_that_shares_nothing_with_before_is_never_proven() -> Result<()> {
    let world = World {
        scroll_hides: 2,
        scroll_shows: vec![at(3, "End", 0), at(4, "Footer", 40)],
        ..page(0)?
    };
    let rig = scrolled_with(world, "scroll to the bottom")?;
    assert!(
        ending(&rig).contains("No change was seen after: Scrolled to the bottom"),
        "{}",
        ending(&rig)
    );
    Ok(())
}

#[test]
fn a_field_focused_after_a_long_pause_is_proven_in_the_time_that_was_left() -> Result<()> {
    let field = element(1, Role::TextField, "Body");
    let world = World {
        seen: Some(Seen {
            elements: vec![field.clone()],
            whole: true,
            lists: Vec::new(),
        }),
        focus_elsewhere: true,
        changes: true,
        ..page(0)?
    };
    let mut rig = Rig::new(world, rules()?);
    rig.typed("press Body")?;
    let run = started(&rig)?;
    rig.command(RunCommand::Pause { run });
    rig.wait(5_000);
    rig.tick();
    rig.command(RunCommand::Resume { run });
    let mut world = rig.world();
    world.focused = Some(Element {
        id: ElementId::new(world.issued),
        ..field
    });
    drop(world);
    rig.wait(1_000);
    assert!(done(&rig), "{}", ending(&rig));
    Ok(())
}

#[test]
fn a_ticker_still_moving_does_not_keep_a_settled_scroll_from_being_proven() -> Result<()> {
    let world = World {
        seen: Some(Seen {
            elements: vec![
                at(1, "Save", 0),
                at(2, "Later", 40),
                at(3, "Inbox", 80),
                at(4, "Drafts", 120),
                at(5, "News", 160),
            ],
            whole: true,
            lists: Vec::new(),
        }),
        ticker: Some("News".to_owned()),
        ..page(-30)?
    };
    let rig = scrolled(world)?;
    assert!(proven(&rig), "{}", ending(&rig));
    Ok(())
}

#[test]
fn slow_looks_that_agree_after_two_seconds_still_prove_the_scroll() -> Result<()> {
    let world = World {
        look_ms: 1_000,
        ..page(-30)?
    };
    let rig = scrolled(world)?;
    assert!(proven(&rig), "{}", ending(&rig));
    Ok(())
}

#[test]
fn a_notice_proves_a_scroll_only_as_soon_as_it_would_prove_a_press() -> Result<()> {
    let mut soon = Rig::new(page(0)?, rules()?);
    soon.typed("scroll down")?;
    soon.world().now.0 += std::time::Duration::from_secs(1);
    soon.change();
    soon.wait(6_000);
    assert!(
        ending(&soon).contains("changed right after"),
        "{}",
        ending(&soon)
    );
    let mut late = Rig::new(page(0)?, rules()?);
    late.typed("scroll down")?;
    late.world().now.0 += std::time::Duration::from_secs(3);
    late.change();
    late.wait(6_000);
    assert!(unseen(&late), "{}", ending(&late));
    Ok(())
}

/// Made up for these tests; it stands for what a person keeps secret.
const SECRET: &str = "Made-up-s3cret-4-tests";

fn password() -> Element {
    Element {
        kind: ElementKind::Password,
        ..element(5, Role::TextField, "Password")
    }
}

/// Atlas is in front with `field` holding the keyboard, a plain field and a Send button.
fn login(field: Element, swallow: bool) -> Result<World> {
    Ok(World {
        front: Some(app("com.example.atlas", "Atlas")?),
        focused: Some(field),
        seen: Some(Seen {
            elements: vec![
                element(6, Role::Button, "Send"),
                element(7, Role::TextField, "Body"),
            ],
            whole: true,
            lists: Vec::new(),
        }),
        changes: true,
        swallow,
        ..World::default()
    })
}

#[test]
fn a_password_is_typed_proven_by_its_length_and_never_shown() -> Result<()> {
    let mut rig = Rig::new(login(password(), false)?, rules()?);
    rig.typed(&format!("type {SECRET} and then press Send"))?;
    rig.command(RunCommand::Approve {
        approval: approval(&rig)?,
    });
    rig.wait(5_000);
    assert_eq!(rig.world().typed, SECRET);
    assert!(
        rig.log().contains(&"press Send".to_owned()),
        "{:?}",
        rig.log()
    );
    let shown = serde_json::to_string(&rig.events())?;
    assert!(!shown.contains(SECRET), "{shown}");
    assert!(shown.contains("Typed a password"), "{shown}");
    assert!(!shown.contains("22"), "{shown}");
    Ok(())
}

/// What went in cannot be checked, and a password is never left for the model to try again.
#[test]
fn a_password_whose_field_goes_away_after_typing_ends_not_done() -> Result<()> {
    let world = World {
        vanishes: true,
        ..login(password(), false)?
    };
    let mut rig = Rig::thinking(world, rules()?);
    rig.typed("log in")?;
    rig.said(Said::Ready);
    let write = vec![Step::Type {
        target: Entry::Focused,
        words: Text::new(SECRET.to_owned()),
    }];
    planned(&mut rig, "c1", write, 100);
    if let Ok(approval) = approval(&rig) {
        rig.command(RunCommand::Approve { approval });
    }
    rig.wait(2_500);
    assert!(!settled(&rig, "settle c1"), "{:?}", rig.log());
    let ended = ending(&rig);
    assert!(ended.contains("NotDone"), "{ended}");
    assert!(!ended.contains(SECRET), "{ended}");
    Ok(())
}

#[test]
fn a_password_that_did_not_land_is_not_called_seen() -> Result<()> {
    let mut rig = Rig::new(login(password(), true)?, rules()?);
    rig.typed(&format!("type {SECRET}"))?;
    rig.wait(5_000);
    let ended = ending(&rig);
    assert!(ended.contains("NotSeen"), "{ended}");
    assert!(
        !serde_json::to_string(&rig.events())?.contains(SECRET),
        "{ended}"
    );
    Ok(())
}

/// Made up for these tests: a command, in a field whose app holds secure typing all the time.
const COMMAND: &str = "ls made-up-folder";

#[test]
fn a_field_whose_app_holds_secure_typing_shows_its_words_and_may_get_them_again() -> Result<()> {
    let field = || Element {
        secure: true,
        ..element(5, Role::TextField, "Shell")
    };
    let mut carded = Rig::new(login(field(), false)?, rules()?);
    carded.typed(&format!("type {COMMAND} and then press Send"))?;
    let shown = serde_json::to_string(&carded.events())?;
    assert!(shown.contains(COMMAND), "{shown}");
    let mut again = Rig::new(login(field(), false)?, rules()?);
    again.typed(&format!(
        "type {COMMAND} and then press Body and then type {COMMAND}"
    ))?;
    again.wait(5_000);
    assert_eq!(again.world().typed, COMMAND.repeat(2), "{:?}", again.log());
    Ok(())
}

#[test]
fn a_typed_password_is_never_typed_again_elsewhere_nor_searched() -> Result<()> {
    let mut retyped = Rig::new(login(password(), false)?, rules()?);
    retyped.typed(&format!(
        "type {SECRET} and then press Body and then type hello {SECRET}"
    ))?;
    let mut searched = Rig::new(login(password(), false)?, rules()?);
    searched.typed(&format!(
        "type {SECRET} and then search the web for {SECRET}"
    ))?;
    for rig in [&mut retyped, &mut searched] {
        rig.wait(5_000);
        let ended = ending(rig);
        assert!(ended.contains("NotDone"), "{ended}");
        assert!(
            rig.log()
                .iter()
                .all(|line| !line.contains("hello") && !line.starts_with("search")),
            "{:?}",
            rig.log()
        );
        assert!(!serde_json::to_string(&rig.events())?.contains(SECRET));
    }
    Ok(())
}

/// Types the made-up password into Atlas's password field, then `then`.
fn after_the_password(world: World, then: &str) -> Result<Rig> {
    let mut rig = Rig::new(world, rules()?);
    rig.typed(&format!("type {SECRET} and then {then}"))?;
    rig.wait(5_000);
    Ok(rig)
}

#[test]
fn a_password_in_another_case_with_punctuation_or_inside_other_text_is_refused() -> Result<()> {
    let variants = [
        SECRET.to_uppercase(),
        format!("pw:{SECRET}"),
        format!("xx{SECRET}yy"),
    ];
    for variant in variants {
        let then = format!("press Body and then type {variant}");
        let rig = after_the_password(login(password(), false)?, &then)?;
        let ended = ending(&rig);
        assert!(ended.contains("reason: Refused"), "{variant}: {ended}");
        assert!(
            !rig.kinds().contains(&"ApprovalNeeded".to_owned()),
            "{variant}"
        );
    }
    Ok(())
}

#[test]
fn half_a_password_typed_elsewhere_is_refused() -> Result<()> {
    let rig = after_the_password(
        login(password(), false)?,
        "press Body and then type Made-up-s3c",
    )?;
    let ended = ending(&rig);
    assert!(ended.contains("reason: Refused"), "{ended}");
    assert!(
        !rig.kinds().contains(&"ApprovalNeeded".to_owned()),
        "{:?}",
        rig.kinds()
    );
    assert_eq!(rig.world().typed, SECRET);
    Ok(())
}

#[test]
fn other_words_typed_elsewhere_after_a_password_ask_first_showing_them() -> Result<()> {
    let rig = after_the_password(
        login(password(), false)?,
        "press Body and then type see you at noon",
    )?;
    assert!(
        rig.kinds().contains(&"ApprovalNeeded".to_owned()),
        "{:?}",
        rig.kinds()
    );
    let shown = serde_json::to_string(&rig.events())?;
    assert!(shown.contains("see you at noon"), "{shown}");
    assert_eq!(rig.world().typed, SECRET);
    Ok(())
}

#[test]
fn ordinary_text_typed_before_any_password_never_asks() -> Result<()> {
    let field = element(5, Role::TextField, "Body");
    let mut rig = Rig::new(login(field, false)?, rules()?);
    rig.typed("type hello there and then type Made-up-s3c")?;
    rig.wait(5_000);
    assert!(
        !rig.kinds().contains(&"ApprovalNeeded".to_owned()),
        "{:?}",
        rig.kinds()
    );
    assert!(ending(&rig).contains("check: Seen"), "{}", ending(&rig));
    Ok(())
}

#[test]
fn a_password_is_never_typed_into_another_apps_password_field() -> Result<()> {
    let world = World {
        installed: vec![app("com.example.jotter", "Jotter")?],
        ..login(password(), false)?
    };
    let rig = after_the_password(world, &format!("open Jotter and then type {SECRET}"))?;
    let ended = ending(&rig);
    assert!(ended.contains("reason: Refused"), "{ended}");
    assert_eq!(rig.world().typed, SECRET);
    Ok(())
}

#[test]
fn a_password_field_that_loses_the_keys_part_way_stops_saying_how_much_went_in() -> Result<()> {
    let world = World {
        type_fails_after: Some(3),
        ..login(password(), false)?
    };
    let mut rig = Rig::new(world, rules()?);
    rig.typed(&format!("type {SECRET}"))?;
    rig.wait(5_000);
    let ended = ending(&rig);
    assert!(ended.contains(": 3 of 22 characters"), "{ended}");
    Ok(())
}

#[test]
fn a_password_field_holding_more_than_was_typed_is_not_seen() -> Result<()> {
    let world = World {
        doubled: true,
        ..login(password(), false)?
    };
    let mut rig = Rig::new(world, rules()?);
    rig.typed(&format!("type {SECRET}"))?;
    rig.wait(5_000);
    let ended = ending(&rig);
    assert!(ended.contains("NotSeen"), "{ended}");
    Ok(())
}

#[test]
fn a_password_with_a_line_break_asks_showing_only_its_length() -> Result<()> {
    let mut rig = Rig::thinking(login(password(), false)?, rules()?);
    rig.typed("sign in")?;
    rig.said(Said::Ready);
    rig.said(Said::Plan {
        call: CallId::new("c1".to_owned()),
        steps: vec![Step::Type {
            target: Entry::Focused,
            words: Text::new(format!("{SECRET}\n")),
        }],
    });
    let shown = serde_json::to_string(&rig.events())?;
    assert!(shown.contains("a password, 23 characters"), "{shown}");
    assert!(!shown.contains(SECRET), "{shown}");
    Ok(())
}

/// Atlas with the password field holding the keyboard, and a second password field, "Again".
fn two_passwords() -> Result<World> {
    let mut world = login(password(), false)?;
    let confirm = Element {
        kind: ElementKind::Password,
        ..element(8, Role::TextField, "Again")
    };
    if let Some(seen) = world.seen.as_mut() {
        seen.elements.push(confirm);
    }
    Ok(world)
}

/// Types `first` into the password field and `then` into "Again"; gives what the run showed.
fn into_two_fields(first: &str, then: &str) -> Result<(Rig, String)> {
    let mut rig = Rig::new(two_passwords()?, rules()?);
    rig.typed(&format!(
        "type {first} and then press Again and then type {then}"
    ))?;
    rig.wait(5_000);
    let shown = serde_json::to_string(&rig.events())?;
    Ok((rig, shown))
}

#[test]
fn a_password_split_over_two_fields_asks_showing_only_its_length_and_app() -> Result<()> {
    let (rig, shown) = into_two_fields("Made-up-s3c", "ret-4-tests")?;
    assert!(
        rig.kinds().contains(&"ApprovalNeeded".to_owned()),
        "{:?}",
        rig.kinds()
    );
    assert!(shown.contains("a password, 11 characters"), "{shown}");
    assert!(shown.contains("Atlas"), "{shown}");
    assert!(!shown.contains("ret-4-tests"), "{shown}");
    assert_eq!(rig.world().typed, "Made-up-s3c");
    Ok(())
}

#[test]
fn the_rest_of_a_partial_password_into_another_field_asks() -> Result<()> {
    let (rig, _) = into_two_fields("Mad", "e-up-s3cret-4-tests")?;
    assert!(
        rig.kinds().contains(&"ApprovalNeeded".to_owned()),
        "{:?}",
        rig.kinds()
    );
    assert_eq!(rig.world().typed, "Mad");
    Ok(())
}

#[test]
fn a_password_typed_again_into_the_same_field_does_not_ask() -> Result<()> {
    let mut rig = Rig::new(login(password(), false)?, rules()?);
    rig.typed(&format!("type {SECRET} and then type {SECRET}"))?;
    rig.wait(5_000);
    assert!(
        !rig.kinds().contains(&"ApprovalNeeded".to_owned()),
        "{:?}",
        rig.kinds()
    );
    assert_eq!(rig.world().typed, SECRET.repeat(2));
    Ok(())
}

#[test]
fn part_of_a_password_ends_the_run_for_the_person_though_a_model_is_there() -> Result<()> {
    let world = World {
        type_fails_after: Some(3),
        ..login(password(), false)?
    };
    let mut rig = Rig::thinking(world, rules()?);
    rig.typed("sign in")?;
    rig.said(Said::Ready);
    rig.said(Said::Plan {
        call: CallId::new("c1".to_owned()),
        steps: vec![Step::Type {
            target: Entry::Focused,
            words: Text::new(SECRET.to_owned()),
        }],
    });
    rig.wait(5_000);
    let ended = ending(&rig);
    assert!(
        ended.contains("Part of a password is in the field: 3 of 22 characters"),
        "{ended}"
    );
    assert!(
        !rig.log()
            .iter()
            .any(|line| line.starts_with("settle c1 Typed")),
        "{:?}",
        rig.log()
    );
    Ok(())
}

#[test]
fn words_a_card_cannot_show_are_refused_not_asked_blind() -> Result<()> {
    for words in ["x".repeat(4_001), " ".repeat(3)] {
        let mut rig = Rig::thinking(login(element(7, Role::TextField, "Body"), false)?, rules()?);
        rig.typed("write it")?;
        rig.said(Said::Ready);
        rig.said(Said::Plan {
            call: CallId::new("c1".to_owned()),
            steps: vec![Step::Type {
                target: Entry::Focused,
                words: Text::new(format!("{words}\n")),
            }],
        });
        rig.wait(5_000);
        assert!(
            !rig.kinds().contains(&"ApprovalNeeded".to_owned()),
            "{:?}",
            rig.kinds()
        );
        assert!(
            ending(&rig).contains("words the card can show"),
            "{}",
            ending(&rig)
        );
    }
    Ok(())
}

#[test]
fn a_password_in_full_width_letters_is_refused() -> Result<()> {
    let wide: String = SECRET
        .chars()
        .map(|letter| char::from_u32(u32::from(letter) + 0xFEE0))
        .collect::<Option<String>>()
        .context("a full-width letter")?;
    let rig = after_the_password(
        login(password(), false)?,
        &format!("press Body and then type {wide}"),
    )?;
    let ended = ending(&rig);
    assert!(ended.contains("reason: Refused"), "{ended}");
    Ok(())
}

const SYMBOLS: &str = "!@#$%^&*";

/// The model types `SYMBOLS` into Atlas's password field, then `then`; gives how the run ended.
fn symbols_then(world: World, then: Step) -> Result<(Rig, String)> {
    let mut rig = Rig::thinking(world, rules()?);
    rig.typed("sign in")?;
    rig.said(Said::Ready);
    let symbols = Step::Type {
        target: Entry::Focused,
        words: Text::new(SYMBOLS.to_owned()),
    };
    rig.said(Said::Plan {
        call: CallId::new("c1".to_owned()),
        steps: vec![symbols.clone(), then, symbols],
    });
    rig.wait(5_000);
    let ended = ending(&rig);
    Ok((rig, ended))
}

#[test]
fn a_password_of_only_symbols_is_refused_in_another_apps_password_field() -> Result<()> {
    let world = World {
        installed: vec![app("com.example.jotter", "Jotter")?],
        ..login(password(), false)?
    };
    let open = Step::OpenApp {
        name: Text::new("Jotter".to_owned()),
    };
    let (rig, ended) = symbols_then(world, open)?;
    assert!(ended.contains("reason: Refused"), "{ended}");
    assert_eq!(rig.world().typed, SYMBOLS);
    Ok(())
}

#[test]
fn a_password_of_only_symbols_is_refused_in_a_plain_field() -> Result<()> {
    let body = Step::Press {
        target: Target::Named(Text::new("Body".to_owned())),
        effect: Effect::Plain,
    };
    let (rig, ended) = symbols_then(login(password(), false)?, body)?;
    assert!(ended.contains("reason: Refused"), "{ended}");
    assert!(
        !rig.kinds().contains(&"ApprovalNeeded".to_owned()),
        "{:?}",
        rig.kinds()
    );
    assert_eq!(rig.world().typed, SYMBOLS);
    Ok(())
}

#[test]
fn a_command_typed_into_a_terminal_is_shown_on_its_card() -> Result<()> {
    let terminal = Element {
        kind: ElementKind::Terminal,
        ..element(5, Role::TextField, "Shell")
    };
    let mut rig = Rig::new(login(terminal, false)?, rules()?);
    rig.typed(&format!("type {COMMAND}"))?;
    let shown = serde_json::to_string(&rig.events())?;
    assert!(
        shown.contains("\"command\":\"ls made-up-folder\""),
        "{shown}"
    );
    Ok(())
}

#[test]
fn a_password_into_a_field_that_cannot_be_read_never_shows_its_length() -> Result<()> {
    let mut world = login(password(), false)?;
    world.unread_once = true;
    let mut rig = Rig::new(world, rules()?);
    rig.typed(&format!("type {SECRET}"))?;
    rig.wait(5_000);
    let shown = serde_json::to_string(&rig.events())?;
    assert!(
        shown.contains("Typed a password; the field could not be read"),
        "{shown}"
    );
    assert!(!shown.contains("22"), "{shown}");
    Ok(())
}

#[test]
fn a_row_press_the_app_shows_no_change_for_ends_unproven_well_before_the_limit() -> Result<()> {
    let world = World {
        changes: false,
        ..mail(Some(false), None)?
    };
    let mut rig = Rig::new(world, rules()?);
    rig.typed("press Inbox")?;
    rig.wait(1_000);
    let ended = ending(&rig);
    assert!(ended.contains("was not seen selected"), "{ended}");
    Ok(())
}

#[test]
fn a_row_press_the_app_shows_a_change_for_waits_the_whole_limit_to_read_it_selected() -> Result<()>
{
    let mut rig = Rig::new(mail(Some(false), None)?, rules()?);
    rig.typed("press Inbox")?;
    rig.wait(1_000);
    let waiting = ending(&rig);
    assert!(
        !waiting.starts_with("Finished"),
        "a slow app may still select it: {waiting}"
    );
    rig.world().seen = Some(Seen {
        elements: vec![item(1, Role::Row, "Inbox", Some(true))],
        whole: true,
        lists: Vec::new(),
    });
    rig.wait(500);
    let ended = ending(&rig);
    assert!(
        ended.contains("\"kind\":\"seen\",\"what\":\"Pressed “inbox”\""),
        "{ended}"
    );
    Ok(())
}

#[test]
fn a_change_after_a_quiet_start_still_earns_the_whole_wait_to_read_a_row_selected() -> Result<()> {
    let world = World {
        changes: false,
        ..mail(Some(false), None)?
    };
    let mut rig = Rig::new(world, rules()?);
    rig.typed("press Inbox")?;
    rig.wait(500);
    rig.change();
    rig.wait(1_000);
    rig.world().seen = Some(Seen {
        elements: vec![item(1, Role::Row, "Inbox", Some(true))],
        whole: true,
        lists: Vec::new(),
    });
    rig.wait(100);
    let ended = ending(&rig);
    assert!(
        ended.contains("\"kind\":\"seen\",\"what\":\"Pressed “inbox”\""),
        "{ended}"
    );
    Ok(())
}
