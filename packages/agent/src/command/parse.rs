use std::collections::HashMap;

use dove_contract::value::App;

use crate::command::fold::{Word, fold, folded, said, words};
use crate::ports::{Scroll, Shortcut};

/// A label as folded for comparing: case, accents and punctuation do not count.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Label(String);

impl Label {
    pub fn of(shown: &str) -> Self {
        Self(fold(shown))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// The label without a leading "on" or "the" and a final "button", as in "click on the Save
    /// button"; only for a second try when nothing shows the exact words.
    pub fn plain(&self) -> Option<Self> {
        let words = self.0.strip_prefix("on ").unwrap_or(&self.0);
        let words = words.strip_prefix("the ").unwrap_or(words);
        let words = words.strip_suffix(" button").unwrap_or(words);
        (!words.is_empty() && words != self.0).then(|| Self(words.to_owned()))
    }
}

/// One action said by the person, in the order said.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Command {
    /// `or` holds the other apps with that name; when there are any, the person chooses.
    Open {
        app: App,
        or: Vec<App>,
    },
    /// A menu item of the app in front at that point, matched again when the step runs.
    Menu(Label),
    Press(Label),
    Type(String),
    Scroll(Scroll),
    Shortcut(Shortcut),
    /// Return in the field that has the keyboard; only a model plans it.
    Return,
    SearchWeb(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Parsed {
    Commands(Vec<Command>),
    /// The words after "open" name no installed app.
    NotFound(String),
    /// The whole sentence is not a chain of known commands.
    NotACommand,
}

/// Reads a final sentence. `apps` comes from `Apps::installed`; `menus` holds the shown labels
/// of the front app's menu items. Only a whole sentence counts: any part left over gives nothing.
pub fn parse(sentence: &str, apps: &[App], menus: &[String]) -> Parsed {
    let mut parser = Parser {
        words: words(sentence),
        apps,
        menus: menus.iter().map(|label| fold(label)).collect(),
        best: HashMap::new(),
        missing: None,
    };
    match parser.chain(parser.polite(), true) {
        Some((_, commands)) => Parsed::Commands(commands),
        None => parser
            .missing
            .map_or(Parsed::NotACommand, |(_, name)| Parsed::NotFound(name)),
    }
}

struct Parser<'s, 'k> {
    words: Vec<Word<'s>>,
    apps: &'k [App],
    menus: Vec<String>,
    best: HashMap<(usize, bool), Option<Reading>>,
    missing: Option<(usize, String)>,
}

/// A part that parsed: the command, where it ends, and whether the front app's menus are still known after it.
type Part = (Command, usize, bool);

/// How many menu parts are not yet checked against a menu, and the commands. Fewer unchecked parts reads better.
type Reading = (usize, Vec<Command>);

impl Parser<'_, '_> {
    /// Of every way to read the rest from `at`, the one with the fewest unchecked menu parts; the first on a tie.
    fn chain(&mut self, at: usize, menus_known: bool) -> Option<Reading> {
        if at >= self.words.len() {
            return None;
        }
        if let Some(known) = self.best.get(&(at, menus_known)) {
            return known.clone();
        }
        let mut best: Option<Reading> = None;
        for (command, end, known_after) in self.parts(at, menus_known) {
            let unchecked = usize::from(matches!(command, Command::Menu(_)) && !menus_known);
            let rest = if end == self.words.len() {
                Some((0, Vec::new()))
            } else {
                self.after_joiner(end)
                    .and_then(|next| self.chain(next, known_after))
            };
            if let Some((rest_unchecked, rest)) = rest
                && best
                    .as_ref()
                    .is_none_or(|(least, _)| unchecked + rest_unchecked < *least)
            {
                best = Some((unchecked + rest_unchecked, [vec![command], rest].concat()));
            }
        }
        self.best.insert((at, menus_known), best.clone());
        best
    }

    /// Where the command starts after a leading "please", "can you" or "could you", with or without "please".
    fn polite(&self) -> usize {
        let asked = match (self.word(0), self.word(1)) {
            (Some("can" | "could"), Some("you")) => 2,
            _ => 0,
        };
        asked + usize::from(self.word(asked) == Some("please"))
    }

    fn word(&self, at: usize) -> Option<&str> {
        self.words.get(at).map(|word| word.folded.as_str())
    }

    fn after_joiner(&self, at: usize) -> Option<usize> {
        match (self.word(at), self.word(at + 1)) {
            (Some("and"), Some("then")) => Some(at + 2),
            (Some("and" | "then"), _) => Some(at + 1),
            _ => None,
        }
    }

    /// The typed words end at the first "and" or "then" after which the whole rest is commands that
    /// begin with a verb taking words and need no guess about menus; never on a menu label or a
    /// shortcut, which are too often words someone types. Otherwise every word after "type" is typed.
    fn typed_end(&mut self, from: usize, known: bool) -> usize {
        let len = self.words.len();
        for end in self.ends(from) {
            if let Some(next) = self.after_joiner(end)
                && matches!(
                    self.word(next),
                    Some("press" | "click" | "open" | "launch" | "scroll" | "search" | "type")
                )
                && matches!(self.chain(next, known), Some((0, _)))
            {
                return end;
            }
        }
        len
    }

    fn ends_part(&self, at: usize) -> bool {
        at == self.words.len() || self.after_joiner(at).is_some()
    }

    /// Where an argument that starts at `from` may end, shortest first.
    fn ends(&self, from: usize) -> Vec<usize> {
        (from + 1..=self.words.len())
            .filter(|&end| self.ends_part(end))
            .collect()
    }

    fn parts(&mut self, at: usize, known: bool) -> Vec<Part> {
        let fixed = self.fixed(at, known);
        if !fixed.is_empty() {
            return fixed;
        }
        self.menu(at, known)
    }

    fn fixed(&mut self, at: usize, known: bool) -> Vec<Part> {
        let at_end = |end: usize, command: Command| vec![(command, end, known)];
        match (
            self.word(at),
            self.word(at + 1),
            self.word(at + 2),
            self.word(at + 3),
        ) {
            (Some("type"), Some(_), _, _) => {
                let end = self.typed_end(at + 1, known);
                at_end(end, Command::Type(said(&self.words[at + 1..end])))
            }
            (Some("open" | "launch"), Some(_), _, _) => self.open(at + 1),
            (Some("go" | "switch"), Some("to"), Some(_), _) => self.open(at + 2),
            (Some("press" | "click"), Some(_), _, _) => self
                .ends(at + 1)
                .into_iter()
                .map(|end| {
                    (
                        Command::Press(Label(folded(&self.words[at + 1..end]))),
                        end,
                        known,
                    )
                })
                .collect(),
            (Some("search"), Some("the"), Some("web"), Some("for")) => self
                .ends(at + 4)
                .into_iter()
                .filter(|&end| end > at + 4)
                .map(|end| {
                    (
                        Command::SearchWeb(said(&self.words[at + 4..end])),
                        end,
                        false,
                    )
                })
                .collect(),
            (Some("scroll"), Some(way), next, _) => self.scroll(at, way, next, known),
            (Some(first), Some(second), _, _) => Self::shortcut(first, second)
                .filter(|_| self.ends_part(at + 2))
                .map_or_else(Vec::new, |shortcut| {
                    at_end(at + 2, Command::Shortcut(shortcut))
                }),
            _ => Vec::new(),
        }
    }

    fn shortcut(first: &str, second: &str) -> Option<Shortcut> {
        match (first, second) {
            ("go", "back") => Some(Shortcut::Back),
            ("go", "forward") => Some(Shortcut::Forward),
            ("new", "tab") => Some(Shortcut::NewTab),
            ("next", "tab") => Some(Shortcut::NextTab),
            ("previous", "tab") => Some(Shortcut::PreviousTab),
            _ => None,
        }
    }

    fn scroll(&self, at: usize, way: &str, next: Option<&str>, known: bool) -> Vec<Part> {
        let (scroll, end) = match (way, next, self.word(at + 3)) {
            ("up", _, _) => (Scroll::Up, at + 2),
            ("down", _, _) => (Scroll::Down, at + 2),
            ("to", Some("the"), Some("top")) => (Scroll::Top, at + 4),
            ("to", Some("the"), Some("bottom")) => (Scroll::Bottom, at + 4),
            _ => return Vec::new(),
        };
        if self.ends_part(end) {
            vec![(Command::Scroll(scroll), end, known)]
        } else {
            Vec::new()
        }
    }

    /// "Jotter and Tasks" stays one app when it is installed: reading "Tasks" as a menu would leave a part unchecked.
    fn open(&mut self, from: usize) -> Vec<Part> {
        let found: Vec<Part> = self
            .ends(from)
            .into_iter()
            .filter_map(|end| {
                let (app, or) = self.apps_named(&folded(&self.words[from..end]))?;
                Some((Command::Open { app, or }, end, false))
            })
            .collect();
        if found.is_empty() && self.missing.as_ref().is_none_or(|(at, _)| *at < from) {
            let end = self.ends(from).first().copied().unwrap_or(self.words.len());
            self.missing = Some((from, said(&self.words[from..end])));
        }
        found
    }

    fn apps_named(&self, name: &str) -> Option<(App, Vec<App>)> {
        apps_named(self.apps, name)
    }

    /// With the front app's menus known, a part must be one of them; after an app opens they are not known yet,
    /// so the part up to the next "and" is taken and matched when its step runs.
    fn menu(&self, at: usize, known: bool) -> Vec<Part> {
        let ends = self.ends(at);
        if known {
            ends.into_iter()
                .rev()
                .filter_map(|end| {
                    let label = folded(&self.words[at..end]);
                    let known = self.menus.contains(&label);
                    known.then_some((Command::Menu(Label(label)), end, true))
                })
                .collect()
        } else {
            ends.first()
                .map(|&end| {
                    vec![(
                        Command::Menu(Label(folded(&self.words[at..end]))),
                        end,
                        false,
                    )]
                })
                .unwrap_or_default()
        }
    }
}

/// The installed apps a folded name means. Entries that share an id are one app, shown by its first entry. An exact name wins; otherwise
/// every app whose name holds the said words whole and in the same order, as "browser" in "Web Browser".
pub fn apps_named(apps: &[App], name: &str) -> Option<(App, Vec<App>)> {
    let exact = apps.iter().any(|entry| fold(entry.name.as_str()) == name);
    let said: Vec<&str> = name.split(' ').collect();
    // A part that begins or ends on a joining word is the start of the next command, not a name.
    let joined = [said.first(), said.last()]
        .into_iter()
        .flatten()
        .any(|word| matches!(*word, "and" | "then"));
    let mut found: Vec<&App> = Vec::new();
    for entry in apps.iter().filter(|entry| {
        let folded = fold(entry.name.as_str());
        if exact || joined {
            return folded == name;
        }
        let words: Vec<&str> = folded.split(' ').collect();
        words
            .windows(said.len())
            .any(|window| window == said.as_slice())
    }) {
        if found.iter().all(|app| app.id != entry.id)
            && let Some(shown) = apps.iter().find(|app| app.id == entry.id)
        {
            found.push(shown);
        }
    }
    let (first, rest) = found.split_first()?;
    Some((
        (*first).clone(),
        rest.iter().map(|app| (*app).clone()).collect(),
    ))
}
