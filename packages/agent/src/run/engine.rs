use std::collections::hash_map::RandomState;
use std::collections::{HashSet, VecDeque};
use std::fmt;
use std::time::{Duration, Instant};

use dove_contract::app::{Permission, Rules};
use dove_contract::run::{Check, Failure, NotDoneReason, PauseReason, RunCommand, RunEvent};
use dove_contract::run::{Role, Target};
use dove_contract::value::{App, AppId, KeyChord, QuestionId, Rect, RunId, ShortText, WindowId};
use uuid::Uuid;

use crate::command::Command;
use crate::policy::Chooser;
use crate::ports::{
    ActError, AppError, Busy, CallId, Captured, Change, Element, ElementId, Heard, Hush, Layout,
    ListName, MicrophoneError, ModelError, Outcome as Settlement, ReadError, Said, Scroll, Seen,
    Selection, Shortcut, SoundFormat, SpeechError, Taken, TakeoverError, Toward, Turn, Why,
};
use crate::run::find::Find;
use crate::run::halt::{End, Halt, Verdict};
use crate::run::line::Line;
use crate::run::step::{Stage, Step};
use crate::run::think::{Listed, Mind, Phrase, Thinking};

pub(crate) const OPEN_LIMIT: Duration = Duration::from_secs(5);
pub(crate) const PROOF_LIMIT: Duration = Duration::from_secs(2);
/// A press the app shows no change at all for in this long selected nothing: selecting tells the
/// watch within a moment, and only then is the whole `PROOF_LIMIT` worth waiting.
pub(crate) const UNSTIRRED: Duration = Duration::from_millis(700);
pub(crate) const POLL: Duration = Duration::from_millis(50);
/// How often a proof by looking reads the whole window again.
pub(crate) const LOOK: Duration = Duration::from_millis(250);
pub(crate) const FINAL_LIMIT: Duration = Duration::from_secs(3);
pub(crate) const APPROVAL_LIFE: Duration = Duration::from_secs(60);
/// A card held under the pointer still runs out this long after it was asked.
pub(crate) const HOLD_LIMIT: Duration = Duration::from_secs(300);
/// After each plan the app settles, quiet this long, at most the limit, before it is read again.
pub(crate) const SETTLE_QUIET: Duration = Duration::from_millis(300);
pub(crate) const SETTLE_LIMIT: Duration = Duration::from_secs(2);
/// A press under 300 ms is a tap, which opens typing; 400 leaves its key-up time to arrive.
pub(crate) const TAP_LIMIT: Duration = Duration::from_millis(400);
/// After the key is let go mid-word, the sentence ends once it is this long quiet, or at the limit.
pub(crate) const QUIET_FOR: Duration = Duration::from_millis(200);
pub(crate) const TRAIL_LIMIT: Duration = Duration::from_millis(800);
/// While the key is held, words then this long quiet for the room end a phrase.
pub(crate) const PHRASE_QUIET: Duration = Duration::from_millis(500);
/// The only limit on the model's answer: the wait since the model last spoke or was sent something
/// to answer.
pub(crate) const ANSWER_LIMIT: Duration = Duration::from_secs(15);
/// Port answers one input may lead to in a row. A real input took at most 10 in the whole suite, even in a plan of a
/// hundred steps, since each step waits for a wake or the inbox before the next; more means the
/// engine asks without end, a broken invariant.
const MOST_ANSWERS: u32 = 32;

/// How loud the sentence is, to hear when it ends after the key is let go.
#[derive(Default)]
pub(crate) struct Trail {
    loudest: u32,
    quiet_since: Option<Instant>,
    room: crate::run::loudness::Room,
    /// Since when every piece has been quiet for the room.
    still: Option<Instant>,
    longest: Duration,
    /// Set while the key is up and the sentence is still sounding.
    until: Option<Instant>,
}

impl Trail {
    pub(crate) fn heard(&mut self, level: u32, at: Instant) {
        self.loudest = self.loudest.max(level);
        if crate::run::loudness::is_quiet(level, self.loudest) {
            self.quiet_since.get_or_insert(at);
        } else {
            self.quiet_since = None;
        }
        let before = self.room.below();
        self.room.hear(level);
        // A quiet run measured against a room not yet learned may have held words.
        if self.room.below() != before || !self.room.quiet(level) {
            self.still = None;
        }
        if self.room.quiet(level) {
            let since = *self.still.get_or_insert(at);
            if self.spoke() {
                self.longest = self.longest.max(at.saturating_duration_since(since));
            }
        }
    }

    /// Loud enough for the room to open a phrase.
    pub(crate) fn opens(&self, level: u32) -> bool {
        self.room.opens(level)
    }

    /// Words were heard in this phrase.
    fn spoke(&self) -> bool {
        !self.room.quiet(self.loudest)
    }

    /// Words were heard in this phrase, then nothing loud for the room for `PHRASE_QUIET`.
    pub(crate) fn paused(&self, at: Instant) -> bool {
        self.spoke()
            && self
                .still
                .and_then(|since| at.checked_duration_since(since))
                .is_some_and(|quiet| quiet >= PHRASE_QUIET)
    }

    /// The longest quiet after words in the hold, and the level below which the room is quiet.
    pub(crate) fn hush(&self) -> Hush {
        Hush {
            quiet: self.longest,
            below: self.room.below(),
        }
    }

    /// A new phrase is measured on its own, so soft words after a loud one are not taken for quiet;
    /// the room stays as learned.
    pub(crate) const fn fresh(&mut self) {
        self.loudest = 0;
        self.quiet_since = None;
        self.still = None;
    }

    /// The key is let go: `true` if the sentence still sounds, so hearing goes on a little.
    pub(crate) fn key_up(&mut self, at: Instant) -> bool {
        let sounding = self.quiet_since.is_none() && self.loudest > 0;
        self.until = sounding.then_some(at + TRAIL_LIMIT);
        sounding
    }

    pub(crate) fn due(&self) -> Option<Instant> {
        self.until.map(|until| {
            self.quiet_since
                .map_or(until, |quiet| until.min(quiet + QUIET_FOR))
        })
    }

    pub(crate) const fn over(&mut self) {
        self.until = None;
    }
}

/// A model's work on one sentence, across its plans.
#[derive(Default)]
pub(crate) struct Rounds {
    /// The names of the lists in the latest read for the model.
    pub(crate) list_names: Vec<ListName>,
    /// Each step a plan ran, with the screen it ran on; the same one again on an unchanged screen is
    /// told to the model as repeated and not run.
    pub(crate) tried: Vec<(String, String)>,
    /// The model's step under way, counted from 0.
    pub(crate) at: usize,
    /// A plan ended: the app is let settle until the first instant, and never past the second.
    pub(crate) settling: Option<(Instant, Instant)>,
    /// After a plan, an app with no window yet is looked at again until then.
    pub(crate) window_by: Option<Instant>,
    /// A question to the person that the run waits on, between plans.
    pub(crate) question: Option<(QuestionId, Between)>,
    /// The model's call still owed its answer.
    pub(crate) pending: Option<Due>,
    /// The step under way, as `order_key` names it.
    pub(crate) current: String,
    /// Since when the model owes its next word.
    pub(crate) asked_at: Option<Instant>,
    /// Steps sent and not seen; planned again after the screen was seen, they run again.
    pub(crate) unseen: Vec<String>,
    /// The app of the field dove put the keyboard in, where secure typing is expected, while
    /// dove has moved the keyboard nowhere since: secure typing held by that app is dove's
    /// own, held by any other it is not.
    pub(crate) secured: Option<AppId>,
    /// The passwords typed in this run, kept as keyed hashes for this run only, and their key.
    pub(crate) secrets: Vec<Secret>,
    pub(crate) keys: RandomState,
    /// The list read again while the person spoke, which the model has not been sent yet.
    pub(crate) stale: Option<(Option<App>, Listed)>,
    /// The person's choice made while they spoke, sent once the speech ends.
    pub(crate) chosen: Option<String>,
}

/// A password typed in this run: keyed hashes of its runs of characters, folded and, when folding
/// leaves too little of it, as typed; and the app, field and window it was typed into.
pub(crate) struct Secret {
    pub(crate) folded: Runs,
    pub(crate) raw: Option<Runs>,
    pub(crate) app: AppId,
    pub(crate) field: (ElementId, WindowId),
}

/// Keyed hashes of every run of `size` characters in a form of a password.
pub(crate) struct Runs {
    pub(crate) size: usize,
    pub(crate) hashes: HashSet<u64>,
}

/// What the person's answer between plans decides.
pub(crate) enum Between {
    /// The model's choices, in its words; the chosen one goes back to it as the person's words.
    Choices(Vec<String>),
}

/// Whole seconds, as the person is shown them.
pub(crate) fn seconds(time: Duration) -> u32 {
    u32::try_from(time.as_secs()).unwrap_or(u32::MAX)
}

/// The time a step runs at: `at` for deadlines, `unix_s` for what the person is shown.
#[derive(Clone, Copy, Debug)]
pub struct Now {
    pub at: Instant,
    pub unix_s: u32,
}

/// Everything the engine reacts to. Commands come from the person; the rest from the ports.
pub enum Input {
    Command(RunCommand),
    Heard(Heard),
    Taken(Taken),
    /// What the model of this run's session said.
    Said(Said),
    /// A piece of the person's sound, or the microphone's failure.
    Captured(Captured),
    /// Every piece the microphone held before it stopped has come.
    HeardAll,
    /// The watched app changed.
    Changed,
    /// The time from `Engine::next_wake` has come.
    Tick,
    Done(Outcome),
}

/// The answer to the one effect that asked a port something.
pub enum Outcome {
    Installed(Vec<App>),
    LookedAgain(Vec<App>),
    Prepared(Result<crate::ports::Page, ReadError>),
    Front(Option<App>),
    Menus(Result<Seen, ReadError>),
    Visible(Result<Seen, ReadError>),
    Focused(Result<Option<Element>, ReadError>),
    Text(Result<Option<String>, ReadError>),
    Selected(Result<Selection, ReadError>),
    Shown(Result<Layout, ReadError>),
    Watching(Result<(), ReadError>),
    Acted(Result<(), ActError>),
    Opened(Result<(), AppError>),
    Searched(Result<App, AppError>),
    Listening(Result<(), SpeechError>),
    Guarding(Result<(), TakeoverError>),
    /// `open` is `None` when no model is set; otherwise whether its session began to open. `sound` is
    /// set when the model hears the person directly, through a microphone that is there.
    ModelOpen {
        open: Option<Result<(), ModelError>>,
        sound: Option<SoundFormat>,
    },
    Hearing(Result<(), MicrophoneError>),
}

/// What the driver does for the engine. An effect that asks a port comes last, and its `Outcome` comes back next.
pub enum Effect {
    Emit(RunEvent),
    ReadInstalled,
    LookAgain,
    Prepare(App),
    ReadFront,
    ReadMenus(App),
    ReadVisible(App),
    ReadFocused,
    ReadText(Element),
    ReadSelected(Element),
    ReadShown(App),
    Watch(App),
    Unwatch,
    Listen(Vec<String>),
    FinishListening,
    CancelListening,
    Guard,
    Unguard,
    Open(App),
    SearchWeb(String),
    Press(Element),
    Focus(Element),
    TypeText(Element, String),
    Shortcut(App, Shortcut),
    Keys(App, KeyChord),
    Scroll(App, Scroll),
    /// The wheel over an element of a list, by about this many points.
    Wheel(Element, Toward, u32),
    ReleaseKeys,
    Model(Talking),
    Trace(Trace),
}

/// A timings line the engine writes, with counts and kinds only.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Trace {
    /// A list was turned for a sought label, this many pages so far.
    Page(u32),
    /// A look at a turned list found it at rest, or still moving.
    Rest(bool),
}

/// What the driver does with the model's session and the microphone.
pub enum Talking {
    /// Asks; the model's answers come later through the inbox.
    Open,
    /// Starts the microphone; asks.
    Hear(SoundFormat),
    Think(Turn),
    /// With the screen the model goes on from, when it is to go on.
    Settle(CallId, Settlement, Option<crate::ports::Screen>),
    /// The key was let go: the microphone stops and hands over what it held; `HeardAll` follows it.
    EndHearing,
    CancelHearing,
    Close,
}

macro_rules! names_only {
    ($($kind:ident { $($variant:ident),+ $(,)? })+) => {$(
        impl fmt::Debug for $kind {
            fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter.write_str(match self { $(Self::$variant { .. } => stringify!($variant)),+ })
            }
        }
    )+};
}

names_only! {
    Input { Command, Heard, Taken, Said, Captured, HeardAll, Changed, Tick, Done }
    Outcome { Installed, LookedAgain, Prepared, Front, Menus, Visible, Focused, Text, Selected, Shown, Watching, Acted, Opened, Searched, Listening, Guarding, ModelOpen, Hearing }
    Effect {
        Emit, ReadInstalled, LookAgain, Prepare, ReadFront, ReadMenus, ReadVisible, ReadFocused, ReadText, ReadSelected, ReadShown, Watch, Unwatch, Listen,
        FinishListening, CancelListening, Guard, Unguard, Open, SearchWeb, Press, Focus, TypeText, Shortcut, Keys, Scroll, Wheel,
        ReleaseKeys, Model, Trace,
    }
    Talking { Open, Hear, Think, Settle, EndHearing, CancelHearing, Close }
}

pub(crate) struct Ids {
    seed: u64,
    issued: u64,
}

impl Ids {
    pub(crate) fn next(&mut self) -> Uuid {
        self.issued = self.issued.wrapping_add(1);
        Uuid::from_u64_pair(self.seed, self.issued)
    }
}

/// What one input may use and change besides the run itself.
pub(crate) struct Cx<'a> {
    pub(crate) rules: &'a Rules,
    pub(crate) ids: &'a mut Ids,
    pub(crate) now: Now,
    pub(crate) out: &'a mut Vec<Effect>,
    pub(crate) ended: bool,
}

impl Cx<'_> {
    pub(crate) fn emit(&mut self, event: RunEvent) {
        self.out.push(Effect::Emit(event));
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Speech {
    Open,
    Ending { by: Instant },
    Closed,
}

/// A command and who chose what it acts on.
pub(crate) struct Order {
    pub(crate) command: Command,
    pub(crate) chooser: Chooser,
    /// The very element a number in the model's list named.
    pub(crate) element: Option<Element>,
    /// The model's step it came from, counted from 0.
    pub(crate) at: usize,
    /// The app was not named as installed: the person picks it, even when only one fits.
    pub(crate) confirm: bool,
    /// A label the model named in a list that may hold it out of view.
    pub(crate) find: Option<Find>,
}

/// A model's call still owed its answer.
pub(crate) enum Due {
    /// What became of the plan, sent once the screen to go with it is read.
    Settled(CallId, Settlement),
    /// A plan that came while paused and was not run.
    Held(CallId),
}

impl Due {
    pub(crate) fn call(self) -> CallId {
        match self {
            Self::Settled(call, _) | Self::Held(call) => call,
        }
    }

    /// A held plan is told it was not run because the run was paused.
    pub(crate) fn settlement(self) -> (CallId, Settlement) {
        match self {
            Self::Settled(call, outcome) => (call, outcome),
            Self::Held(call) => (
                call,
                Settlement::Failed {
                    at: 0,
                    why: Why::Busy(Busy::Paused),
                },
            ),
        }
    }
}

/// One run, from the press of the key or a typed request to its ending.
pub(crate) struct Run {
    pub(crate) id: RunId,
    pub(crate) speech: Speech,
    pub(crate) partial: Option<String>,
    /// The final words or typed request, read once the installed apps and menus are known.
    pub(crate) sentence: Option<String>,
    pub(crate) reading: bool,
    /// The sentence waits for the inbox to be read after `look_again`.
    pub(crate) parse_at: Option<Instant>,
    pub(crate) looked_again: bool,
    /// Apps already asked to show their elements in this run, and those that did not.
    pub(crate) prepared: Vec<AppId>,
    pub(crate) unready: Vec<AppId>,
    /// The person is speaking over a screen read before its app was prepared: it is read again.
    pub(crate) relist: bool,
    pub(crate) page: Option<crate::run::page::Paging>,
    pub(crate) installed: Vec<App>,
    pub(crate) front: Option<App>,
    pub(crate) menus: Vec<String>,
    /// The menus could not be read because this permission is off.
    pub(crate) menus_denied: Option<Permission>,
    /// The person said a step happened while paused; the next step must find this app still in front.
    pub(crate) resume_in: Option<App>,
    pub(crate) plan: VecDeque<Order>,
    pub(crate) mind: Mind,
    pub(crate) thinking: Option<Thinking>,
    pub(crate) line: Line,
    /// The person's speech to the model, from the read of its list until its end goes out.
    pub(crate) phrase: Option<Phrase>,
    /// The elements last sent to the model, in the order of their numbers.
    pub(crate) listed: Vec<Element>,
    /// How many of `listed`, from the start, are menu commands.
    pub(crate) menu_count: usize,
    /// The front app's menu commands, as read before the words were final.
    pub(crate) menu_items: Vec<Element>,
    /// The menus were read whole.
    pub(crate) menus_whole: bool,
    pub(crate) rounds: Rounds,
    /// The model's plan under way, settled when it ends.
    pub(crate) call: Option<CallId>,
    /// The person is heard through the model, not through `Speech`.
    pub(crate) voice: bool,
    pub(crate) opened_at: Instant,
    /// What would go to the model while the key may still be a tap; `None` once it went out.
    pub(crate) held: Option<Vec<Turn>>,
    pub(crate) microphone_on: bool,
    /// The first piece of sound came, and listening was shown.
    pub(crate) sounded: bool,
    pub(crate) trail: Trail,
    /// The sound after a phrase ended, sent when the next words start or at key up.
    pub(crate) kept: crate::run::phrase::Kept,
    pub(crate) step: Option<Step>,
    pub(crate) steps: u32,
    /// `steps` when the model was last told to go on: words alone with no step since end the run.
    pub(crate) nudged: u32,
    /// What the model said since its latest plan or go-on, the words a run ends with.
    pub(crate) words: Option<String>,
    /// Why the run is paused, and since when.
    pub(crate) pause: Option<(PauseReason, Instant)>,
    pub(crate) done: Vec<String>,
    /// What the last proven step showed, in words that claim no more than the proof.
    pub(crate) seen: Option<String>,
    /// The words the step just before typed, which a send right after sends.
    pub(crate) typed_before: Option<String>,
    /// Why the run cannot end as seen; `None` while every step was seen, or a doubt was lifted.
    pub(crate) unproven: Option<Unproven>,
    pub(crate) acting: Acting,
}

/// The words a run ends with when a step was never seen to work.
pub(crate) enum Unproven {
    /// A step went out and was not seen; a later step that is seen lifts it.
    Step(String),
    /// What an act with a consequence did is not known; it stands to the end.
    Consequence(String),
}

impl Unproven {
    pub(crate) fn words(self) -> String {
        match self {
            Self::Step(words) | Self::Consequence(words) => words,
        }
    }
}

/// Whose plan is under way. Once acting begins it never stops for the run: the takeover guard is on
/// and keys may be held.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Acting {
    No,
    /// The person's own commands: the run ends when they run out.
    Person,
    /// The model's plan: the run ends only on the model's answer.
    Model,
}

impl Acting {
    pub(crate) const fn on(self) -> bool {
        match self {
            Self::No => false,
            Self::Person | Self::Model => true,
        }
    }
}

pub struct Engine {
    rules: Rules,
    ids: Ids,
    heard_words_before: bool,
    run: Option<Run>,
    /// Port answers since the last input from outside.
    answers: u32,
}

impl Engine {
    /// What the run keeps of the steps it tried, for tests to find no typed words there.
    pub(crate) fn kept(&self) -> String {
        let rounds = self.run.as_ref().map(|run| &run.rounds);
        format!(
            "{:?} {:?} {:?}",
            rounds.map(|rounds| &rounds.current),
            rounds.map(|rounds| &rounds.tried),
            rounds.map(|rounds| &rounds.unseen)
        )
    }
}

impl fmt::Debug for Engine {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("Engine")
            .field("running", &self.run.is_some())
            .finish_non_exhaustive()
    }
}

impl Engine {
    /// `seed` keeps ids apart between launches.
    pub fn new(rules: Rules, seed: u64) -> Self {
        Self {
            rules,
            ids: Ids { seed, issued: 0 },
            heard_words_before: false,
            run: None,
            answers: 0,
        }
    }

    pub fn next_wake(&self) -> Option<Instant> {
        self.run.as_ref().and_then(Run::wake)
    }

    pub fn step(&mut self, input: Input, now: Now) -> Vec<Effect> {
        let mut out = Vec::new();
        self.answers = if matches!(input, Input::Done(_)) {
            self.answers.saturating_add(1)
        } else {
            0
        };
        if let Input::Command(command @ (RunCommand::Speak {} | RunCommand::Start { .. })) = input {
            // The person's new request wins: the old run stops as a Stop would stop it.
            if let Some(run) = self.run.as_mut() {
                run.stopped(&mut Cx {
                    rules: &self.rules,
                    ids: &mut self.ids,
                    now,
                    out: &mut out,
                    ended: false,
                });
                self.run = None;
            }
            self.open_run(command, now, &mut out);
            return out;
        }
        let Some(run) = self.run.as_mut() else {
            return out;
        };
        let mut cx = Cx {
            rules: &self.rules,
            ids: &mut self.ids,
            now,
            out: &mut out,
            ended: false,
        };
        match input {
            Input::Command(command) => run.command(command, &mut cx),
            Input::Heard(heard) => run.heard(heard, &mut self.heard_words_before, &mut cx),
            Input::Taken(taken) => run.taken(&taken, &mut cx),
            Input::Said(said) => run.said(said, &mut cx),
            Input::Captured(captured) => run.captured(captured, &mut cx),
            Input::HeardAll => run.heard_all(&mut cx),
            Input::Changed => run.changed(&mut cx),
            Input::Tick => run.tick(self.heard_words_before, &mut cx),
            Input::Done(_) if self.answers > MOST_ANSWERS => run.halt(End::Broken, &mut cx),
            Input::Done(outcome) => run.done(outcome, &mut cx),
        }
        if cx.ended {
            self.run = None;
        }
        out
    }

    fn open_run(&mut self, command: RunCommand, now: Now, out: &mut Vec<Effect>) {
        let (speech, sentence) = if let RunCommand::Start { instruction } = command {
            (Speech::Closed, Some(instruction.as_str().to_owned()))
        } else {
            (Speech::Open, None)
        };
        let id = RunId::new(self.ids.next());
        out.push(Effect::Emit(RunEvent::Started { run: id }));
        out.push(Effect::Model(Talking::Open));
        self.run = Some(Run::new(id, speech, sentence, now.at));
    }
}

impl Run {
    fn new(id: RunId, speech: Speech, sentence: Option<String>, at: Instant) -> Self {
        Self {
            id,
            speech,
            partial: None,
            sentence,
            reading: true,
            parse_at: None,
            looked_again: false,
            prepared: Vec::new(),
            unready: Vec::new(),
            relist: false,
            page: None,
            installed: Vec::new(),
            front: None,
            menus: Vec::new(),
            menus_denied: None,
            resume_in: None,
            plan: VecDeque::new(),
            mind: Mind::Absent,
            thinking: None,
            line: Line::Idle,
            phrase: None,
            listed: Vec::new(),
            menu_count: 0,
            menu_items: Vec::new(),
            menus_whole: true,
            rounds: Rounds::default(),
            call: None,
            voice: false,
            opened_at: at,
            held: None,
            microphone_on: false,
            sounded: false,
            trail: Trail::default(),
            kept: crate::run::phrase::Kept::default(),
            step: None,
            steps: 0,
            nudged: 0,
            words: None,
            pause: None,
            done: Vec::new(),
            seen: None,
            typed_before: None,
            unproven: None,
            acting: Acting::No,
        }
    }

    pub(crate) fn wake(&self) -> Option<Instant> {
        let speech = match self.speech {
            Speech::Ending { by } => Some(by),
            Speech::Open | Speech::Closed => None,
        };
        let paused = self.pause.is_some();
        [
            speech,
            self.parse_at,
            self.held.as_ref().map(|_| self.opened_at + TAP_LIMIT),
            self.rounds
                .settling
                .map(|(quiet_by, limit)| quiet_by.min(limit)),
            self.answer_due(),
            self.trail.due(),
            self.page_wake(),
            self.step
                .as_ref()
                .filter(|step| !self.waits(step))
                .and_then(|step| step.wake(paused)),
        ]
        .into_iter()
        .flatten()
        .min()
    }

    fn command(&mut self, command: RunCommand, cx: &mut Cx<'_>) {
        match command {
            RunCommand::EndSpeech { keep } => self.end_speech(keep, cx),
            RunCommand::Stop { run } if run == self.id => self.stopped(cx),
            RunCommand::Pause { run } if run == self.id && self.pause.is_none() => {
                self.pause_for(PauseReason::PersonPaused {}, cx);
            }
            RunCommand::Resume { run } if run == self.id => self.resume(cx),
            RunCommand::Approve { approval } => self.approve(approval, cx),
            RunCommand::Deny { approval } => self.deny(approval, cx),
            RunCommand::Hold { approval, held } => self.hold(approval, held, cx),
            RunCommand::AnswerQuestion {
                question, answer, ..
            } => self.answer(question, &answer, cx),
            RunCommand::AnswerUnknown { step, answer, .. } => self.settle_unknown(step, answer, cx),
            RunCommand::Speak {}
            | RunCommand::Start { .. }
            | RunCommand::AddWords { .. }
            | RunCommand::Stop { .. }
            | RunCommand::Pause { .. }
            | RunCommand::Resume { .. } => {}
        }
    }

    fn taken(&mut self, taken: &Taken, cx: &mut Cx<'_>) {
        let leaving_a_card =
            *taken == Taken::PointerMoved && self.step.as_ref().is_some_and(|step| step.settled);
        let own_field = matches!(
            (taken, &self.rounds.secured),
            (Taken::SecureTyping(Some(holder)), Some(ours)) if holder == ours
        );
        if !self.acting.on() || leaving_a_card || own_field {
            return;
        }
        if let Some(step) = self.step.as_mut() {
            step.spoil();
        }
        let reason = match taken {
            Taken::Person | Taken::PointerMoved => PauseReason::PersonTookOver {},
            Taken::SecureTyping(_) => PauseReason::SecureTyping {},
            Taken::ListenerOff => PauseReason::ListenerOff {},
        };
        if self.pause.is_none() {
            self.pause_for(reason, cx);
        }
    }

    /// Keys are let go and takeover listening stops; it starts again before anything acts after the pause.
    /// While paused the person may scroll: where things were before is forgotten then.
    pub(crate) fn pause_for(&mut self, reason: PauseReason, cx: &mut Cx<'_>) {
        self.pause = Some((reason, cx.now.at));
        if let Some(step) = self.step.as_mut() {
            step.stage.stale();
        }
        // The keyboard may have moved while paused.
        self.rounds.secured = None;
        self.page_paused(cx.now.at);
        cx.emit(RunEvent::Paused {
            run: self.id,
            reason,
        });
        if self.acting.on() {
            cx.out.push(Effect::ReleaseKeys);
            cx.out.push(Effect::Unguard);
        }
    }

    fn resume(&mut self, cx: &mut Cx<'_>) {
        let Some((_, since)) = self.pause.take() else {
            return;
        };
        self.unpaused(since, cx.now.at);
        cx.emit(RunEvent::Resumed { run: self.id });
        // A plan held while paused acts on nothing: with no step under way it hears why with the
        // screen as it is now, and beside one it hears at once that a step is under way.
        match self
            .rounds
            .pending
            .take_if(|due| matches!(due, Due::Held(_)))
        {
            Some(Due::Held(call)) if self.step.is_some() => self.unrun(call, cx),
            Some(held) => {
                self.rounds.pending = Some(held);
                return self.look(None, cx);
            }
            None => {}
        }
        self.go_on(cx);
    }

    /// A proof's limit gets back the time the pause took.
    pub(crate) fn unpaused(&mut self, since: Instant, now: Instant) {
        self.page_resumed(now);
        self.restart(now);
        if let Some(Step {
            stage: Stage::Proving { until, .. },
            ..
        }) = self.step.as_mut()
            && let Some(later) = until.checked_add(now.saturating_duration_since(since))
        {
            *until = later;
        }
    }

    fn tick(&mut self, heard_before: bool, cx: &mut Cx<'_>) {
        if self.trail.due().is_some_and(|due| cx.now.at >= due) {
            self.end_hearing(cx);
        }
        if self.answer_due().is_some_and(|due| cx.now.at >= due) {
            return self.due(cx);
        }
        if self.page_due(cx) {
            return;
        }
        if self.held.is_some() && cx.now.at >= self.opened_at + TAP_LIMIT {
            self.let_go(cx);
        }
        if let Speech::Ending { by } = self.speech
            && cx.now.at >= by
        {
            return self.final_overdue(heard_before, cx);
        }
        if let Some((quiet_by, limit)) = self.rounds.settling
            && cx.now.at >= quiet_by.min(limit)
        {
            self.rounds.settling = None;
            cx.out.push(Effect::Unwatch);
            return self.look(None, cx);
        }
        if self.parse_at.is_some_and(|at| cx.now.at >= at) {
            self.parse_at = None;
            return self.read_sentence(cx);
        }
        if !self.step.as_ref().is_some_and(|step| self.waits(step)) {
            self.tick_step(cx);
        }
    }

    pub(crate) fn holding(&self) -> bool {
        self.phrase.is_some() && self.speech == Speech::Open
    }

    fn done(&mut self, outcome: Outcome, cx: &mut Cx<'_>) {
        if self.page_fronting()
            && let Outcome::Front(front) = outcome
        {
            return self.page_front(front, cx);
        }
        if self.step.is_none()
            && let Outcome::LookedAgain(apps) = outcome
        {
            self.installed = apps;
            self.parse_at = Some(cx.now.at);
            return;
        }
        if (self.relist
            || self.phrase == Some(Phrase::Listing)
            || matches!(
                self.thinking,
                Some(Thinking::Reading(_) | Thinking::Looking(_))
            ))
            && let Outcome::Visible(read) = outcome
        {
            return self.seen_for_model(read, cx);
        }
        match self.reading(outcome, cx) {
            Some(Outcome::Guarding(guarded)) => self.guarded(guarded, cx),
            Some(outcome) => self.step_done(outcome, cx),
            None => {}
        }
    }

    /// Starts the commands, from whichever source they came.
    pub(crate) fn run_plan(&mut self, commands: Vec<Command>, cx: &mut Cx<'_>) {
        self.plan = commands
            .into_iter()
            .map(|command| Order {
                command,
                chooser: Chooser::Person,
                element: None,
                at: 0,
                confirm: false,
                find: None,
            })
            .collect();
        self.acting = Acting::Person;
        cx.out.push(Effect::Guard);
    }

    /// If takeover listening cannot start, nothing is done.
    pub(crate) fn guarded(&mut self, guarded: Result<(), TakeoverError>, cx: &mut Cx<'_>) {
        match guarded {
            Ok(()) => self.rearmed(cx),
            Err(TakeoverError::NotAllowed(permission)) => {
                self.halt(crate::run::halt::End::Permission(permission), cx)
            }
        }
    }

    pub(crate) fn finish(&mut self, cx: &mut Cx<'_>) {
        match self.unproven.take().map(Unproven::words) {
            None => {
                let what = self.seen.clone().unwrap_or_else(|| "Done".to_owned());
                self.end(&what, Ending::Seen, cx);
            }
            Some(words) => self.end(&words, Ending::NotSeen, cx),
        }
    }

    /// Some of the words went in. In a model's sentence the model hears how many, and the same words
    /// planned again are typed again; without a model the run ends saying so.
    /// Part of a password is left for the person, never for the model to finish.
    fn partly_typed(&mut self, typed: usize, of: usize, secret: bool, cx: &mut Cx<'_>) {
        if secret {
            let words = format!(
                "Part of a password is in the field: {typed} of {of} characters. Clear it before you go on"
            );
            return self.not_done(&words, NotDoneReason::PartlyTyped, cx);
        }
        if let Some(call) = self.call.take() {
            let part = crate::ports::Outcome::Typed {
                at: self.rounds.at,
                typed,
                of,
            };
            return self.may_have_happened(call, part, cx);
        }
        let words = format!("Typed {typed} of {of} characters; the rest was not typed");
        self.not_done(&words, NotDoneReason::PartlyTyped, cx);
    }

    pub(crate) fn may_have_happened(&mut self, call: CallId, outcome: Settlement, cx: &mut Cx<'_>) {
        self.rounds.pending = Some(Due::Settled(call, outcome));
        let current = std::mem::take(&mut self.rounds.current);
        self.rounds.unseen.push(current);
        self.plan.clear();
        cx.out.push(Effect::Unwatch);
        self.look(None, cx);
    }

    /// The act went out and nothing showed that it worked.
    /// In a model's sentence the model hears it was not seen, and goes on from the new screen.
    fn not_seen(&mut self, why: &str, cx: &mut Cx<'_>) {
        if let Some(call) = self.call.take() {
            self.suspect(why);
            let failed = crate::ports::Outcome::Failed {
                at: self.rounds.at,
                why: crate::ports::Why::Unanswered,
            };
            return self.may_have_happened(call, failed, cx);
        }
        self.end(why, Ending::NotSeen, cx);
    }

    /// The act went out and the screen changed, but what it was for was not seen. In a model's
    /// sentence the model hears what changed and goes on from the new screen.
    fn unconfirmed(&mut self, change: Change, why: &str, cx: &mut Cx<'_>) {
        if let Some(call) = self.call.take() {
            self.suspect(why);
            let at = self.rounds.at;
            return self.may_have_happened(call, Settlement::Unconfirmed { at, change }, cx);
        }
        self.end(why, Ending::NotSeen, cx);
    }

    /// A step the model goes on after was not seen: the run cannot end as seen unless a later step
    /// is. A consequence already in doubt stays.
    fn suspect(&mut self, why: &str) {
        if !matches!(self.unproven, Some(Unproven::Consequence(_))) {
            self.unproven = Some(Unproven::Step(why.to_owned()));
        }
    }

    /// The only way out of a step that cannot go on, and of a request that cannot: each failure has
    /// chosen what it means before it gets here.
    pub(crate) fn halt(&mut self, halt: impl Into<Halt>, cx: &mut Cx<'_>) {
        match halt.into() {
            Halt::Back(why, words) => self.back(why, &words, cx),
            Halt::Unseen(words) => self.not_seen(&words, cx),
            Halt::Unconfirmed(change, words) => self.unconfirmed(change, &words, cx),
            Halt::Typed { typed, of, secret } => self.partly_typed(typed, of, secret, cx),
            Halt::End(end) => match end.verdict() {
                Verdict::NotDone(words, reason) => self.not_done(&words, reason, cx),
                Verdict::Failed(failure) => self.fail(failure, cx),
            },
        }
    }

    /// Nothing was done. In a model's sentence the model hears why, and picks again from the new
    /// screen; without a model the run ends with the words.
    fn back(&mut self, why: crate::ports::Why, words: &str, cx: &mut Cx<'_>) {
        if let Some(call) = self.call.take() {
            let failed = crate::ports::Outcome::Failed {
                at: self.rounds.at,
                why,
            };
            if matches!(
                why,
                crate::ports::Why::Unclear | crate::ports::Why::Unlisted
            ) {
                // The same label again is told as unclear again, never as repeated.
                let current = &self.rounds.current;
                self.rounds.tried.retain(|(key, _)| key != current);
            }
            self.rounds.pending = Some(Due::Settled(call, failed));
            self.plan.clear();
            cx.out.push(Effect::Unwatch);
            return self.look(None, cx);
        }
        self.not_done(words, NotDoneReason::Missed, cx);
    }

    /// The model says the request is done: the check is still only what was seen.
    pub(crate) fn claimed_done(&mut self, cx: &mut Cx<'_>) {
        if self.seen.is_none() && self.unproven.is_none() {
            return self.end("Nothing was seen to change", Ending::NotSeen, cx);
        }
        self.finish(cx);
    }

    /// This step was not done; earlier steps may have been.
    fn not_done(&mut self, why: &str, reason: NotDoneReason, cx: &mut Cx<'_>) {
        self.end(why, Ending::NotDone(reason), cx);
    }

    fn end(&mut self, text: &str, ending: Ending, cx: &mut Cx<'_>) {
        let Some(text) = short(text) else {
            return self.fail(Failure::Unexpected {}, cx);
        };
        let check = match ending {
            Ending::Seen => Check::Seen { what: text },
            Ending::NotSeen => Check::NotSeen { why: text },
            Ending::NotDone(reason) => Check::NotDone { why: text, reason },
        };
        cx.emit(RunEvent::Finished {
            run: self.id,
            summary: self.summary(),
            check,
        });
        self.close(cx);
    }

    fn fail(&mut self, failure: Failure, cx: &mut Cx<'_>) {
        if self.speech != Speech::Closed && !self.voice {
            cx.out.push(Effect::CancelListening);
        }
        cx.emit(RunEvent::Failed {
            run: self.id,
            failure,
        });
        self.close(cx);
    }

    pub(crate) fn stopped(&mut self, cx: &mut Cx<'_>) {
        if self.speech != Speech::Closed && !self.voice {
            cx.out.push(Effect::CancelListening);
        }
        let pending = self.rounds.pending.take().map(Due::call);
        if let Some(call) = self.call.take().or(pending) {
            cx.out.push(Effect::Model(Talking::Settle(
                call,
                Settlement::Stopped,
                None,
            )));
        }
        let not_done = self.step.as_ref().and_then(|step| short(&step.describe()));
        cx.emit(RunEvent::Stopped {
            run: self.id,
            not_done,
        });
        self.close(cx);
    }

    fn summary(&self) -> String {
        if self.done.is_empty() {
            "Nothing was done".to_owned()
        } else {
            self.done.join(", ")
        }
    }

    fn close(&mut self, cx: &mut Cx<'_>) {
        cx.out.push(Effect::Unwatch);
        if std::mem::take(&mut self.microphone_on) {
            cx.out.push(Effect::Model(Talking::CancelHearing));
        }
        if self.mind != Mind::Absent {
            cx.out.push(Effect::Model(Talking::Close));
        }
        if self.acting.on() {
            cx.out.push(Effect::ReleaseKeys);
            cx.out.push(Effect::Unguard);
        }
        cx.ended = true;
    }
}

#[derive(Clone, Copy)]
enum Ending {
    Seen,
    NotSeen,
    NotDone(NotDoneReason),
}

/// Clips text to what a `ShortText` holds; blank text has none.
pub(crate) fn short(text: &str) -> Option<ShortText> {
    ShortText::try_from(text.trim().chars().take(200).collect::<String>()).ok()
}

/// For an act that has no element of its own, such as a shortcut.
pub(crate) fn nowhere() -> Target {
    Target {
        role: Role::Other,
        label: None,
        bounds: Rect {
            x_pt: 0,
            y_pt: 0,
            width_pt: 0,
            height_pt: 0,
        },
    }
}

pub(crate) const NO_WINDOW: WindowId = WindowId::new(0);
