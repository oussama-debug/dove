use dove_contract::app::Rules;
use dove_contract::run::Consequence;

use crate::policy::Risk;

/// Each risk named by a whole word or phrase of a folded label, in any language's list. Every list
/// counts, so another language can only add a question.
pub(crate) fn risks_in<'a>(folded: &'a str, rules: &'a Rules) -> impl Iterator<Item = Risk> + 'a {
    let navigation = NAVIGATION.contains(&folded);
    rules
        .ask_words
        .lists()
        .values()
        .flatten()
        .filter(move |word| !navigation && whole(folded, word.words.as_str()))
        .map(|word| match word.risk {
            Consequence::Send => Risk::Send,
            Consequence::Pay => Risk::Pay,
            Consequence::Delete => Risk::Delete,
            Consequence::Install => Risk::Install,
            Consequence::Leave => Risk::Leave,
        })
}

/// The phrase stands in the folded label as whole words.
fn whole(folded: &str, phrase: &str) -> bool {
    std::iter::once(0)
        .chain(folded.match_indices(' ').map(|(at, _)| at + 1))
        .filter_map(|at| folded.get(at..)?.strip_prefix(phrase))
        .any(|rest| rest.is_empty() || rest.starts_with(' '))
}

/// Whole labels that only move back or forward, though "forward" alone also sends mail on.
const NAVIGATION: [&str; 2] = ["go back", "go forward"];

/// First words of a label that only show, find or move around, never act for the person.
const HARMLESS_FIRST_WORDS: [&str; 28] = [
    "show",
    "hide",
    "view",
    "search",
    "find",
    "back",
    "previous",
    "home",
    "new",
    "more",
    "menu",
    "filter",
    "sort",
    "expand",
    "collapse",
    "zoom",
    "play",
    "pause",
    "settings",
    "preferences",
    "help",
    "edit",
    "compose",
    "refresh",
    "reload",
    "copy",
    "details",
    "info",
];

/// The folded label starts with a word that is plainly harmless.
pub(crate) fn harmless(folded: &str) -> bool {
    NAVIGATION.contains(&folded)
        || folded
            .split(' ')
            .next()
            .is_some_and(|first| HARMLESS_FIRST_WORDS.contains(&first))
}
