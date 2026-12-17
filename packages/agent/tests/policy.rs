use std::collections::BTreeMap;

use anyhow::Result;
use dove_agent::policy::{
    Chooser, Decision, Refusal, Risk, after_secret, app, press, press_return, said_shortcut,
    scroll, type_into,
};
use dove_agent::ports::{Effect, ElementKind};
use dove_contract::app::{Acts, AskWord, AskWords, FreeChoice, Rules};
use dove_contract::run::{Consequence, Role};
use dove_contract::value::{App, ShortText};

/// Ask words as the settings list them.
fn asks(lists: &[(&str, &[(&str, Consequence)])]) -> Result<AskWords> {
    let lists = lists
        .iter()
        .map(|(language, words)| {
            let words = words
                .iter()
                .map(|(words, risk)| {
                    Ok(AskWord {
                        words: ShortText::try_from((*words).to_owned())?,
                        risk: *risk,
                    })
                })
                .collect::<Result<Vec<_>>>()?;
            Ok((ShortText::try_from((*language).to_owned())?, words))
        })
        .collect::<Result<BTreeMap<_, _>>>()?;
    Ok(AskWords::try_from(lists)?)
}

fn rules() -> Result<Rules> {
    Ok(Rules {
        excluded_apps: Vec::new(),
        newline_apps: Vec::new(),
        private_menus: Vec::new(),
        ask_before_typing: Vec::new(),
        ask_words: asks(&[
            (
                "en",
                &[
                    ("send", Consequence::Send),
                    ("post", Consequence::Send),
                    ("delete", Consequence::Delete),
                    ("trash", Consequence::Delete),
                    ("close", Consequence::Leave),
                    ("sign out", Consequence::Leave),
                ],
            ),
            ("fr", &[("supprimer", Consequence::Delete)]),
        ])?,
        acts: Acts {
            read_and_scroll: FreeChoice::Allow,
            links_tabs_menus: FreeChoice::Allow,
            safe_shortcuts: FreeChoice::Allow,
            send: FreeChoice::Ask,
            delete: FreeChoice::Ask,
            pay: FreeChoice::Ask,
            install_or_terminal: FreeChoice::Ask,
            other_shortcuts: FreeChoice::Ask,
            unreadable_button: FreeChoice::Ask,
        },
    })
}

fn an_app(id: &str, name: &str) -> Result<App> {
    Ok(App {
        id: id.to_owned().try_into()?,
        name: name.to_owned().try_into()?,
    })
}

const GOES: [&str; 6] = [
    "New Note",
    "Show Sidebar",
    "Posts",
    "Sender details",
    "Signal",
    "Closed tabs",
];

#[test]
fn a_risk_word_in_any_listed_language_asks_and_other_labels_are_unchanged() -> Result<()> {
    let rules = rules()?;
    let menu = |label| press(Some(label), Role::MenuItem, Chooser::Person, &rules);
    assert_eq!(menu("Supprimer"), Decision::Ask(Risk::Delete));
    assert_eq!(menu("Delete"), Decision::Ask(Risk::Delete));
    assert_eq!(menu("Inbox"), Decision::Go);
    Ok(())
}

#[test]
fn a_phrase_that_repeats_its_start_matches_where_an_earlier_try_overlaps_it() -> Result<()> {
    let rules = Rules {
        ask_words: asks(&[("en", &[("pay now pay", Consequence::Pay)])])?,
        ..rules()?
    };
    assert_eq!(
        press(
            Some("Xpay now pay now pay"),
            Role::Button,
            Chooser::Person,
            &rules
        ),
        Decision::Ask(Risk::Pay)
    );
    Ok(())
}

#[test]
fn a_label_with_two_risk_words_takes_the_stricter_of_their_decisions() -> Result<()> {
    let mut rules = rules()?;
    rules.acts.delete = FreeChoice::Never;
    for label in ["Send and delete", "Delete and send"] {
        assert_eq!(
            press(Some(label), Role::MenuItem, Chooser::Person, &rules),
            Decision::Refuse(Refusal::TurnedOff),
            "{label}"
        );
    }
    Ok(())
}

#[test]
fn plain_labels_go_and_unreadable_ones_ask() -> Result<()> {
    let rules = rules()?;
    let goes: Vec<Decision> = GOES
        .into_iter()
        .map(|label| press(Some(label), Role::Link, Chooser::Person, &rules))
        .collect();
    assert_eq!(goes, vec![Decision::Go; GOES.len()]);
    let unread = [None, Some(""), Some("…"), Some("  ")]
        .map(|label| press(label, Role::Link, Chooser::Person, &rules));
    assert_eq!(unread, [Decision::Ask(Risk::Unlabeled); 4]);
    Ok(())
}

#[test]
fn settings_can_ask_more_or_refuse() -> Result<()> {
    let mut rules = rules()?;
    rules.acts.send = FreeChoice::Never;
    rules.acts.links_tabs_menus = FreeChoice::Ask;
    rules.acts.unreadable_button = FreeChoice::Never;
    rules.acts.read_and_scroll = FreeChoice::Never;
    assert_eq!(
        press(Some("Send"), Role::Link, Chooser::Person, &rules),
        Decision::Refuse(Refusal::TurnedOff)
    );
    assert_eq!(
        press(Some("Delete"), Role::Link, Chooser::Person, &rules),
        Decision::Ask(Risk::Delete)
    );
    assert_eq!(
        press(Some("New Note"), Role::Link, Chooser::Person, &rules),
        Decision::Ask(Risk::Setting)
    );
    assert_eq!(
        press(None, Role::Link, Chooser::Person, &rules),
        Decision::Refuse(Refusal::TurnedOff)
    );
    assert_eq!(scroll(&rules), Decision::Refuse(Refusal::TurnedOff));
    rules.acts.links_tabs_menus = FreeChoice::Never;
    assert_eq!(
        press(Some("New Note"), Role::Link, Chooser::Person, &rules),
        Decision::Refuse(Refusal::TurnedOff)
    );
    Ok(())
}

#[test]
fn with_every_act_allowed_nothing_asks_but_excluded_apps_stay_untouched() -> Result<()> {
    let mut rules = rules()?;
    rules.acts.send = FreeChoice::Allow;
    rules.acts.delete = FreeChoice::Allow;
    rules.acts.pay = FreeChoice::Allow;
    rules.acts.install_or_terminal = FreeChoice::Allow;
    rules.acts.other_shortcuts = FreeChoice::Allow;
    rules.acts.unreadable_button = FreeChoice::Allow;
    for (label, role) in [
        (Some("Send"), Role::Button),
        (Some("Delete"), Role::Link),
        (Some("Sign out"), Role::Row),
        (Some("Apply"), Role::Button),
        (Some("Remember me"), Role::Checkbox),
        (None, Role::Button),
    ] {
        assert_eq!(
            press(label, role, Chooser::Person, &rules),
            Decision::Go,
            "{label:?}"
        );
    }
    assert_eq!(
        press(
            Some("Next"),
            Role::Button,
            Chooser::Model(Effect::Pay),
            &rules
        ),
        Decision::Go
    );
    assert_eq!(press_return(None, Chooser::Person, &rules), Decision::Go);
    assert_eq!(after_secret(Decision::Go, &rules), Decision::Go);
    let shell = an_app("org.example.shell", "Shell")?;
    assert_eq!(
        type_into(ElementKind::Terminal, "make\n", &shell, &rules),
        Decision::Go
    );
    let vault = an_app("org.example.vault", "Vault")?;
    rules.excluded_apps = vec![an_app("org.example.vault", "Vault")?];
    assert_eq!(app(&vault, &rules), Some(Refusal::NeverTouched));
    Ok(())
}

#[test]
fn a_password_field_is_typed_into_as_a_plain_one_and_terminals_and_line_breaks_ask() -> Result<()> {
    let jotter = an_app("com.example.jotter", "Jotter")?;
    let mut rules = rules()?;
    for field in [ElementKind::Plain, ElementKind::Password] {
        assert_eq!(type_into(field, "buy milk", &jotter, &rules), Decision::Go);
        assert_eq!(
            type_into(field, "one\ntwo", &jotter, &rules),
            Decision::Ask(Risk::LineBreak)
        );
    }
    assert_eq!(
        type_into(ElementKind::Terminal, "ls", &jotter, &rules),
        Decision::Ask(Risk::Terminal)
    );
    rules.newline_apps.push(jotter.clone());
    assert_eq!(
        type_into(ElementKind::Plain, "one\ntwo", &jotter, &rules),
        Decision::Go
    );
    rules.acts.install_or_terminal = FreeChoice::Never;
    assert_eq!(
        type_into(ElementKind::Terminal, "ls", &jotter, &rules),
        Decision::Refuse(Refusal::TurnedOff)
    );
    Ok(())
}

#[test]
fn said_shortcuts_follow_the_safe_shortcut_setting() -> Result<()> {
    let mut rules = rules()?;
    assert_eq!(said_shortcut(&rules), Decision::Go);
    rules.acts.safe_shortcuts = FreeChoice::Ask;
    assert_eq!(said_shortcut(&rules), Decision::Ask(Risk::Setting));
    rules.acts.safe_shortcuts = FreeChoice::Never;
    assert_eq!(said_shortcut(&rules), Decision::Refuse(Refusal::TurnedOff));
    Ok(())
}

#[test]
fn the_persons_excluded_apps_are_never_touched() -> Result<()> {
    let mut rules = rules()?;
    let jotter = an_app("com.example.jotter", "Jotter")?;
    assert_eq!(app(&jotter, &rules), None);
    rules
        .excluded_apps
        .push(an_app("com.example.jotter", "Other name")?);
    assert_eq!(app(&jotter, &rules), Some(Refusal::NeverTouched));
    Ok(())
}

#[test]
fn a_label_the_person_said_goes_when_nothing_in_it_asks() -> Result<()> {
    let rules = rules()?;
    assert_eq!(
        press(Some("New Note"), Role::Link, Chooser::Person, &rules),
        Decision::Go
    );
    assert_eq!(
        press(Some("Send"), Role::Link, Chooser::Person, &rules),
        Decision::Ask(Risk::Send)
    );
    Ok(())
}

#[test]
fn a_model_choice_takes_the_strictest_of_its_label_and_its_claimed_effect() -> Result<()> {
    let rules = rules()?;
    let model = |effect| Chooser::Model(effect);
    assert_eq!(
        press(Some("New Note"), Role::Link, model(Effect::Plain), &rules),
        Decision::Go
    );
    assert_eq!(
        press(Some("Delete"), Role::Link, model(Effect::Plain), &rules),
        Decision::Ask(Risk::Delete)
    );
    assert_eq!(
        press(Some("OK"), Role::Link, model(Effect::Send), &rules),
        Decision::Ask(Risk::Send)
    );
    assert_eq!(
        press(Some("OK"), Role::Link, model(Effect::Pay), &rules),
        Decision::Ask(Risk::Pay)
    );
    assert_eq!(
        press(Some("OK"), Role::Link, model(Effect::Install), &rules),
        Decision::Ask(Risk::Install)
    );
    assert_eq!(
        press(None, Role::Link, model(Effect::Plain), &rules),
        Decision::Ask(Risk::Unlabeled)
    );
    Ok(())
}

#[test]
fn a_model_choice_is_refused_or_asked_as_the_settings_say() -> Result<()> {
    let rules = rules()?;
    let model = |effect| Chooser::Model(effect);
    let never_delete = Rules {
        acts: Acts {
            delete: FreeChoice::Never,
            ..rules.acts
        },
        ..rules.clone()
    };
    assert_eq!(
        press(
            Some("Delete"),
            Role::Link,
            model(Effect::Send),
            &never_delete
        ),
        Decision::Refuse(Refusal::TurnedOff)
    );
    assert_eq!(
        press(
            Some("Send"),
            Role::Link,
            model(Effect::Delete),
            &never_delete
        ),
        Decision::Refuse(Refusal::TurnedOff)
    );
    let ask_links = Rules {
        acts: Acts {
            links_tabs_menus: FreeChoice::Ask,
            ..rules.acts
        },
        ..rules
    };
    assert_eq!(
        press(
            Some("New Note"),
            Role::Link,
            model(Effect::Plain),
            &ask_links
        ),
        Decision::Ask(Risk::Setting)
    );
    Ok(())
}

#[test]
fn a_button_asks_unless_its_first_word_says_it_is_harmless() -> Result<()> {
    let rules = rules()?;
    let button = |label| press(Some(label), Role::Button, Chooser::Person, &rules);
    for harmless in [
        "New Note",
        "Show Sidebar",
        "Search",
        "Go back",
        "Go forward",
        "Zoom In",
        "Help",
    ] {
        assert_eq!(button(harmless), Decision::Go, "{harmless}");
    }
    for unclear in [
        "Place Order",
        "Open Anyway",
        "Open",
        "Go Live",
        "Next",
        "Get",
        "Senden",
        "Cancel",
        "OK",
        "Done",
        "Save",
        "Continue",
        "Yes",
    ] {
        assert_ne!(button(unclear), Decision::Go, "{unclear}");
    }
    assert_eq!(button("Open and Delete"), Decision::Ask(Risk::Delete));
    let other = press(Some("Posts"), Role::Other, Chooser::Person, &rules);
    assert_ne!(other, Decision::Go);
    for role in [Role::Link, Role::Tab, Role::MenuItem] {
        assert_eq!(
            press(Some("Posts"), role, Chooser::Person, &rules),
            Decision::Go
        );
    }
    Ok(())
}

#[test]
fn a_named_row_goes_like_a_link_and_an_unnamed_one_asks() -> Result<()> {
    let rules = rules()?;
    for label in ["Inbox", "Groceries", "Downloads"] {
        assert_eq!(
            press(Some(label), Role::Row, Chooser::Person, &rules),
            Decision::Go,
            "{label}"
        );
    }
    assert_eq!(
        press(None, Role::Row, Chooser::Person, &rules),
        Decision::Ask(Risk::Unlabeled)
    );
    Ok(())
}

#[test]
fn a_risk_word_in_a_row_still_asks_and_a_claimed_effect_only_makes_it_stricter() -> Result<()> {
    let rules = rules()?;
    let model = |effect| Chooser::Model(effect);
    assert_eq!(
        press(Some("Trash"), Role::Row, Chooser::Person, &rules),
        Decision::Ask(Risk::Delete)
    );
    assert_eq!(
        press(Some("Sign Out"), Role::Row, Chooser::Person, &rules),
        Decision::Ask(Risk::Leave)
    );
    assert_eq!(
        press(Some("Inbox"), Role::Row, model(Effect::Plain), &rules),
        Decision::Go
    );
    assert_eq!(
        press(Some("Inbox"), Role::Row, model(Effect::Delete), &rules),
        Decision::Ask(Risk::Delete)
    );
    Ok(())
}

#[test]
fn a_checkbox_goes_as_links_do_and_asks_when_they_ask() -> Result<()> {
    let mut rules = rules()?;
    assert_eq!(
        press(Some("Bluetooth"), Role::Checkbox, Chooser::Person, &rules),
        Decision::Go
    );
    rules.acts.links_tabs_menus = FreeChoice::Ask;
    assert_eq!(
        press(Some("Bluetooth"), Role::Checkbox, Chooser::Person, &rules),
        Decision::Ask(Risk::Setting)
    );
    Ok(())
}
