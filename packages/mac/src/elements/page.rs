use std::time::{Duration, Instant};

use axuielement::AXError;
use dove_agent::ports::Page;

/// The setting that makes an app built on a web engine show its page to assistive apps.
pub(crate) const SHOW_PAGE: &str = "AXManualAccessibility";
/// The older setting, for an app that does not know the first. It may answer with an error and
/// still work.
pub(crate) const SHOW_PAGE_OLDER: &str = "AXEnhancedUserInterface";

/// The engine shows the page only after this long without a new ask; each ask starts it again.
const PAGE_DELAY: Duration = Duration::from_millis(2600);
/// A page of a window just brought to the front is built shortly after; it is given this long.
const IN_FRONT: Duration = Duration::from_millis(600);
/// Nothing is asked again this soon after an ask, since every ask restarts the delay.
const ASK_GAP: Duration = Duration::from_secs(3);

/// What the app's front window shows of a web page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Shows {
    NoWindow,
    /// A native window, or a page not built yet.
    NoWebArea,
    /// A web area with nothing in it yet.
    Empty,
    /// A web area with content.
    Page,
}

/// What is remembered of one process once it was asked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Asked {
    /// When the app took the ask; `None` while it has not.
    at: Option<Instant>,
    /// When the ask was first tried.
    tried: Instant,
    /// When a window was first seen without its page.
    missing_since: Option<Instant>,
    shown: bool,
    asked_again: bool,
}

/// What to answer, whether to ask the app now, and what to remember of it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Decision {
    pub(crate) answer: Page,
    pub(crate) ask: bool,
    pub(crate) remember: Option<Asked>,
}

/// The app does not know the setting, so the older one is tried.
pub(crate) fn unknown_setting(error: &AXError) -> bool {
    matches!(
        error,
        AXError::AttributeUnsupported(_) | AXError::NotImplemented
    )
}

/// An ask to make now; it counts only once the app takes it.
fn asking(shows: Shows, now: Instant) -> Decision {
    Decision {
        answer: Page::Coming,
        ask: true,
        remember: Some(Asked {
            at: None,
            tried: now,
            missing_since: window_without_page(shows, now),
            shown: false,
            asked_again: false,
        }),
    }
}

fn answering(answer: Page, remember: Option<Asked>) -> Decision {
    Decision {
        answer,
        ask: false,
        remember,
    }
}

/// Time with no window does not count as a page missing: the page is built once a window is there.
fn window_without_page(shows: Shows, now: Instant) -> Option<Instant> {
    (shows != Shows::NoWindow).then_some(now)
}

/// The app took the ask made at `now`.
pub(crate) fn took(asked: Asked, now: Instant) -> Asked {
    Asked {
        at: Some(now),
        ..asked
    }
}

/// Whether the app took the ask: the setting answered without error, or the older one answered
/// with the error it gives while it still works.
pub(crate) fn taken(newer: &Result<(), AXError>, older: Option<&Result<(), AXError>>) -> bool {
    match (newer, older) {
        (Ok(()), _) => true,
        (Err(_), Some(older)) => matches!(older, Ok(()) | Err(AXError::NotImplemented)),
        (Err(_), None) => false,
    }
}

/// One look at an app built on a web engine, never waiting: the caller looks again if it is `Coming`.
pub(crate) fn decide(shows: Shows, asked: Option<Asked>, now: Instant) -> Decision {
    let Some(mut asked) = asked else {
        if shows == Shows::Page {
            return answering(Page::Shown, None);
        }
        return asking(shows, now);
    };
    if shows == Shows::Page {
        asked.shown = true;
        asked.asked_again = false;
        asked.missing_since = None;
        return answering(Page::Shown, Some(asked));
    }
    if asked.missing_since.is_none() {
        asked.missing_since = window_without_page(shows, now);
    }
    let since_ask = now.saturating_duration_since(asked.at.unwrap_or(asked.tried));
    if asked.at.is_none() && since_ask < PAGE_DELAY {
        let mut again = asking(shows, now);
        again.remember = Some(asked);
        return again;
    }
    let coming = (asked.at.is_some() && since_ask < PAGE_DELAY)
        || asked
            .missing_since
            .is_some_and(|missing| now.saturating_duration_since(missing) < IN_FRONT);
    if !coming && asked.shown && !asked.asked_again && since_ask >= ASK_GAP {
        let mut again = asking(shows, now);
        if let Some(remembered) = again.remember.as_mut() {
            remembered.shown = true;
            remembered.asked_again = true;
        }
        return again;
    }
    let answer = if coming || shows == Shows::Empty {
        Page::Coming
    } else {
        Page::Nothing
    };
    answering(answer, Some(asked))
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use axuielement::AXError;
    use dove_agent::ports::Page;

    use crate::elements::page::{
        Asked, Decision, SHOW_PAGE, Shows, decide, taken, took, unknown_setting,
    };

    fn ms(value: u64) -> Duration {
        Duration::from_millis(value)
    }

    /// Looks at the app at each time, with what shows then, as one request after another would;
    /// every ask is taken.
    fn looks(start: Instant, at: &[(u64, Shows)]) -> Vec<(Page, bool)> {
        let with: Vec<(u64, Shows, bool)> = at
            .iter()
            .map(|&(after, shows)| (after, shows, true))
            .collect();
        looks_taking(start, &with)
    }

    /// As `looks`, with whether the app takes an ask made at that look.
    fn looks_taking(start: Instant, at: &[(u64, Shows, bool)]) -> Vec<(Page, bool)> {
        let mut asked = None;
        at.iter()
            .map(|&(after, shows, takes)| {
                let now = start + ms(after);
                let Decision {
                    answer,
                    ask,
                    remember,
                } = decide(shows, asked, now);
                asked = match remember {
                    Some(remembered) if ask && takes => Some(took(remembered, now)),
                    other => other,
                };
                (answer, ask)
            })
            .collect()
    }

    #[test]
    fn a_page_that_shows_is_never_asked_for() {
        let t = Instant::now();
        assert_eq!(looks(t, &[(0, Shows::Page)]), [(Page::Shown, false)]);
    }

    #[test]
    fn the_first_look_asks_once_and_the_page_is_coming() {
        let t = Instant::now();
        let seen = looks(
            t,
            &[
                (0, Shows::Empty),
                (100, Shows::Empty),
                (2000, Shows::NoWebArea),
                (2700, Shows::Page),
            ],
        );
        assert_eq!(
            seen,
            [
                (Page::Coming, true),
                (Page::Coming, false),
                (Page::Coming, false),
                (Page::Shown, false),
            ]
        );
    }

    #[test]
    fn a_native_window_costs_its_wait_once() {
        let t = Instant::now();
        let seen = looks(
            t,
            &[
                (0, Shows::NoWebArea),
                (2599, Shows::NoWebArea),
                (2600, Shows::NoWebArea),
                (60_000, Shows::NoWebArea),
            ],
        );
        assert_eq!(
            seen,
            [
                (Page::Coming, true),
                (Page::Coming, false),
                (Page::Nothing, false),
                (Page::Nothing, false),
            ]
        );
    }

    #[test]
    fn no_window_after_the_delay_is_nothing_but_an_empty_page_is_still_coming() {
        let t = Instant::now();
        assert_eq!(
            looks(t, &[(0, Shows::NoWindow), (3000, Shows::NoWindow)]),
            [(Page::Coming, true), (Page::Nothing, false)]
        );
        assert_eq!(
            looks(t, &[(0, Shows::Empty), (9000, Shows::Empty)]),
            [(Page::Coming, true), (Page::Coming, false)]
        );
    }

    #[test]
    fn a_page_missing_after_it_showed_gets_a_moment_before_it_is_asked_for_again() {
        let t = Instant::now();
        let seen = looks(
            t,
            &[
                (0, Shows::NoWebArea),
                (2700, Shows::Page),
                (10_000, Shows::NoWebArea),
                (10_599, Shows::NoWebArea),
                (10_600, Shows::NoWebArea),
                (11_000, Shows::NoWebArea),
                (13_300, Shows::NoWebArea),
                (20_000, Shows::NoWebArea),
            ],
        );
        assert_eq!(
            seen,
            [
                (Page::Coming, true),
                (Page::Shown, false),
                (Page::Coming, false),
                (Page::Coming, false),
                (Page::Coming, true),
                (Page::Coming, false),
                (Page::Nothing, false),
                (Page::Nothing, false),
            ]
        );
    }

    #[test]
    fn nothing_is_asked_again_within_three_seconds_of_an_ask() {
        let t = Instant::now();
        let seen = looks(
            t,
            &[
                (0, Shows::NoWebArea),
                (100, Shows::Page),
                (200, Shows::NoWebArea),
                (2900, Shows::NoWebArea),
                (3000, Shows::NoWebArea),
            ],
        );
        assert_eq!(
            seen.iter().map(|&(_, ask)| ask).collect::<Vec<_>>(),
            [true, false, false, false, true]
        );
    }

    #[test]
    fn a_page_that_shows_again_may_be_asked_for_again_later() {
        let t = Instant::now();
        let seen = looks(
            t,
            &[
                (0, Shows::NoWebArea),
                (2700, Shows::Page),
                (10_000, Shows::NoWebArea),
                (10_600, Shows::NoWebArea),
                (12_000, Shows::Page),
                (20_000, Shows::NoWebArea),
                (20_600, Shows::NoWebArea),
            ],
        );
        assert_eq!(
            seen.iter().map(|&(_, ask)| ask).collect::<Vec<_>>(),
            [true, false, false, true, false, false, true]
        );
    }

    #[test]
    fn what_is_remembered_starts_at_the_ask() {
        let t = Instant::now();
        let first = decide(Shows::NoWindow, None, t);
        assert!(first.remember.is_some());
        assert_eq!(decide(Shows::Page, None, t).remember, None::<Asked>);
    }

    #[test]
    fn only_an_unknown_setting_tries_the_older_one() {
        assert!(unknown_setting(&AXError::AttributeUnsupported(
            SHOW_PAGE.to_owned()
        )));
        assert!(unknown_setting(&AXError::NotImplemented));
        assert!(!unknown_setting(&AXError::CannotComplete));
        assert!(!unknown_setting(&AXError::APIDisabled));
    }

    #[test]
    fn an_ask_the_app_did_not_take_is_tried_at_the_next_look_for_a_while() {
        let t = Instant::now();
        let seen = looks_taking(
            t,
            &[
                (0, Shows::NoWindow, false),
                (300, Shows::NoWebArea, false),
                (2599, Shows::NoWebArea, false),
                (2600, Shows::NoWebArea, false),
                (3000, Shows::Empty, false),
            ],
        );
        assert_eq!(
            seen,
            [
                (Page::Coming, true),
                (Page::Coming, true),
                (Page::Coming, true),
                (Page::Nothing, false),
                (Page::Coming, false),
            ]
        );
    }

    #[test]
    fn a_taken_ask_after_failed_tries_starts_the_page_delay() {
        let t = Instant::now();
        let seen = looks_taking(
            t,
            &[
                (0, Shows::NoWindow, false),
                (1000, Shows::NoWebArea, true),
                (3500, Shows::NoWebArea, true),
                (3600, Shows::NoWebArea, true),
            ],
        );
        assert_eq!(
            seen,
            [
                (Page::Coming, true),
                (Page::Coming, true),
                (Page::Coming, false),
                (Page::Nothing, false),
            ]
        );
    }

    #[test]
    fn time_with_no_window_does_not_count_as_a_page_missing() {
        let t = Instant::now();
        let seen = looks(
            t,
            &[
                (0, Shows::NoWindow),
                (5000, Shows::NoWebArea),
                (5599, Shows::NoWebArea),
                (5600, Shows::NoWebArea),
            ],
        );
        assert_eq!(
            seen,
            [
                (Page::Coming, true),
                (Page::Coming, false),
                (Page::Coming, false),
                (Page::Nothing, false),
            ]
        );
    }

    #[test]
    fn an_ask_is_taken_when_it_answers_or_the_older_setting_says_not_implemented() {
        let unknown = Err(AXError::AttributeUnsupported(SHOW_PAGE.to_owned()));
        assert!(taken(&Ok(()), None));
        assert!(taken(&unknown, Some(&Ok(()))));
        assert!(taken(&unknown, Some(&Err(AXError::NotImplemented))));
        assert!(!taken(&unknown, Some(&Err(AXError::CannotComplete))));
        assert!(!taken(&Err(AXError::CannotComplete), None));
        assert!(!taken(&unknown, None));
    }
}
