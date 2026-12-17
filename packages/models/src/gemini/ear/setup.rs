//! The first message of an ear's connection: speech in, its words out as text, no tools and no
//! instructions, which the transcription model does not take.

use std::collections::HashSet;

use serde_json::{Map, Value, json};

/// The provider takes at most this many vocabulary terms.
pub const VOCABULARY_LIMIT: usize = 1_000;
/// The provider does best with about this many terms, so callers put the likeliest first.
pub const VOCABULARY_AIM: usize = 100;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Mode {
    /// Each final is the next piece of what was said, word for word.
    #[default]
    Verbatim,
    /// Each final is the whole cleaned text so far, and spoken instructions such as "delete that"
    /// become edits to it instead of words.
    Smart,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Detection {
    /// The provider hears where speech ends; ending the stream only flushes a microphone that paused.
    #[default]
    Automatic,
    /// The provider still listens, but ending the stream finalizes at once, when our own detection
    /// hears the speech end.
    Hybrid,
    /// Push to talk: the provider's detection is off, and speech is marked as starting and ending.
    Manual,
}

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum SetupError {
    #[error("the model name is empty or holds characters a model name cannot")]
    Model,
    #[error("`{0}` is not a language code")]
    Language(String),
}

#[derive(Debug, PartialEq, Eq)]
pub struct Setup {
    model: String,
    languages: Vec<String>,
    vocabulary: Vec<String>,
    mode: Mode,
    detection: Detection,
}

#[derive(Debug)]
pub struct SetupBuilder {
    model: String,
    languages: Vec<String>,
    vocabulary: Vec<String>,
    mode: Mode,
    detection: Detection,
}

impl Setup {
    pub fn builder(model: &str) -> SetupBuilder {
        SetupBuilder {
            model: model.to_owned(),
            languages: Vec::new(),
            vocabulary: Vec::new(),
            mode: Mode::default(),
            detection: Detection::default(),
        }
    }

    pub const fn mode(&self) -> Mode {
        self.mode
    }

    pub const fn detection(&self) -> Detection {
        self.detection
    }

    /// Empty when the language is detected as the person speaks.
    pub fn languages(&self) -> &[String] {
        &self.languages
    }

    pub fn vocabulary(&self) -> &[String] {
        &self.vocabulary
    }

    /// Lists left empty are left out, which the provider reads as "none given".
    pub fn message(&self) -> String {
        let mut transcription = Map::new();
        if !self.languages.is_empty() {
            transcription.insert("languageCodes".to_owned(), json!(self.languages));
        }
        if !self.vocabulary.is_empty() {
            transcription.insert("customVocabulary".to_owned(), json!(self.vocabulary));
        }
        let mode = match self.mode {
            Mode::Verbatim => "VERBATIM",
            Mode::Smart => "SMART",
        };
        transcription.insert("mode".to_owned(), json!(mode));
        let mut setup = Map::new();
        setup.insert("model".to_owned(), json!(format!("models/{}", self.model)));
        setup.insert(
            "generationConfig".to_owned(),
            json!({ "responseModalities": ["TEXT"] }),
        );
        match self.detection {
            Detection::Automatic | Detection::Hybrid => {}
            Detection::Manual => {
                setup.insert(
                    "realtimeInputConfig".to_owned(),
                    json!({ "automaticActivityDetection": { "disabled": true } }),
                );
            }
        }
        setup.insert(
            "inputAudioTranscription".to_owned(),
            Value::Object(transcription),
        );
        json!({ "setup": setup }).to_string()
    }
}

impl SetupBuilder {
    /// Language codes such as `en-US`, likeliest first. With none, the language is detected.
    #[must_use]
    pub fn languages<'a>(mut self, codes: impl IntoIterator<Item = &'a str>) -> Self {
        self.languages
            .extend(codes.into_iter().map(|code| code.trim().to_owned()));
        self
    }

    /// Names the person may say, likeliest first: past `VOCABULARY_LIMIT` distinct terms, the rest are
    /// dropped. Spaces are trimmed, and a term repeated in other letter case counts once.
    #[must_use]
    pub fn vocabulary<'a>(mut self, terms: impl IntoIterator<Item = &'a str>) -> Self {
        self.vocabulary.extend(terms.into_iter().map(one_line));
        self
    }

    #[must_use]
    pub fn mode(mut self, mode: Mode) -> Self {
        self.mode = mode;
        self
    }

    #[must_use]
    pub fn detection(mut self, detection: Detection) -> Self {
        self.detection = detection;
        self
    }

    pub fn build(self) -> Result<Setup, SetupError> {
        if !model_name(&self.model) {
            return Err(SetupError::Model);
        }
        Ok(Setup {
            model: self.model,
            languages: languages(self.languages)?,
            vocabulary: vocabulary(self.vocabulary),
            mode: self.mode,
            detection: self.detection,
        })
    }
}

fn model_name(name: &str) -> bool {
    !name.is_empty()
        && name
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '.')
}

fn languages(codes: Vec<String>) -> Result<Vec<String>, SetupError> {
    let mut seen = HashSet::new();
    let mut kept = Vec::new();
    for code in codes {
        if !language_code(&code) {
            return Err(SetupError::Language(code));
        }
        if seen.insert(code.to_ascii_lowercase()) {
            kept.push(code);
        }
    }
    Ok(kept)
}

/// The shape of a BCP-47 tag: a language of two or three letters, then subtags of one to eight
/// letters or digits.
fn language_code(code: &str) -> bool {
    let mut parts = code.split('-');
    let language = parts.next().unwrap_or_default();
    (2..=3).contains(&language.len())
        && language.chars().all(|c| c.is_ascii_alphabetic())
        && parts.all(|part| {
            (1..=8).contains(&part.len()) && part.chars().all(|c| c.is_ascii_alphanumeric())
        })
}

fn vocabulary(terms: Vec<String>) -> Vec<String> {
    let mut seen = HashSet::new();
    terms
        .into_iter()
        .filter(|term| !term.is_empty() && seen.insert(term.to_lowercase()))
        .take(VOCABULARY_LIMIT)
        .collect()
}

fn one_line(term: &str) -> String {
    term.split_whitespace().collect::<Vec<_>>().join(" ")
}
