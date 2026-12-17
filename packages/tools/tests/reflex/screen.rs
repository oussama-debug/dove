use anyhow::Result;
use dove_runtime::board::Care::{self, Careful, Harmless};
use serde_json::json;

use crate::{Reading, element, grasp, reading, reads_as, rect, screen};

fn press(element: u32) -> (Reading, Care) {
    (
        Reading::Call("press".to_owned(), json!({ "element": element })),
        Careful,
    )
}

#[test]
fn press_names_the_one_visible_pressable_element_with_that_label() -> Result<()> {
    let screen = screen(vec![
        element(1, "Send", true, false)?,
        element(2, "إرسال", true, false)?,
        element(3, "Réglages", true, false)?,
    ])?;
    reads_as("press send", &screen, press(1))?;
    reads_as("click on Send.", &screen, press(1))?;
    reads_as("clique sur send", &screen, press(1))?;
    reads_as("appuie sur reglages", &screen, press(3))?;
    reads_as("اضغط على ارسال", &screen, press(2))?;
    reads_as("انقر على إرسال", &screen, press(2))?;
    let titled = crate::screen(vec![
        element(4, "Send", false, false)?,
        element(1, "Send", true, false)?,
    ])?;
    reads_as("press send", &titled, press(1))?;
    assert_eq!(reading("press archive", &screen)?, None);
    Ok(())
}

#[test]
fn a_label_shown_twice_names_nothing_for_sure() -> Result<()> {
    let screen = screen(vec![
        element(1, "Send", true, false)?,
        element(2, "send", true, false)?,
    ])?;
    assert_eq!(reading("press send", &screen)?, None);
    Ok(())
}

#[test]
fn a_label_that_is_also_a_phrase_is_two_readings_and_none_is_taken() -> Result<()> {
    let screen = screen(vec![element(1, "Tab", true, false)?])?;
    assert_eq!(reading("press tab", &screen)?, None);
    Ok(())
}

#[test]
fn text_that_cannot_be_pressed_or_cannot_be_seen_is_not_pressed() -> Result<()> {
    let mut hidden = element(2, "Archive", true, false)?;
    hidden.frame = rect(2000, 2000, 100, 24);
    let mut flat = element(3, "Delete", true, false)?;
    flat.frame = rect(10, 10, 0, 24);
    let screen = screen(vec![element(1, "Heading", false, false)?, hidden, flat])?;
    for words in ["press heading", "press archive", "press delete"] {
        assert_eq!(reading(words, &screen)?, None, "{words}");
    }
    Ok(())
}

#[test]
fn words_naming_a_field_that_hides_what_it_holds_are_never_grasped() -> Result<()> {
    let both = screen(vec![
        element(1, "Password", true, false)?,
        element(2, "Password", false, true)?,
    ])?;
    for words in [
        "press password",
        "open password",
        "click on the password field",
    ] {
        assert_eq!(grasp(words, &both), None, "{words}");
    }
    let shown = screen(vec![element(1, "Password", true, false)?])?;
    reads_as("press password", &shown, press(1))?;
    Ok(())
}

#[test]
fn open_brings_forward_the_app_with_the_name_said() -> Result<()> {
    let screen = screen(Vec::new())?;
    let open = |name: &str| {
        (
            Reading::Call("open".to_owned(), json!({ "app": name })),
            Careful,
        )
    };
    reads_as("open Lighthouse", &screen, open("Lighthouse"))?;
    reads_as("Open Lighthouse.", &screen, open("Lighthouse"))?;
    reads_as("launch Blue Harbor", &screen, open("Blue Harbor"))?;
    reads_as("ouvre Lighthouse", &screen, open("Lighthouse"))?;
    reads_as("افتح Lighthouse", &screen, open("Lighthouse"))?;
    for words in [
        "open",
        "open the report",
        "open my notes",
        "ouvre le rapport",
        "ouvre l'agenda",
        "افتح الملف",
        "open one two three four",
    ] {
        assert_eq!(reading(words, &screen)?, None, "{words}");
    }
    Ok(())
}

#[test]
fn scroll_moves_what_has_the_keyboard_and_only_when_one_thing_has_it() -> Result<()> {
    let mut list = element(4, "Inbox", false, false)?;
    list.focused = true;
    let screen_one = screen(vec![list.clone()])?;
    reads_as(
        "scroll down",
        &screen_one,
        (
            Reading::Call(
                "scroll".to_owned(),
                json!({ "element": 4, "toward": "down", "points": 400 }),
            ),
            Harmless,
        ),
    )?;
    let mut other = element(5, "Search", false, false)?;
    other.focused = true;
    let screen_two = screen(vec![list, other])?;
    assert_eq!(reading("scroll down", &screen_two)?, None);
    Ok(())
}

#[test]
fn an_element_partly_inside_the_focused_window_can_be_pressed() -> Result<()> {
    let mut edge = element(1, "Send", true, false)?;
    edge.frame = rect(880, 690, 100, 24);
    reads_as("press send", &screen(vec![edge])?, press(1))?;
    Ok(())
}

#[test]
fn arabic_spellings_of_the_same_word_match() -> Result<()> {
    let screen = screen(vec![element(1, "رسالة جديدة", true, false)?])?;
    reads_as("اضغط علي رساله جديده", &screen, press(1))?;
    reads_as("اضغـط على رسالة جديدة", &screen, press(1))?;
    Ok(())
}

#[test]
fn a_name_the_open_tool_would_refuse_is_not_grasped() -> Result<()> {
    let long = "x".repeat(90);
    let words = format!("open {long} {long} {long}");
    assert_eq!(reading(&words, &screen(Vec::new())?)?, None);
    Ok(())
}
