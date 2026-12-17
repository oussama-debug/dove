//! Calls written from the function declarations, not recorded from the provider.

use dove_agent::ports::{
    Effect, Entry, Place, Scroll, Shortcut, Step, Target, Text, Thousandths, Toward,
};
use dove_models::gemini::{Answer, Call, Refusal, declarations, parse};
use serde_json::{Value, json};

fn call(name: &str, args: Value) -> Call {
    Call {
        id: format!("made-up-{name}"),
        name: name.to_owned(),
        args,
    }
}

fn text(words: &str) -> Text {
    Text::new(words.to_owned())
}

fn thousandths(value: u16) -> Thousandths {
    Thousandths::new(value).unwrap_or_else(|| panic!("{value} is past 1000"))
}

fn act(steps: &Value) -> Call {
    call("act", json!({ "steps": steps }))
}

#[test]
fn every_step_and_every_kind_of_target_parses_in_order() {
    let calls = [act(&json!([
        { "kind": "open_app", "name": "Jotter" },
        { "kind": "press", "label": "New Note", "effect": "plain" },
        { "kind": "type", "focused": true, "words": "buy milk" },
        { "kind": "press_return", "element": 4.0, "effect": "send" },
        { "kind": "point", "place": { "picture": 2, "x": 500, "y": 1000, "what": "the chart" } },
        { "kind": "shortcut", "name": "new_tab" },
        { "kind": "scroll", "direction": "bottom" },
        { "kind": "search_web", "words": "weather" },
    ]))];
    let place = Place {
        picture: 2,
        x: thousandths(500),
        y: thousandths(1000),
        what: text("the chart"),
    };
    assert_eq!(
        parse(&calls),
        Ok(Answer::Plan(vec![
            Step::OpenApp {
                name: text("Jotter")
            },
            Step::Press {
                target: Target::Named(text("New Note")),
                effect: Effect::Plain
            },
            Step::Type {
                target: Entry::Focused,
                words: text("buy milk")
            },
            Step::Return {
                target: Entry::Target(Target::Element(4)),
                effect: Effect::Send
            },
            Step::Point {
                target: Target::At(place)
            },
            Step::Shortcut(Shortcut::NewTab),
            Step::Scroll(Scroll::Bottom),
            Step::SearchWeb {
                words: text("weather")
            },
        ]))
    );
}

#[test]
fn a_label_with_a_list_is_sought_in_that_list_down_unless_told_up() {
    let calls = [act(&json!([
        { "kind": "press", "label": "Garden club", "list": 2, "effect": "plain" },
        { "kind": "type", "label": "Priya Raman", "list": 1.0, "toward": "up", "words": "hi" },
    ]))];
    assert_eq!(
        parse(&calls),
        Ok(Answer::Plan(vec![
            Step::Press {
                target: Target::Sought {
                    list: 2,
                    label: text("Garden club"),
                    toward: Toward::Down,
                },
                effect: Effect::Plain
            },
            Step::Type {
                target: Entry::Target(Target::Sought {
                    list: 1,
                    label: text("Priya Raman"),
                    toward: Toward::Up,
                }),
                words: text("hi")
            },
        ]))
    );
}

#[test]
fn a_step_that_does_not_fit_exactly_refuses_the_whole_call() {
    let refused = [
        json!({ "kind": "press", "focused": true, "effect": "plain" }),
        json!({ "kind": "point", "focused": true }),
        json!({ "kind": "press", "element": 1, "list": 1, "effect": "plain" }),
        json!({ "kind": "press", "element": 1, "label": "OK", "list": 1, "effect": "plain" }),
        json!({ "kind": "press", "list": 1, "effect": "plain" }),
        json!({ "kind": "press", "label": "OK", "toward": "down", "effect": "plain" }),
        json!({ "kind": "press", "label": "OK", "list": 1, "toward": "left", "effect": "plain" }),
        json!({ "kind": "type", "focused": true, "list": 1, "words": "hi" }),
        json!({ "kind": "press", "effect": "plain" }),
        json!({ "kind": "press", "element": 1, "effect": "format" }),
        json!({ "kind": "press", "element": 1.5, "effect": "plain" }),
        json!({ "kind": "press", "element": -1, "effect": "plain" }),
        json!({ "kind": "press", "element": 1, "effect": "plain", "why": "because" }),
        json!({ "kind": "press", "element": 1, "effect": "plain", "words": "hi" }),
        json!({ "kind": "type", "focused": true, "element": 1, "words": "hi" }),
        json!({ "kind": "type", "focused": false, "words": "hi" }),
        json!({ "kind": "type", "focused": true, "words": "  " }),
        json!({ "kind": "point", "place": { "picture": 1, "x": 1001, "y": 0, "what": "x" } }),
        json!({ "kind": "shortcut", "name": "quit" }),
        json!({ "kind": "delete_everything" }),
        json!({ "element": 1, "effect": "plain" }),
    ];
    for step in refused {
        let shown = step.to_string();
        let steps = json!([{ "kind": "scroll", "direction": "up" }, step]);
        assert!(parse(&[act(&steps)]).is_err(), "{shown}");
    }
    assert_eq!(parse(&[act(&json!([]))]), Err(Refusal::Empty));
    assert_eq!(
        parse(&[call("press", json!({ "element": 1, "effect": "plain" }))]),
        Err(Refusal::Name),
        "a step is no function of its own"
    );
    let steps = json!({ "steps": [{ "kind": "scroll", "direction": "up" }] });
    assert_eq!(
        parse(&[call("scroll", steps)]),
        Err(Refusal::Name),
        "steps come only through act"
    );
}

#[test]
fn a_step_that_says_one_thing_two_ways_is_taken_as_that_thing() {
    let calls = [act(&json!([
        { "kind": "press", "element": 3, "label": "Inbox", "effect": "plain" },
        { "kind": "press", "element": 4, "label": " ", "effect": "plain" },
        { "kind": "press", "element": null, "label": "Archive", "place": null, "effect": "plain" },
        { "kind": "type", "focused": false, "element": 2, "words": "hi" },
        { "kind": "press_return", "focused": false, "label": "Search", "effect": "plain" },
    ]))];
    assert_eq!(
        parse(&calls),
        Ok(Answer::Plan(vec![
            Step::Press {
                target: Target::Checked {
                    number: 3,
                    label: text("Inbox")
                },
                effect: Effect::Plain
            },
            Step::Press {
                target: Target::Element(4),
                effect: Effect::Plain
            },
            Step::Press {
                target: Target::Named(text("Archive")),
                effect: Effect::Plain
            },
            Step::Type {
                target: Entry::Target(Target::Element(2)),
                words: text("hi")
            },
            Step::Return {
                target: Entry::Target(Target::Named(text("Search"))),
                effect: Effect::Plain
            },
        ]))
    );
}

#[test]
fn a_refused_step_names_its_field_and_why() {
    let place = json!({ "picture": 1, "x": 1, "y": 1, "what": "x" });
    let cases = [
        (json!({ "kind": "press", "element": 1 }), "shape", "effect"),
        (
            json!({ "kind": "press", "element": 1, "effect": "plain", "why": "x" }),
            "shape",
            "why",
        ),
        (
            json!({ "kind": "press", "element": 1, "place": place, "effect": "plain" }),
            "aim",
            "place",
        ),
        (
            json!({ "kind": "press", "effect": "plain" }),
            "aim",
            "element",
        ),
        (
            json!({ "kind": "type", "focused": true, "element": 1, "words": "hi" }),
            "entry",
            "focused",
        ),
        (
            json!({ "kind": "type", "focused": false, "words": "hi" }),
            "entry",
            "focused",
        ),
        (
            json!({ "kind": "type", "focused": true, "words": " " }),
            "blank",
            "words",
        ),
        (
            json!({ "kind": "press", "label": " ", "effect": "plain" }),
            "blank",
            "label",
        ),
    ];
    for (step, kind, field) in cases {
        let shown = step.to_string();
        let refused = parse(&[act(&json!([step]))]).err();
        assert_eq!(refused.as_ref().map(Refusal::kind), Some(kind), "{shown}");
        let words = refused.map(|refused| refused.words()).unwrap_or_default();
        assert!(words.contains(field), "{shown}: {words}");
    }
}

#[test]
fn a_question_or_an_end_stands_alone() {
    assert_eq!(
        parse(&[call(
            "ask",
            json!({ "question": "Which note?", "choices": ["First", "Last"] })
        )]),
        Ok(Answer::Ask {
            question: text("Which note?"),
            choices: vec![text("First"), text("Last")]
        })
    );
    assert_eq!(
        parse(&[call("done", json!({ "summary": "Made the note." }))]),
        Ok(Answer::Done {
            summary: text("Made the note.")
        })
    );
    let mixed = [
        call("ask", json!({ "question": "Sure?" })),
        act(&json!([{ "kind": "press", "element": 1, "effect": "pay" }])),
    ];
    assert_eq!(parse(&mixed), Err(Refusal::Name));
    assert_eq!(parse(&[]), Err(Refusal::Name));
}

#[test]
fn the_model_is_given_one_act_function_whose_steps_name_their_kind() {
    let declared = declarations();
    let names: Vec<&str> = declared
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|f| f["name"].as_str())
        .collect();
    assert_eq!(names, vec!["act", "ask", "done"]);
    let kinds = declared
        .pointer("/0/parameters/properties/steps/items/anyOf")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let focused: Vec<&str> = kinds
        .iter()
        .filter(|kind| kind.pointer("/properties/focused").is_some())
        .filter_map(|kind| kind.pointer("/properties/kind/enum/0")?.as_str())
        .collect();
    assert_eq!(
        focused,
        vec!["type", "press_return"],
        "only typing and Return may name the focused field"
    );
    assert_eq!(kinds.len(), 8);
    assert!(kinds.iter().all(|kind| kind["required"][0] == "kind"));
}
