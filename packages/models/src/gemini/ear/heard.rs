//! What the ear hears back, and the transcript it folds into. Like the conversational adapter, new
//! fields and kinds of message are skipped; only text that is not JSON at all is refused.

use std::fmt;

use serde::Deserialize;
use serde_json::{Map, Value};

use crate::gemini::ear::setup::Mode;
use crate::gemini::wire::Usage;

#[derive(PartialEq, Eq)]
pub enum Heard {
    /// A quick guess at the words being said, revised often.
    Interim(String),
    /// Words the provider will not revise. In smart mode, the whole cleaned text so far.
    Final {
        text: String,
        language: Option<String>,
    },
}

impl fmt::Debug for Heard {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Interim(_) => formatter.write_str("Interim(..)"),
            Self::Final { language, .. } => formatter
                .debug_struct("Final")
                .field("language", language)
                .finish_non_exhaustive(),
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum Event {
    /// The setup was taken; sound may follow.
    Ready,
    Heard(Heard),
    TurnOver,
    GoAway,
    Usage(Usage),
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Content {
    interim_input_transcription: Option<Transcription>,
    input_transcription: Option<Transcription>,
    #[serde(default)]
    turn_complete: bool,
    #[serde(default)]
    generation_complete: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Transcription {
    text: Option<String>,
    language_code: Option<String>,
}

/// `None` only when the text is not JSON.
pub fn read(text: &str) -> Option<Vec<Event>> {
    let message: Map<String, Value> = serde_json::from_str(text).ok()?;
    let mut events = Vec::new();
    if message.contains_key("setupComplete") {
        events.push(Event::Ready);
    }
    if let Some(content) = message
        .get("serverContent")
        .and_then(|v| Content::deserialize(v).ok())
    {
        events.extend(content.events());
    }
    if message.contains_key("goAway") {
        events.push(Event::GoAway);
    }
    if let Some(usage) = message
        .get("usageMetadata")
        .and_then(|v| Usage::deserialize(v).ok())
    {
        events.push(Event::Usage(usage));
    }
    Some(events)
}

impl Content {
    fn events(self) -> Vec<Event> {
        let interim = self
            .interim_input_transcription
            .and_then(|t| t.text)
            .filter(|text| !text.is_empty())
            .map(|text| Event::Heard(Heard::Interim(text)));
        // A final with no text is one a voice edit emptied, so it still counts.
        let last = self.input_transcription.map(|t| {
            Event::Heard(Heard::Final {
                text: t.text.unwrap_or_default(),
                language: t.language_code.filter(|code| !code.is_empty()),
            })
        });
        let over = (self.turn_complete || self.generation_complete).then_some(Event::TurnOver);
        interim.into_iter().chain(last).chain(over).collect()
    }
}

/// Everything heard so far: final words, then the guess at the words still being said.
pub struct Transcript {
    mode: Mode,
    settled: String,
    interim: String,
    language: Option<String>,
}

impl fmt::Debug for Transcript {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("Transcript")
            .field("mode", &self.mode)
            .field("settled", &self.settled.len())
            .field("interim", &self.interim.len())
            .field("language", &self.language)
            .finish()
    }
}

impl Transcript {
    pub const fn new(mode: Mode) -> Self {
        Self {
            mode,
            settled: String::new(),
            interim: String::new(),
            language: None,
        }
    }

    pub fn hear(&mut self, heard: Heard) {
        match heard {
            Heard::Interim(text) => self.revise(text),
            Heard::Final { text, language } => self.settle(text, language),
        }
    }

    pub fn settled(&self) -> &str {
        &self.settled
    }

    pub fn interim(&self) -> &str {
        &self.interim
    }

    /// The last language the provider named.
    pub fn language(&self) -> Option<&str> {
        self.language.as_deref()
    }

    pub fn text(&self) -> String {
        let mut all = String::with_capacity(self.settled.len() + self.interim.len() + 1);
        all.push_str(&self.settled);
        join(&mut all, &self.interim);
        all
    }

    /// The provider does not say whether an interim is the whole utterance so far or only its next
    /// piece. One that goes on from the last, allowing its last word to change, is the whole; any
    /// other is a piece, joined as it came, spaces included.
    fn revise(&mut self, text: String) {
        let previous = self.interim.as_str();
        let stem = previous
            .trim_end()
            .rsplit_once(char::is_whitespace)
            .map_or("", |(stem, _)| stem.trim_end());
        if text.starts_with(previous) || (!stem.is_empty() && text.starts_with(stem)) {
            self.interim = text;
        } else {
            self.interim.push_str(&text);
        }
    }

    fn settle(&mut self, text: String, language: Option<String>) {
        self.interim.clear();
        if language.is_some() {
            self.language = language;
        }
        match self.mode {
            Mode::Verbatim => join(&mut self.settled, &text),
            Mode::Smart => self.settled = text,
        }
    }
}

/// One space between pieces that do not bring their own.
fn join(into: &mut String, piece: &str) {
    if piece.trim().is_empty() {
        return;
    }
    if !into.is_empty()
        && !into.ends_with(char::is_whitespace)
        && !piece.starts_with(char::is_whitespace)
    {
        into.push(' ');
    }
    into.push_str(piece);
}
