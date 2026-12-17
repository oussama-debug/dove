use std::time::{Duration, Instant};

/// The moments the speed targets are measured between, named the same by every part that
/// records one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Mark {
    /// The person pressed the key, or began to speak.
    SpeechStarted,
    /// The person's last word ended.
    SpeechEnded,
    Asked,
    /// The planner's first tool call of the request was complete.
    FirstCall,
    /// An act was handed to the hands.
    ActSent,
    /// The screen first showed what an act did.
    Observed,
    Finished,
    StopAsked,
    Stopped,
    /// The island was on the screen.
    IslandShown,
}

/// The marks of one request, in the order they were recorded.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Timeline {
    marks: Vec<(Mark, Instant)>,
}

impl Timeline {
    pub fn record(&mut self, mark: Mark, at: Instant) {
        self.marks.push((mark, at));
    }

    /// Each `from` paired with the first `to` recorded after it and before the next `from`, as the
    /// time between them. A request's calls run one at a time, so this pairs each act with its own
    /// observation, and an act with none gives no span.
    pub fn spans(&self, from: Mark, to: Mark) -> Vec<Duration> {
        let mut spans = Vec::new();
        let mut start = None;
        for &(mark, at) in &self.marks {
            if mark == from {
                start = Some(at);
            } else if mark == to
                && let Some(start) = start.take()
            {
                spans.push(at.saturating_duration_since(start));
            }
        }
        spans
    }
}
