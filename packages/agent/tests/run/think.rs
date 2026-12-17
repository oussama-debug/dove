use anyhow::{Context, Result};
use dove_agent::ports::{
    ActError, CallId, Effect, Element, ElementKind, Entry, ModelError, ReadError, Said, Shortcut,
    Step, Target, Text,
};
use dove_contract::app::Permission;
use dove_contract::run::{Act, Answer, Role, RunCommand, RunEvent};
use dove_contract::value::{App, Around, ConsentText, ShortText};

use crate::fake::{Rig, World, app, element, rules};
use dove_agent::ports::{InList, ListName, Seen};
use dove_agent::ports::{Outcome, Why};
use dove_agent::testing::model::FakeModel;
use dove_agent::testing::model::suite::{Answer as Will, Bench, Received};

fn atlas() -> Result<App> {
    app("com.example.atlas", "Atlas")
}

/// Atlas and Jotter are installed, Jotter is in front showing a link "Save", and acting changes the app.
fn desk() -> Result<World> {
    let jotter = app("com.example.jotter", "Jotter")?;
    Ok(World {
        installed: vec![atlas()?, jotter.clone()],
        front: Some(jotter),
        seen: Some(Seen {
            elements: vec![element(1, Role::Link, "Save")],
            whole: true,
            lists: Vec::new(),
        }),
        changes: true,
        ..World::default()
    })
}

fn plan(steps: Vec<Step>) -> Said {
    Said::Plan {
        call: CallId::new("c1".to_owned()),
        steps,
    }
}

fn text(words: &str) -> Text {
    Text::new(words.to_owned())
}

/// Where the first log line that starts so stands, if any.
fn at(rig: &Rig, start: &str) -> Option<usize> {
    rig.log().iter().position(|line| line.starts_with(start))
}

fn ending(rig: &Rig) -> String {
    rig.events()
        .last()
        .map(crate::fake::as_text)
        .unwrap_or_default()
}

#[test]
fn an_open_of_something_not_installed_goes_to_the_model_and_its_plan_runs() -> Result<()> {
    let mut rig = Rig::thinking(desk()?, rules()?);
    rig.typed("open new tab in Atlas")?;
    rig.said(Said::Ready);
    assert_eq!(
        rig.log()
            .iter()
            .find(|line| line.starts_with("model words")),
        Some(&"model words open new tab in Atlas in com.example.jotter: 1 Save".to_owned())
    );
    assert_eq!(at(&rig, "open "), None, "nothing acts before the plan");
    rig.said(plan(vec![
        Step::OpenApp {
            name: text("atlas"),
        },
        Step::Shortcut(Shortcut::NewTab),
    ]));
    rig.world().front = Some(atlas()?);
    rig.wait(100);
    rig.wait(2_000);
    rig.said(Said::Done {
        summary: text("A new tab is open"),
    });
    let opened = at(&rig, "open com.example.atlas").context("not opened")?;
    let tab = at(&rig, "shortcut NewTab").context("no new tab")?;
    let settled = at(&rig, "settle c1 Done").context("not settled")?;
    assert!(opened < tab && tab < settled, "{:?}", rig.log());
    assert!(ending(&rig).contains("Seen"), "{}", ending(&rig));
    Ok(())
}

#[test]
fn without_a_model_a_name_that_is_not_installed_is_said_as_today() -> Result<()> {
    let mut rig = Rig::new(desk()?, rules()?);
    rig.typed("open new tab in Atlas")?;
    assert_eq!(at(&rig, "model"), None);
    assert!(
        ending(&rig).contains("Nothing installed is called"),
        "{}",
        ending(&rig)
    );
    Ok(())
}

#[test]
fn a_sentence_understood_only_in_part_goes_whole_to_the_model_and_none_of_it_runs_first()
-> Result<()> {
    let mut rig = Rig::thinking(desk()?, rules()?);
    rig.typed("open Atlas and make it full screen")?;
    rig.said(Said::Ready);
    assert!(
        at(&rig, "model words open Atlas and make it full screen").is_some(),
        "{:?}",
        rig.log()
    );
    assert_eq!(at(&rig, "open "), None);
    Ok(())
}

#[test]
fn unreadable_menus_still_let_the_model_read_the_sentence() -> Result<()> {
    let world = World {
        menus_error: Some(ReadError::NotAllowed(Permission::Accessibility)),
        ..desk()?
    };
    let mut rig = Rig::thinking(world, rules()?);
    rig.typed("make the text bigger")?;
    rig.said(Said::Ready);
    assert!(
        at(&rig, "model words make the text bigger").is_some(),
        "{:?}",
        rig.log()
    );
    assert!(
        !rig.kinds().contains(&"Failed".to_owned()),
        "{:?}",
        rig.kinds()
    );
    Ok(())
}

#[test]
fn the_session_opens_first_and_the_words_wait_until_it_is_ready() -> Result<()> {
    let mut rig = Rig::thinking(desk()?, rules()?);
    rig.typed("make the text bigger")?;
    assert_eq!(at(&rig, "model open"), Some(0), "{:?}", rig.log());
    assert!(
        rig.kinds().contains(&"WaitingForModel".to_owned()),
        "{:?}",
        rig.kinds()
    );
    assert_eq!(at(&rig, "model words"), None);
    rig.said(Said::Ready);
    assert!(at(&rig, "model words").is_some());
    Ok(())
}

#[test]
fn a_press_the_model_claims_sends_asks_first_whatever_its_label() -> Result<()> {
    let mut rig = Rig::thinking(desk()?, rules()?);
    rig.typed("keep this")?;
    rig.said(Said::Ready);
    rig.said(plan(vec![Step::Press {
        target: Target::Element(1),
        effect: Effect::Send,
    }]));
    assert_eq!(at(&rig, "press"), None, "{:?}", rig.log());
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
    assert!(at(&rig, "press Save").is_some(), "{:?}", rig.log());
    Ok(())
}

#[test]
fn a_model_that_cannot_open_says_what_to_do() -> Result<()> {
    let world = World {
        model_error: Some(ModelError::KeyRefused),
        ..desk()?
    };
    let mut rig = Rig::thinking(world, rules()?);
    rig.typed("make the text bigger")?;
    assert!(ending(&rig).contains("refused the key"), "{}", ending(&rig));
    Ok(())
}

#[test]
fn a_plan_that_comes_after_a_stop_is_dropped() -> Result<()> {
    let mut rig = Rig::thinking(desk()?, rules()?);
    rig.typed("keep this")?;
    rig.said(Said::Ready);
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
        .context("no run")?;
    rig.command(RunCommand::Stop { run });
    assert!(at(&rig, "model closed").is_some(), "{:?}", rig.log());
    rig.said(plan(vec![Step::Press {
        target: Target::Element(1),
        effect: Effect::Plain,
    }]));
    assert_eq!(at(&rig, "press"), None, "{:?}", rig.log());
    Ok(())
}

#[test]
fn a_model_with_no_key_at_open_is_heard_and_parsed_as_with_no_model() -> Result<()> {
    let world = World {
        model_error: Some(ModelError::NoKey),
        hears: true,
        ..desk()?
    };
    let mut rig = Rig::thinking(world, rules()?);
    rig.say("open new", "open new tab in Atlas");
    assert_eq!(
        rig.world().hearers.len(),
        1,
        "the computer's speech heard it"
    );
    assert_eq!(at(&rig, "model words"), None, "{:?}", rig.log());
    assert!(
        ending(&rig).contains("Nothing installed is called"),
        "{}",
        ending(&rig)
    );
    let refused = World {
        model_error: Some(ModelError::KeyNotAllowed),
        ..desk()?
    };
    let mut rig = Rig::thinking(refused, rules()?);
    rig.typed("open new tab in Atlas")?;
    assert!(
        ending(&rig).contains("Allow dove to read the model's key"),
        "{}",
        ending(&rig)
    );
    Ok(())
}

/// A menu command, its parents outermost first.
fn command(id: u64, path: &[&str], label: &str) -> Result<Element> {
    let parents = path
        .iter()
        .map(|parent| ShortText::try_from((*parent).to_owned()))
        .collect::<Result<Vec<_>, _>>()?;
    Ok(Element {
        around: Around::try_from(parents)?,
        ..element(id, Role::MenuItem, label)
    })
}

fn listed(rig: &Rig) -> String {
    rig.log()
        .into_iter()
        .find(|line| line.starts_with("model words"))
        .unwrap_or_default()
}

fn heard(rig: &mut Rig, words: &str, steps: Vec<Step>) -> Result<()> {
    rig.typed(words)?;
    rig.said(Said::Ready);
    rig.said(plan(steps));
    Ok(())
}

#[test]
fn a_command_found_only_in_a_menu_is_listed_with_its_path_and_chosen_by_number() -> Result<()> {
    let world = World {
        menus: vec![command(20, &["File"], "New Tab")?],
        ..desk()?
    };
    let mut rig = Rig::thinking(world, rules()?);
    let steps = vec![Step::Press {
        target: Target::Element(2),
        effect: Effect::Plain,
    }];
    heard(&mut rig, "give me another tab", steps)?;
    assert!(
        listed(&rig).ends_with(": 1 Save, 2 File > New Tab"),
        "{}",
        listed(&rig)
    );
    assert!(at(&rig, "press New Tab").is_some(), "{:?}", rig.log());
    Ok(())
}

#[test]
fn a_name_the_model_gives_is_looked_for_in_the_menus_too() -> Result<()> {
    let world = World {
        menus: vec![command(20, &["File"], "New Tab")?],
        ..desk()?
    };
    let mut rig = Rig::thinking(world, rules()?);
    let steps = vec![Step::Press {
        target: Target::Named(text("New Tab")),
        effect: Effect::Plain,
    }];
    heard(&mut rig, "give me another tab", steps)?;
    assert!(at(&rig, "press New Tab").is_some(), "{:?}", rig.log());
    Ok(())
}

#[test]
fn two_commands_with_one_name_differ_by_path_and_a_number_picks_one() -> Result<()> {
    let world = World {
        menus: vec![
            command(20, &["File"], "Zoom")?,
            command(21, &["Window"], "Zoom")?,
        ],
        ..desk()?
    };
    let mut rig = Rig::thinking(world, rules()?);
    let by_number = vec![Step::Press {
        target: Target::Element(3),
        effect: Effect::Plain,
    }];
    heard(&mut rig, "make the window bigger", by_number)?;
    assert!(
        listed(&rig).contains("2 File > Zoom, 3 Window > Zoom"),
        "{}",
        listed(&rig)
    );
    assert!(
        !rig.kinds().contains(&"QuestionAsked".to_owned()),
        "{:?}",
        rig.kinds()
    );
    let presses: Vec<String> = rig
        .log()
        .into_iter()
        .filter(|line| line.starts_with("press"))
        .collect();
    assert_eq!(presses, ["press Zoom"], "{:?} {}", rig.log(), ending(&rig));
    Ok(())
}

#[test]
fn a_name_that_two_commands_share_is_told_as_unclear_each_time_and_never_asks() -> Result<()> {
    let world = World {
        menus: vec![
            command(20, &["File"], "Close")?,
            command(21, &["Window"], "Close")?,
        ],
        ..desk()?
    };
    let mut rig = Rig::thinking(world, rules()?);
    let by_name = vec![Step::Press {
        target: Target::Named(text("Close")),
        effect: Effect::Plain,
    }];
    heard(&mut rig, "close it", by_name.clone())?;
    rig.said(plan(by_name));
    rig.wait(2_000);
    assert_eq!(
        count(&rig, "settle c1 Failed { at: 0, why: Unclear } with screen"),
        2,
        "{:?}",
        rig.log()
    );
    assert!(!rig.kinds().contains(&"QuestionAsked".to_owned()));
    assert_eq!(at(&rig, "press"), None);
    Ok(())
}

#[test]
fn a_number_that_is_not_in_the_list_is_refused_and_told_to_the_model() -> Result<()> {
    let mut rig = Rig::thinking(desk()?, rules()?);
    let steps = vec![Step::Press {
        target: Target::Element(9),
        effect: Effect::Plain,
    }];
    heard(&mut rig, "keep this", steps)?;
    assert!(
        at(&rig, "settle c1 Failed { at: 0, why: NoSuchElement }").is_some(),
        "{:?}",
        rig.log()
    );
    assert_eq!(at(&rig, "press"), None);
    Ok(())
}

#[test]
fn a_list_that_changed_before_the_press_presses_nothing() -> Result<()> {
    let world = World {
        press_error: Some(ActError::Gone),
        ..desk()?
    };
    let mut rig = Rig::thinking(world, rules()?);
    let steps = vec![Step::Press {
        target: Target::Element(1),
        effect: Effect::Plain,
    }];
    heard(&mut rig, "keep this", steps)?;
    assert!(
        at(&rig, "settle c1 Failed { at: 0, why: Changed } with screen").is_some(),
        "{:?}",
        rig.log()
    );
    assert_eq!(count(&rig, "press"), 1, "{:?}", rig.log());
    assert!(!ending(&rig).contains("Finished"), "{}", ending(&rig));
    Ok(())
}

#[test]
fn an_element_with_no_label_can_be_pressed_by_its_number_after_a_card() -> Result<()> {
    let mut blank = element(1, Role::Button, "x");
    blank.target.label = None;
    let world = World {
        seen: Some(Seen {
            elements: vec![blank],
            whole: true,
            lists: Vec::new(),
        }),
        ..desk()?
    };
    let mut rig = Rig::thinking(world, rules()?);
    let steps = vec![Step::Press {
        target: Target::Element(1),
        effect: Effect::Plain,
    }];
    heard(&mut rig, "the round thing", steps)?;
    assert!(
        rig.kinds().contains(&"ApprovalNeeded".to_owned()),
        "{:?}",
        rig.kinds()
    );
    Ok(())
}

#[test]
fn pointing_is_refused_in_words_and_the_model_picks_again() -> Result<()> {
    let mut rig = Rig::thinking(desk()?, rules()?);
    let steps = vec![Step::Point {
        target: Target::Element(1),
    }];
    heard(&mut rig, "show me where", steps.clone())?;
    assert!(
        at(&rig, "settle c1 Failed { at: 0, why: NotAllowed }").is_some(),
        "{:?}",
        rig.log()
    );
    rig.said(plan(steps));
    assert_eq!(
        count(&rig, "settle c1 Failed { at: 0, why: NotAllowed }"),
        2,
        "{:?}",
        rig.log()
    );
    rig.said(plan(press_number(1)));
    assert!(at(&rig, "press Save").is_some(), "{:?}", rig.log());
    Ok(())
}

#[test]
fn one_menu_gives_at_most_forty_commands_the_shallowest_first_and_labels_are_cut() -> Result<()> {
    let long = "w".repeat(100);
    let mut menus = vec![command(100, &["History", "Older"], "Deep")?];
    for id in 0..45 {
        menus.push(command(200 + id, &["History"], &format!("Page {id}"))?);
    }
    menus.push(command(300, &["File"], &long)?);
    let world = World { menus, ..desk()? };
    let mut rig = Rig::thinking(world, rules()?);
    rig.typed("go back a while")?;
    rig.said(Said::Ready);
    let list = listed(&rig);
    assert_eq!(list.matches("History > Page").count(), 40, "{list}");
    assert!(!list.contains("Deep"), "{list}");
    assert!(
        list.contains(&format!("File > {}", "w".repeat(80))),
        "{list}"
    );
    assert!(!list.contains(&"w".repeat(81)), "{list}");
    Ok(())
}

#[test]
fn menus_too_long_drop_their_deepest_first_and_leave_the_screen_listed() -> Result<()> {
    let mut menus = vec![command(1, &["A", "Deeper"], "Buried")?];
    for (top, name) in ["A", "B", "C", "D", "E"].into_iter().enumerate() {
        for id in 0..30 {
            let label = format!("{name}{id:02}{}", "x".repeat(40));
            menus.push(command(1_000 * (top as u64 + 1) + id, &[name], &label)?);
        }
    }
    let world = World { menus, ..desk()? };
    let mut rig = Rig::thinking(world, rules()?);
    rig.typed("go back a while")?;
    rig.said(Said::Ready);
    let list = listed(&rig);
    assert!(
        list.contains(": 1 Save, "),
        "the window comes first: {list}"
    );
    assert!(list.ends_with(" [part]"), "{list}");
    assert!(!list.contains("Buried"), "the deepest goes first");
    assert!(list.contains("E00"), "the last menu keeps its own");
    let menu_part: usize = list
        .split(", ")
        .filter(|line| line.contains(" > "))
        .map(str::len)
        .sum();
    assert!(menu_part < 6_000, "{menu_part}");
    Ok(())
}

fn in_list(element: Element, list: u32, item: u32) -> Element {
    Element {
        place: Some(InList { list, item }),
        ..element
    }
}

fn row(id: u64, label: &str, list: u32, item: u32) -> Element {
    let row = Element {
        pressable: false,
        ..element(id, Role::Row, label)
    };
    in_list(row, list, item)
}

#[test]
fn each_item_of_a_list_carries_its_list_and_position_whatever_the_order_shown() -> Result<()> {
    let elements = vec![
        row(1, "Drafts", 1, 1),
        row(2, "Sent", 1, 2),
        row(3, "Hello", 2, 1),
        row(4, "Lunch", 2, 2),
        row(5, "Invoice", 2, 3),
        row(6, "Trip", 2, 4),
        in_list(element(7, Role::Button, "Reply"), 2, 4),
        element(8, Role::Button, "Compose"),
    ];
    let world = World {
        seen: Some(Seen {
            elements,
            whole: true,
            lists: vec![ListName {
                list: 2,
                name: text("Messages"),
            }],
        }),
        ..desk()?
    };
    let mut rig = Rig::thinking(world, rules()?);
    rig.typed("open the fourth message")?;
    rig.said(Said::Ready);
    let list = listed(&rig);
    assert!(list.contains(" Trip @2.4"), "{list}");
    assert!(list.contains(" Reply @2.4"), "{list}");
    assert!(list.contains(" Drafts @1.1"), "{list}");
    assert!(
        list.contains(" Compose,") || list.contains(" Compose "),
        "{list}"
    );
    assert!(!list.contains("Compose @"), "{list}");
    assert!(list.ends_with(" [lists 1 - 2, 2 Messages 4]"), "{list}");
    Ok(())
}

#[test]
fn a_list_too_long_to_show_whole_still_counts_every_item_read() -> Result<()> {
    let elements = (1..=200_u32)
        .map(|item| {
            row(
                u64::from(item),
                &format!("Item {item} {}", "w".repeat(60)),
                1,
                item,
            )
        })
        .collect();
    let world = World {
        seen: Some(Seen {
            elements,
            whole: true,
            lists: Vec::new(),
        }),
        ..desk()?
    };
    let mut rig = Rig::thinking(world, rules()?);
    rig.typed("open the last one")?;
    rig.said(Said::Ready);
    let list = listed(&rig);
    assert!(list.ends_with(" [lists 1 - 200] [part]"), "{list}");
    assert!(!list.contains(" Item 200 "), "{list}");
    Ok(())
}

#[test]
fn every_row_of_a_long_window_is_listed_before_any_menu_command() -> Result<()> {
    let near = Around::try_from(vec![ShortText::try_from("n".repeat(60))?])?;
    let elements = (1..=60_u32)
        .map(|item| Element {
            around: near.clone(),
            ..row(
                u64::from(item),
                &format!("Chat {item:02} {}", "w".repeat(80)),
                1,
                item,
            )
        })
        .collect();
    let menus = (0..70_u64)
        .map(|id| {
            let top = if id % 2 == 0 { "File" } else { "Edit" };
            command(100 + id, &[top], &format!("Command {id:02}"))
        })
        .collect::<Result<Vec<_>>>()?;
    let world = World {
        seen: Some(Seen {
            elements,
            whole: true,
            lists: Vec::new(),
        }),
        menus,
        ..desk()?
    };
    let mut rig = Rig::thinking(world, rules()?);
    rig.typed("open the last chat")?;
    rig.said(Said::Ready);
    let list = listed(&rig);
    assert_eq!(list.matches(" @1.").count(), 60, "{list}");
    let cut = rig
        .log()
        .into_iter()
        .find(|line| line.starts_with("model cut"))
        .unwrap_or_default();
    assert!(cut.starts_with("model cut window 0 menus "), "{cut}");
    assert!(!cut.ends_with(" menus 0"), "{cut}");
    Ok(())
}

/// About 330 commands in seven menus of many sizes and depths, far over the menu limit.
fn many_menus() -> Result<Vec<Element>> {
    let mut menus = Vec::new();
    let mut id: u64 = 0;
    for (top, size) in [70, 60, 55, 50, 45, 30, 20].into_iter().enumerate() {
        let name = format!("Top{top}");
        for _ in 0..size {
            id += 1;
            let sub = format!("Sub{}", id % 4);
            let deeper = format!("Deep{}", id % 3);
            let path: Vec<&str> = match id % 3 {
                0 => vec![&name],
                1 => vec![&name, &sub],
                _ => vec![&name, &sub, &deeper],
            };
            let label = format!("Item{id}{}", "w".repeat(usize::try_from(id * 7 % 30)?));
            menus.push(command(id, &path, &label)?);
        }
    }
    Ok(menus)
}

/// A fixed digest of the text, so the choice of commands can be pinned without spelling it out.
fn digest(text: &str) -> u64 {
    text.bytes().fold(0xcbf2_9ce4_8422_2325, |hash, byte| {
        (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3)
    })
}

#[test]
fn the_commands_kept_from_many_menus_stay_the_same() -> Result<()> {
    let world = World {
        menus: many_menus()?,
        ..desk()?
    };
    let mut rig = Rig::thinking(world, rules()?);
    rig.typed("go back a while")?;
    rig.said(Said::Ready);
    let list = listed(&rig);
    let kept = list.split(", ").count();
    assert_eq!(
        (kept, digest(&list)),
        (135, 17_425_646_931_342_014_027),
        "{list}"
    );
    Ok(())
}

#[test]
fn return_after_typing_always_asks_with_the_words_it_would_send() -> Result<()> {
    let field = element(5, Role::TextField, "Message");
    let world = World {
        focused: Some(field.clone()),
        seen: Some(Seen {
            elements: vec![field],
            whole: true,
            lists: Vec::new(),
        }),
        ..desk()?
    };
    let mut rig = Rig::thinking(world, rules()?);
    let steps = vec![
        Step::Type {
            target: Entry::Focused,
            words: text("see you"),
        },
        Step::Return {
            target: Entry::Focused,
            effect: Effect::Plain,
        },
    ];
    heard(&mut rig, "tell them see you", steps)?;
    assert!(at(&rig, "type see you").is_some(), "{:?}", rig.log());
    assert_eq!(at(&rig, "keys"), None, "{:?}", rig.log());
    let card = rig
        .events()
        .iter()
        .find_map(|event| {
            if let RunEvent::ApprovalNeeded { approval, .. } = event {
                Some(approval.clone())
            } else {
                None
            }
        })
        .context("no approval asked")?;
    let sent = ConsentText::try_from("see you".to_owned())?;
    assert!(
        matches!(&card.act, Act::Send { words: Some(words), .. } if *words == sent),
        "{card:?}"
    );
    rig.command(RunCommand::Approve { approval: card.id });
    assert!(at(&rig, "keys").is_some(), "{:?}", rig.log());
    assert!(
        at(&rig, "settle c1 Changed { at: 1 }").is_some(),
        "an approved send that changed the app may have happened: {:?}",
        rig.log()
    );
    Ok(())
}

#[test]
fn private_menus_are_never_listed_and_still_found_by_name() -> Result<()> {
    let world = World {
        menus: vec![
            command(20, &["File"], "New Tab")?,
            command(21, &["Pages", "Older"], "Evening plans")?,
        ],
        ..desk()?
    };
    let mut rules = rules()?;
    rules.private_menus = vec![ShortText::try_from("pages".to_owned())?];
    let mut rig = Rig::thinking(world, rules);
    let steps = vec![Step::Press {
        target: Target::Named(text("Evening plans")),
        effect: Effect::Plain,
    }];
    heard(&mut rig, "open my evening plans", steps)?;
    let list = listed(&rig);
    assert!(
        list.ends_with(": 1 Save, 2 File > New Tab [part]"),
        "{list}"
    );
    assert!(at(&rig, "press Evening plans").is_some(), "{:?}", rig.log());
    Ok(())
}

#[test]
fn a_private_name_found_twice_is_only_unclear_to_the_model_and_never_asks_the_person() -> Result<()>
{
    let world = World {
        menus: vec![
            command(20, &["Pages"], "Plans")?,
            command(21, &["Pages", "Older"], "Plans")?,
        ],
        seen: Some(Seen {
            elements: vec![element(1, Role::Link, "Save")],
            whole: false,
            lists: Vec::new(),
        }),
        ..desk()?
    };
    let mut rules = rules()?;
    rules.private_menus = vec![ShortText::try_from("Pages".to_owned())?];
    let mut rig = Rig::thinking(world, rules);
    let steps = vec![Step::Press {
        target: Target::Named(text("Plans")),
        effect: Effect::Plain,
    }];
    heard(&mut rig, "open my plans", steps.clone())?;
    rig.said(plan(steps));
    rig.wait(2_000);
    assert_eq!(
        count(&rig, "settle c1 Failed { at: 0, why: Unclear }"),
        2,
        "{:?}",
        rig.log()
    );
    let asked = rig
        .events()
        .iter()
        .any(|event| matches!(event, RunEvent::QuestionAsked { .. }));
    assert!(!asked, "{:?}", rig.kinds());
    assert_eq!(at(&rig, "press"), None);
    Ok(())
}

fn typed_then_return(kind: ElementKind, effect: Effect) -> Result<Rig> {
    let mut field = element(5, Role::TextField, "Find");
    field.kind = kind;
    let world = World {
        focused: Some(field.clone()),
        seen: Some(Seen {
            elements: vec![field],
            whole: true,
            lists: Vec::new(),
        }),
        ..desk()?
    };
    let mut rig = Rig::thinking(world, rules()?);
    let steps = vec![
        Step::Type {
            target: Entry::Focused,
            words: text("rain"),
        },
        Step::Return {
            target: Entry::Focused,
            effect,
        },
    ];
    heard(&mut rig, "look for rain", steps)?;
    Ok(rig)
}

#[test]
fn return_in_a_search_field_goes_unasked_unless_the_model_claims_more() -> Result<()> {
    let rig = typed_then_return(ElementKind::Search, Effect::Plain)?;
    assert!(at(&rig, "keys").is_some(), "{:?}", rig.log());
    assert!(
        !rig.kinds().contains(&"ApprovalNeeded".to_owned()),
        "{:?}",
        rig.kinds()
    );
    for (kind, effect) in [
        (ElementKind::Search, Effect::Send),
        (ElementKind::Plain, Effect::Plain),
    ] {
        let rig = typed_then_return(kind, effect)?;
        assert_eq!(
            at(&rig, "keys"),
            None,
            "{kind:?} {effect:?}: {:?}",
            rig.log()
        );
        assert!(
            rig.kinds().contains(&"ApprovalNeeded".to_owned()),
            "{:?}",
            rig.kinds()
        );
    }
    Ok(())
}

/// Answers the question asked last with the choice at `index`.
fn answer_last(rig: &mut Rig, index: u8) -> Result<()> {
    let (run, question) = rig
        .events()
        .iter()
        .rev()
        .find_map(|event| {
            if let RunEvent::QuestionAsked { run, question } = event {
                Some((*run, question.id))
            } else {
                None
            }
        })
        .context("no question asked")?;
    rig.command(RunCommand::AnswerQuestion {
        run,
        question,
        answer: Answer::Choice { index },
    });
    Ok(())
}

fn press_number(number: u32) -> Vec<Step> {
    vec![Step::Press {
        target: Target::Element(number),
        effect: Effect::Plain,
    }]
}

#[test]
fn a_wrong_number_is_told_to_the_model_once_and_its_next_pick_runs() -> Result<()> {
    let mut rig = Rig::thinking(desk()?, rules()?);
    heard(&mut rig, "keep this", press_number(9))?;
    assert!(
        at(&rig, "settle c1 Failed { at: 0, why: NoSuchElement }").is_some(),
        "{:?}",
        rig.log()
    );
    assert!(
        !rig.kinds().contains(&"Finished".to_owned()),
        "{:?}",
        rig.kinds()
    );
    rig.said(plan(press_number(1)));
    assert!(at(&rig, "press Save").is_some(), "{:?}", rig.log());
    Ok(())
}

#[test]
fn a_second_miss_in_one_sentence_is_told_and_the_model_picks_again() -> Result<()> {
    let mut blank = element(2, Role::Other, "Title");
    blank.pressable = false;
    let world = World {
        seen: Some(Seen {
            elements: vec![element(1, Role::Link, "Save"), blank],
            whole: true,
            lists: Vec::new(),
        }),
        ..desk()?
    };
    let mut rig = Rig::thinking(world, rules()?);
    heard(&mut rig, "keep this", press_number(9))?;
    rig.said(plan(press_number(2)));
    assert!(
        at(&rig, "settle c1 Failed { at: 0, why: NotAllowed }").is_some(),
        "{:?}",
        rig.log()
    );
    assert_eq!(at(&rig, "press"), None);
    rig.said(plan(press_number(1)));
    assert!(at(&rig, "press Save").is_some(), "{:?}", rig.log());
    Ok(())
}

#[test]
fn an_app_named_only_in_part_is_picked_by_the_person_from_the_real_names() -> Result<()> {
    let mut rig = Rig::thinking(desk()?, rules()?);
    let steps = vec![Step::OpenApp {
        name: text("Atlas Browser"),
    }];
    heard(&mut rig, "open the atlas browser", steps)?;
    assert_eq!(at(&rig, "open"), None, "{:?}", rig.log());
    let asked = rig.events().iter().any(|event| {
        matches!(event, RunEvent::QuestionAsked { question, .. }
            if serde_json::to_string(&question.choices)
                .unwrap_or_default()
                .contains("Atlas (com.example.atlas)"))
    });
    assert!(asked, "{:?}", rig.events());
    answer_last(&mut rig, 0)?;
    assert!(
        at(&rig, "open com.example.atlas").is_some(),
        "{:?}",
        rig.log()
    );
    Ok(())
}

#[test]
fn an_app_with_no_word_in_common_is_told_to_the_model() -> Result<()> {
    let mut rig = Rig::thinking(desk()?, rules()?);
    let steps = vec![Step::OpenApp {
        name: text("Harbor"),
    }];
    heard(&mut rig, "open harbor", steps)?;
    assert!(
        at(&rig, "settle c1 Failed { at: 0, why: NoSuchApp }").is_some(),
        "{:?}",
        rig.log()
    );
    assert!(
        !rig.kinds().contains(&"Finished".to_owned()),
        "the model may pick again"
    );
    assert_eq!(at(&rig, "open"), None);
    assert!(
        !rig.kinds().contains(&"QuestionAsked".to_owned()),
        "{:?}",
        rig.kinds()
    );
    Ok(())
}

#[test]
fn more_than_three_matches_are_never_offered() -> Result<()> {
    let world = World {
        menus: (0..4)
            .map(|id| command(20 + id, &[&format!("Menu {id}")], "Zoom"))
            .collect::<Result<_>>()?,
        ..desk()?
    };
    let mut rig = Rig::thinking(world, rules()?);
    let steps = vec![Step::Press {
        target: Target::Named(text("Zoom")),
        effect: Effect::Plain,
    }];
    heard(&mut rig, "zoom", steps)?;
    assert!(
        !rig.kinds().contains(&"QuestionAsked".to_owned()),
        "{:?}",
        rig.kinds()
    );
    assert!(
        ending(&rig).contains("Too many things match"),
        "{}",
        ending(&rig)
    );
    Ok(())
}

/// The plan runs, the app settles, and the model gets the new screen.
fn ran(rig: &mut Rig, steps: Vec<Step>) {
    rig.said(plan(steps));
    rig.wait(100);
    rig.wait(2_000);
}

fn count(rig: &Rig, start: &str) -> usize {
    rig.log()
        .iter()
        .filter(|line| line.starts_with(start))
        .count()
}

#[test]
fn a_choice_the_app_shows_after_a_plan_is_the_persons_and_the_run_goes_on() -> Result<()> {
    let mut rig = Rig::thinking(desk()?, rules()?);
    rig.typed("open a new atlas tab")?;
    rig.said(Said::Ready);
    rig.said(plan(vec![Step::OpenApp {
        name: text("atlas"),
    }]));
    rig.world().front = Some(atlas()?);
    rig.wait(100);
    rig.wait(2_000);
    assert!(
        at(&rig, "settle c1 Done with screen of 1").is_some(),
        "the new screen goes with the settlement: {:?}",
        rig.log()
    );
    assert_eq!(count(&rig, "model screen"), 0, "{:?}", rig.log());
    assert!(
        !rig.kinds().contains(&"Finished".to_owned()),
        "{:?}",
        rig.kinds()
    );
    rig.said(Said::Ask {
        question: text("Which profile?"),
        choices: vec![text("Work"), text("Home")],
    });
    rig.said(Said::Replied);
    rig.said(Said::Ended);
    rig.said(Said::Ended);
    answer_last(&mut rig, 1)?;
    assert!(
        at(&rig, "model words Home in com.example.atlas").is_some(),
        "{:?}",
        rig.log()
    );
    ran(&mut rig, vec![Step::Shortcut(Shortcut::NewTab)]);
    assert!(at(&rig, "shortcut NewTab").is_some(), "{:?}", rig.log());
    rig.said(Said::Done {
        summary: text("A new tab is open"),
    });
    assert!(ending(&rig).contains("Seen"), "{}", ending(&rig));
    Ok(())
}

#[test]
fn done_claimed_with_nothing_seen_is_reported_as_not_seen() -> Result<()> {
    let mut rig = Rig::thinking(desk()?, rules()?);
    rig.typed("tidy everything")?;
    rig.said(Said::Ready);
    rig.said(Said::Done {
        summary: text("All tidy"),
    });
    assert!(
        ending(&rig).contains("Nothing was seen to change"),
        "{}",
        ending(&rig)
    );
    Ok(())
}

#[test]
fn a_sentence_takes_as_many_plans_as_it_needs() -> Result<()> {
    let mut rig = Rig::thinking(desk()?, rules()?);
    rig.typed("keep going")?;
    rig.said(Said::Ready);
    for round in 0..12 {
        rig.world().seen = Some(Seen {
            elements: vec![element(1, Role::Link, &format!("Page {round}"))],
            whole: true,
            lists: Vec::new(),
        });
        ran(
            &mut rig,
            vec![Step::Scroll(dove_agent::ports::Scroll::Down)],
        );
    }
    assert_eq!(count(&rig, "scroll"), 12, "{:?}", rig.log());
    Ok(())
}

#[test]
fn the_same_step_on_an_unchanged_screen_is_told_and_the_run_goes_on() -> Result<()> {
    let mut rig = Rig::thinking(desk()?, rules()?);
    rig.typed("keep going")?;
    rig.said(Said::Ready);
    ran(
        &mut rig,
        vec![Step::Scroll(dove_agent::ports::Scroll::Down)],
    );
    ran(
        &mut rig,
        vec![Step::Scroll(dove_agent::ports::Scroll::Down)],
    );
    assert_eq!(count(&rig, "scroll"), 1, "{:?}", rig.log());
    assert!(
        at(&rig, "settle c1 Failed { at: 0, why: Repeated }").is_some(),
        "{:?}",
        rig.log()
    );
    ran(&mut rig, vec![Step::Scroll(dove_agent::ports::Scroll::Up)]);
    assert_eq!(count(&rig, "scroll"), 2, "{:?}", rig.log());
    Ok(())
}

#[test]
fn a_stop_between_two_plans_ends_the_run_and_the_next_plan_does_nothing() -> Result<()> {
    let mut rig = Rig::thinking(desk()?, rules()?);
    rig.typed("keep going")?;
    rig.said(Said::Ready);
    ran(
        &mut rig,
        vec![Step::Scroll(dove_agent::ports::Scroll::Down)],
    );
    let (run, _) = rig
        .events()
        .iter()
        .find_map(|event| {
            if let RunEvent::Started { run } = event {
                Some((*run, ()))
            } else {
                None
            }
        })
        .context("no run")?;
    rig.command(RunCommand::Stop { run });
    assert!(
        rig.kinds().contains(&"Stopped".to_owned()),
        "{:?}",
        rig.kinds()
    );
    rig.said(plan(vec![Step::Scroll(dove_agent::ports::Scroll::Up)]));
    rig.wait(100);
    assert_eq!(count(&rig, "scroll"), 1, "{:?}", rig.log());
    Ok(())
}

#[test]
fn a_model_that_answers_only_completed_turns_goes_on_after_a_step_not_seen() -> Result<()> {
    let model = FakeModel::default();
    let cost = dove_agent::ports::Dollars::from_micros(1);
    model.will(Will::Plan {
        steps: vec![Step::Shortcut(Shortcut::NewTab)],
        cost,
    });
    model.will(Will::Plan {
        steps: vec![Step::OpenApp {
            name: text("atlas"),
        }],
        cost,
    });
    model.will(Will::Done {
        summary: text("Atlas is open"),
    });
    let world = World {
        changes: false,
        ..desk()?
    };
    let mut rig = Rig::answered_by(world, rules()?, Box::new(model));
    rig.typed("get me into atlas")?;
    rig.wait(2_100);
    rig.world().front = Some(atlas()?);
    rig.wait(2_100);
    rig.wait(2_100);
    assert!(
        at(&rig, "open com.example.atlas").is_some(),
        "{:?}",
        rig.log()
    );
    assert!(ending(&rig).contains("Seen"), "{}", ending(&rig));
    Ok(())
}

#[test]
fn a_refused_key_ends_the_run_in_words_in_any_round() -> Result<()> {
    for later in [false, true] {
        let mut rig = Rig::thinking(desk()?, rules()?);
        rig.typed("keep going")?;
        rig.said(Said::Ready);
        if later {
            ran(
                &mut rig,
                vec![Step::Scroll(dove_agent::ports::Scroll::Down)],
            );
        } else {
            rig.said(plan(vec![Step::Scroll(dove_agent::ports::Scroll::Down)]));
        }
        rig.said(Said::Failed(dove_agent::ports::ModelError::KeyRefused));
        rig.wait(2_100);
        assert!(
            ending(&rig).contains("refused the key"),
            "{later}: {}",
            ending(&rig)
        );
    }
    Ok(())
}

#[test]
fn a_press_not_seen_and_planned_again_runs_again() -> Result<()> {
    let world = World {
        changes: false,
        ..desk()?
    };
    let mut rig = Rig::thinking(world, rules()?);
    rig.typed("keep this")?;
    rig.said(Said::Ready);
    rig.world().seen = Some(Seen {
        elements: vec![
            element(1, Role::Link, "Save"),
            element(2, Role::Link, "Later"),
        ],
        whole: true,
        lists: Vec::new(),
    });
    ran(&mut rig, press_number(1));
    assert!(
        at(
            &rig,
            "settle c1 Failed { at: 0, why: Unanswered } with screen"
        )
        .is_some(),
        "{:?}",
        rig.log()
    );
    rig.said(plan(press_number(1)));
    rig.wait(100);
    assert_eq!(count(&rig, "press Save"), 2, "{:?}", rig.log());
    assert!(
        !rig.kinds().contains(&"QuestionAsked".to_owned()),
        "{:?}",
        rig.kinds()
    );
    Ok(())
}

#[test]
fn a_typed_request_with_nothing_to_do_ends_at_once_and_asks_for_other_words() -> Result<()> {
    let mut rig = Rig::thinking(desk()?, rules()?);
    rig.typed("hmm")?;
    rig.said(Said::Ready);
    rig.said(Said::Ended);
    assert!(
        ending(&rig).contains("I found nothing to do for that. Try other words"),
        "{}",
        ending(&rig)
    );
    assert!(
        ending(&rig).contains("reason: ModelSaid }"),
        "{}",
        ending(&rig)
    );
    Ok(())
}

#[test]
fn words_answering_a_request_with_nothing_acted_end_the_run_with_them() -> Result<()> {
    let mut rig = Rig::thinking(desk()?, rules()?);
    rig.typed("what is in front")?;
    rig.said(Said::Ready);
    rig.said(Said::Say(text("Jotter is in front")));
    rig.said(Said::Ended);
    assert!(
        ending(&rig).contains("reason: ModelSaid }"),
        "{}",
        ending(&rig)
    );
    assert_eq!(count(&rig, "model words"), 1, "{:?}", rig.log());
    Ok(())
}

/// Words from the model after a plan ran, with no claim to be done.
fn spoke_after_acting() -> Result<Rig> {
    let mut rig = Rig::thinking(desk()?, rules()?);
    rig.typed("open a new atlas tab")?;
    rig.said(Said::Ready);
    rig.said(plan(vec![Step::OpenApp {
        name: text("atlas"),
    }]));
    rig.world().front = Some(atlas()?);
    rig.wait(100);
    rig.wait(2_000);
    rig.said(Said::Say(text("Atlas is open")));
    rig.said(Said::Ended);
    rig.wait(100);
    Ok(rig)
}

const GO_ON: &str = "model words The request is not done yet";

#[test]
fn words_with_no_act_after_acting_send_the_screen_back_and_the_run_goes_on() -> Result<()> {
    let mut rig = spoke_after_acting()?;
    assert!(!finished(&rig), "{}", ending(&rig));
    assert_eq!(count(&rig, GO_ON), 1, "{:?}", rig.log());
    rig.wait(1_000);
    assert_eq!(count(&rig, GO_ON), 1, "none again before the model answers");
    rig.said(Said::Plan {
        call: CallId::new("c2".to_owned()),
        steps: vec![Step::Shortcut(Shortcut::NewTab)],
    });
    rig.wait(2_000);
    assert!(at(&rig, "shortcut NewTab").is_some(), "{:?}", rig.log());
    rig.said(Said::Say(text("Still on it")));
    rig.said(Said::Ended);
    rig.wait(100);
    assert_eq!(count(&rig, GO_ON), 2, "a step ran since: {:?}", rig.log());
    rig.said(Said::Done {
        summary: text("A new tab is open"),
    });
    assert!(ending(&rig).contains("Seen"), "{}", ending(&rig));
    Ok(())
}

#[test]
fn words_after_a_go_on_with_no_new_step_end_the_run_with_them() -> Result<()> {
    let mut rig = spoke_after_acting()?;
    assert_eq!(count(&rig, GO_ON), 1, "{:?}", rig.log());
    rig.said(Said::Say(text("Which tab do you mean?")));
    rig.said(Said::Ended);
    rig.wait(100);
    assert_eq!(count(&rig, GO_ON), 1, "{:?}", rig.log());
    assert!(
        ending(&rig).contains("Which tab do you mean?")
            && ending(&rig).contains("reason: ModelSaid }"),
        "{}",
        ending(&rig)
    );
    Ok(())
}

#[test]
fn a_turn_end_after_done_never_ends_the_run_again() -> Result<()> {
    let mut rig = Rig::thinking(desk()?, rules()?);
    rig.typed("open new tab in Atlas")?;
    rig.said(Said::Ready);
    rig.said(plan(vec![Step::OpenApp {
        name: text("atlas"),
    }]));
    rig.world().front = Some(atlas()?);
    rig.wait(2_000);
    rig.said(Said::Done {
        summary: text("Atlas is open"),
    });
    let events = rig.events().len();
    rig.said(Said::Replied);
    rig.said(Said::Ended);
    assert_eq!(rig.events().len(), events, "{:?}", rig.kinds());
    assert!(ending(&rig).contains("Seen"), "{}", ending(&rig));
    Ok(())
}

/// Kept by the test to read what the model received; its clone answers the engine.
fn stand_in(answers: Vec<Will>) -> FakeModel {
    let model = FakeModel::default();
    for answer in answers {
        model.will(answer);
    }
    model
}

fn answer_plan(steps: Vec<Step>) -> Will {
    Will::Plan {
        steps,
        cost: dove_agent::ports::Dollars::from_micros(1),
    }
}

fn press_label(label: &str) -> Step {
    Step::Press {
        target: Target::Named(text(label)),
        effect: Effect::Plain,
    }
}

/// Atlas shows the channel under a longer name than the person said.
fn channel_desk() -> Result<World> {
    Ok(World {
        seen: Some(Seen {
            elements: vec![element(1, Role::Link, "general-team")],
            whole: true,
            lists: Vec::new(),
        }),
        ..desk()?
    })
}

#[test]
fn a_label_that_matches_nothing_goes_back_and_the_number_picked_from_the_new_screen_runs()
-> Result<()> {
    let open_then_press = vec![
        Step::OpenApp {
            name: text("atlas"),
        },
        press_label("general"),
    ];
    let model = stand_in(vec![
        answer_plan(open_then_press),
        answer_plan(press_number(1)),
        Will::Done {
            summary: text("The channel is open"),
        },
    ]);
    let mut rig = Rig::answered_by(channel_desk()?, rules()?, Box::new(model.clone()));
    rig.typed("open atlas and the general channel")?;
    for _ in 0..6 {
        rig.wait(2_100);
    }
    let missed = model.received().into_iter().any(|received| {
        matches!(received, Received::Settled(_, Outcome::Failed { at: 1, why: Why::NoSuchElement }, Some(screen))
            if screen.elements.len() == 1)
    });
    assert!(missed, "{:?}", model.received());
    assert_eq!(count(&rig, "press general-team"), 1, "{:?}", rig.log());
    assert!(ending(&rig).contains("Seen"), "{}", ending(&rig));
    Ok(())
}

#[test]
fn a_label_the_model_never_finds_is_told_each_time_and_the_run_goes_on() -> Result<()> {
    let model = stand_in(
        (1..=12)
            .map(|tries| format!("general {tries}"))
            .map(|label| answer_plan(vec![press_label(&label)]))
            .collect(),
    );
    let mut rig = Rig::answered_by(channel_desk()?, rules()?, Box::new(model.clone()));
    rig.typed("open the general channel")?;
    for _ in 0..30 {
        rig.wait(2_100);
    }
    assert_eq!(count(&rig, "press"), 0, "{:?}", rig.log());
    let missed = model
        .received()
        .into_iter()
        .filter(|received| matches!(received, Received::Settled(_, Outcome::Failed { .. }, _)))
        .count();
    assert_eq!(missed, 12, "{:?}", model.received());
    Ok(())
}

#[test]
fn every_answer_that_cannot_be_read_is_awaited_again() -> Result<()> {
    let mut rig = Rig::thinking(desk()?, rules()?);
    rig.typed("keep this")?;
    rig.said(Said::Ready);
    rig.said(Said::Failed(ModelError::Malformed));
    rig.said(Said::Failed(ModelError::Malformed));
    assert!(!ending(&rig).contains("Finished"), "{}", ending(&rig));
    assert!(
        !ending(&rig).contains("could not be used"),
        "{}",
        ending(&rig)
    );
    rig.said(plan(press_number(1)));
    rig.wait(2_100);
    assert_eq!(count(&rig, "press Save"), 1, "{:?}", rig.log());
    Ok(())
}

fn approvals(rig: &Rig) -> Vec<dove_contract::value::ApprovalId> {
    rig.events()
        .iter()
        .filter_map(|event| {
            if let RunEvent::ApprovalNeeded { approval, .. } = event {
                Some(approval.id)
            } else {
                None
            }
        })
        .collect()
}

/// "Close" asks first and changes the app; the plan then presses "Save".
fn closed_after_approval() -> Result<Rig> {
    let world = World {
        seen: Some(Seen {
            elements: vec![
                element(1, Role::Button, "Close"),
                element(2, Role::Link, "Save"),
            ],
            whole: true,
            lists: Vec::new(),
        }),
        ..desk()?
    };
    let mut rig = Rig::thinking(world, rules()?);
    let steps = [press_number(1), press_number(2)].concat();
    heard(&mut rig, "close it and save", steps)?;
    let first = approvals(&rig)
        .first()
        .copied()
        .context("no approval asked")?;
    rig.command(RunCommand::Approve { approval: first });
    rig.wait(100);
    Ok(rig)
}

#[test]
fn an_approved_act_that_changed_the_app_hands_the_new_screen_to_the_model_without_asking()
-> Result<()> {
    let mut rig = closed_after_approval()?;
    assert_eq!(count(&rig, "press Close"), 1, "{:?}", rig.log());
    assert!(
        !rig.kinds().contains(&"ResultUnknown".to_owned()),
        "{:?}",
        rig.kinds()
    );
    assert!(
        at(&rig, "settle c1 Changed { at: 0 } with screen").is_some(),
        "{:?}",
        rig.log()
    );
    assert_eq!(
        count(&rig, "press Save"),
        0,
        "the rest of the plan is dropped"
    );
    rig.said(Said::Done {
        summary: text("Closed"),
    });
    assert!(
        ending(&rig).contains("NotSeen") && ending(&rig).contains("can't tell whether it worked"),
        "{}",
        ending(&rig)
    );
    Ok(())
}

#[test]
fn the_same_step_again_after_a_change_needs_a_new_approval() -> Result<()> {
    let mut rig = closed_after_approval()?;
    rig.said(plan(press_number(1)));
    rig.wait(100);
    let again = approvals(&rig);
    assert_eq!(again.len(), 2, "{:?}", rig.kinds());
    assert_eq!(count(&rig, "press Close"), 1, "{:?}", rig.log());
    rig.command(RunCommand::Approve {
        approval: again.last().copied().context("no second approval")?,
    });
    rig.wait(100);
    assert_eq!(count(&rig, "press Close"), 2, "{:?}", rig.log());
    Ok(())
}

#[test]
fn a_denied_card_tells_the_model_which_step_the_person_refused() -> Result<()> {
    let world = World {
        seen: Some(Seen {
            elements: vec![element(1, Role::Button, "Close")],
            whole: true,
            lists: Vec::new(),
        }),
        ..desk()?
    };
    let mut rig = Rig::thinking(world, rules()?);
    heard(&mut rig, "close it", press_number(1))?;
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
    rig.command(RunCommand::Deny { approval });
    assert!(
        at(&rig, "settle c1 Denied { at: 0 }").is_some(),
        "{:?}",
        rig.log()
    );
    assert_eq!(at(&rig, "press"), None);
    Ok(())
}

fn press_save() -> Vec<Step> {
    vec![Step::Press {
        target: Target::Element(1),
        effect: Effect::Plain,
    }]
}

#[test]
fn a_turn_end_right_after_a_refused_plan_leaves_the_request_open_for_the_retry() -> Result<()> {
    let mut rig = Rig::thinking(desk()?, rules()?);
    let point = vec![Step::Point {
        target: Target::Element(1),
    }];
    heard(&mut rig, "show me where", point)?;
    at(&rig, "settle c1 Failed { at: 0, why: NotAllowed }").context("not refused")?;
    rig.said(Said::Ended);
    assert!(!ending(&rig).contains("Finished"), "{}", ending(&rig));
    rig.said(plan(press_save()));
    rig.wait(1_000);
    assert!(at(&rig, "press Save").is_some(), "{:?}", rig.log());
    Ok(())
}

#[test]
fn a_turn_end_right_after_an_unreadable_call_leaves_the_request_open() -> Result<()> {
    let mut rig = Rig::thinking(desk()?, rules()?);
    rig.typed("keep this")?;
    rig.said(Said::Ready);
    rig.said(Said::Failed(ModelError::Malformed));
    rig.said(Said::Replied);
    rig.said(Said::Ended);
    assert!(!ending(&rig).contains("Finished"), "{}", ending(&rig));
    rig.said(plan(press_save()));
    rig.wait(1_000);
    assert!(at(&rig, "press Save").is_some(), "{:?}", rig.log());
    Ok(())
}

#[test]
fn a_turn_end_right_after_a_question_waits_for_its_answer_before_the_choice_goes_out() -> Result<()>
{
    let mut rig = Rig::thinking(desk()?, rules()?);
    rig.typed("open a profile")?;
    rig.said(Said::Ready);
    rig.said(Said::Ask {
        question: text("Which profile?"),
        choices: vec![text("Work"), text("Home")],
    });
    rig.said(Said::Replied);
    rig.said(Said::Ended);
    answer_last(&mut rig, 1)?;
    rig.wait(1_000);
    assert!(at(&rig, "model words Home").is_none(), "{:?}", rig.log());
    rig.said(Said::Ended);
    assert!(at(&rig, "model words Home").is_some(), "{:?}", rig.log());
    assert!(!ending(&rig).contains("Finished"), "{}", ending(&rig));
    Ok(())
}

fn refused() -> Result<Rig> {
    let mut rig = Rig::thinking(desk()?, rules()?);
    let point = vec![Step::Point {
        target: Target::Element(1),
    }];
    heard(&mut rig, "show me where", point)?;
    at(&rig, "settle c1 Failed { at: 0, why: NotAllowed }").context("not refused")?;
    Ok(rig)
}

#[test]
fn a_second_turn_end_after_a_refused_plan_closes_the_request_at_once() -> Result<()> {
    let mut rig = refused()?;
    rig.said(Said::Ended);
    rig.said(Said::Ended);
    assert!(ending(&rig).contains("nothing to do"), "{}", ending(&rig));
    Ok(())
}

#[test]
fn one_turn_end_after_a_refused_plan_closes_the_request_after_the_grace() -> Result<()> {
    let mut rig = refused()?;
    rig.said(Said::Ended);
    rig.wait(5_000);
    assert!(!finished(&rig), "{:?}", rig.kinds());
    rig.wait(1_500);
    assert!(ending(&rig).contains("nothing to do"), "{}", ending(&rig));
    Ok(())
}

#[test]
fn a_plan_in_the_grace_keeps_the_request_open() -> Result<()> {
    let mut rig = refused()?;
    rig.said(Said::Ended);
    rig.said(plan(press_save()));
    rig.wait(7_000);
    assert!(at(&rig, "press Save").is_some(), "{:?}", rig.log());
    assert!(!finished(&rig), "{:?}", rig.kinds());
    Ok(())
}

#[test]
fn words_said_with_a_refused_call_never_count_as_its_answer() -> Result<()> {
    let mut rig = refused()?;
    rig.said(Said::Say(text("Let me point at it")));
    rig.said(Said::Ended);
    assert!(!finished(&rig), "{:?}", rig.kinds());
    rig.said(plan(press_save()));
    rig.wait(1_000);
    assert!(at(&rig, "press Save").is_some(), "{:?}", rig.log());
    Ok(())
}

#[test]
fn a_plan_after_a_refused_one_takes_the_owed_end_with_it() -> Result<()> {
    let mut rig = refused()?;
    rig.said(plan(press_save()));
    rig.wait(2_000);
    assert!(at(&rig, "settle c1 Done").is_some(), "{:?}", rig.log());
    rig.said(Said::Ended);
    assert_eq!(
        count(&rig, GO_ON),
        1,
        "the end closes the request: {:?}",
        rig.log()
    );
    assert!(!finished(&rig), "{:?}", rig.kinds());
    Ok(())
}

#[test]
fn a_busy_answer_while_a_plan_runs_owes_no_turn_end() -> Result<()> {
    let mut rig = Rig::thinking(desk()?, rules()?);
    heard(&mut rig, "keep this", press_save())?;
    rig.said(Said::Plan {
        call: CallId::new("c2".to_owned()),
        steps: press_save(),
    });
    assert!(
        at(&rig, "settle c2 Failed { at: 0, why: Busy(").is_some(),
        "{:?}",
        rig.log()
    );
    rig.said(Said::Ended);
    rig.wait(2_000);
    assert!(at(&rig, "settle c1 Done").is_some(), "{:?}", rig.log());
    rig.said(Said::Ended);
    assert_eq!(
        count(&rig, GO_ON),
        1,
        "the end closes the request: {:?}",
        rig.log()
    );
    assert!(!finished(&rig), "{:?}", rig.kinds());
    Ok(())
}

#[test]
fn a_plan_held_while_a_step_is_paused_is_answered_when_the_run_goes_on() -> Result<()> {
    let world = World {
        seen: Some(Seen {
            elements: vec![element(1, Role::Link, "Load")],
            whole: true,
            lists: Vec::new(),
        }),
        ..desk()?
    };
    let mut rig = Rig::thinking(world, rules()?);
    rig.said(Said::Ready);
    rig.typed("press Save")?;
    rig.take_over();
    assert!(
        rig.kinds().contains(&"Paused".to_owned()),
        "{:?}",
        rig.kinds()
    );
    rig.said(plan(press_save()));
    assert_eq!(at(&rig, "settle c1"), None, "{:?}", rig.log());
    let run = crate::run_id(&rig)?;
    rig.command(RunCommand::Resume { run });
    rig.wait(3_000);
    assert!(
        at(&rig, "settle c1 Failed { at: 0, why: Busy(").is_some(),
        "{:?}",
        rig.log()
    );
    assert_eq!(at(&rig, "press"), None, "{:?}", rig.log());
    Ok(())
}

#[test]
fn an_unreadable_call_while_a_plan_runs_keeps_the_run_and_the_plan_going() -> Result<()> {
    let mut rig = Rig::thinking(desk()?, rules()?);
    heard(&mut rig, "keep this", press_save())?;
    rig.said(Said::Failed(ModelError::Malformed));
    assert!(!finished(&rig), "{:?}", rig.kinds());
    rig.wait(2_000);
    assert!(at(&rig, "settle c1 Done").is_some(), "{:?}", rig.log());
    assert!(!finished(&rig), "{:?}", rig.kinds());
    Ok(())
}

#[test]
fn a_known_command_with_a_model_ready_ends_when_it_is_done() -> Result<()> {
    let mut rig = Rig::thinking(desk()?, rules()?);
    rig.said(Said::Ready);
    rig.typed("open atlas")?;
    rig.wait(3_000);
    assert!(ending(&rig).contains("Seen"), "{}", ending(&rig));
    Ok(())
}

fn finished(rig: &Rig) -> bool {
    rig.kinds().iter().any(|kind| kind == "Finished")
}

#[test]
fn a_question_after_a_refused_plan_sends_its_choice_once_the_end_its_reply_owes_is_waited_out()
-> Result<()> {
    let mut rig = refused()?;
    rig.said(Said::Ask {
        question: text("Which profile?"),
        choices: vec![text("Work"), text("Home")],
    });
    rig.said(Said::Replied);
    rig.said(Said::Ended);
    answer_last(&mut rig, 1)?;
    rig.wait(1_000);
    assert!(at(&rig, "model words Home").is_none(), "{:?}", rig.log());
    rig.wait(5_500);
    assert!(at(&rig, "model words Home").is_some(), "{:?}", rig.log());
    Ok(())
}

#[test]
fn an_answer_begun_in_the_grace_keeps_the_request_open_until_its_own_turn_end() -> Result<()> {
    let mut rig = refused()?;
    rig.said(Said::Ended);
    rig.wait(5_000);
    rig.said(Said::Answering);
    rig.wait(3_000);
    assert!(!finished(&rig), "{:?}", rig.kinds());
    rig.wait(9_000);
    assert!(!finished(&rig), "{:?}", rig.kinds());
    rig.said(Said::Ended);
    assert!(ending(&rig).contains("nothing to do"), "{}", ending(&rig));
    Ok(())
}

#[test]
fn an_answer_begun_before_the_turn_end_a_refused_call_owes_never_stands_for_it() -> Result<()> {
    let mut rig = refused()?;
    rig.said(Said::Answering);
    rig.said(Said::Ended);
    assert!(!finished(&rig), "{:?}", rig.kinds());
    Ok(())
}

#[test]
fn a_field_below_many_rows_is_listed_first_and_a_window_cut_short_lists_no_menu_command()
-> Result<()> {
    let mut elements: Vec<Element> = (1..=300_u32)
        .map(|item| {
            let label = format!("Chat {item} {}", "w".repeat(30));
            in_list(element(u64::from(item), Role::Row, &label), 1, item)
        })
        .collect();
    elements.push(element(999, Role::TextField, "Message"));
    let world = World {
        menus: many_menus()?,
        seen: Some(Seen {
            elements,
            whole: true,
            lists: Vec::new(),
        }),
        ..desk()?
    };
    let mut rig = Rig::thinking(world, rules()?);
    rig.typed("write hello")?;
    rig.said(Said::Ready);
    let list = listed(&rig);
    assert!(list.contains(": 1 Message, 2 Chat 1 "), "{list}");
    assert!(!list.contains(" > "), "the window took the room: {list}");
    assert!(list.ends_with(" [part]"), "{list}");
    let cut = rig
        .log()
        .into_iter()
        .find(|line| line.starts_with("model cut"))
        .unwrap_or_default();
    assert!(!cut.starts_with("model cut window 0 "), "{cut}");
    Ok(())
}
