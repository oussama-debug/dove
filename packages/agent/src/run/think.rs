use std::collections::hash_map::RandomState;
use std::hash::BuildHasher;

use dove_contract::app::Rules;
use dove_contract::run::{Question, RunEvent, TranscriptStage};
use dove_contract::value::{App, Around, Choices, QuestionId, ShortText};

use crate::command::{Command, Label, apps_named, fold};
use crate::policy::{self, Chooser};
use crate::ports::{
    Busy, CallId, Captured, Cut, Effect as Claimed, Element, Entry, ListName, ListShown,
    MicrophoneError, ModelError, Outcome as Settlement, ReadError, Said, Screen, Seen, Shown,
    SoundFormat, Step, Target, Text, Turn, Why,
};
use crate::run::engine::{
    Acting, Between, Cx, Due, Effect, Order, Run, SETTLE_LIMIT, SETTLE_QUIET, Speech, Talking,
    short,
};
use crate::run::find::Find;
use crate::run::halt::{End, Unheard};
use crate::run::line::{Exchange, Line, Owed};
use crate::run::step::{MOST_CHOICES, Stage};

/// Whether this run has a model, and how its session stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Mind {
    Absent,
    Opening,
    Ready,
    Failed(ModelError),
}

/// The person's speech, apart from the model's work, so a plan can run while it goes on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Phrase {
    /// The screen's list is read first, and sound waits in the inbox.
    Listing,
    /// The screen and the start of speech went out; each piece of sound follows as it comes.
    Open,
    /// A short quiet ended a phrase while the key is held; the sound after it is kept.
    Between,
    /// The key was let go; the pieces the microphone still held come before the end.
    Ending,
    /// Every piece came, and the end waits for the list read again.
    Heard,
}

pub(crate) enum Thinking {
    /// The front app's elements are being read for this sentence.
    Reading(String),
    /// The words wait for the session to be ready and for no exchange to be open.
    Waiting(Turn),
    /// The app is read again after a plan, or after the person chose: the screen goes out, with the
    /// person's choice as words when there is one.
    Looking(Option<String>),
}

impl Run {
    /// A spoken run with a model that hears sound starts the microphone at once; otherwise it reads on.
    pub(crate) fn model_opened(
        &mut self,
        open: Option<Result<(), ModelError>>,
        sound: Option<SoundFormat>,
        cx: &mut Cx<'_>,
    ) {
        self.mind = match open {
            None => Mind::Absent,
            Some(Ok(())) => Mind::Opening,
            // No key at the opening itself means no provider is set up: the computer's speech and the
            // known commands, as with no model. A refused or unreadable key is said, never passed over;
            // a key gone after a model was found fails in the session, until the next start.
            Some(Err(ModelError::NoKey)) => Mind::Absent,
            Some(Err(error)) => Mind::Failed(error),
        };
        match sound {
            Some(format) if self.speech == Speech::Open && self.mind != Mind::Absent => {
                self.voice = true;
                if let Mind::Failed(error) = self.mind {
                    return self.model_failed(error, cx);
                }
                self.kept.hear(format);
                cx.out.push(Effect::Model(Talking::Hear(format)));
            }
            Some(_) | None => cx.out.push(Effect::ReadInstalled),
        }
    }

    /// A sentence that is not a whole chain of known commands goes to the model with what is on the screen.
    pub(crate) fn think(&mut self, sentence: String, cx: &mut Cx<'_>) {
        self.thinking = Some(Thinking::Reading(sentence));
        self.read_window(cx);
    }

    /// A read that failed goes on with no list: the model can still open an app or ask.
    pub(crate) fn seen_for_model(&mut self, read: Result<Seen, ReadError>, cx: &mut Cx<'_>) {
        let windowless = matches!(&read, Ok(seen) if self.awaits_window(seen, cx));
        let (elements, whole) = match read {
            Ok(seen) => {
                self.rounds.list_names = seen.lists;
                (seen.elements, seen.whole)
            }
            Err(_) => {
                self.rounds.list_names.clear();
                (Vec::new(), false)
            }
        };
        if std::mem::take(&mut self.relist) {
            return self.relisted(elements, whole, cx);
        }
        if self.phrase == Some(Phrase::Listing) {
            return self.screen_out(elements, whole, cx);
        }
        match self.thinking.take() {
            Some(Thinking::Looking(None)) if windowless => self.settle(cx),
            Some(Thinking::Reading(sentence)) => self.ask_model(sentence, elements, whole, cx),
            Some(Thinking::Looking(Some(words))) => self.ask_model(words, elements, whole, cx),
            Some(Thinking::Looking(None)) => match self.unprepared_front(cx) {
                Some(front) => {
                    self.thinking = Some(Thinking::Looking(None));
                    self.ask_page(front, cx);
                }
                None => self.screen_after(elements, whole, cx),
            },
            other @ (Some(Thinking::Waiting(_)) | None) => {
                self.thinking = other;
            }
        }
    }

    pub(crate) fn hearing(&mut self, heard: Result<(), MicrophoneError>, cx: &mut Cx<'_>) {
        match heard {
            Ok(()) => {
                self.microphone_on = true;
                self.held = Some(Vec::new());
                self.phrase = Some(Phrase::Listing);
                cx.out.push(Effect::ReadInstalled);
            }
            Err(error) => self.microphone_failed(error, cx),
        }
    }

    /// The screen goes out before the speech starts, so the model has it before the person ends.
    fn screen_out(&mut self, elements: Vec<Element>, whole: bool, cx: &mut Cx<'_>) {
        let front = self.touchable_front(cx);
        let listed = self.list(elements, whole, cx.rules);
        let screen = self.screen(front, listed);
        self.tell(turn(screen), cx);
        self.tell(Turn::SpeechStarts, cx);
        self.phrase = Some(Phrase::Open);
        if self
            .touchable_front(cx)
            .is_some_and(|front| !self.prepared.contains(&front.id))
        {
            self.relist = true;
            self.read_window(cx);
        }
    }

    /// The screen read again once its app was prepared goes out at the end of the speech if it differs
    /// from the one sent, or as a part if the app could not be prepared. Until then the model's numbers
    /// still point into the list it has: a plan on them is answered with the new one.
    fn relisted(&mut self, elements: Vec<Element>, whole: bool, cx: &mut Cx<'_>) {
        let front = self.touchable_front(cx);
        let unready = front
            .as_ref()
            .is_some_and(|front| self.unready.contains(&front.id));
        let listed = self.list(elements, whole, cx.rules);
        let same = same(&listed.elements, &self.listed);
        if same {
            // The same numbers: only the ids are new, as a new read voids those of the one before. The
            // list also goes out as a part when the app could not be prepared, so both keep it.
            self.listed.clone_from(&listed.elements);
            self.menu_count = listed.menus;
        }
        if !same || unready {
            self.rounds.stale = Some((front, listed));
        }
        if self.phrase == Some(Phrase::Heard) {
            self.speech_ends(cx);
        }
    }

    pub(crate) fn captured(&mut self, captured: Captured, cx: &mut Cx<'_>) {
        match captured {
            Captured::Sound(bytes) => self.sound(bytes, cx),
            Captured::Failed(error) => self.microphone_failed(error, cx),
        }
    }

    /// The key was let go, or tapped: a tap ends the run and nothing of the answer is heard.
    pub(crate) fn voice_ended(&mut self, keep: bool, cx: &mut Cx<'_>) {
        if !keep {
            return self.stopped(cx);
        }
        self.speech = Speech::Closed;
        self.let_go(cx);
        self.unhold(cx);
        // Kept pieces quiet for the room would open a silent phrase; any loud enough to open one
        // go out, as the room may have been learned quieter since they were kept.
        if self.phrase == Some(Phrase::Between) {
            if self.trail.opens(self.kept.loudest()) {
                self.reopen(cx);
            } else {
                self.kept.take();
            }
        }
        if !self.trail.key_up(cx.now.at) {
            self.end_hearing(cx);
        }
        // Last, as only the last effect's outcome comes back.
        self.rejudge(cx);
    }

    /// The sentence is over: the microphone stops and hands over what it held; `HeardAll` follows it.
    pub(crate) fn end_hearing(&mut self, cx: &mut Cx<'_>) {
        self.trail.over();
        self.microphone_on = false;
        cx.out.push(Effect::Model(Talking::EndHearing));
        if self.phrase == Some(Phrase::Open) {
            self.phrase = Some(Phrase::Ending);
        }
    }

    /// The last piece the microphone held has come: the speech ends.
    pub(crate) fn heard_all(&mut self, cx: &mut Cx<'_>) {
        match self.phrase {
            Some(Phrase::Ending) if self.relist => self.phrase = Some(Phrase::Heard),
            Some(Phrase::Ending | Phrase::Between) => self.speech_ends(cx),
            Some(Phrase::Listing | Phrase::Open | Phrase::Heard) | None => {}
        }
    }

    /// Sends to the model, or keeps while the key may still be a tap; a tap sends nothing of the person's.
    pub(crate) fn tell(&mut self, turn: Turn, cx: &mut Cx<'_>) {
        match self.held.as_mut() {
            Some(held) => held.push(turn),
            None => cx.out.push(Effect::Model(Talking::Think(turn))),
        }
    }

    /// The key is held past a tap, or let go to be heard: what was kept goes out, in order.
    pub(crate) fn let_go(&mut self, cx: &mut Cx<'_>) {
        for turn in self.held.take().unwrap_or_default() {
            cx.out.push(Effect::Model(Talking::Think(turn)));
        }
    }

    fn microphone_failed(&mut self, error: MicrophoneError, cx: &mut Cx<'_>) {
        match error {
            MicrophoneError::NotAllowed
            | MicrophoneError::NoDevice
            | MicrophoneError::Unavailable
            | MicrophoneError::Silent => self.halt(End::Unheard(Unheard::Microphone(error)), cx),
        }
    }

    pub(crate) fn touchable_front(&self, cx: &Cx<'_>) -> Option<dove_contract::value::App> {
        self.front
            .clone()
            .filter(|app| policy::app(app, cx.rules).is_none())
    }

    fn ask_model(
        &mut self,
        sentence: String,
        elements: Vec<Element>,
        whole: bool,
        cx: &mut Cx<'_>,
    ) {
        let listed = self.list(elements, whole, cx.rules);
        let front = self.touchable_front(cx);
        let screen = self.screen(front, listed);
        let turn = Turn::Words {
            words: Text::new(sentence),
            front: screen.front,
            elements: screen.elements,
            lists: screen.lists,
            whole: screen.whole,
            cut: screen.cut,
        };
        match self.mind {
            Mind::Ready => self.request(turn, cx),
            Mind::Opening => {
                cx.emit(RunEvent::WaitingForModel {
                    run: self.id,
                    usual_s: None,
                });
                self.request(turn, cx);
            }
            Mind::Failed(error) => self.model_failed(error, cx),
            Mind::Absent => self.halt(End::Broken, cx),
        }
    }

    /// The one list the model picks from: the front app's visible elements, then its menu commands,
    /// each with its path, numbered together from 1; the numbers point into `listed`. The window may
    /// use all of `LIST_CHARS`, as the person acts on what they see; menu commands are listed only
    /// when every item of the window fitted, in what it leaves, at most `MENU_CHARS`, and stay
    /// reachable by their label. `false` with it says something was left out.
    fn list(&self, visible: Vec<Element>, whole: bool, rules: &Rules) -> Listed {
        let read = visible.len();
        let window = self.window(visible, LIST_CHARS);
        let mut commands = chosen_menus(&self.menu_items, &rules.private_menus);
        let room = if window.whole {
            LIST_CHARS.saturating_sub(window.used).min(MENU_CHARS)
        } else {
            0
        };
        commands.trim(room);
        let count = commands.chosen.len();
        let cut = Cut {
            window: counted(read.saturating_sub(window.lines.len())),
            menus: counted(commands.offered.saturating_sub(count)),
        };
        let mut lines = window.lines;
        lines.extend(
            commands
                .chosen
                .into_iter()
                .map(|(item, path, _)| (item.clone(), path, Around::none())),
        );
        let shown = numbered(&lines);
        let ready = self
            .front
            .as_ref()
            .is_none_or(|front| !self.unready.contains(&front.id));
        Listed {
            shown,
            lists: window.lists,
            whole: whole && self.menus_whole && commands.whole && window.whole && ready,
            elements: lines.into_iter().map(|(element, ..)| element).collect(),
            menus: count,
            cut,
        }
    }

    /// The window's lines, text fields first, then what can be pressed, within `budget` characters;
    /// with the lists they name, the characters used, and `false` when some were left out.
    fn window(&self, visible: Vec<Element>, budget: usize) -> Window {
        let all = lists_in(&visible, &self.rounds.list_names);
        let mut lines = Vec::new();
        let mut used = 0;
        let mut lists: Vec<ListShown> = Vec::new();
        let mut fitted = true;
        for element in first_actable(visible) {
            let label = element.target.label.as_deref().map(cut);
            let around = element.around.clone();
            let list = element
                .place
                .filter(|place| lists.iter().all(|shown| shown.list != place.list))
                .and_then(|place| all.iter().find(|list| list.list == place.list));
            let spent = cost(label.as_deref(), &around)
                + element.place.map_or(0, |_| PLACE_CHARS)
                + list.map_or(0, list_cost);
            if used + spent > budget {
                fitted = false;
                break;
            }
            used += spent;
            lists.extend(list.cloned());
            lines.push((element, label, around));
        }
        lists.sort_by_key(|list| list.list);
        Window {
            lines,
            lists,
            used,
            whole: fitted,
        }
    }

    /// The list goes out: from now on the model's numbers point into it.
    pub(crate) fn screen(&mut self, front: Option<App>, listed: Listed) -> Screen {
        self.listed = listed.elements;
        self.menu_count = listed.menus;
        self.rounds.stale = None;
        Screen {
            front,
            elements: listed.shown,
            lists: listed.lists,
            whole: listed.whole,
            cut: listed.cut,
        }
    }

    /// The model's text is shown, never obeyed: only a plan leads to acts, and only one that was asked for.
    pub(crate) fn said(&mut self, said: Said, cx: &mut Cx<'_>) {
        match said {
            Said::Ready => {
                self.mind = Mind::Ready;
                self.unwait(cx);
            }
            Said::Ended => {
                self.restart(cx.now.at);
                self.ended(cx);
            }
            Said::Replied => {
                self.restart(cx.now.at);
                self.line = self.line.owe(Owed::Yes);
            }
            Said::Answering => {
                self.restart(cx.now.at);
                self.line = self.line.answering();
            }
            // The adapter already told the model which field was wrong and why, so the session is
            // sound whatever is under way: its next answer is awaited.
            Said::Failed(ModelError::Malformed) => self.restart(cx.now.at),
            Said::Failed(error) => {
                self.mind = Mind::Failed(error);
                let at_work = self.call.is_some()
                    || self.rounds.pending.is_some()
                    || self.phrase.is_some()
                    || self.line.open().is_some();
                if self.thinking.take().is_some() || at_work {
                    self.model_failed(error, cx);
                }
            }
            Said::Heard(words) => {
                if self.voice {
                    cx.emit(RunEvent::Transcript {
                        run: self.id,
                        text: words.as_str().to_owned(),
                        stage: TranscriptStage::Partial,
                    });
                    self.partial = Some(words.as_str().to_owned());
                }
            }
            said @ (Said::Plan { .. } | Said::Done { .. } | Said::Ask { .. }) => {
                self.restart(cx.now.at);
                self.answered(said, cx);
            }
            Said::Say(words) => {
                self.restart(cx.now.at);
                self.words = Some(words.as_str().to_owned());
            }
            // Costs are the shell's to count.
            Said::Used(_) | Said::Estimated(_) => {}
        }
    }

    /// Only an answer that was asked for is taken, one call at a time; only the request's own
    /// exchange can claim it done, as the person may add to a phrase. A plan not taken is settled at
    /// once and nothing of it is done. A plan on numbers the list no longer has gets the new list
    /// instead.
    fn answered(&mut self, said: Said, cx: &mut Cx<'_>) {
        let free = self.free();
        self.line = self
            .line
            .answered(free && matches!(said, Said::Done { .. }));
        // While an earlier end's turn is owed, a claim to be done waits for the request's own turn,
        // or for none to come.
        let last = self.line.open() == Some(Exchange::Final) && self.line.owed() != Owed::End;
        match said {
            Said::Plan { call, .. } if !free => self.unrun(call, cx),
            Said::Plan { call, .. } if self.renumbers() => self.renumber(call, cx),
            Said::Plan { call, steps } => {
                self.thinking = None;
                self.final_words(cx);
                self.plan_from(call, steps, cx);
            }
            Said::Done { .. } if free && last => {
                self.thinking = None;
                self.final_words(cx);
                self.claimed_done(cx);
            }
            Said::Ask { question, choices } if free => {
                self.thinking = None;
                self.final_words(cx);
                self.model_asks(question.as_str(), &choices, cx);
            }
            Said::Done { .. }
            | Said::Ask { .. }
            | Said::Ready
            | Said::Ended
            | Said::Replied
            | Said::Answering
            | Said::Failed(_)
            | Said::Heard(_)
            | Said::Say(_)
            | Said::Used(_)
            | Said::Estimated(_) => {}
        }
    }

    /// A phrase's claim to be done stands for the request when nothing followed it. After a step
    /// ran, words alone are not an end: the model gets the screen again and goes on, and the person
    /// stops the run when they choose. Words alone with no step since the last go-on end the run on
    /// the model's words.
    pub(crate) fn nothing_to_do(&mut self, cx: &mut Cx<'_>) {
        self.thinking = None;
        self.final_words(cx);
        if self.line == Line::Claimed {
            return self.claimed_done(cx);
        }
        if self.steps > self.nudged {
            self.nudged = self.steps;
            self.words = None;
            return self.look(Some(GO_ON.to_owned()), cx);
        }
        let why = self.words.take().unwrap_or_else(|| {
            if self.voice {
                "I didn't catch that. Hold the keys and say it again"
            } else {
                "I found nothing to do for that. Try other words"
            }
            .to_owned()
        });
        self.halt(End::ModelSaid(why), cx);
    }

    /// What the model heard becomes the final transcript once it answers after the speech ended.
    fn final_words(&mut self, cx: &mut Cx<'_>) {
        if self.phrase.is_some() {
            return;
        }
        if let Some(words) = self.partial.take().filter(|_| self.voice) {
            cx.emit(RunEvent::Transcript {
                run: self.id,
                text: words,
                stage: TranscriptStage::Final,
            });
        }
    }

    /// After a plan, the app is let settle: each change it shows waits a little longer, up to a limit.
    pub(crate) fn settle_then_look(&mut self, cx: &mut Cx<'_>) {
        let settled = cx.now.at + SETTLE_LIMIT;
        self.rounds.window_by = Some(self.rounds.window_by.map_or(settled, |by| by.max(settled)));
        self.settle(cx);
    }

    /// Waits for the front app to be quiet, at most until `window_by`, then looks at it.
    fn settle(&mut self, cx: &mut Cx<'_>) {
        match (self.front.clone(), self.rounds.window_by) {
            (Some(front), Some(by)) => {
                cx.out.push(Effect::Watch(front));
                self.rounds.settling = Some(((cx.now.at + SETTLE_QUIET).min(by), by));
            }
            (Some(_) | None, _) => self.look(None, cx),
        }
    }

    /// A change while settling: the app is not quiet yet.
    pub(crate) fn still_settling(&mut self, cx: &Cx<'_>) -> bool {
        let Some((quiet_by, limit)) = self.rounds.settling.as_mut() else {
            return false;
        };
        *quiet_by = (cx.now.at + SETTLE_QUIET).min(*limit);
        true
    }

    /// Reads the front app, its menus and its visible elements again.
    pub(crate) fn look(&mut self, words: Option<String>, cx: &mut Cx<'_>) {
        self.thinking = Some(Thinking::Looking(words));
        self.reading = true;
        cx.out.push(Effect::ReadFront);
    }

    /// The plan is settled as done, and the model gets the screen it left, to go on or say it is done.
    fn screen_after(&mut self, elements: Vec<Element>, whole: bool, cx: &mut Cx<'_>) {
        let front = self.touchable_front(cx);
        let listed = self.list(elements, whole, cx.rules);
        let screen = self.screen(front, listed);
        match self.rounds.pending.take().map(Due::settlement) {
            Some((call, outcome)) => {
                self.restart(cx.now.at);
                cx.out
                    .push(Effect::Model(Talking::Settle(call, outcome, Some(screen))));
            }
            None => self.request(turn(screen), cx),
        }
    }

    /// A plan that came while something else was under way is not run, and the model hears why.
    /// While paused it is held instead, so the model waits for the person rather than ask again, and
    /// hears why with the screen once the run goes on.
    pub(crate) fn unrun(&mut self, call: CallId, cx: &mut Cx<'_>) {
        let busy = self.busy();
        let not_run = Settlement::Failed {
            at: 0,
            why: Why::Busy(busy),
        };
        if busy == Busy::Paused && self.call.is_none() && self.rounds.pending.is_none() {
            self.rounds.pending = Some(Due::Held(call));
            return;
        }
        cx.out
            .push(Effect::Model(Talking::Settle(call, not_run, None)));
        // A turn end that comes while a call runs is taken as that call's, never owed.
        if !self.calling() {
            self.line = self.line.owe(Owed::Yes);
        }
    }

    /// What keeps a plan taken now from running, the person's part first.
    fn busy(&self) -> Busy {
        let asking = self.rounds.question.is_some()
            || self.rounds.chosen.is_some()
            || self.step.as_ref().is_some_and(|step| {
                matches!(
                    step.stage,
                    Stage::Asking { .. } | Stage::Choosing { .. } | Stage::Unknown
                )
            });
        let acting = self.call.is_some()
            || self.step.is_some()
            || !self.plan.is_empty()
            || self.rounds.pending.is_some();
        if self.pause.is_some() {
            Busy::Paused
        } else if asking {
            Busy::Asking
        } else if self.held.is_some() {
            Busy::Starting
        } else if acting {
            Busy::Acting
        } else if self.thinking.is_some() || self.rounds.settling.is_some() || self.relist {
            Busy::Reading
        } else {
            Busy::Closed
        }
    }

    /// The list changed while the person spoke: nothing of the plan is done, and the model gets the
    /// list its numbers will point into from now on.
    fn renumber(&mut self, call: CallId, cx: &mut Cx<'_>) {
        let Some((front, listed)) = self.rounds.stale.take() else {
            return;
        };
        let screen = self.screen(front, listed);
        let changed = Settlement::Failed {
            at: 0,
            why: Why::Changed,
        };
        self.restart(cx.now.at);
        self.line = self.line.owe(Owed::Yes);
        cx.out
            .push(Effect::Model(Talking::Settle(call, changed, Some(screen))));
    }

    /// The list read again while the person spoke numbers its elements otherwise than the one sent.
    fn renumbers(&self) -> bool {
        self.rounds
            .stale
            .as_ref()
            .is_some_and(|(_, listed)| !same(&listed.elements, &self.listed))
    }

    /// Nothing is under way that a plan taken now could cross: one call at a time. While the key may
    /// still be a tap, nothing acts.
    pub(crate) fn idle(&self) -> bool {
        self.thinking.is_none()
            && self.held.is_none()
            && self.call.is_none()
            && self.step.is_none()
            && self.plan.is_empty()
            && self.rounds.pending.is_none()
            && self.rounds.settling.is_none()
            && self.rounds.question.is_none()
            && self.rounds.chosen.is_none()
            && self.pause.is_none()
            && !self.relist
    }

    /// An answer now is taken: nothing is under way, and an exchange is open or the person speaks.
    fn free(&self) -> bool {
        self.idle() && (self.phrase.is_some() || self.line.open().is_some())
    }

    /// A choice only the person can make is a card of its real choices; any other question ends the run.
    fn model_asks(&mut self, question: &str, choices: &[Text], cx: &mut Cx<'_>) {
        let words: Vec<String> = choices
            .iter()
            .map(|choice| choice.as_str().to_owned())
            .collect();
        let shown: Option<Vec<_>> = words.iter().map(|choice| short(choice)).collect();
        let card = shown
            .filter(|shown| (2..=MOST_CHOICES).contains(&shown.len()))
            .and_then(|shown| Choices::try_from(shown).ok());
        let (Some(text), Some(choices)) = (short(question), card) else {
            return self.halt(End::ModelSaid(question.to_owned()), cx);
        };
        let id = QuestionId::new(cx.ids.next());
        cx.out.push(Effect::Unguard);
        cx.emit(RunEvent::QuestionAsked {
            run: self.id,
            question: Question { id, text, choices },
        });
        self.rounds.question = Some((id, Between::Choices(words)));
    }

    /// The whole plan becomes orders before any of it runs; a step that cannot be one runs none of it.
    fn plan_from(&mut self, call: CallId, steps: Vec<Step>, cx: &mut Cx<'_>) {
        self.words = None;
        let mut orders = Vec::new();
        for (at, step) in steps.into_iter().enumerate() {
            match self.orders(step, at) {
                Ok(more) => orders.extend(more),
                Err(refused) => return self.refused(call, at, refused, cx),
            }
        }
        let screen = self.screen_key();
        let keys: Vec<(usize, String)> = orders
            .iter()
            .map(|order| (order.at, order_key(order, &self.rounds.keys)))
            .collect();
        if let Some(&(at, _)) = keys.iter().find(|(_, key)| {
            !self.rounds.unseen.contains(key)
                && self.rounds.tried.contains(&(key.clone(), screen.clone()))
        }) {
            // The model hears it changed nothing here and picks again from the same screen.
            let failed = Settlement::Failed {
                at,
                why: Why::Repeated,
            };
            cx.out
                .push(Effect::Model(Talking::Settle(call, failed, None)));
            self.line = self.line.owe(Owed::Yes);
            return self.restart(cx.now.at);
        }
        self.rounds
            .tried
            .extend(keys.into_iter().map(|(_, key)| (key, screen.clone())));
        let again = orders.iter().any(|order| {
            may_repeat(&order.command)
                && self
                    .rounds
                    .unseen
                    .contains(&order_key(order, &self.rounds.keys))
        });
        if again {
            // The model asked for it again after seeing the screen since: it is done again.
            self.rounds.unseen.clear();
        }
        self.run_orders(call, orders, cx);
    }

    pub(crate) fn run_orders(&mut self, call: CallId, orders: Vec<Order>, cx: &mut Cx<'_>) {
        self.call = Some(call);
        self.rounds.window_by = None;
        self.plan = orders.into();
        self.acting = Acting::Model;
        cx.out.push(Effect::Guard);
    }

    /// The model is told what could not be done, and picks again from the screen.
    fn refused(&mut self, call: CallId, at: usize, refused: Refused, cx: &mut Cx<'_>) {
        let why = match refused {
            Refused::Why(why) => why,
            Refused::Point => Why::NotAllowed,
        };
        cx.out.push(Effect::Model(Talking::Settle(
            call,
            Settlement::Failed { at, why },
            None,
        )));
        self.line = self.line.owe(Owed::Yes);
        self.restart(cx.now.at);
    }

    /// What the model was shown, to tell an unchanged screen.
    fn screen_key(&self) -> String {
        self.listed
            .iter()
            .map(|element| format!("{:?} {:?}", element.target.role, element.target.label))
            .collect::<Vec<_>>()
            .join("|")
    }

    /// A label sought in a list is looked for in that list as the model was shown it.
    fn find(&self, target: &Target) -> Option<Find> {
        match target {
            Target::Sought { list, toward, .. } => Some(Find::new(
                *list,
                *toward,
                &self.listed,
                &self.rounds.list_names,
            )),
            Target::Element(_) | Target::Checked { .. } | Target::Named(_) | Target::At(_) => None,
        }
    }

    fn orders(&self, step: Step, at: usize) -> Result<Vec<Order>, Refused> {
        let order = |command, claimed| Order {
            command,
            chooser: Chooser::Model(claimed),
            element: None,
            at,
            confirm: false,
            find: None,
        };
        let press = |target: &Target, claimed| {
            let (command, element) = self.aim(target)?;
            Ok::<_, Refused>(Order {
                element,
                find: self.find(target),
                ..order(command, claimed)
            })
        };
        Ok(match step {
            Step::OpenApp { name } => vec![self.open_app(name.as_str(), at)?],
            Step::Press { target, effect } => vec![press(&target, effect)?],
            Step::Type { target, words } => {
                let into = match target {
                    Entry::Target(target) => Some(press(&target, Claimed::Plain)?),
                    Entry::Focused => None,
                };
                let typed = order(Command::Type(words.as_str().to_owned()), Claimed::Plain);
                into.into_iter().chain([typed]).collect()
            }
            Step::Shortcut(which) => vec![order(Command::Shortcut(which), Claimed::Plain)],
            Step::Scroll(way) => vec![order(Command::Scroll(way), Claimed::Plain)],
            Step::SearchWeb { words } => vec![order(
                Command::SearchWeb(words.as_str().to_owned()),
                Claimed::Plain,
            )],
            Step::Point { .. } => return Err(Refused::Point),
            Step::Return { target, effect } => {
                let into = match target {
                    Entry::Target(target) => Some(press(&target, Claimed::Plain)?),
                    Entry::Focused => None,
                };
                into.into_iter()
                    .chain([order(Command::Return, effect)])
                    .collect()
            }
        })
    }

    /// An app found once by its name opens. Found several times, or found only by some of its words, the
    /// person picks among the real names; nothing is opened on a guess.
    fn open_app(&self, name: &str, at: usize) -> Result<Order, Refused> {
        let name = fold(name);
        let (found, confirm) = match apps_named(&self.installed, &name) {
            Some((app, or)) => (std::iter::once(app).chain(or).collect::<Vec<_>>(), false),
            None => (sharing_a_word(&self.installed, &name), true),
        };
        let mut found = found.into_iter().take(MOST_APPS);
        let app = found.next().ok_or(Refused::Why(Why::NoSuchApp))?;
        let or: Vec<App> = found.collect();
        Ok(Order {
            confirm: confirm || !or.is_empty(),
            command: Command::Open { app, or },
            chooser: Chooser::Model(Claimed::Plain),
            element: None,
            at,
            find: None,
        })
    }

    /// A number is that very element of the list sent: a menu command is chosen in the menus, anything
    /// else pressed where it is. A label is looked for when the step runs, in a named list a page at a
    /// time. A place in a picture is not supported.
    fn aim(&self, target: &Target) -> Result<(Command, Option<Element>), Refused> {
        match target {
            Target::Element(number) | Target::Checked { number, .. } => {
                let index = usize::try_from(*number)
                    .ok()
                    .and_then(|number| number.checked_sub(1))
                    .filter(|index| *index < self.listed.len())
                    .ok_or(Refused::Why(Why::NoSuchElement))?;
                let element = self.listed.get(index).cloned();
                if let Target::Checked { label, .. } = target
                    && !element
                        .as_ref()
                        .is_some_and(|element| named(element, label))
                {
                    return Err(Refused::Why(Why::Mismatch));
                }
                let pressable = element.as_ref().is_some_and(|element| {
                    element.pressable || element.target.role == dove_contract::run::Role::TextField
                });
                if !pressable {
                    return Err(Refused::Why(Why::NotAllowed));
                }
                let label = Label::of(
                    element
                        .as_ref()
                        .and_then(|element| element.target.label.as_deref())
                        .unwrap_or_default(),
                );
                let command = if index >= self.listed.len().saturating_sub(self.menu_count) {
                    Command::Menu(label)
                } else {
                    Command::Press(label)
                };
                Ok((command, element))
            }
            Target::Named(label) | Target::Sought { label, .. } => {
                Ok((Command::Press(Label::of(label.as_str())), None))
            }
            Target::At(_) => Err(Refused::Why(Why::NoSuchElement)),
        }
    }

    pub(crate) fn model_failed(&mut self, error: ModelError, cx: &mut Cx<'_>) {
        self.halt(End::from(error), cx);
    }
}

/// The list's limits: the whole list and its menu commands in characters, one label, and the commands
/// kept from one menu.
const LIST_CHARS: usize = 12_000;
/// Sent with the screen when the model answered in words alone after acting.
const GO_ON: &str = "The request is not done yet. Here is the screen now: go on with the request, and call \
done only when it is finished.";
const MENU_CHARS: usize = 6_000;
const LABEL_CHARS: usize = 80;
const PER_MENU: usize = 40;
/// The most apps a model's name offers the person.
const MOST_APPS: usize = 3;
/// What a line costs beyond its words: its number, role and separators.
const LINE_CHARS: usize = 16;
/// What an element's place in a list adds to its line: " | list 2, item 14".
const PLACE_CHARS: usize = 20;
/// The window's lines with their lists, the characters they use, and whether all fitted.
struct Window {
    lines: Vec<(Element, Option<String>, Around)>,
    lists: Vec<ListShown>,
    used: usize,
    whole: bool,
}

/// The lines as the model sees them, numbered from 1.
fn numbered(lines: &[(Element, Option<String>, Around)]) -> Vec<Shown> {
    lines
        .iter()
        .zip(1..)
        .map(|((element, label, around), number)| Shown {
            number,
            role: element.target.role,
            label: label.clone().map(Text::new),
            around: around.clone(),
            place: element.place,
        })
        .collect()
}

/// What a list's own line costs beyond its name: "List 2: \"\", 14 items shown".
const LIST_LINE_CHARS: usize = 30;

#[derive(Clone, Copy)]
pub(crate) enum Refused {
    Why(Why),
    Point,
}

/// Whether the model's label for a number is that element's, as listed: whole, cut, or as a menu
/// command's path.
fn named(element: &Element, label: &Text) -> bool {
    let given = fold(label.as_str());
    let whole = element.target.label.as_deref().unwrap_or_default();
    [
        fold(whole),
        fold(&cut(whole)),
        path(element).map(|path| fold(&path)).unwrap_or_default(),
    ]
    .contains(&given)
}

fn cut(text: &str) -> String {
    text.chars().take(LABEL_CHARS).collect()
}

/// What a line costs: its words, and its number, role and separators.
fn cost(label: Option<&str>, around: &Around) -> usize {
    LINE_CHARS
        + label.map_or(0, |label| label.chars().count())
        + around
            .labels()
            .iter()
            .map(|near| near.as_str().chars().count())
            .sum::<usize>()
}

/// A menu command shows its path, outermost first, as "File > New Tab".
fn path(item: &Element) -> Option<String> {
    let label = cut(item.target.label.as_deref()?);
    let mut path: Vec<String> = item
        .around
        .labels()
        .iter()
        .map(|parent| cut(parent.as_str()))
        .collect();
    path.push(label);
    Some(path.join(" > "))
}

/// The menu commands the model may see, with their paths, in the order the menus show them. A command
/// under a private title, at any depth, is never listed. Each top menu keeps its `PER_MENU` shallowest.
fn chosen_menus<'a>(items: &'a [Element], private: &[ShortText]) -> Commands<'a> {
    let private: Vec<String> = private.iter().map(|title| fold(title.as_str())).collect();
    let mut kept: Vec<usize> = (0..items.len())
        .filter(|index| {
            items.get(*index).is_some_and(|item| {
                !item
                    .around
                    .labels()
                    .iter()
                    .any(|parent| private.contains(&fold(parent.as_str())))
            })
        })
        .collect();
    let offered = kept.len();
    let mut by_depth = kept.clone();
    by_depth.sort_by_key(|index| items.get(*index).map_or(0, depth));
    let mut menus = Menus::default();
    let mut allowed = vec![false; items.len()];
    for index in by_depth {
        let menu = menus.of(items.get(index));
        if menus.count(menu) < PER_MENU
            && let Some(allow) = allowed.get_mut(index)
        {
            *allow = true;
        }
        menus.add(menu);
    }
    let whole = allowed.iter().all(|allow| *allow);
    kept.retain(|index| allowed.get(*index).copied().unwrap_or(false));
    let mut menus = Menus::default();
    let chosen: Vec<(&Element, Option<String>, usize)> = kept
        .iter()
        .filter_map(|index| items.get(*index))
        .map(|item| {
            let menu = menus.of(Some(item));
            menus.add(menu);
            (item, path(item), menu)
        })
        .collect();
    let used = chosen
        .iter()
        .map(|(_, path, _)| cost(path.as_deref(), &Around::none()))
        .sum();
    Commands {
        chosen,
        menus,
        used,
        whole,
        offered,
    }
}

/// The menu commands kept, each with its path and top menu, the characters they use, `false` once
/// any was left out, and how many were not private.
struct Commands<'a> {
    chosen: Vec<(&'a Element, Option<String>, usize)>,
    menus: Menus<'a>,
    used: usize,
    whole: bool,
    offered: usize,
}

impl Commands<'_> {
    /// Past `budget`, the deepest commands go first across all menus, then the last of the fullest
    /// menu, so every menu keeps some.
    fn trim(&mut self, budget: usize) {
        while self.used > budget {
            let deepest = self
                .chosen
                .iter()
                .enumerate()
                .max_by_key(|(at, (item, _, menu))| (depth(item), self.menus.count(*menu), *at))
                .map(|(at, _)| at);
            let Some((_, path, menu)) = deepest.map(|at| self.chosen.remove(at)) else {
                break;
            };
            self.whole = false;
            self.menus.remove(menu);
            self.used = self
                .used
                .saturating_sub(cost(path.as_deref(), &Around::none()));
        }
    }
}

fn depth(item: &Element) -> usize {
    item.around.labels().len()
}

/// How many commands each top menu holds, by the order its name was first met.
#[derive(Default)]
struct Menus<'a> {
    names: Vec<Option<&'a ShortText>>,
    counts: Vec<usize>,
}

impl<'a> Menus<'a> {
    fn of(&mut self, item: Option<&'a Element>) -> usize {
        let name = item.and_then(|item| item.around.labels().first());
        self.names
            .iter()
            .position(|seen| *seen == name)
            .unwrap_or_else(|| {
                self.names.push(name);
                self.counts.push(0);
                self.names.len() - 1
            })
    }

    fn count(&self, menu: usize) -> usize {
        self.counts.get(menu).copied().unwrap_or(0)
    }

    fn add(&mut self, menu: usize) {
        if let Some(count) = self.counts.get_mut(menu) {
            *count += 1;
        }
    }

    fn remove(&mut self, menu: usize) {
        if let Some(count) = self.counts.get_mut(menu) {
            *count = count.saturating_sub(1);
        }
    }
}

/// The lists the read found, each with its name and how many items it showed.
fn lists_in(visible: &[Element], names: &[ListName]) -> Vec<ListShown> {
    let mut lists: Vec<ListShown> = Vec::new();
    for place in visible.iter().filter_map(|element| element.place) {
        match lists.iter_mut().find(|list| list.list == place.list) {
            Some(list) => list.items = list.items.max(place.item),
            None => lists.push(ListShown {
                list: place.list,
                name: names
                    .iter()
                    .find(|named| named.list == place.list)
                    .map(|named| named.name.clone()),
                items: place.item,
            }),
        }
    }
    lists
}

/// What a list's own line costs: its name, and its number and count.
fn list_cost(list: &ListShown) -> usize {
    LIST_LINE_CHARS
        + list
            .name
            .as_ref()
            .map_or(0, |name| name.as_str().chars().count())
}

/// What the model is shown of a read, and the elements its numbers point into.
pub(crate) struct Listed {
    shown: Vec<Shown>,
    lists: Vec<ListShown>,
    whole: bool,
    elements: Vec<Element>,
    /// How many of `elements`, at the end, are menu commands.
    menus: usize,
    cut: Cut,
}

/// A count as the model's types carry it; past `u32::MAX` it stays there.
fn counted(count: usize) -> u32 {
    u32::try_from(count).unwrap_or(u32::MAX)
}

/// Whether two lists give each number to an element of the same role, label and place.
fn same(one: &[Element], other: &[Element]) -> bool {
    one.len() == other.len()
        && one.iter().zip(other).all(|(one, other)| {
            one.target.role == other.target.role
                && one.target.label == other.target.label
                && one.around == other.around
        })
}

pub(crate) fn turn(screen: Screen) -> Turn {
    Turn::Screen {
        front: screen.front,
        elements: screen.elements,
        lists: screen.lists,
        whole: screen.whole,
        cut: screen.cut,
    }
}

/// The order the window is listed in.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Rank {
    /// First, as a window often shows one below many rows.
    Field,
    Pressable,
    Other,
}

fn first_actable(mut visible: Vec<Element>) -> Vec<Element> {
    visible.sort_by_key(|element| {
        if element.target.role == dove_contract::run::Role::TextField {
            Rank::Field
        } else if element.pressable {
            Rank::Pressable
        } else {
            Rank::Other
        }
    });
    visible
}

/// Installed apps with a word of the name in theirs, in their order.
fn sharing_a_word(installed: &[App], name: &str) -> Vec<App> {
    installed
        .iter()
        .filter(|app| {
            let theirs = fold(app.name.as_str());
            name.split(' ')
                .any(|word| theirs.split(' ').any(|their| their == word))
        })
        .cloned()
        .collect()
}

/// A step as it would act: its command and what the element a number named is, since its id
/// changes with every read. Typed words go in as a keyed hash, as they may be a password.
pub(crate) fn order_key(order: &Order, keys: &RandomState) -> String {
    let command = match &order.command {
        Command::Type(words) => format!("Type({:x})", keys.hash_one(words)),
        Command::SearchWeb(words) => format!("SearchWeb({:x})", keys.hash_one(words)),
        command @ (Command::Open { .. }
        | Command::Menu(_)
        | Command::Press(_)
        | Command::Scroll(_)
        | Command::Shortcut(_)
        | Command::Return) => format!("{command:?}"),
    };
    format!(
        "{command} {:?}",
        order.element.as_ref().map(|element| (
            element.target.role,
            &element.target.label,
            &element.around
        ))
    )
}

/// Acts whose effect may not show: done twice, they may happen twice.
const fn may_repeat(command: &Command) -> bool {
    match command {
        Command::Press(_)
        | Command::Menu(_)
        | Command::Shortcut(_)
        | Command::Return
        | Command::Type(_) => true,
        Command::Open { .. } | Command::Scroll(_) | Command::SearchWeb(_) => false,
    }
}
