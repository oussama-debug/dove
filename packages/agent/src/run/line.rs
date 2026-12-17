use std::time::{Duration, Instant};

use crate::ports::Turn;
use crate::run::engine::{ANSWER_LIMIT, Cx, Effect, Run, Talking};
use crate::run::think::{Mind, Phrase, Thinking, turn};

/// Sent with the screen when the model has said nothing for `ANSWER_LIMIT`.
const NUDGE: &str = "No answer came yet; the request above still stands. Here is the screen now: go on with it, or say it is done.";

/// shortcut: whether a call's own turn ends before the answer to it is unproven, so its first end
/// opens this grace instead of closing the exchange; drop the grace once the order is seen live.
const GRACE: Duration = Duration::from_secs(6);

/// What an exchange answers: a phrase the person may still add to, or the whole request.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Exchange {
    Phrase,
    Final,
}

/// A turn end an open exchange may still get that is not its answer's.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Owed {
    No,
    /// A call in it was answered at once: the turn that made the call may end once more.
    Yes,
    /// The request's end went out while an earlier end was unanswered: that end's turn ends first,
    /// whatever calls it makes, or both answers end as one turn.
    End,
    /// Such an end came: another one, or none by then, closes the exchange.
    Grace(Instant),
}

/// The model answers one exchange at a time: from an end sent to it until its turn is over. A
/// phrase's end asked for meanwhile waits behind; the request's own end never waits, as the sound
/// must not stay open on the model. A claim to be done holds only for the words it answered: any
/// later end, plan or question drops it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Line {
    #[default]
    Idle,
    /// Nothing is open, and the latest answer claimed the request done with nothing said since.
    Claimed,
    Open {
        kind: Exchange,
        owed: Owed,
        claimed: bool,
    },
    /// A phrase's end waits for the open exchange.
    Behind { open: Exchange, owed: Owed },
}

impl Line {
    /// The exchange to send now, if any.
    #[must_use]
    pub(crate) const fn end(self, kind: Exchange) -> (Self, Option<Exchange>) {
        match (self, kind) {
            (Self::Idle | Self::Claimed, _) => (
                Self::Open {
                    kind,
                    owed: Owed::No,
                    claimed: false,
                },
                Some(kind),
            ),
            (Self::Open { .. } | Self::Behind { .. }, Exchange::Final) => (
                Self::Open {
                    kind: Exchange::Final,
                    owed: Owed::End,
                    claimed: false,
                },
                Some(Exchange::Final),
            ),
            (
                Self::Open {
                    kind: open, owed, ..
                }
                | Self::Behind { open, owed },
                Exchange::Phrase,
            ) => (Self::Behind { open, owed }, None),
        }
    }

    /// A phrase's end goes out only into a quiet: sent while the person speaks it would cut their
    /// words, and their next quiet ends the phrase anyway.
    #[must_use]
    pub(crate) const fn close(self, quiet: bool) -> (Self, Option<Exchange>) {
        match self {
            Self::Idle | Self::Open { claimed: false, .. } => (Self::Idle, None),
            Self::Claimed | Self::Open { claimed: true, .. } => (Self::Claimed, None),
            Self::Behind { .. } if !quiet => (Self::Idle, None),
            Self::Behind { .. } => (
                Self::Open {
                    kind: Exchange::Phrase,
                    owed: Owed::No,
                    claimed: false,
                },
                Some(Exchange::Phrase),
            ),
        }
    }

    /// A call came: any end owed before it was its turn's, but not an earlier end's; and a claim is
    /// kept only if it makes one.
    #[must_use]
    pub(crate) const fn answered(self, claimed: bool) -> Self {
        let owed = match self.owed() {
            Owed::End => Owed::End,
            Owed::No | Owed::Yes | Owed::Grace(_) => Owed::No,
        };
        match self {
            Self::Idle => Self::Idle,
            Self::Claimed if claimed => Self::Claimed,
            Self::Claimed => Self::Idle,
            Self::Open { kind, .. } => Self::Open {
                kind,
                owed,
                claimed,
            },
            Self::Behind { open, .. } => Self::Behind { open, owed },
        }
    }

    /// The model began an answer: a grace ends, so the answer's own turn end closes the exchange.
    /// Words are no answer to a call, so an end still owed stays owed.
    #[must_use]
    pub(crate) const fn answering(self) -> Self {
        match self.owed() {
            Owed::Grace(_) => self.owe(Owed::No),
            Owed::No | Owed::Yes | Owed::End => self,
        }
    }

    /// An earlier end's turn stays owed until it comes: a call answered at once does not replace it.
    #[must_use]
    pub(crate) const fn owe(self, owed: Owed) -> Self {
        let owed = match (self.owed(), owed) {
            (Owed::End, Owed::Yes) => Owed::End,
            (_, owed) => owed,
        };
        match self {
            Self::Idle | Self::Claimed => self,
            Self::Open { kind, claimed, .. } => Self::Open {
                kind,
                owed,
                claimed,
            },
            Self::Behind { open, .. } => Self::Behind { open, owed },
        }
    }

    pub(crate) const fn owed(self) -> Owed {
        match self {
            Self::Idle | Self::Claimed => Owed::No,
            Self::Open { owed, .. } | Self::Behind { owed, .. } => owed,
        }
    }

    pub(crate) const fn open(self) -> Option<Exchange> {
        match self {
            Self::Idle | Self::Claimed => None,
            Self::Open { kind: open, .. } | Self::Behind { open, .. } => Some(open),
        }
    }
}

impl Run {
    /// A phrase's quiet, or the end of the speech.
    pub(crate) fn seal(&mut self, kind: Exchange, cx: &mut Cx<'_>) {
        let (line, out) = self.line.end(kind);
        self.line = line;
        if let Some(kind) = out {
            self.submit(kind, cx);
        }
    }

    /// A list read again while the person spoke goes first, so the model plans on the one the
    /// engine holds.
    fn submit(&mut self, kind: Exchange, cx: &mut Cx<'_>) {
        if let Some((front, listed)) = self.rounds.stale.take() {
            let screen = self.screen(front, listed);
            self.tell(turn(screen), cx);
        }
        match kind {
            Exchange::Phrase => {
                self.tell(Turn::Pause, cx);
                if self.phrase == Some(Phrase::Open) {
                    self.phrase = Some(Phrase::Between);
                }
            }
            Exchange::Final => self.tell(Turn::SpeechEnds(self.trail.hush()), cx),
        }
        self.restart(cx.now.at);
    }

    /// With words since the latest end, the request's own end goes out at once; with none, the
    /// latest end's answer is the request's.
    pub(crate) fn speech_ends(&mut self, cx: &mut Cx<'_>) {
        let said = self.phrase != Some(Phrase::Between);
        self.phrase = None;
        if said {
            self.seal(Exchange::Final, cx);
        } else {
            match self.line {
                Line::Open { owed, claimed, .. } => {
                    self.line = Line::Open {
                        kind: Exchange::Final,
                        owed,
                        claimed,
                    };
                }
                // A queued end keeps the phrase open, so nothing unsaid can sit behind one.
                Line::Idle | Line::Claimed | Line::Behind { .. } => {}
            }
        }
        if let Some(chosen) = self.rounds.chosen.take() {
            return self.look(Some(chosen), cx);
        }
        if self.line.open().is_none() && self.idle() {
            if self.words.is_none() {
                // A hold with no new words, and no words from the model, never tells it to go on.
                self.nudged = self.steps;
            }
            self.nothing_to_do(cx);
        }
    }

    /// Words or a screen to go on from open the request's own exchange once the session is ready
    /// and nothing else is open.
    pub(crate) fn request(&mut self, turn: Turn, cx: &mut Cx<'_>) {
        if self.mind == Mind::Ready && self.line.open().is_none() {
            self.line = Line::Open {
                kind: Exchange::Final,
                owed: Owed::No,
                claimed: false,
            };
            self.restart(cx.now.at);
            cx.out.push(Effect::Model(Talking::Think(turn)));
        } else {
            self.thinking = Some(Thinking::Waiting(turn));
        }
    }

    pub(crate) fn unwait(&mut self, cx: &mut Cx<'_>) {
        if let Some(Thinking::Waiting(turn)) = self
            .thinking
            .take_if(|thinking| matches!(thinking, Thinking::Waiting(_)))
        {
            self.request(turn, cx);
        }
    }

    /// The turn that made a call may end before the call's answer: the exchange spans the call.
    pub(crate) fn ended(&mut self, cx: &mut Cx<'_>) {
        if self.calling() {
            return;
        }
        match (self.line.owed(), cx.now.at.checked_add(GRACE)) {
            (Owed::Yes | Owed::End, Some(until)) => self.line = self.line.owe(Owed::Grace(until)),
            (Owed::Yes | Owed::End, None) | (Owed::No | Owed::Grace(_), _) => self.shut(cx),
        }
    }

    /// The request's own exchange over with nothing under way ends the run.
    fn shut(&mut self, cx: &mut Cx<'_>) {
        let closed = self.line.open();
        let (line, out) = self.line.close(self.trail.paused(cx.now.at));
        self.line = line;
        if closed == Some(Exchange::Final) && self.idle() {
            return self.nothing_to_do(cx);
        }
        match out {
            Some(kind) => self.submit(kind, cx),
            None => self.unwait(cx),
        }
    }

    /// A call the model made is not answered yet: its plan runs or waits on the person, or its
    /// outcome waits for the screen to go with it.
    pub(crate) fn calling(&self) -> bool {
        self.call.is_some() || self.rounds.pending.is_some()
    }

    /// Owed while an exchange is open and nothing waits on a call, a question or a pause; a grace
    /// ends sooner.
    pub(crate) fn answer_due(&self) -> Option<Instant> {
        let owed = self.line.open().is_some()
            && !self.calling()
            && self.rounds.question.is_none()
            && self.pause.is_none();
        let limit = self
            .rounds
            .asked_at
            .filter(|_| owed)
            .and_then(|at| at.checked_add(ANSWER_LIMIT))?;
        Some(self.grace().map_or(limit, |grace| grace.min(limit)))
    }

    /// At the answer's due time, a grace that is over closes the exchange. Silence otherwise is
    /// not an end: the request goes out again with the screen as it is now, and the person stops
    /// the run when they choose.
    pub(crate) fn due(&mut self, cx: &mut Cx<'_>) {
        if self.grace().is_some_and(|grace| cx.now.at >= grace) {
            return self.shut(cx);
        }
        self.line = Line::Idle;
        self.rounds.asked_at = None;
        self.look(Some(NUDGE.to_owned()), cx);
    }

    const fn grace(&self) -> Option<Instant> {
        match self.line.owed() {
            Owed::Grace(until) => Some(until),
            Owed::No | Owed::Yes | Owed::End => None,
        }
    }

    /// Anything sent that the model owes an answer to, any word from it, and every wait's end.
    pub(crate) const fn restart(&mut self, at: Instant) {
        self.rounds.asked_at = Some(at);
    }
}
