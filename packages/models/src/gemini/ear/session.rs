//! One listening session, decided with no connection or clock of its own: what goes out, what the
//! person hears, and when to connect, hang up or give up. `live` runs it on a thread.
//!
//! The provider's own detection is off: the gate hears where speech starts and ends, only speech is
//! sent, and each utterance is marked at both ends. Its sound is kept until its final words come, to
//! send again on a new connection if the old one is lost before them.

use std::collections::VecDeque;
use std::fmt;
use std::sync::Arc;
use std::time::{Duration, Instant};

use dove_agent::ports::Dollars;
use dove_runtime::ear::{
    self as port, EarError, Edge, Gate, Order, Phrase, Sound, Vocabulary, Why, lasting,
};

use crate::gemini::ear::MODEL;
use crate::gemini::ear::fault::{Kind, Retry, classify};
use crate::gemini::ear::heard::{self, Event, Transcript};
use crate::gemini::ear::price::{cost, estimate};
use crate::gemini::ear::setup::{Detection, Mode, Setup, SetupError};
use crate::gemini::ear::sound::{PIECE_BYTES, sound, speech_ends, speech_starts};
use crate::gemini::fault::Ending;

/// The provider closes a connection that sent nothing for 120 s, and pings do not count. Silence is
/// never streamed, so a connection with nothing to send is hung up before, and a new one opens when
/// speech starts.
pub const IDLE_HANG_UP: Duration = Duration::from_secs(90);
/// The provider ends a connection after 10 minutes; one with nothing pending is replaced before.
pub const MOST_AGE: Duration = Duration::from_secs(9 * 60);
pub const SETUP_WAIT: Duration = Duration::from_secs(10);
/// After a stop, how long the last final words are waited for.
pub const STOP_WAIT: Duration = Duration::from_secs(2);
/// A connection lost after this long open was steady: the pauses before trying again start over.
pub const STEADY: Duration = Duration::from_secs(10);
/// The pause before each try after temporary losses in a row; past the last, the session ends.
pub const PAUSES: [Duration; 4] = [
    Duration::ZERO,
    Duration::from_millis(250),
    Duration::from_secs(1),
    Duration::from_secs(4),
];
/// Sound kept from before speech starts, so its first sound is not cut.
pub const LEAD_IN: usize = 3 * PIECE_BYTES;
/// The most sound one utterance keeps: 10 s.
pub const HELD_LIMIT: usize = 100 * PIECE_BYTES;

/// What the session asks of whoever holds the connection, in order.
#[derive(PartialEq, Eq)]
pub enum Act {
    /// Connect, then say `dialed`, or `lost` with why not.
    Dial,
    Send(String),
    Tell(port::Heard),
    /// Close the connection on purpose.
    HangUp,
    Spent(Dollars),
    /// Nothing follows.
    End,
}

impl fmt::Debug for Act {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Dial => formatter.write_str("Dial"),
            Self::Send(text) => write!(formatter, "Send({} bytes)", text.len()),
            Self::Tell(heard) => formatter.debug_tuple("Tell").field(heard).finish(),
            Self::HangUp => formatter.write_str("HangUp"),
            Self::Spent(cost) => formatter.debug_tuple("Spent").field(cost).finish(),
            Self::End => formatter.write_str("End"),
        }
    }
}

#[derive(Debug)]
pub struct Options {
    pub model: Box<str>,
    /// Language codes such as `en-US`, likeliest first; with none, the language is detected.
    pub languages: Vec<String>,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            model: MODEL.into(),
            languages: Vec::new(),
        }
    }
}

impl Options {
    pub(in crate::gemini::ear) fn setup(
        &self,
        vocabulary: &Vocabulary,
    ) -> Result<Setup, SetupError> {
        Setup::builder(&self.model)
            .languages(self.languages.iter().map(String::as_str))
            .vocabulary(vocabulary.terms())
            .detection(Detection::Manual)
            .build()
    }
}

#[derive(Clone, Copy, Debug)]
enum Line {
    Off,
    /// Dialled, or its setup sent, and not yet ready.
    Opening {
        since: Instant,
    },
    Open {
        since: Instant,
        /// When the last message went out.
        sent: Instant,
        /// The provider said it will close this connection soon.
        leaving: bool,
    },
}

struct Utterance {
    /// When its first loud sound was captured.
    spoken: Instant,
    held: Vec<u8>,
    /// How much of `held` this connection was sent.
    sent: usize,
    /// Its start was marked on this connection.
    marked: bool,
    /// Its end was marked on this connection: only its final words are awaited.
    closed: bool,
    speaking: bool,
}

impl Utterance {
    fn hold(&mut self, bytes: &[u8]) {
        self.held.extend_from_slice(bytes);
        let over = self.held.len().saturating_sub(HELD_LIMIT);
        if over > 0 {
            self.held.drain(..over);
            self.sent = self.sent.saturating_sub(over);
        }
    }

    /// The provider has the words of all that was sent: only the rest is sent again.
    fn forget_sent(&mut self) {
        self.held.drain(..self.sent);
        self.sent = 0;
    }
}

impl fmt::Debug for Utterance {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("Utterance")
            .field("held", &self.held.len())
            .field("sent", &self.sent)
            .field("marked", &self.marked)
            .field("closed", &self.closed)
            .field("speaking", &self.speaking)
            .finish_non_exhaustive()
    }
}

/// What this connection used, for an estimate when the provider's count never comes.
#[derive(Debug, Default)]
struct Bill {
    sound: usize,
    text: usize,
    counted: bool,
}

#[derive(Debug)]
pub struct Session {
    options: Arc<Options>,
    vocabulary: Vocabulary,
    gate: Gate,
    line: Line,
    losses: usize,
    not_before: Option<Instant>,
    lead_in: VecDeque<Sound>,
    lead_in_bytes: usize,
    utterance: Option<Utterance>,
    transcript: Transcript,
    stopping: Option<Instant>,
    bill: Bill,
    over: bool,
}

impl Session {
    pub fn new(options: Arc<Options>, vocabulary: Vocabulary) -> Self {
        Self {
            options,
            vocabulary,
            gate: Gate::new(),
            line: Line::Off,
            losses: 0,
            not_before: None,
            lead_in: VecDeque::new(),
            lead_in_bytes: 0,
            utterance: None,
            transcript: Transcript::new(Mode::Verbatim),
            stopping: None,
            bill: Bill::default(),
            over: false,
        }
    }

    pub fn order(&mut self, order: Order, now: Instant) -> Vec<Act> {
        if self.over {
            return Vec::new();
        }
        match order {
            Order::Sound(piece) => self.sound(piece, now),
            Order::Vocabulary(vocabulary) => {
                // The provider takes it only in a setup, so it counts from the next connection.
                self.vocabulary = vocabulary;
                Vec::new()
            }
            Order::Stop => self.stop(now),
        }
    }

    /// The connection was made: its setup goes first.
    pub fn dialed(&mut self, now: Instant) -> Vec<Act> {
        if self.over {
            return Vec::new();
        }
        self.line = Line::Opening { since: now };
        match self.options.setup(&self.vocabulary) {
            Ok(setup) => vec![Act::Send(setup.message())],
            Err(_) => self.finish(Why::Failed(EarError::BadSetup)),
        }
    }

    /// A message from the provider.
    pub fn heard(&mut self, text: &str, now: Instant) -> Vec<Act> {
        if self.over {
            return Vec::new();
        }
        let Some(events) = heard::read(text) else {
            return self.lost(&Ending::Garbled, now);
        };
        let mut acts = Vec::new();
        for event in events {
            match event {
                Event::Ready => {
                    if let Line::Opening { .. } = self.line {
                        self.line = Line::Open {
                            since: now,
                            sent: now,
                            leaving: false,
                        };
                        acts.extend(self.flush(now));
                    }
                }
                Event::Heard(words) => acts.extend(self.words(words)),
                Event::TurnOver => self.settled(),
                Event::GoAway => {
                    if let Line::Open { leaving, .. } = &mut self.line {
                        *leaving = true;
                    }
                }
                Event::Usage(usage) => {
                    self.bill.counted = true;
                    acts.push(Act::Spent(cost(&usage)));
                }
            }
        }
        acts
    }

    /// The connection ended, or was never made.
    pub fn lost(&mut self, ending: &Ending, now: Instant) -> Vec<Act> {
        if self.over {
            return Vec::new();
        }
        if matches!(self.line, Line::Open { since, .. } if now.duration_since(since) >= STEADY) {
            self.losses = 0;
        }
        let mut acts = self.close_line();
        let fault = classify(ending);
        let error = match fault.kind {
            Kind::Failed(error) => error,
            Kind::Finished | Kind::Idle => EarError::Unexpected,
        };
        match fault.retry {
            Retry::OnDemand => {}
            Retry::Temporary => {
                self.losses += 1;
                let Some(pause) = self.losses.checked_sub(1).and_then(|n| PAUSES.get(n)) else {
                    acts.extend(self.finish(Why::Failed(error)));
                    return acts;
                };
                self.not_before = Some(now + *pause);
            }
            Retry::Permanent => {
                acts.extend(self.finish(Why::Failed(error)));
                return acts;
            }
        }
        acts.extend(self.pump(now));
        acts
    }

    /// Time passed: what is due now.
    pub fn tick(&mut self, now: Instant) -> Vec<Act> {
        if self.over {
            return Vec::new();
        }
        if let Some(deadline) = self.stopping
            && (self.utterance.is_none() || now >= deadline)
        {
            return self.finish(Why::Stopped);
        }
        match self.line {
            Line::Opening { since } if now.duration_since(since) >= SETUP_WAIT => {
                return self.lost(&Ending::Lost, now);
            }
            Line::Open {
                since,
                sent,
                leaving,
            } => {
                let pending = self.utterance.is_some();
                let idle = now.duration_since(sent) >= IDLE_HANG_UP;
                let old = leaving || now.duration_since(since) >= MOST_AGE;
                if idle || (old && !pending) {
                    // Words that have not come after so long never will.
                    if idle && self.utterance.as_ref().is_some_and(|u| u.closed) {
                        self.utterance = None;
                    }
                    return self.close_line();
                }
            }
            Line::Off | Line::Opening { .. } => {}
        }
        self.pump(now)
    }

    /// Whether words may come at any moment, so the connection is read without pause.
    pub const fn eager(&self) -> bool {
        match self.line {
            Line::Off => false,
            Line::Opening { .. } => true,
            Line::Open { .. } => self.utterance.is_some() || self.stopping.is_some(),
        }
    }

    /// The listener let go: what the open connection used, when the provider never said.
    pub fn dropped(&mut self) -> Option<Dollars> {
        if matches!(self.line, Line::Off) {
            return None;
        }
        self.line = Line::Off;
        self.bill()
    }

    fn sound(&mut self, piece: Sound, now: Instant) -> Vec<Act> {
        if self.stopping.is_some() {
            return Vec::new();
        }
        for edge in self.gate.hear(&piece) {
            match edge {
                Edge::Started(at) => self.begin(at),
                Edge::Ended(_) => {
                    if let Some(utterance) = self.utterance.as_mut() {
                        utterance.speaking = false;
                    }
                }
            }
        }
        match self.utterance.as_mut() {
            Some(utterance) if utterance.speaking => utterance.hold(piece.bytes()),
            Some(_) | None => self.lead(piece),
        }
        self.pump(now)
    }

    /// Speech started. One whose end was not marked yet goes on, the pause included, so nothing said
    /// while the connection opens is lost.
    fn begin(&mut self, at: Instant) {
        let mut lead_in = Vec::with_capacity(self.lead_in_bytes);
        for piece in self.lead_in.drain(..) {
            lead_in.extend_from_slice(piece.bytes());
        }
        self.lead_in_bytes = 0;
        if let Some(utterance) = self.utterance.as_mut()
            && !utterance.closed
        {
            utterance.speaking = true;
            utterance.hold(&lead_in);
            return;
        }
        self.utterance = Some(Utterance {
            spoken: at,
            held: lead_in,
            sent: 0,
            marked: false,
            closed: false,
            speaking: true,
        });
        self.transcript = Transcript::new(Mode::Verbatim);
    }

    fn lead(&mut self, piece: Sound) {
        self.lead_in_bytes += piece.bytes().len();
        self.lead_in.push_back(piece);
        while let Some(first) = self.lead_in.front()
            && self.lead_in_bytes - first.bytes().len() >= LEAD_IN
        {
            self.lead_in_bytes -= first.bytes().len();
            self.lead_in.pop_front();
        }
    }

    fn words(&mut self, words: heard::Heard) -> Option<Act> {
        self.losses = 0;
        let spoken = self.utterance.as_ref().map(|u| u.spoken);
        let heard::Heard::Final { text, .. } = &words else {
            self.transcript.hear(words);
            let guess = Phrase::new(self.transcript.text(), spoken);
            return Some(Act::Tell(port::Heard::Interim(guess)));
        };
        self.bill.text += text.len();
        let phrase = (!text.trim().is_empty()).then(|| Phrase::new(text.as_str(), spoken));
        self.transcript.hear(words);
        self.settled();
        phrase.map(|phrase| Act::Tell(port::Heard::Final(phrase)))
    }

    /// The provider gave the words of what it was sent.
    fn settled(&mut self) {
        match self.utterance.as_mut() {
            Some(utterance) if utterance.closed => self.utterance = None,
            Some(utterance) => utterance.forget_sent(),
            None => {}
        }
    }

    fn stop(&mut self, now: Instant) -> Vec<Act> {
        self.stopping = Some(now + STOP_WAIT);
        if let Some(utterance) = self.utterance.as_mut() {
            utterance.speaking = false;
        }
        self.tick(now)
    }

    fn pump(&mut self, now: Instant) -> Vec<Act> {
        match self.line {
            Line::Off => {
                let due = self.not_before.is_none_or(|at| now >= at);
                if self.utterance.is_some() && due {
                    self.line = Line::Opening { since: now };
                    vec![Act::Dial]
                } else {
                    Vec::new()
                }
            }
            Line::Opening { .. } => Vec::new(),
            Line::Open { .. } => self.flush(now),
        }
    }

    /// Sends what this connection has not had of the utterance, in whole pieces while it goes on.
    fn flush(&mut self, now: Instant) -> Vec<Act> {
        let Some(utterance) = self.utterance.as_mut() else {
            return Vec::new();
        };
        if utterance.closed {
            return Vec::new();
        }
        let mut acts = Vec::new();
        if !utterance.marked {
            acts.extend(speech_starts(Detection::Manual).map(Act::Send));
            utterance.marked = true;
        }
        let unsent = utterance.held.len() - utterance.sent;
        let end = if utterance.speaking {
            utterance.sent + unsent / PIECE_BYTES * PIECE_BYTES
        } else {
            utterance.held.len()
        };
        if let Some(fresh) = utterance.held.get(utterance.sent..end) {
            acts.extend(
                fresh
                    .chunks(PIECE_BYTES)
                    .map(|piece| Act::Send(sound(piece))),
            );
        }
        self.bill.sound += end - utterance.sent;
        utterance.sent = end;
        if !utterance.speaking {
            acts.push(Act::Send(speech_ends(Detection::Manual)));
            utterance.closed = true;
        }
        if !acts.is_empty()
            && let Line::Open { sent, .. } = &mut self.line
        {
            *sent = now;
        }
        acts
    }

    /// Hangs up; the utterance is sent again whole on the next connection.
    fn close_line(&mut self) -> Vec<Act> {
        self.line = Line::Off;
        if let Some(utterance) = self.utterance.as_mut() {
            utterance.sent = 0;
            utterance.marked = false;
            utterance.closed = false;
        }
        self.bill()
            .map(Act::Spent)
            .into_iter()
            .chain([Act::HangUp])
            .collect()
    }

    fn finish(&mut self, why: Why) -> Vec<Act> {
        let mut acts = if matches!(self.line, Line::Off) {
            Vec::new()
        } else {
            self.close_line()
        };
        acts.extend([Act::Tell(port::Heard::Ended(why)), Act::End]);
        self.over = true;
        acts
    }

    /// The provider's count, when it never came: on the high side, two bytes of text a token.
    fn bill(&mut self) -> Option<Dollars> {
        let bill = std::mem::take(&mut self.bill);
        let text = u64::try_from(bill.text.div_ceil(2)).unwrap_or(u64::MAX);
        (!bill.counted && bill.sound > 0).then(|| estimate(lasting(bill.sound / 2), text))
    }
}
