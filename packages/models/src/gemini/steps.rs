//! Our steps as the functions the model may call, and its calls parsed back into steps. A call that
//! says one thing two ways is taken as that thing; any other that does not fit is refused whole, with
//! the field and the reason, and nothing in it is guessed.

use dove_agent::ports::{
    Effect, Entry, Place, Scroll, Shortcut, Step, Target, Text, Thousandths, Toward,
};
use serde::de::Error as _;
use serde::{Deserialize, Deserializer};
use serde_json::{Value, json};

use super::wire::Call;

/// What one tool call message means.
#[derive(Debug, PartialEq, Eq)]
pub enum Answer {
    Plan(Vec<Step>),
    Ask { question: Text, choices: Vec<Text> },
    Done { summary: Text },
}

const TARGET: &str =
    "Give exactly one of element, label or place; list and toward go only with label.";
const ENTRY: &str =
    "Give exactly one of element, label, place or focused; list and toward go only with label.";

/// Why a call was refused, in words the model can correct its next call from.
#[derive(Debug, PartialEq, Eq)]
pub enum Refusal {
    /// No call, a function that is not ours, or a question or an end with other calls.
    Name,
    /// The arguments do not fit the declared fields: the parser's own words name the field.
    Shape(String),
    Empty,
    /// This field holds no words.
    Blank(&'static str),
    /// A target with more than one of element, label and place, none of them, or a list or direction
    /// without a label alone.
    Aim,
    /// `focused` true with a target, or false with none.
    Entry,
}

impl Refusal {
    /// The kind alone, for the trace.
    pub const fn kind(&self) -> &'static str {
        match self {
            Self::Name => "name",
            Self::Shape(_) => "shape",
            Self::Empty => "empty",
            Self::Blank(_) => "blank",
            Self::Aim => "aim",
            Self::Entry => "entry",
        }
    }

    pub fn words(&self) -> String {
        let why = match self {
            Self::Name => "call act with steps, or ask or done alone".to_owned(),
            Self::Shape(fields) => fields.to_owned(),
            Self::Empty => "steps is empty; give at least one step".to_owned(),
            Self::Blank(field) => format!("{field} holds no words"),
            Self::Aim => "give exactly one of element, label or place; an element may also give \
                its label from the list, and list and toward go only with a label alone"
                .to_owned(),
            Self::Entry => "give focused true alone, or one of element, label or place".to_owned(),
        };
        format!("not a valid call, nothing was done: {why}")
    }
}

const ACT: &str = "Act on the screen. Give every step you can already name, in order, in one call; after \
it you get the new screen. Each step names its kind and gives only that kind's fields.";

/// Blocking, so the model waits to hear what became of a plan before it goes on.
pub fn declarations() -> Value {
    let words = json!({ "type": "STRING" });
    let question = json!({ "question": words, "choices": { "type": "ARRAY", "items": words } });
    let mut kinds = aimed_steps();
    kinds.extend(other_steps());
    let steps = json!({ "steps": { "type": "ARRAY", "items": { "anyOf": kinds } } });
    json!([
        function("act", ACT, &steps, &["steps"]),
        function(
            "ask",
            "Ask the person one short question only when their words name two different things and either could be wrong; otherwise act.",
            &question,
            &["question"],
        ),
        function(
            "done",
            "Say the request is finished.",
            &json!({ "summary": words }),
            &["summary"],
        ),
    ])
}

fn aimed_steps() -> Vec<Value> {
    let effect = json!({ "type": "STRING", "enum": ["plain", "send", "delete", "pay", "install"],
        "description": "What pressing it does." });
    let words = json!({ "type": "STRING" });
    let press = format!("Press one element. {TARGET}");
    let type_in = format!("Type words into a field. {ENTRY}");
    let enter = format!("Press Return in a field, which sends what was typed. {ENTRY}");
    let point = format!("Point at one element without pressing it. {TARGET}");
    vec![
        kind(
            "press",
            &press,
            target(false, Some(&effect), None),
            &["effect"],
        ),
        kind(
            "type",
            &type_in,
            target(true, None, Some(&words)),
            &["words"],
        ),
        kind(
            "press_return",
            &enter,
            target(true, Some(&effect), None),
            &["effect"],
        ),
        kind("point", &point, target(false, None, None), &[]),
    ]
}

fn other_steps() -> Vec<Value> {
    let words = json!({ "type": "STRING" });
    let shortcuts = json!({ "name": { "type": "STRING",
        "enum": ["back", "forward", "new_tab", "next_tab", "previous_tab"] } });
    let directions =
        json!({ "direction": { "type": "STRING", "enum": ["up", "down", "top", "bottom"] } });
    vec![
        kind(
            "open_app",
            "Open or bring forward an app by its name.",
            json!({ "name": words }),
            &["name"],
        ),
        kind("shortcut", "Use a named shortcut.", shortcuts, &["name"]),
        kind(
            "scroll",
            "Scroll the front window.",
            directions,
            &["direction"],
        ),
        kind(
            "search_web",
            "Search the web for these words.",
            json!({ "words": words }),
            &["words"],
        ),
    ]
}

fn function(name: &str, description: &str, properties: &Value, required: &[&str]) -> Value {
    json!({ "name": name, "description": description, "behavior": "BLOCKING",
        "parameters": { "type": "OBJECT", "properties": properties, "required": required } })
}

/// One kind of step: its name in `kind`, and only its own fields.
fn kind(name: &str, description: &str, mut properties: Value, required: &[&str]) -> Value {
    properties["kind"] = json!({ "type": "STRING", "enum": [name] });
    let mut required = required.to_vec();
    required.insert(0, "kind");
    json!({ "type": "OBJECT", "description": description, "properties": properties,
        "required": required })
}

fn target(entry: bool, effect: Option<&Value>, words: Option<&Value>) -> Value {
    let thousandths = json!({ "type": "INTEGER", "minimum": 0, "maximum": 1000 });
    let mut properties = json!({
        "element": { "type": "INTEGER", "description": "A number from the latest list." },
        "label": { "type": "STRING", "description": "The exact label of an element not in the list yet." },
        "list": { "type": "INTEGER", "description": "The number of a list that may hold the label out of \
    view. The list is scrolled a page at a time until the label shows; you are told if it never does." },
        "toward": { "type": "STRING", "enum": ["up", "down"],
            "description": "Which way that list is scrolled; down when not given." },
        "place": { "type": "OBJECT", "description": "Only for a window with no list.", "properties": {
            "picture": { "type": "INTEGER" }, "x": thousandths, "y": thousandths,
            "what": { "type": "STRING", "description": "What is there." } },
            "required": ["picture", "x", "y", "what"] },
    });
    if entry {
        properties["focused"] =
            json!({ "type": "BOOLEAN", "description": "The field that has the keyboard." });
    }
    if let Some(effect) = effect {
        properties["effect"] = effect.to_owned();
    }
    if let Some(words) = words {
        properties["words"] = words.to_owned();
    }
    properties
}

pub fn parse(calls: &[Call]) -> Result<Answer, Refusal> {
    match calls {
        [one] if one.name == "ask" => {
            let args: AskArgs = args(one)?;
            Ok(Answer::Ask {
                question: text(args.question, "question")?,
                choices: args
                    .choices
                    .into_iter()
                    .map(|choice| text(choice, "choices"))
                    .collect::<Result<_, _>>()?,
            })
        }
        [one] if one.name == "done" => {
            let args: DoneArgs = args(one)?;
            Ok(Answer::Done {
                summary: text(args.summary, "summary")?,
            })
        }
        [] => Err(Refusal::Name),
        acts => {
            let mut plan = Vec::new();
            for act in acts {
                if act.name != "act" {
                    return Err(Refusal::Name);
                }
                let ActArgs { steps } = args(act)?;
                if steps.is_empty() {
                    return Err(Refusal::Empty);
                }
                for kind in steps {
                    plan.push(step(kind)?);
                }
            }
            Ok(Answer::Plan(plan))
        }
    }
}

fn step(kind: StepArg) -> Result<Step, Refusal> {
    Ok(match kind {
        StepArg::OpenApp(a) => Step::OpenApp {
            name: text(a.name, "name")?,
        },
        StepArg::Press(a) => Step::Press {
            target: aimed(Aim::of(a.element, a.label, a.place, a.list, a.toward))?,
            effect: a.effect.into(),
        },
        StepArg::Type(a) => Step::Type {
            target: entry(
                Aim::of(a.element, a.label, a.place, a.list, a.toward),
                a.focused,
            )?,
            words: text(a.words, "words")?,
        },
        StepArg::PressReturn(a) => Step::Return {
            target: entry(
                Aim::of(a.element, a.label, a.place, a.list, a.toward),
                a.focused,
            )?,
            effect: a.effect.into(),
        },
        StepArg::Shortcut(a) => Step::Shortcut(a.name.into()),
        StepArg::Scroll(a) => Step::Scroll(a.direction.into()),
        StepArg::Point(a) => Step::Point {
            target: aimed(Aim::of(a.element, a.label, a.place, a.list, a.toward))?,
        },
        StepArg::SearchWeb(a) => Step::SearchWeb {
            words: text(a.words, "words")?,
        },
    })
}

fn args<'a, T: Deserialize<'a>>(call: &'a Call) -> Result<T, Refusal> {
    T::deserialize(&call.args).map_err(|error| Refusal::Shape(error.to_string()))
}

fn text(words: String, field: &'static str) -> Result<Text, Refusal> {
    if words.trim().is_empty() {
        Err(Refusal::Blank(field))
    } else {
        Ok(Text::new(words))
    }
}

/// A blank label beside a number adds nothing; one with words is checked against the list. A list
/// and a direction go only with a label alone.
fn aimed(aim: Aim) -> Result<Target, Refusal> {
    let Aim {
        element,
        label,
        place,
        list,
        toward,
    } = aim;
    let label = match (element, label) {
        (Some(_), Some(label)) if label.trim().is_empty() => None,
        (_, label) => label,
    };
    match (element, label, place, list) {
        (Some(number), None, None, None) if toward.is_none() => Ok(Target::Element(number)),
        (Some(number), Some(label), None, None) if toward.is_none() => Ok(Target::Checked {
            number,
            label: Text::new(label),
        }),
        (None, Some(label), None, None) if toward.is_none() => {
            Ok(Target::Named(text(label, "label")?))
        }
        (None, Some(label), None, Some(list)) => Ok(Target::Sought {
            list,
            label: text(label, "label")?,
            toward: toward.map_or(Toward::Down, Toward::from),
        }),
        (None, None, Some(place), None) if toward.is_none() => Ok(Target::At(Place {
            picture: place.picture,
            x: place.x,
            y: place.y,
            what: text(place.what, "place.what")?,
        })),
        _ => Err(Refusal::Aim),
    }
}

/// `focused: false` beside a target only says the target is meant.
fn entry(aim: Aim, focused: Option<bool>) -> Result<Entry, Refusal> {
    let aims = aim.element.is_some()
        || aim.label.is_some()
        || aim.place.is_some()
        || aim.list.is_some()
        || aim.toward.is_some();
    match (focused, aims) {
        (Some(true), false) => Ok(Entry::Focused),
        (None | Some(false), true) => aimed(aim).map(Entry::Target),
        (None, false) => Err(Refusal::Aim),
        (Some(true), true) | (Some(false), false) => Err(Refusal::Entry),
    }
}

/// Call arguments arrive as a structured value in which every number is a double, so `3.0` is the
/// number 3; a fraction is still refused.
fn whole<'de, D: Deserializer<'de>>(deserializer: D) -> Result<u32, D::Error> {
    let number = f64::deserialize(deserializer)?;
    let fits = number.fract() == 0.0 && (0.0..=f64::from(u32::MAX)).contains(&number);
    if !fits {
        return Err(D::Error::custom("not a whole number"));
    }
    format!("{number:.0}").parse().map_err(D::Error::custom)
}

/// `null` is no number, as an absent field is.
fn some_whole<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<u32>, D::Error> {
    Option::<f64>::deserialize(deserializer)?
        .map(|number| whole(serde::de::value::F64Deserializer::<D::Error>::new(number)))
        .transpose()
}

fn thousandths<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Thousandths, D::Error> {
    let number = whole(deserializer)?;
    u16::try_from(number)
        .ok()
        .and_then(Thousandths::new)
        .ok_or_else(|| D::Error::custom("past 1000"))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ActArgs {
    steps: Vec<StepArg>,
}

/// The `kind` names the step; the rest are that kind's own fields, and no other.
#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
enum StepArg {
    OpenApp(NameArgs),
    Press(PressArgs),
    Type(TypeArgs),
    PressReturn(ReturnArgs),
    Point(PointArgs),
    Shortcut(ShortcutArgs),
    Scroll(ScrollArgs),
    SearchWeb(WordsArgs),
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PlaceArgs {
    #[serde(deserialize_with = "whole")]
    picture: u32,
    #[serde(deserialize_with = "thousandths")]
    x: Thousandths,
    #[serde(deserialize_with = "thousandths")]
    y: Thousandths,
    what: String,
}

/// What a step is aimed at, as the model may name it.
struct Aim {
    element: Option<u32>,
    label: Option<String>,
    place: Option<PlaceArgs>,
    list: Option<u32>,
    toward: Option<TowardArg>,
}

impl Aim {
    const fn of(
        element: Option<u32>,
        label: Option<String>,
        place: Option<PlaceArgs>,
        list: Option<u32>,
        toward: Option<TowardArg>,
    ) -> Self {
        Self {
            element,
            label,
            place,
            list,
            toward,
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PressArgs {
    #[serde(default, deserialize_with = "some_whole")]
    element: Option<u32>,
    label: Option<String>,
    place: Option<PlaceArgs>,
    #[serde(default, deserialize_with = "some_whole")]
    list: Option<u32>,
    toward: Option<TowardArg>,
    effect: EffectArg,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PointArgs {
    #[serde(default, deserialize_with = "some_whole")]
    element: Option<u32>,
    label: Option<String>,
    place: Option<PlaceArgs>,
    #[serde(default, deserialize_with = "some_whole")]
    list: Option<u32>,
    toward: Option<TowardArg>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct TypeArgs {
    #[serde(default, deserialize_with = "some_whole")]
    element: Option<u32>,
    label: Option<String>,
    place: Option<PlaceArgs>,
    #[serde(default, deserialize_with = "some_whole")]
    list: Option<u32>,
    toward: Option<TowardArg>,
    focused: Option<bool>,
    words: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ReturnArgs {
    #[serde(default, deserialize_with = "some_whole")]
    element: Option<u32>,
    label: Option<String>,
    place: Option<PlaceArgs>,
    #[serde(default, deserialize_with = "some_whole")]
    list: Option<u32>,
    toward: Option<TowardArg>,
    focused: Option<bool>,
    effect: EffectArg,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct NameArgs {
    name: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct WordsArgs {
    words: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct AskArgs {
    question: String,
    #[serde(default)]
    choices: Vec<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct DoneArgs {
    summary: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ShortcutArgs {
    name: ShortcutArg,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ScrollArgs {
    direction: ScrollArg,
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "snake_case")]
enum EffectArg {
    Plain,
    Send,
    Delete,
    Pay,
    Install,
}

impl From<EffectArg> for Effect {
    fn from(effect: EffectArg) -> Self {
        match effect {
            EffectArg::Plain => Self::Plain,
            EffectArg::Send => Self::Send,
            EffectArg::Delete => Self::Delete,
            EffectArg::Pay => Self::Pay,
            EffectArg::Install => Self::Install,
        }
    }
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "snake_case")]
enum ShortcutArg {
    Back,
    Forward,
    NewTab,
    NextTab,
    PreviousTab,
}

impl From<ShortcutArg> for Shortcut {
    fn from(name: ShortcutArg) -> Self {
        match name {
            ShortcutArg::Back => Self::Back,
            ShortcutArg::Forward => Self::Forward,
            ShortcutArg::NewTab => Self::NewTab,
            ShortcutArg::NextTab => Self::NextTab,
            ShortcutArg::PreviousTab => Self::PreviousTab,
        }
    }
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "snake_case")]
enum ScrollArg {
    Up,
    Down,
    Top,
    Bottom,
}

impl From<ScrollArg> for Scroll {
    fn from(direction: ScrollArg) -> Self {
        match direction {
            ScrollArg::Up => Self::Up,
            ScrollArg::Down => Self::Down,
            ScrollArg::Top => Self::Top,
            ScrollArg::Bottom => Self::Bottom,
        }
    }
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "snake_case")]
enum TowardArg {
    Up,
    Down,
}

impl From<TowardArg> for Toward {
    fn from(toward: TowardArg) -> Self {
        match toward {
            TowardArg::Up => Self::Up,
            TowardArg::Down => Self::Down,
        }
    }
}
