use std::collections::VecDeque;

use anyhow::Result;
use dove_agent::ports::{
    CallId, Effect, Element, InList, ListName, Said, Seen, Step, Target, Text, Toward,
};
use dove_contract::app::FreeChoice;
use dove_contract::run::{Role, RunEvent};
use dove_contract::value::Rect;

use crate::fake::{Rig, World, app, element, rules};

/// One page of a list: a row for each label, one under the other, always in the same places.
fn page(first: u64, labels: &[&str]) -> Vec<Element> {
    labels
        .iter()
        .zip(0_u32..)
        .map(|(label, at)| Element {
            target: dove_contract::run::Target {
                bounds: Rect {
                    x_pt: 0,
                    y_pt: 100 + 30 * i32::try_from(at).unwrap_or(0),
                    width_pt: 200,
                    height_pt: 30,
                },
                ..element(first + u64::from(at), Role::Row, label).target
            },
            place: Some(InList {
                list: 1,
                item: at + 1,
            }),
            ..element(first + u64::from(at), Role::Row, label)
        })
        .collect()
}

/// A chat app in front showing the first page of its list, with `pages` below it.
fn chats(pages: Vec<Vec<Element>>) -> Result<World> {
    let front = app("com.example.chats", "Chats")?;
    Ok(World {
        installed: vec![front.clone()],
        front: Some(front),
        seen: Some(Seen {
            elements: page(1, &["Book club", "Running", "Family", "Work"]),
            whole: true,
            lists: Vec::new(),
        }),
        pages: pages.into(),
        changes: true,
        ..World::default()
    })
}

fn sought(label: &str) -> Vec<Step> {
    vec![Step::Press {
        target: Target::Sought {
            list: 1,
            label: Text::new(label.to_owned()),
            toward: Toward::Down,
        },
        effect: Effect::Plain,
    }]
}

fn asked(rig: &mut Rig, steps: Vec<Step>) -> Result<()> {
    rig.typed("open the garden club chat")?;
    rig.said(Said::Ready);
    rig.said(Said::Plan {
        call: CallId::new("c1".to_owned()),
        steps,
    });
    rig.wait(15_000);
    Ok(())
}

fn count(rig: &Rig, start: &str) -> usize {
    rig.log()
        .iter()
        .filter(|line| line.starts_with(start))
        .count()
}

#[test]
fn a_label_three_pages_down_is_scrolled_to_and_pressed() -> Result<()> {
    let pages = vec![
        page(10, &["Garage", "Gym", "Golf", "Guitar"]),
        page(20, &["Hiking", "History", "Holiday", "House"]),
        page(30, &["Games", "Garden club", "Gifts", "Group"]),
    ];
    let mut rig = Rig::thinking(chats(pages)?, rules()?);
    asked(&mut rig, sought("Garden club"))?;
    assert_eq!(count(&rig, "wheel"), 3, "{:?}", rig.log());
    assert!(
        rig.log().iter().any(|line| line == "wheel Family Down 108"),
        "a page is nine tenths of the list shown, over its middle row: {:?}",
        rig.log()
    );
    assert_eq!(count(&rig, "press Garden club"), 1, "{:?}", rig.log());
    assert_eq!(count(&rig, "press"), 1, "{:?}", rig.log());
    Ok(())
}

/// A sidebar the reader numbers as a list only because it scrolls: links, not rows, beside a main
/// area that is in no list.
fn sidebar(first: u64, labels: &[&str]) -> Vec<Element> {
    let mut shown: Vec<Element> = page(first, labels)
        .into_iter()
        .map(|row| Element {
            target: dove_contract::run::Target {
                role: Role::Link,
                ..row.target
            },
            ..row
        })
        .collect();
    shown.push(element(900, Role::Button, "Compose"));
    shown
}

#[test]
fn a_link_three_pages_down_a_scrolling_sidebar_is_found_and_pressed() -> Result<()> {
    let mut world = chats(vec![
        sidebar(10, &["Drafts", "Sent", "Spam", "Trash"]),
        sidebar(20, &["Archive", "Priya Raman", "Ideas", "Later"]),
        sidebar(30, &["Travel", "Receipts", "Garden club", "Bills"]),
    ])?;
    world.seen = Some(Seen {
        elements: sidebar(1, &["Inbox", "Starred", "Snoozed", "Important"]),
        whole: true,
        lists: Vec::new(),
    });
    let mut rig = Rig::thinking(world, rules()?);
    asked(&mut rig, sought("Garden club"))?;
    assert_eq!(count(&rig, "wheel"), 3, "{:?}", rig.log());
    assert_eq!(count(&rig, "press Garden club"), 1, "{:?}", rig.log());
    assert_eq!(count(&rig, "press"), 1, "{:?}", rig.log());
    Ok(())
}

#[test]
fn a_label_in_view_is_pressed_with_no_scroll() -> Result<()> {
    let mut rig = Rig::thinking(chats(vec![page(10, &["Garage"])])?, rules()?);
    asked(&mut rig, sought("Family"))?;
    assert_eq!(count(&rig, "wheel"), 0, "{:?}", rig.log());
    assert_eq!(count(&rig, "press Family"), 1, "{:?}", rig.log());
    Ok(())
}

#[test]
fn a_label_that_never_shows_is_looked_for_to_the_end_of_a_long_list() -> Result<()> {
    let pages = (0..20_u64)
        .map(|at| {
            let labels: Vec<String> = (0..4).map(|row| format!("Chat {at} {row}")).collect();
            let labels: Vec<&str> = labels.iter().map(String::as_str).collect();
            page(100 + at * 10, &labels)
        })
        .collect();
    let mut rig = Rig::thinking(chats(pages)?, rules()?);
    asked(&mut rig, sought("Garden club"))?;
    rig.wait(30_000);
    assert_eq!(
        count(&rig, "wheel"),
        21,
        "every page, then the end: {:?}",
        rig.log()
    );
    assert_eq!(count(&rig, "press"), 0, "{:?}", rig.log());
    assert_eq!(
        count(
            &rig,
            "settle c1 Failed { at: 0, why: NoSuchElement } with screen"
        ),
        1,
        "{:?}",
        rig.log()
    );
    assert!(!finished(&rig), "the model goes on: {:?}", rig.kinds());
    Ok(())
}

fn finished(rig: &Rig) -> bool {
    rig.kinds().iter().any(|kind| kind == "Finished")
}

#[test]
fn the_end_of_the_list_ends_not_found_at_once() -> Result<()> {
    let mut rig = Rig::thinking(chats(vec![page(10, &["Garage", "Gym"])])?, rules()?);
    asked(&mut rig, sought("Garden club"))?;
    assert_eq!(count(&rig, "wheel"), 2, "{:?}", rig.log());
    assert_eq!(count(&rig, "press"), 0, "{:?}", rig.log());
    assert_eq!(
        count(&rig, "settle c1 Failed { at: 0, why: NoSuchElement }"),
        1,
        "{:?}",
        rig.log()
    );
    Ok(())
}

#[test]
fn two_rows_with_the_label_go_back_to_the_model_each_time_and_its_number_is_pressed() -> Result<()>
{
    let pages = vec![page(10, &["Garden club", "Gym", "Garden club", "Guitar"])];
    let mut rig = Rig::thinking(chats(pages)?, rules()?);
    asked(&mut rig, sought("Garden club"))?;
    assert_eq!(count(&rig, "wheel"), 1, "{:?}", rig.log());
    assert_eq!(
        count(&rig, "settle c1 Failed { at: 0, why: Unclear } with screen"),
        1,
        "{:?}",
        rig.log()
    );
    rig.said(Said::Plan {
        call: CallId::new("c2".to_owned()),
        steps: sought("Garden club"),
    });
    rig.wait(15_000);
    assert_eq!(
        count(&rig, "settle c2 Failed { at: 0, why: Unclear } with screen"),
        1,
        "the same label again is told again: {:?}",
        rig.log()
    );
    rig.said(Said::Plan {
        call: CallId::new("c3".to_owned()),
        steps: vec![Step::Press {
            target: Target::Element(3),
            effect: Effect::Plain,
        }],
    });
    rig.wait(2_000);
    let asked = rig
        .events()
        .iter()
        .any(|event| matches!(event, RunEvent::QuestionAsked { .. }));
    assert!(!asked, "the person is never asked: {:?}", rig.kinds());
    assert_eq!(count(&rig, "press Garden club"), 1, "{:?}", rig.log());
    Ok(())
}

#[test]
fn a_list_that_moves_late_is_waited_for_before_it_counts_as_ended() -> Result<()> {
    let pages = vec![page(10, &["Games", "Garden club", "Gifts", "Group"])];
    let mut world = chats(pages)?;
    world.turn_ms = 400;
    let mut rig = Rig::thinking(world, rules()?);
    asked(&mut rig, sought("Garden club"))?;
    assert_eq!(count(&rig, "wheel"), 1, "{:?}", rig.log());
    assert_eq!(count(&rig, "press Garden club"), 1, "{:?}", rig.log());
    Ok(())
}

#[test]
fn a_label_seen_while_its_list_glides_is_pressed_only_once_the_list_rests() -> Result<()> {
    let mut world = chats(vec![page(30, &["Games", "Garden club", "Gifts", "Group"])])?;
    world.glide = VecDeque::from([
        page(40, &["Gym", "Golf", "Guitar", "Garden club"]),
        page(50, &["Golf", "Guitar", "Garden club", "Games"]),
    ]);
    let mut rig = Rig::thinking(world, rules()?);
    asked(&mut rig, sought("Garden club"))?;
    assert_eq!(count(&rig, "gliding"), 0, "{:?}", rig.log());
    assert_eq!(count(&rig, "press Garden club"), 1, "{:?}", rig.log());
    Ok(())
}

#[test]
fn a_list_is_never_turned_when_scrolling_is_turned_off() -> Result<()> {
    let mut off = rules()?;
    off.acts.read_and_scroll = FreeChoice::Never;
    let pages = vec![page(10, &["Games", "Garden club", "Gifts", "Group"])];
    let mut rig = Rig::thinking(chats(pages)?, off);
    asked(&mut rig, sought("Garden club"))?;
    assert_eq!(count(&rig, "wheel"), 0, "{:?}", rig.log());
    assert_eq!(count(&rig, "press"), 0, "{:?}", rig.log());
    Ok(())
}

#[test]
fn a_list_that_never_rests_is_never_pressed_and_the_looking_goes_on() -> Result<()> {
    let mut world = chats(vec![page(30, &["Games", "Garden club", "Gifts", "Group"])])?;
    world.glide = (0..400_u64)
        .map(|frame| {
            let labels = if frame % 2 == 0 {
                ["Garden club", "Gym", "Golf", "Guitar"]
            } else {
                ["Gym", "Garden club", "Golf", "Guitar"]
            };
            page(1_000 + frame * 10, &labels)
        })
        .collect();
    let mut rig = Rig::thinking(world, rules()?);
    asked(&mut rig, sought("Garden club"))?;
    assert_eq!(count(&rig, "gliding"), 0, "{:?}", rig.log());
    assert_eq!(count(&rig, "press"), 0, "{:?}", rig.log());
    assert_eq!(count(&rig, "settle c1"), 0, "{:?}", rig.log());
    assert!(!finished(&rig), "{:?}", rig.kinds());
    Ok(())
}

/// The list's first page with `extra` among its rows, at `at` in reading order.
fn with(extra: Element, at: usize) -> Seen {
    let mut elements = page(1, &["Book club", "Running", "Family", "Work"]);
    elements.insert(at, extra);
    Seen {
        elements,
        whole: true,
        lists: Vec::new(),
    }
}

fn at_bounds(element: Element, bounds: Rect) -> Element {
    Element {
        target: dove_contract::run::Target {
            bounds,
            ..element.target
        },
        ..element
    }
}

#[test]
fn a_sought_label_outside_its_list_or_in_a_menu_is_never_pressed_and_the_row_is() -> Result<()> {
    let toolbar = element(900, Role::Button, "Garden club");
    let mut next = page(10, &["Games", "Garden club", "Gifts", "Group"]);
    next.push(toolbar.clone());
    let mut world = chats(vec![next])?;
    world.seen = Some(with(toolbar, 4));
    world.menus = vec![element(950, Role::MenuItem, "Garden club")];
    let mut rig = Rig::thinking(world, rules()?);
    asked(&mut rig, sought("Garden club"))?;
    assert_eq!(count(&rig, "wheel"), 1, "{:?}", rig.log());
    assert_eq!(count(&rig, "press"), 1, "{:?}", rig.log());
    let log = rig.log();
    let wheel = log.iter().position(|line| line.starts_with("wheel"));
    let press = log.iter().position(|line| line == "press Garden club");
    assert!(
        wheel < press,
        "the row shown by the turn is pressed: {log:?}"
    );
    Ok(())
}

#[test]
fn a_list_is_turned_over_its_own_middle_row_not_a_button_floating_on_it() -> Result<()> {
    let floating = at_bounds(
        element(900, Role::Button, "New chat"),
        Rect {
            x_pt: 150,
            y_pt: 140,
            width_pt: 40,
            height_pt: 20,
        },
    );
    let mut world = chats(vec![page(10, &["Games", "Garden club", "Gifts", "Group"])])?;
    world.seen = Some(with(floating, 2));
    let mut rig = Rig::thinking(world, rules()?);
    asked(&mut rig, sought("Garden club"))?;
    let first = rig.log().into_iter().find(|line| line.starts_with("wheel"));
    assert_eq!(
        first.as_deref(),
        Some("wheel Family Down 108"),
        "{:?}",
        rig.log()
    );
    Ok(())
}

#[test]
fn a_list_that_is_not_the_one_the_model_saw_is_never_turned_and_the_model_gets_the_new_screen()
-> Result<()> {
    let pages = vec![page(10, &["Games", "Garden club", "Gifts", "Group"])];
    let mut rig = Rig::thinking(chats(pages)?, rules()?);
    rig.typed("open the garden club chat")?;
    rig.said(Said::Ready);
    rig.world().seen = Some(Seen {
        elements: page(1, &["Inbox", "Sent", "Drafts", "Trash"]),
        whole: true,
        lists: Vec::new(),
    });
    rig.said(Said::Plan {
        call: CallId::new("c1".to_owned()),
        steps: sought("Garden club"),
    });
    rig.wait(15_000);
    assert_eq!(count(&rig, "wheel"), 0, "{:?}", rig.log());
    assert_eq!(count(&rig, "press"), 0, "{:?}", rig.log());
    assert_eq!(
        count(&rig, "settle c1 Failed { at: 0, why: Changed } with screen"),
        1,
        "{:?}",
        rig.log()
    );
    Ok(())
}

/// The chats' first page, from a window too long to read whole.
fn cut() -> Result<World> {
    let mut world = chats(Vec::new())?;
    world.seen = Some(Seen {
        elements: page(1, &["Book club", "Running", "Family", "Work"]),
        whole: false,
        lists: Vec::new(),
    });
    Ok(world)
}

#[test]
fn one_match_in_its_list_is_pressed_in_a_window_not_read_whole() -> Result<()> {
    let mut rig = Rig::thinking(cut()?, rules()?);
    asked(&mut rig, sought("Family"))?;
    assert_eq!(count(&rig, "press Family"), 1, "{:?}", rig.log());
    Ok(())
}

#[test]
fn one_match_by_label_alone_in_a_window_not_read_whole_tells_the_model_to_name_its_list()
-> Result<()> {
    let mut rig = Rig::thinking(cut()?, rules()?);
    let named = vec![Step::Press {
        target: Target::Named(Text::new("Family".to_owned())),
        effect: Effect::Plain,
    }];
    asked(&mut rig, named)?;
    assert_eq!(count(&rig, "press"), 0, "{:?}", rig.log());
    assert_eq!(
        count(
            &rig,
            "settle c1 Failed { at: 0, why: Unlisted } with screen"
        ),
        1,
        "{:?}",
        rig.log()
    );
    Ok(())
}

#[test]
fn each_page_and_each_look_for_rest_is_traced_by_count_and_kind_only() -> Result<()> {
    let pages = vec![
        page(10, &["Garage", "Gym", "Golf", "Guitar"]),
        page(20, &["Games", "Garden club", "Gifts", "Group"]),
    ];
    let mut rig = Rig::thinking(chats(pages)?, rules()?);
    asked(&mut rig, sought("Garden club"))?;
    let traced: Vec<String> = rig
        .log()
        .into_iter()
        .filter(|line| line.starts_with("trace"))
        .collect();
    assert_eq!(
        traced,
        [
            "trace find page=1",
            "trace find rested=no",
            "trace find rested=yes",
            "trace find page=2",
            "trace find rested=no",
            "trace find rested=yes",
        ],
        "{:?}",
        rig.log()
    );
    Ok(())
}

#[test]
fn a_named_list_is_known_by_its_name_and_turned() -> Result<()> {
    let mut world = chats(vec![page(10, &["Games", "Garden club", "Gifts", "Group"])])?;
    world.seen = Some(Seen {
        elements: page(1, &["Book club", "Running", "Family", "Work"]),
        whole: true,
        lists: vec![ListName {
            list: 1,
            name: Text::new("Chats".to_owned()),
        }],
    });
    let mut rig = Rig::thinking(world, rules()?);
    asked(&mut rig, sought("Garden club"))?;
    assert_eq!(count(&rig, "press Garden club"), 1, "{:?}", rig.log());
    Ok(())
}
