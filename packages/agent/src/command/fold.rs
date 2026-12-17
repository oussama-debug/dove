use unicode_normalization::UnicodeNormalization;
use unicode_normalization::char::is_combining_mark;

/// Folds case, accents and punctuation, so a said name and a shown label compare equal.
/// Any mark separates words, so a trailing "…" goes.
pub fn fold(text: &str) -> String {
    let mut folded = String::with_capacity(text.len());
    let mut gap = false;
    for character in text
        .nfd()
        .filter(|character| !is_combining_mark(*character))
    {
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

/// A word of the sentence: as said, and folded. Words that fold to nothing are dropped.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Word<'a> {
    pub(crate) said: &'a str,
    pub(crate) folded: String,
}

pub(crate) fn words(sentence: &str) -> Vec<Word<'_>> {
    sentence
        .split_whitespace()
        .map(|said| Word {
            said,
            folded: fold(said),
        })
        .filter(|word| !word.folded.is_empty())
        .collect()
}

pub(crate) fn folded(words: &[Word<'_>]) -> String {
    words
        .iter()
        .map(|word| word.folded.as_str())
        .collect::<Vec<_>>()
        .join(" ")
}

/// The words as said, joined by one space, without the full stop speech puts at the end.
pub(crate) fn said(words: &[Word<'_>]) -> String {
    let mut joined = words
        .iter()
        .map(|word| word.said)
        .collect::<Vec<_>>()
        .join(" ");
    if joined.ends_with('.') {
        joined.pop();
    }
    joined
}
