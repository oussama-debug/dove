use std::borrow::Cow;
use std::hash::BuildHasher;
use std::time::{Duration, Instant};

use dove_contract::run::{Act, Action, Approval, Mark, Place, Question, Role, RunEvent};
use dove_contract::value::{
    App, AppId, ApprovalId, Around, Choices, ConsentText, NamedKey, QuestionId, StepId, WindowId,
};
use unicode_normalization::UnicodeNormalization;

use crate::command::{Command, fold};
use crate::policy::{self, Chooser, Decision, Risk};
use crate::ports::{Element, ElementId, Layout, ReadError, Scroll, Seen, Shortcut};
use crate::run::engine::{
    Acting, Cx, Effect, NO_WINDOW, Order, Run, Runs, Secret, nowhere, seconds, short,
};
use crate::run::find::Find;
use crate::run::halt::{End, Miss};
use crate::run::think::{Mind, order_key};

/// Typing goes in pieces this long, so a stop or a takeover is seen between them.
pub(crate) const PIECE: usize = 8;
/// Any run of this many characters of a password, or the whole of a shorter one, is never typed
/// elsewhere.
const SECRET_RUN: usize = 6;

const NONE_OF_THESE: &str = "None of these";

pub(crate) struct Step {
    pub(crate) id: StepId,
    pub(crate) command: Command,
    pub(crate) chooser: Chooser,
    /// The very element to act on, named by its number in the model's list.
    pub(crate) element: Option<Element>,
    /// The model's step it came from, counted from 0.
    pub(crate) at: usize,
    pub(crate) confirm: bool,
    /// A model's label is looked for in the visible elements and the menu commands: the first read waits here.
    pub(crate) visible: Option<Result<Seen, ReadError>>,
    pub(crate) stage: Stage,
    /// The person approved it: if no effect is seen, its result is unknown.
    pub(crate) consequence: bool,
    /// A card of this step was settled: a pointer move is the hand leaving it, until the step ends.
    pub(crate) settled: bool,
    /// Read again once, or looked for the app again once; never twice.
    pub(crate) retried: bool,
    /// Waiting for the app to change and read again, until this time.
    pub(crate) reread_until: Option<Instant>,
    /// The app did not finish showing its elements in time.
    pub(crate) unready: bool,
    /// Matches of the typed words the field held before typing.
    pub(crate) before: Option<usize>,
    /// Characters typed and answered.
    pub(crate) typed: usize,
    /// Types into a password field: its words are never shown, nor carried to the act after it.
    // shortcut: the typed secret is not zeroized after use; upgrade with the vault adapter.
    pub(crate) secret: bool,
    pub(crate) action: Option<Action>,
    pub(crate) find: Option<Find>,
}

pub(crate) enum Stage {
    Waiting,
    /// Waiting for `look_again` after the app was gone.
    Looking(App),
    /// Looked once and found nothing; waits for the app to change before reading again.
    Rereading {
        until: Instant,
    },
    /// A list was turned a page; waits for the wheel's answer.
    Paging,
    /// Lets the inbox be read before going on, after a slow call.
    Next {
        at: Instant,
        then: After,
    },
    Choosing {
        question: QuestionId,
        among: Vec<Element>,
        /// The last choice says none of these is the one.
        none: bool,
    },
    Asking {
        approval: ApprovalId,
        expires: Instant,
        /// The latest it can run out, held or not.
        cap: Instant,
        /// The time it had left when the pointer came onto it; its deadline is `cap` meanwhile.
        held: Option<Duration>,
        expired: bool,
        pick: Pick,
        risk: Risk,
    },
    /// A card was settled; takeover listening starts again before anything acts.
    Rearming(After),
    Watching(Pending),
    Acting(Proof),
    Typing {
        into: Element,
        sent: usize,
        next: Instant,
    },
    /// The field is read before typing, so the proof can count one more match than before.
    Measuring(Element),
    /// Waits for the front app, read again after a card or a pause.
    Checking(After),
    /// Waits for the front app, read when a step that works in it begins.
    Fronting,
    /// A piece is out; `sent` counts it.
    Typed {
        into: Element,
        sent: usize,
    },
    Proving {
        proof: Proof,
        until: Instant,
        poll: Instant,
        since: Since,
    },
    Unknown,
}

pub(crate) enum Pick {
    Nothing,
    Element(Element),
}

pub(crate) enum After {
    Act(Pick),
    Judge(Element),
    Open(App),
    /// Goes on with the stage a pause interrupted.
    Continue(Box<Stage>),
    /// Sends a decided act.
    Send(Pending),
}

/// An act decided and not yet sent. It goes out only on a tick after the inbox was read, never while paused.
pub(crate) enum Pending {
    Press(Element),
    /// A text field gets the keyboard rather than a press.
    Focus(Element),
    Shortcut(Shortcut),
    Return,
    /// With where the shown elements were before it, when they could be read.
    Scroll(Scroll, Option<Layout>),
    Open(App),
    Search(String),
}

/// What happened in the app while a proof was awaited.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Since {
    Clean,
    /// The app changed: a row press earned the whole wait, and a proof that reads its own item read
    /// it at once.
    Noticed,
    /// The person may have acted, so nothing seen proves the step.
    Spoiled,
}

pub(crate) enum Proof {
    Front(App),
    /// This very field has the keyboard.
    Focused(Element),
    Changed,
    Text(Element),
    /// This very row or tab reads as selected; any other change proves nothing.
    Selected(Element),
    /// A change, or the app's shown elements moved as this scroll moves them; with the last look that
    /// saw them moved, as one look is not enough while the page still moves.
    Moved(App, Scroll, Layout, Option<Layout>),
    /// Seen moved by looking: proven on the next tick, once any notice of the person's is read.
    Looked,
}

impl Stage {
    /// After any pause the person may have scrolled or selected: where things were before a scroll and
    /// a selection read back are stale, and only a notice can prove the step.
    pub(crate) fn stale(&mut self) {
        if let Self::Watching(Pending::Scroll(_, before))
        | Self::Next {
            then: After::Send(Pending::Scroll(_, before)),
            ..
        } = self
        {
            *before = None;
        } else if let Self::Proving {
            proof,
            since: Since::Clean | Since::Noticed,
            ..
        } = self
            && matches!(proof, Proof::Moved(..) | Proof::Looked | Proof::Selected(_))
        {
            *proof = Proof::Changed;
        }
    }
}

impl Step {
    pub(crate) fn wake(&self, paused: bool) -> Option<Instant> {
        match &self.stage {
            Stage::Typing { next, .. } | Stage::Next { at: next, .. } if !paused => Some(*next),
            Stage::Rereading { until } if !paused => Some(*until),
            // The limit stands still while paused.
            Stage::Proving {
                since: Since::Clean | Since::Noticed,
                ..
            } if paused => None,
            Stage::Proving {
                proof: Proof::Changed,
                until,
                ..
            } => Some(*until),
            Stage::Proving { until, poll, .. } => Some((*until).min(*poll)),
            Stage::Asking {
                expires,
                expired: false,
                ..
            } => Some(*expires),
            Stage::Waiting
            | Stage::Looking(_)
            | Stage::Measuring(_)
            | Stage::Checking(_)
            | Stage::Fronting
            | Stage::Rereading { .. }
            | Stage::Paging
            | Stage::Next { .. }
            | Stage::Choosing { .. }
            | Stage::Asking { .. }
            | Stage::Rearming(_)
            | Stage::Watching(_)
            | Stage::Acting(_)
            | Stage::Typing { .. }
            | Stage::Typed { .. }
            | Stage::Unknown => None,
        }
    }

    pub(crate) fn spoil(&mut self) {
        if let Stage::Proving {
            proof: Proof::Changed | Proof::Selected(_) | Proof::Moved(..) | Proof::Looked,
            since,
            ..
        } = &mut self.stage
        {
            *since = Since::Spoiled;
        }
    }

    pub(crate) fn describe(&self) -> String {
        match &self.command {
            Command::Open { app, .. } => format!("Opened {}", app.name.as_str()),
            Command::Menu(label) => format!("Chose “{}”", label.as_str()),
            Command::Press(label) => format!("Pressed “{}”", label.as_str()),
            Command::Type(_) if self.secret => "Typed a password".to_owned(),
            Command::Type(words) if self.typed > 0 && self.typed < words.chars().count() => {
                format!(
                    "Typed {} of {} characters",
                    self.typed,
                    words.chars().count()
                )
            }
            Command::Type(words) => format!("Typed {} characters", words.chars().count()),
            Command::Scroll(way) => format!("Scrolled {}", scroll_words(*way)),
            Command::Shortcut(said) => shortcut_words(*said).to_owned(),
            Command::Return => "Pressed Return".to_owned(),
            Command::SearchWeb(_) => "Searched the web".to_owned(),
        }
    }

    pub(crate) fn words(&self) -> &str {
        match &self.command {
            Command::Type(words) | Command::SearchWeb(words) => words,
            Command::Open { .. }
            | Command::Menu(_)
            | Command::Press(_)
            | Command::Scroll(_)
            | Command::Shortcut(_)
            | Command::Return => "",
        }
    }
}

const fn scroll_words(way: Scroll) -> &'static str {
    match way {
        Scroll::Up => "up",
        Scroll::Down => "down",
        Scroll::Top => "to the top",
        Scroll::Bottom => "to the bottom",
    }
}

const fn shortcut_words(said: Shortcut) -> &'static str {
    match said {
        Shortcut::Back => "Went back",
        Shortcut::Forward => "Went forward",
        Shortcut::NewTab => "Opened a new tab",
        Shortcut::NextTab => "Went to the next tab",
        Shortcut::PreviousTab => "Went to the previous tab",
    }
}

pub(crate) fn characters(words: &str) -> u32 {
    u32::try_from(words.chars().count()).unwrap_or(u32::MAX)
}

impl Run {
    /// Starts the next command, unless paused or one is under way; with none left the run is finished.
    pub(crate) fn begin(&mut self, cx: &mut Cx<'_>) {
        if self.pause.is_some() || self.step.is_some() {
            return;
        }
        let Some(order) = self.plan.pop_front() else {
            return self.planned(cx);
        };
        self.rounds.current = order_key(&order, &self.rounds.keys);
        let Order {
            command,
            chooser,
            element,
            at,
            confirm,
            find,
        } = order;
        self.rounds.at = at;
        self.steps = self.steps.saturating_add(1);
        let mut step = Step {
            id: StepId::new(self.steps),
            command,
            chooser,
            element,
            at,
            confirm,
            visible: None,
            stage: Stage::Waiting,
            consequence: false,
            settled: false,
            reread_until: None,
            retried: false,
            unready: false,
            before: None,
            typed: 0,
            secret: false,
            action: None,
            find,
        };
        if let Some(stage) = self.first_stage(&mut step, cx) {
            step.stage = stage;
            self.step = Some(step);
        }
    }

    /// The plan has no step left: its call is settled.
    fn planned(&mut self, cx: &mut Cx<'_>) {
        if self.thinking.is_some() || self.rounds.settling.is_some() {
            return;
        }
        if let Mind::Failed(error) = self.mind {
            return self.model_failed(error, cx);
        }
        if let Some(call) = self.call.take() {
            self.rounds.pending = Some(crate::run::engine::Due::Settled(
                call,
                crate::ports::Outcome::Done,
            ));
            return self.settle_then_look(cx);
        }
        match self.acting {
            Acting::Person => self.finish(cx),
            Acting::Model | Acting::No => {}
        }
    }

    fn first_stage(&mut self, step: &mut Step, cx: &mut Cx<'_>) -> Option<Stage> {
        if matches!(step.command, Command::Open { .. } | Command::SearchWeb(_)) {
            // A step that brings its own app to the front does not need the earlier one.
            self.resume_in = None;
        }
        match &step.command {
            Command::Open { app, or } if or.is_empty() && !step.confirm => {
                let app = app.clone();
                self.open(step, app, cx)
            }
            Command::Open { app, or } => {
                let names = std::iter::once(app)
                    .chain(or)
                    .map(|app| format!("{} ({})", app.name.as_str(), app.id.as_str()));
                self.question(
                    "Which app?",
                    &names.collect::<Vec<_>>(),
                    Vec::new(),
                    step.confirm,
                    cx,
                )
            }
            Command::Menu(_)
            | Command::Press(_)
            | Command::Type(_)
            | Command::Scroll(_)
            | Command::Shortcut(_)
            | Command::Return => {
                cx.out.push(Effect::ReadFront);
                Some(Stage::Fronting)
            }
            Command::SearchWeb(words) if self.repeats_secret(words, None) => {
                self.halt(End::Refused(policy::Refusal::Secret), cx);
                None
            }
            Command::SearchWeb(_) if !self.rounds.secrets.is_empty() => {
                let decision = policy::after_secret(Decision::Go, cx.rules);
                self.decide(step, decision, Pick::Nothing, cx)
            }
            Command::SearchWeb(words) => {
                let words = words.clone();
                Some(self.search(step, words, cx))
            }
        }
    }

    /// The front app was just read: the step works in it.
    pub(crate) fn in_front(&mut self, step: &mut Step, cx: &mut Cx<'_>) -> Option<Stage> {
        match &step.command {
            Command::Scroll(_) => self.decide(step, policy::scroll(cx.rules), Pick::Nothing, cx),
            Command::Shortcut(_) => {
                self.decide(step, policy::said_shortcut(cx.rules), Pick::Nothing, cx)
            }
            Command::Return
            | Command::Menu(_)
            | Command::Press(_)
            | Command::Type(_)
            | Command::Open { .. }
            | Command::SearchWeb(_) => self.prepare_then_read(step, cx),
        }
    }

    fn started(&self, step: &mut Step, action: Action, around: Around, cx: &mut Cx<'_>) {
        cx.emit(RunEvent::StepStarted {
            run: self.id,
            step: step.id,
            action: action.clone(),
            around,
        });
        step.action = Some(action);
    }

    pub(crate) fn open(&mut self, step: &mut Step, app: App, cx: &mut Cx<'_>) -> Option<Stage> {
        if let Some(refusal) = policy::app(&app, cx.rules) {
            self.halt(End::Refused(refusal), cx);
            return None;
        }
        self.started(step, Action::OpenApp { app: app.clone() }, no_around(), cx);
        Some(send_next(Pending::Open(app), cx))
    }

    /// The front app is prepared once, when acting on it begins, then read. A step that already holds
    /// its element is never preceded by a read: a new read voids the ids of the one before.
    fn prepare_then_read(&mut self, step: &mut Step, cx: &mut Cx<'_>) -> Option<Stage> {
        let Some(front) = self.front.clone() else {
            self.halt(Miss::NoFront, cx);
            return None;
        };
        if let Some(refusal) = policy::app(&front, cx.rules) {
            self.halt(End::Refused(refusal), cx);
            return None;
        }
        if let Some(element) = step.element.take() {
            return self.judge(step, element, cx);
        }
        let peek =
            self.launching(cx) && !matches!(step.command, Command::Type(_) | Command::Return);
        if self.prepared.contains(&front.id) || peek {
            step.unready = self.unready.contains(&front.id);
            return Some(read_front(front, &step.command, cx));
        }
        self.ask_page(front, cx);
        Some(Stage::Waiting)
    }

    pub(crate) fn question(
        &mut self,
        text: &str,
        choices: &[String],
        among: Vec<Element>,
        none: bool,
        cx: &mut Cx<'_>,
    ) -> Option<Stage> {
        if choices.len() > MOST_CHOICES {
            self.halt(Miss::TooMany, cx);
            return None;
        }
        let none_of_these = none.then_some(NONE_OF_THESE);
        let shown: Option<Vec<_>> = choices
            .iter()
            .map(String::as_str)
            .chain(none_of_these)
            .map(short)
            .collect();
        let (Some(text), Some(Ok(choices))) = (short(text), shown.map(Choices::try_from)) else {
            self.halt(Miss::TooMany, cx);
            return None;
        };
        let id = QuestionId::new(cx.ids.next());
        cx.out.push(Effect::Unguard);
        cx.emit(RunEvent::QuestionAsked {
            run: self.id,
            question: Question { id, text, choices },
        });
        Some(Stage::Choosing {
            question: id,
            among,
            none,
        })
    }

    pub(crate) fn decide(
        &mut self,
        step: &mut Step,
        decision: Decision,
        pick: Pick,
        cx: &mut Cx<'_>,
    ) -> Option<Stage> {
        match decision {
            Decision::Go => self.act(step, pick, cx),
            Decision::Ask(risk) => self.ask(step, risk, pick, cx),
            Decision::Refuse(refusal) => {
                self.halt(End::Refused(refusal), cx);
                None
            }
        }
    }

    pub(crate) fn ask(
        &mut self,
        step: &Step,
        risk: Risk,
        pick: Pick,
        cx: &mut Cx<'_>,
    ) -> Option<Stage> {
        let Some(app) = self.front.clone() else {
            self.halt(Miss::NoFront, cx);
            return None;
        };
        let Some(act) = act_for(risk, place_of(app, &pick), &self.sent_words(step)) else {
            self.halt(End::Refused(policy::Refusal::Unshown), cx);
            return None;
        };
        if let Pick::Element(element) = &pick {
            cx.emit(RunEvent::Annotation {
                run: self.id,
                mark: Mark::Highlight {
                    bounds: element.target.bounds,
                },
            });
        }
        let id = ApprovalId::new(cx.ids.next());
        let approval = Approval {
            id,
            asked_at_unix_s: cx.now.unix_s,
            expires_at_unix_s: Some(cx.now.unix_s.saturating_add(seconds(self.life()))),
            act,
            people: None,
            can_undo: None,
            warning: None,
        };
        cx.out.push(Effect::Unguard);
        cx.emit(RunEvent::ApprovalNeeded {
            run: self.id,
            approval,
        });
        Some(self.asking(id, risk, pick, cx))
    }

    /// While the talk key is held an app may read it as held down and do another thing than asked:
    /// a press, a menu command, an open, a shortcut, Return or a web search waits for key up. Typing,
    /// a field and a scroll go ahead.
    pub(crate) fn waits(&self, step: &Step) -> bool {
        let Stage::Next {
            then: After::Send(pending),
            ..
        } = &step.stage
        else {
            return false;
        };
        self.holding() && !matches!(pending, Pending::Focus(_) | Pending::Scroll(..))
    }

    /// Whether the words hold any part of a password typed earlier in this run, in any case, width or
    /// punctuation, or inside other text. A password typed into `own`'s app does not count.
    pub(crate) fn repeats_secret(&self, words: &str, own: Option<&AppId>) -> bool {
        let (folded, raw) = (compact(words), bare(words));
        self.rounds
            .secrets
            .iter()
            .filter(|secret| Some(&secret.app) != own)
            .any(|secret| {
                self.holds(&folded, &secret.folded)
                    || secret
                        .raw
                        .as_ref()
                        .is_some_and(|runs| self.holds(&raw, runs))
            })
    }

    fn holds(&self, text: &[char], runs: &Runs) -> bool {
        runs.size > 0
            && text
                .windows(runs.size)
                .any(|run| runs.hashes.contains(&self.hash(run)))
    }

    fn runs(&self, text: &[char]) -> Runs {
        let size = text.len().min(SECRET_RUN);
        Runs {
            size,
            hashes: text
                .windows(size.max(1))
                .map(|run| self.hash(run))
                .collect(),
        }
    }

    fn hash(&self, run: &[char]) -> u64 {
        self.rounds.keys.hash_one(run)
    }

    /// Keeps a password this step types, for the rest of the run, as keyed hashes of its runs. Folding
    /// drops marks and symbols, so a password it leaves short is also kept as typed.
    fn keep_secret(&mut self, words: &str, app: AppId, field: (ElementId, WindowId)) {
        let (folded, raw) = (compact(words), bare(words));
        let short = folded.len() < 4 || folded.len() * 2 < raw.len();
        let secret = Secret {
            folded: self.runs(&folded),
            raw: short.then(|| self.runs(&raw)),
            app,
            field,
        };
        self.rounds.secrets.push(secret);
    }

    fn search(&self, step: &mut Step, words: String, cx: &mut Cx<'_>) -> Stage {
        let action = Action::OpenAddress {
            target: nowhere(),
            characters: characters(&words),
        };
        self.started(step, action, no_around(), cx);
        send_next(Pending::Search(words), cx)
    }

    /// The words an act would send: what this step types or searches, or what the step just before
    /// typed. A password is shown only as its length.
    fn sent_words<'a>(&'a self, step: &'a Step) -> Cow<'a, str> {
        match &step.command {
            Command::Press(_) | Command::Menu(_) | Command::Return => {
                Cow::Borrowed(self.typed_before.as_deref().unwrap_or_default())
            }
            Command::Type(words) if step.secret => {
                Cow::Owned(format!("a password, {} characters", words.chars().count()))
            }
            Command::Type(words) | Command::SearchWeb(words) => Cow::Borrowed(words),
            Command::Open { .. } | Command::Scroll(_) | Command::Shortcut(_) => Cow::Borrowed(""),
        }
    }

    /// Typing starts by reading what the field holds, so what goes in can be counted after.
    fn typing(&mut self, step: &mut Step, into: Element, app: AppId, cx: &mut Cx<'_>) -> Stage {
        self.rounds.secured = (step.secret || into.secure).then(|| app.clone());
        if step.secret {
            self.keep_secret(step.words(), app, (into.id, into.window));
        }
        // Only the person sees a password's length, on a card.
        let action = Action::Type {
            target: into.target.clone(),
            characters: if step.secret {
                0
            } else {
                characters(step.words())
            },
        };
        self.started(step, action, into.around.clone(), cx);
        cx.out.push(Effect::ReadText(into.clone()));
        Stage::Measuring(into)
    }

    pub(crate) fn act(&mut self, step: &mut Step, pick: Pick, cx: &mut Cx<'_>) -> Option<Stage> {
        let Some(front) = self.front.clone() else {
            self.halt(Miss::NoFront, cx);
            return None;
        };
        let pick = match (&step.command, pick) {
            (Command::Type(_), Pick::Element(into)) => {
                return Some(self.typing(step, into, front.id, cx));
            }
            (Command::SearchWeb(words), _) => {
                let words = words.clone();
                return Some(self.search(step, words, cx));
            }
            (_, pick) => pick,
        };
        let (pending, action, around) = match (whole_app(&step.command), pick) {
            (Some((pending, action)), _) => (pending, action, no_around()),
            (None, Pick::Element(element)) => {
                let around = element.around.clone();
                let pending = if element.target.role == Role::TextField {
                    Pending::Focus(element.clone())
                } else {
                    Pending::Press(element.clone())
                };
                (
                    pending,
                    Action::Click {
                        target: element.target,
                    },
                    around,
                )
            }
            (None, Pick::Nothing) => {
                self.halt(End::Broken, cx);
                return None;
            }
        };
        self.started(step, action, around, cx);
        cx.out.push(match pending {
            Pending::Scroll(..) if !step.consequence => Effect::ReadShown(front),
            Pending::Scroll(..)
            | Pending::Press(_)
            | Pending::Focus(_)
            | Pending::Shortcut(_)
            | Pending::Return
            | Pending::Open(_)
            | Pending::Search(_) => Effect::Watch(front),
        });
        Some(Stage::Watching(pending))
    }
}

/// An act on the app in front as a whole, with no element of it.
fn whole_app(command: &Command) -> Option<(Pending, Action)> {
    let target = nowhere();
    Some(match command {
        Command::Scroll(way) => (Pending::Scroll(*way, None), Action::Scroll { target }),
        Command::Shortcut(which) => (Pending::Shortcut(*which), Action::Click { target }),
        Command::Return => (
            Pending::Return,
            Action::KeyPress {
                target,
                key: NamedKey::Return,
            },
        ),
        Command::Open { .. }
        | Command::Menu(_)
        | Command::Press(_)
        | Command::Type(_)
        | Command::SearchWeb(_) => return None,
    })
}

/// A card offers at most this many real choices.
pub(crate) const MOST_CHOICES: usize = 3;

pub(crate) fn read_front(front: App, command: &Command, cx: &mut Cx<'_>) -> Stage {
    cx.out.push(match command {
        Command::Type(_) | Command::Return => Effect::ReadFocused,
        Command::Menu(_) => Effect::ReadMenus(front),
        Command::Open { .. }
        | Command::Press(_)
        | Command::Scroll(_)
        | Command::Shortcut(_)
        | Command::SearchWeb(_) => Effect::ReadVisible(front),
    });
    Stage::Waiting
}

/// The act waits one turn, so a stop or a takeover already in the inbox is seen before it goes out.
pub(crate) fn send_next(pending: Pending, cx: &Cx<'_>) -> Stage {
    Stage::Next {
        at: cx.now.at,
        then: After::Send(pending),
    }
}

/// The words as typed, width aside, with every space taken out.
fn bare(words: &str) -> Vec<char> {
    words
        .nfkc()
        .filter(|character| !character.is_whitespace())
        .collect()
}

/// The words folded, with every space and mark taken out, so case, width and punctuation hide
/// nothing.
fn compact(words: &str) -> Vec<char> {
    fold(&words.nfkc().collect::<String>())
        .chars()
        .filter(|character| *character != ' ')
        .collect()
}

fn no_around() -> Around {
    Around::none()
}

fn consent(words: &str) -> Option<ConsentText> {
    ConsentText::try_from(words.to_owned()).ok()
}

/// Where a card's act happens: the picked element, or the app as a whole.
fn place_of(app: App, pick: &Pick) -> Place {
    match pick {
        Pick::Element(element) => Place {
            app,
            window: element.window,
            target: element.target.clone(),
            around: element.around.clone(),
        },
        Pick::Nothing => Place {
            app,
            window: NO_WINDOW,
            target: nowhere(),
            around: no_around(),
        },
    }
}

/// The act a card asks about; none when it would have to ask without the words it is about.
fn act_for(risk: Risk, place: Place, words: &str) -> Option<Act> {
    let shown = consent(words);
    let shows_words = matches!(
        risk,
        Risk::Send | Risk::LineBreak | Risk::AfterSecret | Risk::Terminal
    );
    if shows_words && shown.is_none() && !words.is_empty() {
        return None;
    }
    Some(match risk {
        Risk::Send | Risk::LineBreak | Risk::AfterSecret => Act::Send {
            place,
            to: None,
            words: shown,
        },
        Risk::Delete => Act::Delete { place, what: None },
        Risk::Pay => Act::Pay {
            place,
            amount: None,
            to: None,
        },
        Risk::Terminal => match shown {
            Some(command) => Act::Install { place, command },
            None => Act::Unknown { place },
        },
        Risk::Install | Risk::Leave | Risk::Unlabeled | Risk::Setting | Risk::Unclear => {
            Act::Unknown { place }
        }
    })
}
