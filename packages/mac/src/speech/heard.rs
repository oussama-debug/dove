use std::sync::atomic::{AtomicBool, Ordering};

use dove_agent::ports::SpeechError;

/// Lets exactly one ending through, whichever comes first: words, a failure, a cancel or the watchdog.
#[derive(Debug, Default)]
pub(crate) struct Once(AtomicBool);

impl Once {
    pub(crate) fn take(&self) -> bool {
        !self.0.swap(true, Ordering::AcqRel)
    }

    pub(crate) fn is_taken(&self) -> bool {
        self.0.load(Ordering::Acquire)
    }
}

/// Keeps the words from before a pause: after one, Speech may start a new hypothesis without them.
#[derive(Debug, Default)]
pub(crate) struct Words {
    earlier: Vec<String>,
    current: Option<Region>,
    untimed: Option<String>,
}

#[derive(Debug)]
struct Region {
    start: f64,
    end: f64,
    text: String,
}

const SAME_REGION_GAP_S: f64 = 0.15;

impl Words {
    /// `timed` is the start of the first and the end of the last segment that has a duration.
    pub(crate) fn update(&mut self, text: &str, timed: Option<(f64, f64)>) -> String {
        let Some((start, end)) = timed else {
            self.untimed = Some(text.to_owned());
            return self.joined();
        };
        let incoming = Region {
            start,
            end,
            text: text.to_owned(),
        };
        if let Some(current) = self.current.take()
            && incoming.start > current.end + SAME_REGION_GAP_S
        {
            self.earlier.push(current.text);
        }
        self.current = Some(incoming);
        self.untimed = None;
        self.joined()
    }

    pub(crate) fn joined(&self) -> String {
        let mut parts: Vec<&str> = self.earlier.iter().map(String::as_str).collect();
        let current = self.current.as_ref().map(|region| region.text.as_str());
        match (current, self.untimed.as_deref()) {
            (Some(now), Some(guess)) if guess.starts_with(now) => parts.push(guess),
            (Some(now), Some(guess)) if now.starts_with(guess) || now == guess => parts.push(now),
            (Some(now), Some(guess)) => parts.extend([now, guess]),
            (Some(now), None) => parts.push(now),
            (None, Some(guess)) => parts.push(guess),
            (None, None) => {}
        }
        parts.retain(|part| !part.trim().is_empty());
        parts.join(" ")
    }
}

const ASSISTANT: &str = "kAFAssistantErrorDomain";
const SPEECH: &str = "SFSpeechErrorDomain";
const LOCAL_SPEECH: &str = "kLSRErrorDomain";

/// Apple's own error for a finished task, as the engine should read it.
pub(crate) fn failure(domain: &str, code: i64) -> SpeechError {
    match (domain, code) {
        (ASSISTANT, 216 | 301) => SpeechError::Interrupted,
        // Also what a microphone that is not allowed gives: macOS hands over silence, not an error.
        (ASSISTANT, 1110) => SpeechError::NothingHeard,
        (SPEECH, 4) | (LOCAL_SPEECH, 300) => SpeechError::NoModel,
        // Dictation is turned off in the system settings.
        (LOCAL_SPEECH, 201) => SpeechError::TurnedOff,
        _ => SpeechError::Unavailable,
    }
}

#[cfg(test)]
mod tests {
    use dove_agent::ports::SpeechError;

    use crate::speech::heard::{Once, Words, failure};

    #[test]
    fn once_lets_only_the_first_ending_through() {
        let gate = Once::default();
        assert!(!gate.is_taken());
        assert!(gate.take());
        assert!(!gate.take());
        assert!(gate.is_taken());
    }

    #[test]
    fn a_revision_of_the_same_words_replaces_them() {
        let mut words = Words::default();
        words.update("open", Some((0.0, 0.4)));
        assert_eq!(words.update("open notes", Some((0.0, 0.9))), "open notes");
    }

    #[test]
    fn words_after_a_pause_keep_the_words_before_it() {
        let mut words = Words::default();
        words.update("open notes", Some((0.0, 0.9)));
        assert_eq!(
            words.update("and new note", Some((2.0, 2.8))),
            "open notes and new note"
        );
    }

    #[test]
    fn adjacent_results_count_as_one_region() {
        let mut words = Words::default();
        words.update("open notes", Some((0.0, 0.9)));
        assert_eq!(
            words.update("open notes now", Some((0.95, 1.3))),
            "open notes now"
        );
    }

    #[test]
    fn an_untimed_guess_that_extends_the_words_wins() {
        let mut words = Words::default();
        words.update("open", Some((0.0, 0.4)));
        assert_eq!(words.update("open notes", None), "open notes");
    }

    #[test]
    fn an_untimed_guess_for_new_words_is_added() {
        let mut words = Words::default();
        words.update("open notes", Some((0.0, 0.9)));
        assert_eq!(words.update("then", None), "open notes then");
    }

    #[test]
    fn nothing_said_gives_no_words() {
        let mut words = Words::default();
        assert_eq!(words.joined(), "");
        assert_eq!(words.update(" ", None), "");
    }

    #[test]
    fn apple_errors_map_to_what_the_engine_can_say() {
        assert_eq!(
            failure("kAFAssistantErrorDomain", 216),
            SpeechError::Interrupted
        );
        assert_eq!(
            failure("kAFAssistantErrorDomain", 1110),
            SpeechError::NothingHeard
        );
        assert_eq!(failure("SFSpeechErrorDomain", 4), SpeechError::NoModel);
        assert_eq!(failure("kLSRErrorDomain", 300), SpeechError::NoModel);
        assert_eq!(failure("kLSRErrorDomain", 201), SpeechError::TurnedOff);
        assert_eq!(
            failure("NSOSStatusErrorDomain", -1),
            SpeechError::Unavailable
        );
    }
}
