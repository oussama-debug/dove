//! One session: `Conversation` decides every message and every word heard, with no connection of its
//! own, and `Live` runs it on a thread that owns the connection.

use std::collections::{HashMap, HashSet};
use std::sync::mpsc::{self, Receiver, Sender, TryRecvError};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use dove_agent::ports::{
    Busy, CallId, Dollars, ModelError, Outcome, Said, Screen, Session, Text, Turn, Why,
};
use dove_contract::value::ApiKey;
use serde_json::{Value, json};

use super::fault::{Ending, Fault, classify};
use super::link::{Dial, FindKey, Link};
use super::price::cost;
use super::steps::{self, Answer};
use super::wire::{self, Call, Counted, Event, Usage};

/// Sound sent while no connection is open is kept for it up to this much, at the adapter's 16 kHz.
pub const HELD_LIMIT: usize = 10 * 16_000 * 2;
/// How long a read waits before the thread looks for new turns; also the most a turn waits to leave.
const POLL: Duration = Duration::from_millis(10);
const CLOSE_WAIT: Duration = Duration::from_secs(2);
/// shortcut: whether the model answers a phrase while the next activity is open is unproven; the
/// person's later sound waits at most this long for the answer to begin. Drop it once a live trace
/// shows the answer comes either way.
const WAIT: Duration = Duration::from_millis(1_500);
const SETUP_WAIT: Duration = Duration::from_secs(10);
const PAUSES: [Duration; 3] = [
    Duration::ZERO,
    Duration::from_millis(250),
    Duration::from_secs(1),
];

/// What the conversation asks of whoever holds the connection, in order.
#[derive(Debug, PartialEq, Eq)]
pub enum Act {
    Send(String),
    Hear(Said),
    /// Close this connection; the next one starts clean.
    Disconnect,
    /// The session is over; this is what the person hears.
    End(ModelError),
}

#[derive(Debug)]
pub struct Conversation {
    handle: Option<String>,
    /// Sent since the latest handle, so the server may not have them: sent again on the next connection.
    unconfirmed: Vec<String>,
    online: bool,
    /// Bytes of sound sent since the connection was lost, all of them waiting in `unconfirmed`.
    held: usize,
    /// From the start of speech until its answer: the person's words so far, as the provider heard them.
    hearing: Option<String>,
    /// From the start of speech until its end: the person holds the key.
    speaking: bool,
    activity: Activity,
    going_away: bool,
    /// An answer was heard that no handle covers yet: the server could forget it, so losing the
    /// connection now ends the session rather than send the words again.
    answered: bool,
    /// After a cancel: connect again at once, with no handle.
    fresh: bool,
    ready: bool,
    /// Call ids already heard, so a call repeated after a resume never acts twice.
    seen: HashSet<String>,
    plans: HashMap<String, Vec<(String, String)>>,
    said: String,
    /// Connections lost in a row with nothing heard on them; past a few, the session ends.
    losses: usize,
    count: Count,
    sent: Sent,
    /// The model began to answer in this turn, and was told so.
    answering: bool,
    /// The kind of each message to and from the server that orders a turn, in order, until read.
    traced: Vec<Wire>,
}

/// The provider's activity that frames the person's sound.
#[derive(Debug, Default)]
enum Activity {
    #[default]
    Closed,
    /// Sound goes into it, and a pause or the end of speech closes it.
    Open,
    /// A pause ended one and its answer has not begun: later sound waits here, in order.
    Waiting { since: Instant, sound: Vec<Vec<u8>> },
}

/// shortcut: diagnostic only, to learn in which order a call's turn ends; removed with the engine's
/// grace once the order is known.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Wire {
    /// An activity of the person's sound was started.
    Start,
    /// The person's speech or pause was ended.
    End,
    Call,
    /// A call was answered.
    Response,
    /// The model said all of its answer.
    Generated,
    Over,
    /// The provider cut the model's answer short.
    Interrupted,
    /// The provider counted this many tokens of the model's thinking so far.
    Thoughts(u64),
    /// A call was refused, for this kind of reason.
    Malformed(&'static str),
}

/// Where the provider's count of the latest request stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Count {
    Nothing,
    Asked,
    /// Answered, and no usage heard since.
    Answered,
}

/// What the session sent, for an estimate when the provider's count never comes.
#[derive(Debug, Default)]
struct Sent {
    text: usize,
    sound: usize,
    pictures: usize,
    setups: usize,
}

impl Sent {
    /// On the high side of the provider's own count: two characters a token where text runs nearer
    /// four, twice the 32 tokens a second of sound, a thousand tokens a picture, the whole session's
    /// context for the one answer, and two thousand tokens out at the dearest rate.
    fn estimate(&self) -> Dollars {
        let text = self
            .text
            .saturating_add(self.setups.saturating_mul(wire::setup("", None).len()));
        let count = |n: usize| u64::try_from(n).unwrap_or(u64::MAX);
        let (text, sound, pictures) = (
            count(text.div_ceil(2)),
            count(self.sound.div_ceil(500)),
            count(self.pictures.saturating_mul(1_000)),
        );
        let counted = |modality: &str, token_count| Counted {
            modality: modality.to_owned(),
            token_count,
        };
        cost(&Usage {
            prompt_token_count: text.saturating_add(sound).saturating_add(pictures),
            prompt_tokens_details: vec![
                counted("TEXT", text),
                counted("AUDIO", sound),
                counted("IMAGE", pictures),
            ],
            response_token_count: 2_000,
            ..Usage::default()
        })
    }
}

impl Default for Conversation {
    fn default() -> Self {
        Self {
            handle: None,
            unconfirmed: Vec::new(),
            online: false,
            held: 0,
            hearing: None,
            speaking: false,
            activity: Activity::Closed,
            going_away: false,
            answered: false,
            fresh: false,
            ready: false,
            seen: HashSet::new(),
            plans: HashMap::new(),
            said: String::new(),
            losses: 0,
            count: Count::Nothing,
            sent: Sent::default(),
            answering: false,
            traced: Vec::new(),
        }
    }
}

impl Conversation {
    /// The first message of every connection, with the handle when there is one.
    pub fn setup(&self, model: &str) -> String {
        wire::setup(model, self.handle.as_deref())
    }

    /// A new connection is ready: `Ready` the first time, then what the server may not have yet.
    pub fn connected(&mut self) -> Vec<Act> {
        self.sent.setups += 1;
        self.fresh = false;
        self.online = true;
        self.going_away = false;
        self.held = 0;
        let first = !std::mem::replace(&mut self.ready, true);
        let ready = first.then_some(Act::Hear(Said::Ready));
        ready
            .into_iter()
            .chain(self.unconfirmed.iter().map(|m| Act::Send(m.to_owned())))
            .collect()
    }

    /// No connection is open and something is waiting for one.
    pub fn wants_connection(&self) -> bool {
        self.fresh || self.count == Count::Asked || !self.unconfirmed.is_empty()
    }

    /// The server will end this connection soon, nothing is under way and a handle covers every
    /// answer: move to a new one now. Before a handle covers an answer, a new connection would send
    /// its words again, so the move waits; a connection lost meanwhile ends the session.
    pub fn should_move(&mut self) -> bool {
        let now = self.going_away && self.count != Count::Asked && !self.answered;
        if now {
            self.going_away = false;
            self.online = false;
        }
        now
    }

    /// Every turn is kept until a handle covers it, so what is sent with no connection open goes out,
    /// in order, on the next one.
    pub fn turn(&mut self, turn: &Turn) -> Vec<Act> {
        match turn {
            Turn::Words { .. } => self.count = Count::Asked,
            Turn::Pause => return self.end(false),
            Turn::SpeechEnds(_) => return self.end(true),
            Turn::Sound(sound) => return self.sound(sound),
            Turn::SpeechStarts => {
                self.hearing = Some(String::new());
                self.speaking = true;
                self.activity = Activity::Open;
                self.traced.push(Wire::Start);
            }
            Turn::Picture(_) => self.sent.pictures += 1,
            Turn::Screen { .. } => {}
        }
        wire::turn(turn)
            .into_iter()
            .map(|m| self.send(m, true))
            .collect()
    }

    /// Sound goes into the open activity, starts one after an end, or waits for a pause's answer to
    /// begin, as the model may not answer while a new activity is open.
    fn sound(&mut self, sound: &[u8]) -> Vec<Act> {
        if self.speaking
            && let Activity::Waiting { sound: waiting, .. } = &mut self.activity
        {
            waiting.push(sound.to_vec());
            return Vec::new();
        }
        let mut acts = Vec::new();
        if self.speaking && matches!(self.activity, Activity::Closed) {
            acts.extend(self.start());
        }
        acts.push(self.piece(sound));
        acts
    }

    fn start(&mut self) -> Vec<Act> {
        self.activity = Activity::Open;
        self.traced.push(Wire::Start);
        wire::turn(&Turn::SpeechStarts)
            .into_iter()
            .map(|m| self.send(m, true))
            .collect()
    }

    fn piece(&mut self, sound: &[u8]) -> Act {
        self.sent.sound += sound.len();
        if !self.online {
            self.held += sound.len();
        }
        if self.held > HELD_LIMIT {
            return Act::End(ModelError::Unreachable);
        }
        self.send(wire::sound(sound), true)
    }

    /// A pause or the end of speech closes the activity, with any sound still waiting sent first.
    fn end(&mut self, last: bool) -> Vec<Act> {
        if last {
            self.speaking = false;
        }
        let mut acts = self.release();
        if !matches!(self.activity, Activity::Open) {
            // Nothing went out to end, so no answer will come: the end is told at once.
            acts.push(Act::Hear(Said::Ended));
            return acts;
        }
        self.traced.push(Wire::End);
        self.count = Count::Asked;
        self.activity = if last {
            Activity::Closed
        } else {
            Activity::Waiting {
                since: Instant::now(),
                sound: Vec::new(),
            }
        };
        acts.extend(
            wire::turn(&Turn::Pause)
                .into_iter()
                .map(|m| self.send(m, true)),
        );
        acts
    }

    /// Sound that waited goes out, in order, in an activity of its own; with none, the next sound
    /// starts one.
    fn release(&mut self) -> Vec<Act> {
        match std::mem::take(&mut self.activity) {
            Activity::Waiting { sound, .. } if !sound.is_empty() => {
                let mut acts = self.start();
                for piece in &sound {
                    acts.push(self.piece(piece));
                }
                acts
            }
            Activity::Waiting { .. } | Activity::Closed => Vec::new(),
            Activity::Open => {
                self.activity = Activity::Open;
                Vec::new()
            }
        }
    }

    /// Sound that waited `WAIT` for a pause's answer to begin goes out anyway.
    pub fn due(&mut self, now: Instant) -> Vec<Act> {
        match &self.activity {
            Activity::Waiting { since, .. } if now.saturating_duration_since(*since) >= WAIT => {
                self.release()
            }
            Activity::Waiting { .. } | Activity::Open | Activity::Closed => Vec::new(),
        }
    }

    /// The outcome and the screen the model goes on from leave as one answer, which the model answers
    /// at a cost.
    pub fn settle(&mut self, call: &CallId, outcome: Outcome, screen: Option<&Screen>) -> Vec<Act> {
        let Some(calls) = self.plans.remove(call.as_str()) else {
            return Vec::new();
        };
        self.count = Count::Asked;
        self.traced.push(Wire::Response);
        vec![self.send(wire::answer(&calls, settled(outcome), screen), true)]
    }

    /// The reference does not say for certain that an interruption stops a call already on its way, so
    /// the connection is closed and the next one starts with no handle: nothing of the cancelled request
    /// can come back as the answer to the next one.
    pub fn cancel(&mut self) -> Vec<Act> {
        // The connection goes, and the provider's count of the request with it.
        self.handle = None;
        self.unconfirmed.clear();
        self.plans.clear();
        self.said.clear();
        self.hearing = None;
        self.speaking = false;
        self.activity = Activity::Closed;
        self.held = 0;
        self.online = false;
        self.going_away = false;
        self.answered = false;
        self.answering = false;
        self.fresh = true;
        let mut acts = self.estimate();
        acts.push(Act::Disconnect);
        acts
    }

    /// One message from the server.
    pub fn heard(&mut self, text: &str) -> Vec<Act> {
        let Some(events) = wire::read(text) else {
            return vec![Act::End(ModelError::Unexpected)];
        };
        self.losses = 0;
        let mut acts = Vec::new();
        for event in events {
            acts.extend(self.on(event));
            if matches!(acts.last(), Some(Act::End(_))) {
                break;
            }
        }
        acts
    }

    /// The connection ended; whether to connect again follows from `wants_connection`.
    pub fn lost(&mut self, ending: &Ending) -> Vec<Act> {
        self.losses += 1;
        self.online = false;
        if self.answered {
            return vec![Act::End(ModelError::Dropped)];
        }
        match classify(ending) {
            Fault::Resume | Fault::Retry(_) if self.losses > PAUSES.len() => {
                vec![Act::End(ModelError::Dropped)]
            }
            Fault::Resume | Fault::Retry(_) => Vec::new(),
            Fault::Tell(error) => {
                self.hearing = None;
                self.held = 0;
                self.unconfirmed.clear();
                vec![Act::Hear(Said::Failed(error))]
            }
            Fault::End(error) => vec![Act::End(error)],
        }
    }

    /// No connection could be made: `Ok` with the error to give if no later try works, or `Err` to end now.
    pub fn not_connected(&self, ending: &Ending) -> Result<ModelError, ModelError> {
        match classify(ending) {
            Fault::Resume if self.handle.is_some() => Ok(ModelError::Dropped),
            Fault::Resume => Ok(ModelError::Unreachable),
            Fault::Retry(error) => Ok(error),
            Fault::Tell(error) | Fault::End(error) => Err(error),
        }
    }

    fn send(&mut self, message: String, kept: bool) -> Act {
        // Sound and pictures are counted from the turn, not from their encoding.
        if !message.starts_with(r#"{"realtimeInput""#) {
            self.sent.text += message.len();
        }
        if kept {
            self.unconfirmed.push(message.to_owned());
        }
        Act::Send(message)
    }

    fn on(&mut self, event: Event) -> Vec<Act> {
        match event {
            Event::SetupComplete | Event::CallsCancelled | Event::Handle(None) => Vec::new(),
            Event::Generated => {
                self.traced.push(Wire::Generated);
                let mut acts = self.release();
                acts.extend(self.began(true));
                acts
            }
            Event::Handle(Some(handle)) => {
                self.handle = Some(handle);
                self.unconfirmed.clear();
                self.answered = false;
                Vec::new()
            }
            Event::GoAway => {
                self.going_away = true;
                Vec::new()
            }
            Event::Calls(calls) => {
                self.traced.push(Wire::Call);
                let mut acts = self.release();
                acts.extend(self.calls(calls));
                acts
            }
            Event::Content {
                heard,
                said,
                voiced,
                turn_complete,
                interrupted,
            } => {
                let mut acts = self.hear(heard);
                if voiced || turn_complete || interrupted {
                    acts.extend(self.release());
                }
                // A transcript can come after its turn is over, so only sound starts an answer.
                acts.extend(self.began(voiced));
                acts.extend(self.content(said, (turn_complete, interrupted)));
                acts
            }
            Event::Usage(usage) => {
                self.traced.push(Wire::Thoughts(usage.thoughts_token_count));
                if self.count == Count::Answered {
                    self.count = Count::Nothing;
                }
                self.spent(cost(&usage), Said::Used)
            }
        }
    }

    fn calls(&mut self, calls: Vec<Call>) -> Vec<Act> {
        let fresh: Vec<Call> = calls
            .into_iter()
            .filter(|c| self.seen.insert(c.id.to_owned()))
            .collect();
        let named: Vec<(String, String)> = fresh
            .iter()
            .map(|c| (c.id.to_owned(), c.name.to_owned()))
            .collect();
        let Some((first, _)) = named.first() else {
            return Vec::new();
        };
        let first = first.to_owned();
        // Words said before a call are heard before it, as they came.
        let mut acts = self.spoken();
        self.answered_now();
        // A plan can come while the person still speaks: their words go on from what was heard.
        if !self.speaking {
            self.hearing = None;
        }
        self.answered = true;
        let (heard, reply) = match steps::parse(&fresh) {
            Ok(Answer::Plan(steps)) => {
                self.plans.insert(first.to_owned(), named);
                acts.push(Act::Hear(Said::Plan {
                    call: CallId::new(first),
                    steps,
                }));
                return acts;
            }
            Ok(Answer::Ask { question, choices }) => (
                Said::Ask { question, choices },
                json!({ "result": "asked; the answer is the next request" }),
            ),
            Ok(Answer::Done { summary }) => (Said::Done { summary }, json!({ "result": "shown" })),
            Err(refusal) => {
                self.traced.push(Wire::Malformed(refusal.kind()));
                (
                    Said::Failed(ModelError::Malformed),
                    json!({ "error": refusal.words() }),
                )
            }
        };
        self.traced.push(Wire::Response);
        acts.push(Act::Hear(heard));
        acts.push(self.send(wire::answer(&named, reply, None), true));
        acts.push(Act::Hear(Said::Replied));
        acts
    }

    fn spoken(&mut self) -> Vec<Act> {
        let text = std::mem::take(&mut self.said);
        (!text.trim().is_empty())
            .then(|| Act::Hear(Said::Say(Text::new(text))))
            .into_iter()
            .collect()
    }

    pub fn traced(&mut self) -> Vec<Wire> {
        std::mem::take(&mut self.traced)
    }

    /// The model's words are said once its turn is over, and every turn's end is told.
    fn content(&mut self, said: Option<String>, ended: (bool, bool)) -> Vec<Act> {
        let (turn_complete, interrupted) = ended;
        if interrupted {
            self.traced.push(Wire::Interrupted);
            self.said.clear();
        }
        if let Some(text) = said {
            self.said.push_str(&text);
        }
        if !turn_complete {
            return Vec::new();
        }
        self.traced.push(Wire::Over);
        self.answering = false;
        self.answered = true;
        self.answered_now();
        let mut acts = self.spoken();
        acts.push(Act::Hear(Said::Ended));
        acts
    }

    /// Pieces that come after the answer are dropped: they would replace the words the answer is for.
    fn hear(&mut self, piece: Option<String>) -> Vec<Act> {
        let (Some(so_far), Some(piece)) = (self.hearing.as_mut(), piece) else {
            return Vec::new();
        };
        so_far.push_str(&piece);
        vec![Act::Hear(Said::Heard(Text::new(so_far.to_owned())))]
    }

    /// Told once a turn, at the model's first sound or when its answer is all said.
    fn began(&mut self, now: bool) -> Vec<Act> {
        (now && !std::mem::replace(&mut self.answering, true))
            .then_some(Act::Hear(Said::Answering))
            .into_iter()
            .collect()
    }

    fn answered_now(&mut self) {
        if self.count == Count::Asked {
            self.count = Count::Answered;
        }
    }

    /// The provider still owes the count of the latest request.
    pub fn owes(&self) -> bool {
        self.count != Count::Nothing
    }

    /// The count the provider still owes, estimated from what was sent; nothing when none is owed.
    pub fn estimate(&mut self) -> Vec<Act> {
        if !self.owes() {
            return Vec::new();
        }
        self.count = Count::Nothing;
        let estimate = self.sent.estimate();
        self.spent(estimate, Said::Estimated)
    }

    fn spent(&mut self, cost: Dollars, told: fn(Dollars) -> Said) -> Vec<Act> {
        vec![Act::Hear(told(cost))]
    }
}

fn settled(outcome: Outcome) -> Value {
    match outcome {
        Outcome::Done => json!({ "outcome": "done" }),
        Outcome::Failed { at, why } => {
            json!({ "outcome": "failed", "step": at, "why": reason(why) })
        }
        Outcome::Typed { at, typed, of } => json!({
            "outcome": "typed only part of the words",
            "step": at,
            "characters typed": typed,
            "characters in all": of,
        }),
        Outcome::Changed { at } => json!({
            "outcome": "done, the app changed; not known whether it worked",
            "step": at,
        }),
        Outcome::Unconfirmed { at, change } => json!({
            "outcome": "sent and the screen changed, but what the step was for was not seen; it may \
        already have happened: look at the screen and do not repeat it unless it clearly did not happen",
            "step": at,
            "what changed": change.words(),
        }),
        Outcome::Denied { at } => json!({ "outcome": "denied by the person", "step": at }),
        Outcome::Stopped => json!({ "outcome": "stopped by the person" }),
    }
}

const fn reason(why: Why) -> &'static str {
    match why {
        Why::NoSuchElement => {
            "not found on the screen, nor in a list it was looked for in, to that list's end"
        }
        Why::NoSuchApp => "no such app",
        Why::Changed => "the screen changed",
        Why::NotAllowed => "not allowed",
        Why::NeverTouched => "never touched",
        Why::Repeated => {
            "already done on this same screen and nothing changed; read the list again and try another way"
        }
        Why::Unanswered => {
            "sent with no answer, so it may already have happened: look at the screen and do not \
repeat it unless it clearly did not happen"
        }
        Why::Unclear => {
            "more than one element fits, or the person chose none; pick one by its number in the list"
        }
        Why::Unlisted => {
            "the window was too long to list whole, so another element may have this label; name it \
by its list number and its label"
        }
        Why::Mismatch => {
            "that label is not that number's in the latest list; give the number alone, or its label as listed"
        }
        Why::Busy(busy) => match busy {
            Busy::Starting => "not run: the person's request has not begun; wait for it",
            Busy::Reading => "not run: the screen is being read; the new list comes next",
            Busy::Acting => "not run: an earlier step is still under way; its outcome comes next",
            Busy::Asking => {
                "not run: a card or a question waits for the person; wait for their answer"
            }
            Busy::Paused => "not run: the person paused the run; here is the screen now",
            Busy::Closed => "not run: no request is open; wait for the person's next words",
        },
    }
}

pub type Hear = Box<dyn Fn(Said) + Send + Sync>;
/// Told the kind of each message that orders a turn, with the time since the session opened.
pub type Trace = dyn Fn(Wire, Duration) + Send + Sync;
type Ended = Arc<Mutex<Option<ModelError>>>;

enum Order {
    Turn(Turn),
    Settle(CallId, Outcome, Option<Screen>),
    Cancel,
}

pub struct Live {
    orders: Sender<Order>,
    ended: Ended,
}

impl Live {
    pub fn start(
        find_key: Arc<FindKey>,
        dial: Arc<Dial>,
        model: String,
        hear: Hear,
        trace: Arc<Trace>,
    ) -> Result<Self, ModelError> {
        let (orders, inbox) = mpsc::channel();
        let ended = Ended::default();
        let run = Run {
            find_key,
            key: None,
            dial,
            model,
            hear,
            trace,
            opened: Instant::now(),
            ended: Arc::clone(&ended),
            talk: Conversation::default(),
            link: None,
        };
        thread::Builder::new()
            .name("dove-model".to_owned())
            .spawn(move || run.serve(&inbox))
            .map_err(|_| ModelError::Unexpected)?;
        Ok(Self { orders, ended })
    }

    fn order(&self, order: Order) -> Result<(), ModelError> {
        let ended = *self.ended.lock().unwrap_or_else(PoisonError::into_inner);
        ended.map_or(Ok(()), Err)?;
        self.orders.send(order).map_err(|_| ModelError::Closed)
    }
}

impl Session for Live {
    fn send(&mut self, turn: Turn) -> Result<(), ModelError> {
        self.order(Order::Turn(turn))
    }

    fn settle(
        &mut self,
        call: CallId,
        outcome: Outcome,
        screen: Option<Screen>,
    ) -> Result<(), ModelError> {
        self.order(Order::Settle(call, outcome, screen))
    }

    fn cancel(&mut self) {
        // Once the session has ended there is no answer under way to cancel.
        match self.order(Order::Cancel) {
            Ok(()) | Err(_) => {}
        }
    }
}

/// The session is over.
struct Stop;

struct Run {
    find_key: Arc<FindKey>,
    /// Kept while the session lasts, to connect again, and dropped with it.
    key: Option<ApiKey>,
    dial: Arc<Dial>,
    model: String,
    hear: Hear,
    trace: Arc<Trace>,
    opened: Instant,
    ended: Ended,
    talk: Conversation,
    link: Option<Box<dyn Link>>,
}

impl Run {
    fn serve(mut self, inbox: &Receiver<Order>) {
        // Here and not in `open`: the system may ask the person before it gives the key, and turns,
        // a cancel included, wait in the inbox meanwhile.
        match (self.find_key)() {
            Ok(key) => self.key = Some(key),
            Err(error) => {
                self.end(error);
                return;
            }
        }
        // The connection opens at once, so it is ready before the first word.
        if self.connect().is_err() {
            return;
        }
        while self.step(inbox).is_ok() {}
    }

    fn step(&mut self, inbox: &Receiver<Order>) -> Result<(), Stop> {
        match inbox.try_recv() {
            Ok(order) => return self.obey(order),
            Err(TryRecvError::Disconnected) => return Err(self.close()),
            Err(TryRecvError::Empty) => {}
        }
        let due = self.talk.due(Instant::now());
        if !due.is_empty() {
            return self.perform(due);
        }
        if self.talk.should_move() {
            self.link = None;
            return self.connect();
        }
        let Some(link) = self.link.as_mut() else {
            if self.talk.wants_connection() {
                return self.connect();
            }
            // Nothing to say and no connection: wait for the next order rather than hold one open idle.
            return match inbox.recv() {
                Ok(order) => self.obey(order),
                Err(_) => Err(self.close()),
            };
        };
        match link.receive(POLL) {
            Ok(None) => Ok(()),
            Ok(Some(text)) => {
                let acts = self.talk.heard(&text);
                self.perform(acts)
            }
            Err(ending) => self.drop_link(&ending),
        }
    }

    /// The session was let go. The provider's count of the last answer may still be on its way: it is
    /// awaited here, on the session's thread, for at most `CLOSE_WAIT`, and estimated if it never comes.
    /// Nothing else is told.
    fn close(&mut self) -> Stop {
        let until = Instant::now() + CLOSE_WAIT;
        while self.talk.owes() && Instant::now() < until {
            let Some(link) = self.link.as_mut() else {
                break;
            };
            match link.receive(POLL) {
                Ok(Some(text)) => {
                    let acts = self.talk.heard(&text);
                    self.tell_costs(acts);
                }
                Ok(None) => {}
                Err(_) => break,
            }
        }
        let estimate = self.talk.estimate();
        self.tell_costs(estimate);
        Stop
    }

    fn tell_costs(&self, acts: Vec<Act>) {
        for act in acts {
            if let Act::Hear(said @ (Said::Used(_) | Said::Estimated(_))) = act {
                (self.hear)(said);
            }
        }
    }

    fn obey(&mut self, order: Order) -> Result<(), Stop> {
        let acts = match order {
            Order::Turn(turn) => self.talk.turn(&turn),
            Order::Settle(call, outcome, screen) => {
                self.talk.settle(&call, outcome, screen.as_ref())
            }
            Order::Cancel => self.talk.cancel(),
        };
        self.perform(acts)
    }

    fn perform(&mut self, acts: Vec<Act>) -> Result<(), Stop> {
        for kind in self.talk.traced() {
            (self.trace)(kind, self.opened.elapsed());
        }
        for act in acts {
            match act {
                Act::Send(message) => {
                    let sent = self
                        .link
                        .as_mut()
                        .map_or(Ok(()), |link| link.send(&message));
                    if let Err(ending) = sent {
                        return self.drop_link(&ending);
                    }
                }
                Act::Hear(said) => (self.hear)(said),
                Act::Disconnect => self.link = None,
                Act::End(error) => return Err(self.end(error)),
            }
        }
        Ok(())
    }

    fn drop_link(&mut self, ending: &Ending) -> Result<(), Stop> {
        self.link = None;
        let acts = self.talk.lost(ending);
        self.perform(acts)
    }

    fn connect(&mut self) -> Result<(), Stop> {
        let mut last = ModelError::Unreachable;
        for pause in PAUSES {
            thread::sleep(pause);
            match self.open() {
                Ok(link) => {
                    self.link = Some(link);
                    let acts = self.talk.connected();
                    return self.perform(acts);
                }
                Err(ending) => match self.talk.not_connected(&ending) {
                    Ok(error) => last = error,
                    Err(error) => return Err(self.end(error)),
                },
            }
        }
        Err(self.end(last))
    }

    fn open(&self) -> Result<Box<dyn Link>, Ending> {
        let key = self.key.as_ref().ok_or(Ending::Lost)?;
        let mut link = (self.dial)(key)?;
        link.send(&self.talk.setup(&self.model))?;
        let deadline = Instant::now() + SETUP_WAIT;
        while Instant::now() < deadline {
            let Some(text) = link.receive(POLL)? else {
                continue;
            };
            if wire::read(&text)
                .ok_or(Ending::Garbled)?
                .contains(&Event::SetupComplete)
            {
                return Ok(link);
            }
        }
        Err(Ending::Lost)
    }

    /// Later turns are refused with `Closed`.
    fn end(&mut self, error: ModelError) -> Stop {
        self.link = None;
        *self.ended.lock().unwrap_or_else(PoisonError::into_inner) = Some(ModelError::Closed);
        (self.hear)(Said::Failed(error));
        Stop
    }
}
