use std::fmt;

use dove_contract::live::{Arguments, ElementSeen, Observation, ToolName, Toward};
use dove_contract::value::Rect;
use dove_runtime::board::{Care, Grasp, Grasped, Reflex};
use serde_json::json;
use unicode_normalization::UnicodeNormalization;
use unicode_normalization::char::is_combining_mark;

use crate::act::{KeyPress, Open, Press, Scroll};
use crate::reflex::phrases::{
    Does, FIXED, Fixed, MOST_NAME_WORDS, NOT_A_NAME, NOT_A_NAME_START, OPEN, PRESS,
};
use crate::registry::Tool;

/// How far one spoken scroll moves.
const SCROLL_POINTS: u32 = 400;

/// Turns a few stable phrases into one call of a built-in tool, with no model. Names come only from
/// what the person said, and labels only from the screen.
pub struct Grammar {
    fixed: Vec<(String, &'static Fixed)>,
    open: Vec<String>,
    press: Vec<String>,
}

impl Default for Grammar {
    fn default() -> Self {
        Self {
            fixed: FIXED
                .iter()
                .map(|fixed| (fold(fixed.words), fixed))
                .collect(),
            open: OPEN.iter().map(|words| fold(words)).collect(),
            press: PRESS.iter().map(|words| fold(words)).collect(),
        }
    }
}

impl fmt::Debug for Grammar {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("Grammar")
            .field("phrases", &self.fixed.len())
            .finish_non_exhaustive()
    }
}

impl Reflex for Grammar {
    /// Every way the words can be read is found; only one way gives a grasp.
    fn grasp(&self, words: &str, screen: &Observation) -> Option<Grasp> {
        let said = words_of(words);
        let whole = joined(&said);
        if whole.is_empty() || names_secret(&whole, screen) {
            return None;
        }
        let mut readings = Vec::new();
        for (folded, fixed) in &self.fixed {
            if *folded == whole {
                readings.push(fixed_grasp(fixed, screen)?);
            }
        }
        for verb in &self.open {
            if let Some(rest) = after(&said, verb) {
                readings.extend(open(rest, screen));
            }
        }
        for verb in &self.press {
            if let Some(rest) = after(&said, verb) {
                readings.extend(press(rest, screen).ok()?);
            }
        }
        let first = readings.first()?;
        readings
            .iter()
            .all(|reading| reading == first)
            .then(|| first.clone())
    }
}

struct Word<'a> {
    said: &'a str,
    folded: String,
}

fn words_of(sentence: &str) -> Vec<Word<'_>> {
    sentence
        .split_whitespace()
        .map(|said| Word {
            said,
            folded: fold(said),
        })
        .filter(|word| !word.folded.is_empty())
        .collect()
}

fn joined(words: &[Word<'_>]) -> String {
    words
        .iter()
        .map(|word| word.folded.as_str())
        .collect::<Vec<_>>()
        .join(" ")
}

/// Folds case, accents, Arabic short vowels and letter forms; any mark separates words.
fn fold(text: &str) -> String {
    let mut folded = String::with_capacity(text.len());
    let mut gap = false;
    for character in text
        .nfd()
        .filter(|character| !is_combining_mark(*character))
    {
        let character = match character {
            'ة' => 'ه',
            'ى' => 'ي',
            'ـ' => continue,
            other => other,
        };
        if character.is_alphanumeric() {
            if gap && !folded.is_empty() {
                folded.push(' ');
            }
            gap = false;
            folded.extend(character.to_lowercase());
        } else {
            gap = true;
        }
    }
    folded
}

/// The words after `verb`, when the sentence starts with it and goes on.
fn after<'s, 'a>(said: &'s [Word<'a>], verb: &str) -> Option<&'s [Word<'a>]> {
    (1..said.len())
        .find(|&split| said.get(..split).is_some_and(|head| joined(head) == verb))
        .and_then(|split| said.get(split..))
}

/// Whether the words hold the label of a field that hides what it holds.
fn names_secret(whole: &str, screen: &Observation) -> bool {
    let padded = format!(" {whole} ");
    screen
        .elements
        .iter()
        .filter(|element| element.secret)
        .any(|element| {
            let label = element
                .label
                .as_ref()
                .map_or(String::new(), |label| fold(label.as_str()));
            !label.is_empty() && padded.contains(&format!(" {label} "))
        })
}

fn fixed_grasp(fixed: &Fixed, screen: &Observation) -> Option<Grasp> {
    match fixed.does {
        Does::Stop => Some(Grasp {
            what: Grasped::Stop,
            care: fixed.care,
        }),
        Does::Key(chord) => call(
            &KeyPress,
            &json!({
                "key": chord.key,
                "primary": chord.primary,
                "alternate": false,
                "control": false,
                "shift": chord.shift,
            }),
            fixed.care,
            screen,
        ),
        Does::Scroll(toward) => scroll(toward, fixed.care, screen),
    }
}

/// Scrolls what has the keyboard; with nothing focused, the page keys scroll the window.
fn scroll(toward: Toward, care: Care, screen: &Observation) -> Option<Grasp> {
    let mut focused = screen.elements.iter().filter(|element| element.focused);
    match (focused.next(), focused.next()) {
        (Some(element), None) => {
            let way = match toward {
                Toward::Up => "up",
                Toward::Down => "down",
                Toward::Left => "left",
                Toward::Right => "right",
            };
            let arguments = json!({
                "element": element.id.get(),
                "toward": way,
                "points": SCROLL_POINTS,
            });
            call(&Scroll, &arguments, care, screen)
        }
        (None, _) => {
            let key = match toward {
                Toward::Up => "page_up",
                Toward::Down => "page_down",
                Toward::Left | Toward::Right => return None,
            };
            let arguments = json!({
                "key": key,
                "primary": false,
                "alternate": false,
                "control": false,
                "shift": false,
            });
            call(&KeyPress, &arguments, care, screen)
        }
        (Some(_), Some(_)) => None,
    }
}

fn open(rest: &[Word<'_>], screen: &Observation) -> Option<Grasp> {
    let first = rest.first()?.folded.split(' ').next()?;
    let determined = NOT_A_NAME.contains(&first)
        || NOT_A_NAME_START
            .iter()
            .any(|start| first.starts_with(start));
    if determined || rest.len() > MOST_NAME_WORDS {
        return None;
    }
    let name = rest
        .iter()
        .map(|word| word.said)
        .collect::<Vec<_>>()
        .join(" ");
    let name = name.trim_matches(|character: char| !character.is_alphanumeric());
    call(&Open, &json!({ "app": name }), Care::Careful, screen)
}

/// More than one thing on the screen has the label, so the words name none for sure.
struct Ambiguous;

fn press(rest: &[Word<'_>], screen: &Observation) -> Result<Option<Grasp>, Ambiguous> {
    let label = joined(rest);
    let mut matching = screen.elements.iter().filter(|element| {
        element.pressable
            && visible(element, screen)
            && element
                .label
                .as_ref()
                .is_some_and(|shown| fold(shown.as_str()) == label)
    });
    match (matching.next(), matching.next()) {
        (None, _) => Ok(None),
        (Some(element), None) => Ok(call(
            &Press,
            &json!({ "element": element.id.get() }),
            Care::Careful,
            screen,
        )),
        (Some(_), Some(_)) => Err(Ambiguous),
    }
}

/// Has a size, and lies at least partly inside the focused window.
fn visible(element: &ElementSeen, screen: &Observation) -> bool {
    let sized = element.frame.width_pt > 0 && element.frame.height_pt > 0;
    sized
        && screen
            .focused()
            .is_none_or(|window| overlap(&element.frame, &window.frame))
}

fn overlap(one: &Rect, other: &Rect) -> bool {
    let span = |start: i32, length: u32| (i64::from(start), i64::from(start) + i64::from(length));
    let (left, right) = span(one.x_pt, one.width_pt);
    let (top, bottom) = span(one.y_pt, one.height_pt);
    let (other_left, other_right) = span(other.x_pt, other.width_pt);
    let (other_top, other_bottom) = span(other.y_pt, other.height_pt);
    left < other_right && other_left < right && top < other_bottom && other_top < bottom
}

/// A call of `tool` the tool itself would plan on this screen.
fn call(
    tool: &dyn Tool,
    arguments: &serde_json::Value,
    care: Care,
    screen: &Observation,
) -> Option<Grasp> {
    let name = ToolName::try_from(tool.name()).ok()?;
    let arguments = Arguments::try_from(arguments.to_string().as_str()).ok()?;
    tool.plan(&arguments, screen).ok()?;
    Some(Grasp {
        what: Grasped::Call {
            tool: name,
            arguments,
        },
        care,
    })
}
