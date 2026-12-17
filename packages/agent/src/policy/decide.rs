use dove_contract::app::{FreeChoice, Rules};
use dove_contract::run::Role;
use dove_contract::value::App;

use crate::command::fold;
use crate::policy::words::{harmless, risks_in};
use crate::ports::{Effect, ElementKind};

/// Why an act waits for the person.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Risk {
    Send,
    Delete,
    Pay,
    Install,
    /// Quits, closes or signs out.
    Leave,
    Unlabeled,
    Terminal,
    LineBreak,
    /// Nothing risky, but the person's settings ask first for this kind of act.
    Setting,
    /// A button whose words do not say it is harmless, as "OK" or "Continue": what it does depends on the window.
    Unclear,
    /// A password was typed in this run: anything typed or searched elsewhere is shown first.
    AfterSecret,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// An app the computer never touches, or one the person excluded.
    NeverTouched,
    /// The words hold a password typed earlier in this run, bound for somewhere else.
    Secret,
    /// The person's settings say never for this kind of act.
    TurnedOff,
    /// A card would have to ask without the words it is about: too long to show, or blank.
    Unshown,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Decision {
    Go,
    Ask(Risk),
    Refuse(Refusal),
}

pub fn app(app: &App, rules: &Rules) -> Option<Refusal> {
    rules
        .excluded_apps
        .iter()
        .any(|excluded| excluded.id == app.id)
        .then_some(Refusal::NeverTouched)
}

/// Who picked the element to press. Each chooser states here what a label with no ask word may do,
/// so a new chooser cannot be added without deciding it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Chooser {
    /// The person said this exact label: an ordinary one goes by the settings.
    Person,
    /// A model's plan named it and claims this effect. The model never makes a press safer: the
    /// stricter of the label's own words and the claimed effect wins, and an ordinary label with a
    /// plain claim goes by the settings, as for the person.
    Model(Effect),
}

/// For pressing an element with this label and role, or choosing a menu item. A button, or an element
/// whose role is unknown, goes unasked only when its first word says it is harmless. Every role asks
/// when the label is missing or holds a risk word.
pub fn press(label: Option<&str>, role: Role, chooser: Chooser, rules: &Rules) -> Decision {
    let folded = label.map(fold).unwrap_or_default();
    let own = if folded.is_empty() {
        held(Risk::Unlabeled, rules)
    } else if let Some(strictest) = risks_in(&folded, rules)
        .map(|risk| held(risk, rules))
        .reduce(stricter)
    {
        strictest
    } else {
        match role {
            // Picking a row shows it. A risk word in its label already asked above: the label may be
            // someone's content, but a row can also be an action of the app itself, such as signing out.
            Role::Link | Role::MenuItem | Role::Tab | Role::TextField | Role::Row => {
                free(rules.acts.links_tabs_menus)
            }
            // A checkbox changes a setting, whatever its label says.
            Role::Checkbox => held(Risk::Setting, rules),
            Role::Button | Role::Other if harmless(&folded) => free(rules.acts.links_tabs_menus),
            Role::Button | Role::Other => held(Risk::Unclear, rules),
        }
    };
    claimed(own, chooser, rules)
}

/// Return sends what a field holds, unless the field only searches. What the model says it does can
/// only make it stricter.
pub fn press_return(field: Option<ElementKind>, chooser: Chooser, rules: &Rules) -> Decision {
    let own = match field {
        Some(ElementKind::Search) => Decision::Go,
        Some(ElementKind::Plain | ElementKind::Password | ElementKind::Terminal) | None => {
            held(Risk::Send, rules)
        }
    };
    claimed(own, chooser, rules)
}

/// The stricter of an act's own decision and what the model said the act does.
fn claimed(own: Decision, chooser: Chooser, rules: &Rules) -> Decision {
    let claimed = match chooser {
        Chooser::Person | Chooser::Model(Effect::Plain) => None,
        Chooser::Model(Effect::Send) => Some(Risk::Send),
        Chooser::Model(Effect::Delete) => Some(Risk::Delete),
        Chooser::Model(Effect::Pay) => Some(Risk::Pay),
        Chooser::Model(Effect::Install) => Some(Risk::Install),
    };
    claimed.map_or(own, |risk| stricter(own, held(risk, rules)))
}

/// The label's own decision wins a tie, so the card names what the label says.
fn stricter(own: Decision, claimed: Decision) -> Decision {
    let rank = |decision: Decision| match decision {
        Decision::Go => 0,
        Decision::Ask(_) => 1,
        Decision::Refuse(_) => 2,
    };
    if rank(claimed) > rank(own) {
        claimed
    } else {
        own
    }
}

pub fn type_into(field: ElementKind, words: &str, app: &App, rules: &Rules) -> Decision {
    match field {
        ElementKind::Terminal => held(Risk::Terminal, rules),
        ElementKind::Plain | ElementKind::Password | ElementKind::Search => {
            let newline_app = rules
                .newline_apps
                .iter()
                .any(|allowed| allowed.id == app.id);
            if words.contains(['\n', '\r']) && !newline_app {
                held(Risk::LineBreak, rules)
            } else {
                Decision::Go
            }
        }
    }
}

/// Typing or searching after a password was typed in this run goes as sending does, if not stricter.
pub fn after_secret(own: Decision, rules: &Rules) -> Decision {
    stricter(own, held(Risk::AfterSecret, rules))
}

/// A shortcut the person said by name, such as "go back".
pub fn said_shortcut(rules: &Rules) -> Decision {
    free(rules.acts.safe_shortcuts)
}

pub fn scroll(rules: &Rules) -> Decision {
    free(rules.acts.read_and_scroll)
}

fn free(choice: FreeChoice) -> Decision {
    chosen(choice, Risk::Setting)
}

/// The person's setting for this kind of act.
fn held(risk: Risk, rules: &Rules) -> Decision {
    let acts = &rules.acts;
    let choice = match risk {
        Risk::Send | Risk::LineBreak | Risk::AfterSecret => acts.send,
        Risk::Delete => acts.delete,
        Risk::Pay => acts.pay,
        Risk::Install | Risk::Terminal => acts.install_or_terminal,
        Risk::Unlabeled | Risk::Unclear => acts.unreadable_button,
        Risk::Leave => acts.other_shortcuts,
        Risk::Setting => acts.links_tabs_menus,
    };
    chosen(choice, risk)
}

fn chosen(choice: FreeChoice, risk: Risk) -> Decision {
    match choice {
        FreeChoice::Allow => Decision::Go,
        FreeChoice::Ask => Decision::Ask(risk),
        FreeChoice::Never => Decision::Refuse(Refusal::TurnedOff),
    }
}
