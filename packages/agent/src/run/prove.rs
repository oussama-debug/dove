use std::collections::HashMap;
use std::time::Instant;

use dove_contract::run::{Action, RunEvent, Target};
use dove_contract::value::{App, Key, KeyChord, Modifiers, NamedKey};

use crate::command::{Command, Label, fold};
use crate::policy::{self, Chooser};
use crate::ports::ElementKind;
use crate::ports::{
    ActError, AppError, Change, Element, Layout, Outcome as Settlement, ReadError, Scroll, Seen,
    Selection,
};
use crate::run::engine::{
    Cx, Effect, LOOK, OPEN_LIMIT, Outcome, POLL, PROOF_LIMIT, Run, UNSTIRRED, Unproven, nowhere,
};
use crate::run::find::Paged;
use crate::run::halt::{End, Halt, Miss};
use crate::run::step::{
    After, PIECE, Pending, Pick, Proof, Since, Stage, Step, read_front, send_next,
};
use dove_contract::run::Role;

impl Run {
    pub(crate) fn step_done(&mut self, outcome: Outcome, cx: &mut Cx<'_>) {
        let Some(mut step) = self.step.take() else {
            return;
        };
        let stage = std::mem::replace(&mut step.stage, Stage::Waiting);
        if let Some(stage) = self.advance(&mut step, stage, outcome, cx) {
            step.stage = stage;
            self.step = Some(step);
        }
    }

    fn advance(
        &mut self,
        step: &mut Step,
        stage: Stage,
        outcome: Outcome,
        cx: &mut Cx<'_>,
    ) -> Option<Stage> {
        match (stage, outcome) {
            (Stage::Waiting, Outcome::Prepared(prepared)) => match self.paged(prepared, cx) {
                None => Some(Stage::Waiting),
                Some(Err(
                    error @ (ReadError::NotAllowed(_) | ReadError::Refused | ReadError::Gone),
                )) => self.read_error(error, cx),
                Some(Ok(()) | Err(_)) => {
                    let front = self.front.clone()?;
                    step.unready = self.unready.contains(&front.id);
                    Some(read_front(front, &step.command, cx))
                }
            },
            (Stage::Waiting, Outcome::Menus(read) | Outcome::Visible(read)) => {
                self.matched(step, read, cx)
            }
            (Stage::Waiting, Outcome::Focused(read)) => self.focused(step, read, cx),
            (Stage::Waiting, Outcome::Searched(Ok(browser))) => {
                Some(prove(Proof::Front(browser), step.consequence, cx))
            }
            (Stage::Waiting, Outcome::Searched(Err(error))) => self.app_error(error, cx),
            (Stage::Acting(proof), Outcome::Opened(Ok(()))) => {
                Some(prove(proof, step.consequence, cx))
            }
            (Stage::Acting(Proof::Front(want)), Outcome::Opened(Err(AppError::Gone)))
                if !step.retried =>
            {
                step.retried = true;
                cx.out.push(Effect::LookAgain);
                Some(Stage::Looking(want))
            }
            (Stage::Acting(_), Outcome::Opened(Err(error))) => self.app_error(error, cx),
            (Stage::Looking(want), Outcome::LookedAgain(apps)) => {
                self.found_again(&want, &apps, cx)
            }
            (stage, Outcome::Shown(read)) => self.looked(stage, read, cx),
            (Stage::Watching(pending), Outcome::Watching(watched)) => {
                self.act_now(pending, watched, cx)
            }
            (Stage::Rereading { until }, Outcome::Watching(_)) => Some(Stage::Rereading { until }),
            (Stage::Paging, Outcome::Acted(acted)) => self.wheeled(acted, cx),
            (Stage::Acting(proof), Outcome::Acted(Ok(()) | Err(ActError::Unanswered))) => {
                Some(prove(proof, step.consequence, cx))
            }
            (Stage::Acting(_), Outcome::Acted(Err(error))) => self.act_error(error, cx),
            (stage, outcome) => self.typing_or_check(step, stage, outcome, cx),
        }
    }

    fn typing_or_check(
        &mut self,
        step: &mut Step,
        stage: Stage,
        outcome: Outcome,
        cx: &mut Cx<'_>,
    ) -> Option<Stage> {
        match (stage, outcome) {
            (Stage::Fronting, Outcome::Front(front)) => {
                let moved = self
                    .resume_in
                    .take()
                    .is_some_and(|was| front.as_ref().is_none_or(|now| now.id != was.id));
                // A model's plan was made for the app it saw; another app in front is not the person's.
                let drifted = self.call.is_some()
                    && matches!((&front, &self.front), (Some(now), Some(was)) if now.id != was.id);
                if moved || drifted {
                    self.halt(Miss::FrontMoved, cx);
                    return None;
                }
                self.front = front;
                self.in_front(step, cx)
            }
            (Stage::Measuring(into), Outcome::Text(read)) => {
                step.before = read
                    .ok()
                    .flatten()
                    .map(|text| counted(&into, &text, step.words()));
                Some(Stage::Typing {
                    into,
                    sent: 0,
                    next: cx.now.at,
                })
            }
            (Stage::Checking(then), Outcome::Front(front)) => {
                self.checked(step, then, front.as_ref(), cx)
            }
            (Stage::Typed { .. }, Outcome::Acted(Err(error)))
                if step.typed > 0 && error != ActError::Unanswered =>
            {
                let of = step.words().chars().count();
                self.halt(
                    Halt::Typed {
                        typed: step.typed,
                        of,
                        secret: step.secret,
                    },
                    cx,
                );
                None
            }
            (Stage::Typed { into, sent }, Outcome::Acted(Ok(()) | Err(ActError::Unanswered))) => {
                step.typed = sent;
                self.typed(step, into, sent, cx)
            }
            (Stage::Typed { .. }, Outcome::Acted(Err(error))) => self.act_error(error, cx),
            (stage, outcome) => self.proof_read(step, stage, outcome, cx),
        }
    }

    fn proof_read(
        &mut self,
        step: &Step,
        stage: Stage,
        outcome: Outcome,
        cx: &mut Cx<'_>,
    ) -> Option<Stage> {
        if let Some((proof, change)) = lost(&stage, &outcome) {
            return self.doubt(step, proof, change, cx);
        }
        match (stage, outcome) {
            (
                Stage::Proving {
                    proof: Proof::Front(want),
                    since: Since::Clean | Since::Noticed,
                    ..
                },
                Outcome::Front(Some(app)),
            ) if app.id == want.id => {
                self.front = Some(app);
                self.rounds.window_by = Some(cx.now.at + crate::run::page::LAUNCH_LIMIT);
                self.proven(step, step.describe(), cx)
            }
            (
                Stage::Proving {
                    proof: Proof::Text(into),
                    since: Since::Clean | Since::Noticed,
                    ..
                },
                Outcome::Text(Ok(Some(text))),
            ) if step
                .before
                .is_some_and(|before| proves(&into, step.words(), before, &text)) =>
            {
                drop(into);
                self.proven(step, step.describe(), cx)
            }
            (
                Stage::Proving {
                    proof: Proof::Focused(field),
                    since: Since::Clean | Since::Noticed,
                    ..
                },
                Outcome::Focused(Ok(Some(now))),
            ) if now.id == field.id => self.proven(step, step.describe(), cx),
            (
                Stage::Proving {
                    proof: Proof::Selected(_),
                    since: Since::Clean | Since::Noticed,
                    ..
                },
                Outcome::Selected(Ok(Selection::Selected)),
            ) => self.proven(step, step.describe(), cx),
            (stage, _) => Some(stage),
        }
    }

    /// One match goes to the policy, more ask which. With no match the window is read once more
    /// after it changes, for an app that fills its list late.
    fn matched(
        &mut self,
        step: &mut Step,
        read: Result<Seen, ReadError>,
        cx: &mut Cx<'_>,
    ) -> Option<Stage> {
        let Some(read) = self.with_menus(step, read, cx) else {
            return Some(Stage::Waiting);
        };
        let (Command::Menu(label) | Command::Press(label)) = &step.command else {
            self.halt(End::Broken, cx);
            return None;
        };
        let seen = match read {
            Ok(seen) => seen,
            Err(error) => return self.read_error(error, cx),
        };
        if self.awaits_window(&seen, cx)
            && let Some(front) = self.front.clone()
        {
            cx.out.push(Effect::Watch(front));
            return Some(Stage::Rereading {
                until: cx.now.at + crate::run::engine::SETTLE_QUIET,
            });
        }
        if let Some(front) = self.unprepared_front(cx) {
            self.ask_page(front, cx);
            return Some(Stage::Waiting);
        }
        let exact = labelled(&seen.elements, label);
        let mut matches = match label.plain() {
            Some(plain) if exact.is_empty() && step.chooser == Chooser::Person => {
                labelled(&seen.elements, &plain)
            }
            Some(_) | None => exact,
        };
        match self.sought(step.find.as_mut(), label.as_str(), &seen, &mut matches, cx) {
            Paged::Settled => {}
            Paged::Turning(stage) => return Some(stage),
            Paged::Ended => return None,
        }
        // A match the find confined to its list is the one, even in a window not read whole.
        let alone = seen.whole || step.find.is_some();
        if matches.len() > 1 || (!alone && matches.len() == 1) {
            return self.which(label.as_str(), seen.whole, matches, cx);
        }
        if let Some(element) = matches.pop() {
            return self.judge(step, element, cx);
        }
        let why = unfound(label.as_str(), &seen, step.unready);
        self.missing(step, Miss::Nothing(why), cx)
    }

    /// The model hears it is unclear and picks by number from the new screen, every time; only the
    /// person's own command asks them which. In a cut list even one match is unclear, because
    /// another with the same label may sit in the part that was not read.
    fn which(
        &mut self,
        label: &str,
        whole: bool,
        matches: Vec<Element>,
        cx: &mut Cx<'_>,
    ) -> Option<Stage> {
        let count = matches.len();
        if self.call.is_some() {
            let miss = if count == 1 {
                Miss::Unlisted
            } else {
                Miss::Several
            };
            self.halt(miss, cx);
            return None;
        }
        let choices: Vec<String> = matches
            .iter()
            .zip(1..)
            .map(|(element, place)| {
                let place = if count > 1 {
                    format!(" ({place} of {count})")
                } else {
                    String::new()
                };
                let near: Vec<&str> = element
                    .around
                    .labels()
                    .iter()
                    .map(|label| label.as_str())
                    .collect();
                let near = if near.is_empty() {
                    String::new()
                } else {
                    format!(", near {}", near.join(", "))
                };
                let shown = element.target.label.as_deref().unwrap_or(label);
                format!("{shown}{place}{near}")
            })
            .collect();
        let text = match (whole, count) {
            (true, _) => "Which one?",
            (false, 1) => "I could not read all of this window. Is this the one?",
            (false, _) => "Which one? There may be more I could not read",
        };
        self.question(text, &choices, matches, !whole, cx)
    }

    /// After a card or a pause: the step goes on only in the app it was planned for, unless it opens one.
    fn checked(
        &mut self,
        step: &mut Step,
        then: After,
        front: Option<&App>,
        cx: &mut Cx<'_>,
    ) -> Option<Stage> {
        let same = matches!((&front, &self.front), (Some(now), Some(was)) if now.id == was.id);
        let moves = matches!(step.command, Command::Open { .. } | Command::SearchWeb(_))
            || matches!(then, After::Open(_));
        if same || moves {
            return self.after(step, then, cx);
        }
        self.halt(Miss::FrontMoved, cx);
        None
    }

    /// After a piece: the next waits for the inbox to be read; after the last, the text is proven,
    /// unless the field could not be read before typing.
    fn typed(&mut self, step: &Step, into: Element, sent: usize, cx: &mut Cx<'_>) -> Option<Stage> {
        let total = step.words().chars().count();
        if sent < total {
            return Some(Stage::Typing {
                into,
                sent,
                next: cx.now.at,
            });
        }
        if step.before.is_none() {
            let what = if step.secret {
                "a password".to_owned()
            } else {
                format!("{total} characters")
            };
            self.halt(
                Halt::Unseen(format!(
                    "Typed {what}; the field could not be read, so it was not checked"
                )),
                cx,
            );
            return None;
        }
        Some(prove(Proof::Text(into), step.consequence, cx))
    }

    /// Nothing to act on yet: read again after the app changes. A press reads once more; typing reads
    /// on each change until the limit, as a field gets the keyboard a moment after its app opens.
    fn missing(&mut self, step: &mut Step, miss: Miss, cx: &mut Cx<'_>) -> Option<Stage> {
        let until = *step.reread_until.get_or_insert(cx.now.at + PROOF_LIMIT);
        let typing = matches!(step.command, Command::Type(_));
        let first = !step.retried;
        if (first || (typing && cx.now.at < until))
            && let Some(front) = self.front.clone()
        {
            step.retried = true;
            cx.out.push(Effect::Watch(front));
            return Some(Stage::Rereading { until });
        }
        self.halt(miss, cx);
        None
    }

    fn focused(
        &mut self,
        step: &mut Step,
        read: Result<Option<Element>, ReadError>,
        cx: &mut Cx<'_>,
    ) -> Option<Stage> {
        if matches!(step.command, Command::Return) {
            let field = read.ok().flatten();
            let decision = policy::press_return(
                field.as_ref().map(|field| field.kind),
                step.chooser,
                cx.rules,
            );
            let pick = field.map_or(Pick::Nothing, Pick::Element);
            return self.decide(step, decision, pick, cx);
        }
        match read {
            Ok(Some(into)) => {
                step.secret = into.kind == ElementKind::Password;
                let front = self.front.as_ref()?;
                // A password goes only into a password field of the app it was first typed into.
                let own = step.secret.then_some(&front.id);
                if self.repeats_secret(step.words(), own) {
                    self.halt(End::Refused(policy::Refusal::Secret), cx);
                    return None;
                }
                let decision = policy::type_into(into.kind, step.words(), front, cx.rules);
                // After a password, typing anywhere but the very field it went into is shown first.
                let field = (into.id, into.window);
                let elsewhere = self
                    .rounds
                    .secrets
                    .iter()
                    .any(|secret| !step.secret || secret.field != field);
                let decision = if elsewhere {
                    policy::after_secret(decision, cx.rules)
                } else {
                    decision
                };
                self.decide(step, decision, Pick::Element(into), cx)
            }
            Ok(None) => self.missing(step, Miss::NoField, cx),
            Err(error) => self.read_error(error, cx),
        }
    }

    /// The app was gone when opened: open it again only if the live lookup finds it, after reading the inbox.
    fn found_again(&mut self, want: &App, apps: &[App], cx: &mut Cx<'_>) -> Option<Stage> {
        if let Some(found) = same_app(apps, want) {
            return Some(Stage::Next {
                at: cx.now.at,
                then: After::Open(found.clone()),
            });
        }
        self.halt(Miss::NotInstalled(want.name.as_str().to_owned()), cx);
        None
    }

    /// Where the shown elements are: before a scroll, kept, and the app is watched next; while its
    /// proof is awaited, seen moved once they moved.
    fn looked(
        &mut self,
        stage: Stage,
        read: Result<Layout, ReadError>,
        cx: &mut Cx<'_>,
    ) -> Option<Stage> {
        match (stage, read) {
            (Stage::Watching(Pending::Scroll(way, _)), read) => {
                let Some(front) = self.front.clone() else {
                    self.halt(Miss::NoFront, cx);
                    return None;
                };
                cx.out.push(Effect::Watch(front));
                Some(Stage::Watching(Pending::Scroll(way, read.ok())))
            }
            (
                Stage::Proving {
                    proof: Proof::Moved(app, way, before, last),
                    since: since @ (Since::Clean | Since::Noticed),
                    until,
                    poll,
                },
                Ok(after),
            ) if cx.now.at < until => {
                let (seen, still) = glance(way, &before, last.as_ref(), &after);
                let (proof, poll) = match (seen, still) {
                    (true, true) => (Proof::Looked, cx.now.at),
                    (true, false) => (Proof::Moved(app, way, before, Some(after)), later(poll, cx)),
                    (false, _) => (Proof::Moved(app, way, before, last), later(poll, cx)),
                };
                Some(Stage::Proving {
                    proof,
                    until,
                    poll,
                    since,
                })
            }
            (
                Stage::Proving {
                    proof: proof @ Proof::Moved(..),
                    until,
                    poll,
                    since,
                },
                _,
            ) => Some(Stage::Proving {
                proof,
                until,
                poll: later(poll, cx),
                since,
            }),
            (stage, _) => Some(stage),
        }
    }

    fn act_now(
        &mut self,
        pending: Pending,
        watched: Result<(), ReadError>,
        cx: &mut Cx<'_>,
    ) -> Option<Stage> {
        if let Err(error) = watched {
            return self.read_error(error, cx);
        }
        Some(send_next(pending, cx))
    }

    /// Which app's password field takes the keys next; anything that can move the keyboard forgets it.
    fn secure(&mut self, pending: &Pending) {
        match pending {
            Pending::Focus(field) => {
                self.rounds.secured = self
                    .front
                    .as_ref()
                    .filter(|_| field.kind == ElementKind::Password)
                    .map(|app| app.id.clone());
            }
            // A press, a shortcut or Return can move the keyboard, as "Log in" does.
            Pending::Open(_)
            | Pending::Search(_)
            | Pending::Press(_)
            | Pending::Shortcut(_)
            | Pending::Return => self.rounds.secured = None,
            Pending::Scroll(..) => {}
        }
    }

    /// The one place an act goes out; `Stage::Next` brings it here only while not paused. A selection
    /// read back proves only a plain press: after a consequence it would say nothing about the act.
    fn send(&mut self, pending: Pending, consequence: bool, cx: &mut Cx<'_>) -> Option<Stage> {
        self.secure(&pending);
        let front = self.front.clone();
        let (effect, stage) = match (pending, front) {
            (Pending::Open(app), _) => {
                (Effect::Open(app.clone()), Stage::Acting(Proof::Front(app)))
            }
            (Pending::Search(words), _) => (Effect::SearchWeb(words), Stage::Waiting),
            (Pending::Press(element), _) if element.selected == Some(false) && !consequence => (
                Effect::Press(element.clone()),
                Stage::Acting(Proof::Selected(element)),
            ),
            (Pending::Press(element), _) => (Effect::Press(element), Stage::Acting(Proof::Changed)),
            (Pending::Focus(field), _) => (
                Effect::Focus(field.clone()),
                Stage::Acting(Proof::Focused(field)),
            ),
            (Pending::Shortcut(which), Some(front)) => (
                Effect::Shortcut(front, which),
                Stage::Acting(Proof::Changed),
            ),
            (Pending::Scroll(way, Some(before)), Some(front)) if !consequence => (
                Effect::Scroll(front.clone(), way),
                Stage::Acting(Proof::Moved(front, way, before, None)),
            ),
            (Pending::Scroll(way, _), Some(front)) => {
                (Effect::Scroll(front, way), Stage::Acting(Proof::Changed))
            }
            (Pending::Return, Some(front)) => (
                Effect::Keys(front, return_key()),
                Stage::Acting(Proof::Changed),
            ),
            (Pending::Shortcut(_) | Pending::Scroll(..) | Pending::Return, None) => {
                self.halt(Miss::NoFront, cx);
                return None;
            }
        };
        cx.out.push(effect);
        Some(stage)
    }

    pub(crate) fn proven(&mut self, step: &Step, seen: String, cx: &mut Cx<'_>) -> Option<Stage> {
        self.seen = Some(seen);
        if matches!(self.unproven, Some(Unproven::Step(_))) {
            self.unproven = None;
        }
        self.typed_before = match &step.command {
            Command::Type(words) => (!step.secret).then(|| words.clone()),
            Command::Open { .. }
            | Command::Menu(_)
            | Command::Press(_)
            | Command::Scroll(_)
            | Command::Shortcut(_)
            | Command::Return
            | Command::SearchWeb(_) => None,
        };
        cx.out.push(Effect::Unwatch);
        cx.emit(RunEvent::StepFinished {
            run: self.id,
            step: step.id,
        });
        self.done.push(step.describe());
        self.begin(cx);
        None
    }

    /// The limit came, or the person may have acted. A row that the app changed around and that was
    /// never seen selected is said as such; anything else was not seen at all.
    fn unproven(
        &mut self,
        step: &Step,
        proof: &Proof,
        since: Since,
        cx: &mut Cx<'_>,
    ) -> Option<Stage> {
        if since == Since::Noticed && matches!(proof, Proof::Selected(_)) {
            return self.doubt(step, proof, Change::WindowChanged, cx);
        }
        cx.out.push(Effect::Unwatch);
        if matches!(proof, Proof::Focused(_)) {
            self.halt(Miss::KeyboardElsewhere, cx);
            return None;
        }
        if step.consequence {
            return Some(self.ask_whether_it_happened(step, cx));
        }
        let what = if matches!(proof, Proof::Selected(_)) {
            "It was not seen selected after"
        } else {
            "No change was seen after"
        };
        self.halt(Halt::Unseen(format!("{what}: {}", step.describe())), cx);
        None
    }

    /// The act went out and the screen changed, but its own proof was not seen: never done, and said
    /// with what changed.
    fn doubt(
        &mut self,
        step: &Step,
        proof: &Proof,
        change: Change,
        cx: &mut Cx<'_>,
    ) -> Option<Stage> {
        cx.out.push(Effect::Unwatch);
        if step.secret {
            self.halt(End::Vanished, cx);
            return None;
        }
        if step.consequence {
            return Some(self.ask_whether_it_happened(step, cx));
        }
        let missing = match proof {
            Proof::Selected(_) => "it was not seen selected",
            Proof::Focused(_) => "the keyboard was not seen in that field",
            Proof::Text(_) => "the words were not seen in the field",
            Proof::Front(_) | Proof::Changed | Proof::Moved(..) | Proof::Looked => {
                "what it was for was not seen"
            }
        };
        let words = format!("{}: {}, but {missing}", step.describe(), change.words());
        self.halt(Halt::Unconfirmed(change, words), cx);
        None
    }

    fn ask_whether_it_happened(&self, step: &Step, cx: &mut Cx<'_>) -> Stage {
        let action = step
            .action
            .clone()
            .unwrap_or(Action::Click { target: nowhere() });
        cx.emit(RunEvent::ResultUnknown {
            run: self.id,
            step: step.id,
            action,
        });
        Stage::Unknown
    }

    /// A change right after the act shows only that the app changed; after an act with a consequence
    /// it proves nothing about whether that consequence happened.
    fn changed_after(&mut self, step: &Step, cx: &mut Cx<'_>) -> Option<Stage> {
        let app = self
            .front
            .as_ref()
            .map_or_else(|| "The app".to_owned(), |app| app.name.as_str().to_owned());
        if step.consequence {
            // The rest of the plan is dropped: it was made before anyone knew whether this worked.
            cx.out.push(Effect::Unwatch);
            self.done.push(step.describe());
            let words = format!("{app} changed, but dove can't tell whether it worked");
            match self.call.take() {
                Some(call) => {
                    self.unproven = Some(Unproven::Consequence(words));
                    let changed = Settlement::Changed { at: self.rounds.at };
                    self.may_have_happened(call, changed, cx);
                }
                None => self.halt(Halt::Unseen(words), cx),
            }
            return None;
        }
        self.proven(step, format!("{app} changed right after"), cx)
    }

    pub(crate) fn changed(&mut self, cx: &mut Cx<'_>) {
        if self.still_settling(cx) {
            return;
        }
        let Some(mut step) = self.step.take() else {
            return;
        };
        let mut stage = std::mem::replace(&mut step.stage, Stage::Waiting);
        stir(&mut stage);
        // A notice while paused may be the person's.
        let next = if self.pause.is_none() && notice_counts(&stage, cx.now.at) {
            self.changed_after(&step, cx)
        } else if self.pause.is_none() && eager(&stage) {
            Some(notice(stage, cx))
        } else if matches!(stage, Stage::Rereading { .. }) && self.pause.is_none() {
            self.read_again(&step, cx)
        } else {
            Some(stage)
        };
        if let Some(stage) = next {
            step.stage = stage;
            self.step = Some(step);
        }
    }

    /// Return is judged on the field that has the keyboard; after a wait for key up or a pause the
    /// keyboard may be elsewhere, so the field is read and judged again. An approved card is not asked
    /// twice.
    pub(crate) fn rejudge(&mut self, cx: &mut Cx<'_>) {
        if self.pause.is_some() {
            return;
        }
        self.with_step(cx, |run, step, stage, cx| run.judged(step, stage, cx));
    }

    /// A Return planned earlier is judged again on the field that has the keyboard now, unless its
    /// card was already approved.
    fn judged(&mut self, step: &Step, stage: Stage, cx: &mut Cx<'_>) -> Option<Stage> {
        let returns = matches!(
            &stage,
            Stage::Next {
                then: After::Send(Pending::Return),
                ..
            }
        );
        if returns && !step.consequence {
            return self.read_again(step, cx);
        }
        Some(stage)
    }

    fn read_again(&mut self, step: &Step, cx: &mut Cx<'_>) -> Option<Stage> {
        cx.out.push(Effect::Unwatch);
        let front = self.front.clone()?;
        Some(read_front(front, &step.command, cx))
    }

    pub(crate) fn tick_step(&mut self, cx: &mut Cx<'_>) {
        let Some(mut step) = self.step.take() else {
            return;
        };
        let stage = std::mem::replace(&mut step.stage, Stage::Waiting);
        if let Some(stage) = self.timed(&mut step, stage, cx) {
            step.stage = stage;
            self.step = Some(step);
        }
    }

    /// An approval card whose time ran out stays, marked, until the person answers or stops.
    fn expired(&mut self, stage: Stage, cx: &mut Cx<'_>) -> Stage {
        match stage {
            Stage::Asking {
                approval,
                expires,
                cap,
                pick,
                risk,
                ..
            } => {
                self.expire(approval, cx);
                Stage::Asking {
                    approval,
                    expires,
                    cap,
                    held: None,
                    expired: true,
                    pick,
                    risk,
                }
            }
            other @ (Stage::Waiting
            | Stage::Looking(_)
            | Stage::Measuring(_)
            | Stage::Checking(_)
            | Stage::Fronting
            | Stage::Rereading { .. }
            | Stage::Paging
            | Stage::Next { .. }
            | Stage::Choosing { .. }
            | Stage::Rearming(_)
            | Stage::Watching(_)
            | Stage::Acting(_)
            | Stage::Typing { .. }
            | Stage::Typed { .. }
            | Stage::Proving { .. }
            | Stage::Unknown) => other,
        }
    }

    fn timed(&mut self, step: &mut Step, stage: Stage, cx: &mut Cx<'_>) -> Option<Stage> {
        let now = cx.now.at;
        let paused = self.pause.is_some();
        match stage {
            Stage::Typing { into, sent, next } if !paused && now >= next => {
                Some(next_piece(step, into, sent, cx))
            }
            Stage::Next { at, then } if !paused && now >= at => self.after(step, then, cx),
            Stage::Rereading { until } if !paused && now >= until => self.read_again(step, cx),
            // Seen in time: the look ended before the limit.
            Stage::Proving {
                proof: Proof::Looked,
                since: Since::Clean | Since::Noticed,
                ..
            } if !paused => self.proven(step, step.describe(), cx),
            Stage::Proving {
                proof,
                since,
                until,
                ..
            } if since == Since::Spoiled || (!paused && now >= until) => {
                self.unproven(step, &proof, since, cx)
            }
            Stage::Proving {
                proof,
                until,
                poll,
                since,
            } if !paused && now >= poll => Some(poll_proof(proof, until, since, cx)),
            Stage::Asking {
                expires,
                expired: false,
                ..
            } if now >= expires => Some(self.expired(stage, cx)),
            stage @ (Stage::Waiting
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
            | Stage::Proving { .. }
            | Stage::Unknown) => Some(stage),
        }
    }

    /// A label a model named is looked for in the visible elements and in the menu commands together,
    /// unless it is sought in a list; `None` while the menus are being read.
    fn with_menus(
        &mut self,
        step: &mut Step,
        read: Result<Seen, ReadError>,
        cx: &mut Cx<'_>,
    ) -> Option<Result<Seen, ReadError>> {
        let model_press = matches!(step.chooser, Chooser::Model(_))
            && matches!(step.command, Command::Press(_))
            && step.find.is_none();
        if !model_press {
            return Some(read);
        }
        match (step.visible.take(), self.front.clone()) {
            (None, Some(front)) => {
                step.visible = Some(read);
                cx.out.push(Effect::ReadMenus(front));
                None
            }
            (None, None) => Some(read),
            (Some(visible), _) => Some(match (visible, read) {
                (Ok(shown), Ok(menus)) => Ok(Seen {
                    whole: shown.whole && menus.whole,
                    elements: shown.elements.into_iter().chain(menus.elements).collect(),
                    lists: shown.lists,
                }),
                (Ok(seen), Err(_)) | (Err(_), Ok(seen)) => Ok(seen),
                (Err(error), Err(_)) => Err(error),
            }),
        }
    }

    /// Something that offers no press ends here, before any card asks about it.
    pub(crate) fn judge(
        &mut self,
        step: &mut Step,
        element: Element,
        cx: &mut Cx<'_>,
    ) -> Option<Stage> {
        let field = element.target.role == Role::TextField;
        if !element.pressable && !field {
            self.halt(Miss::NotPressable, cx);
            return None;
        }
        let decision = policy::press(
            element.target.label.as_deref(),
            element.target.role,
            step.chooser,
            cx.rules,
        );
        self.decide(step, decision, Pick::Element(element), cx)
    }

    /// Goes on after a card was settled or the inbox was read.
    pub(crate) fn after(&mut self, step: &mut Step, then: After, cx: &mut Cx<'_>) -> Option<Stage> {
        match then {
            After::Act(pick) => self.act(step, pick, cx),
            After::Judge(element) => self.judge(step, element, cx),
            After::Open(app) => self.open(step, app, cx),
            After::Send(pending) => self.send(pending, step.consequence, cx),
            After::Continue(stage) => {
                let stage = *stage;
                // Typing a password goes on after a pause: its app's secure typing is expected again.
                if let Stage::Typing { into, .. } = &stage
                    && (step.secret || into.secure)
                {
                    self.rounds.secured = self.front.as_ref().map(|front| front.id.clone());
                }
                if let Stage::Proving {
                    proof: proof @ (Proof::Front(_) | Proof::Text(_)),
                    ..
                } = stage
                {
                    Some(prove(proof, step.consequence, cx))
                } else {
                    // The keyboard may have moved while paused.
                    self.judged(step, stage, cx)
                }
            }
        }
    }

    pub(crate) fn read_error(&mut self, error: ReadError, cx: &mut Cx<'_>) -> Option<Stage> {
        self.halt(error, cx);
        None
    }

    pub(crate) fn act_error(&mut self, error: ActError, cx: &mut Cx<'_>) -> Option<Stage> {
        self.halt(error, cx);
        None
    }

    fn app_error(&mut self, error: AppError, cx: &mut Cx<'_>) -> Option<Stage> {
        self.halt(error, cx);
        None
    }
}

/// Reads again what the awaited proof needs while it is awaited.
fn poll_proof(proof: Proof, until: Instant, since: Since, cx: &mut Cx<'_>) -> Stage {
    read_proof(&proof, cx);
    Stage::Proving {
        poll: cx.now.at + POLL,
        proof,
        until,
        since,
    }
}

/// What changed, when a proof's own read finds its item changed or gone; `None` while the wait goes
/// on, as an item still not as wanted may become so before the limit.
fn lost<'a>(stage: &'a Stage, outcome: &Outcome) -> Option<(&'a Proof, Change)> {
    let Stage::Proving {
        proof,
        since: Since::Clean | Since::Noticed,
        ..
    } = stage
    else {
        return None;
    };
    let change = match proof {
        Proof::Selected(_) => {
            let Outcome::Selected(Ok(selection)) = outcome else {
                return None;
            };
            match selection {
                Selection::Changed => Change::ItemChanged,
                Selection::Gone => Change::ItemGone,
                Selection::Selected | Selection::NotSelected | Selection::Silent => return None,
            }
        }
        Proof::Text(_) if matches!(outcome, Outcome::Text(Err(ReadError::Gone))) => {
            Change::ItemGone
        }
        Proof::Text(_)
        | Proof::Front(_)
        | Proof::Focused(_)
        | Proof::Changed
        | Proof::Moved(..)
        | Proof::Looked => return None,
    };
    Some((proof, change))
}

/// A proof that reads its own item answers a notice with a read at once.
fn eager(stage: &Stage) -> bool {
    matches!(
        stage,
        Stage::Proving {
            proof: Proof::Selected(_) | Proof::Focused(_),
            since: Since::Clean | Since::Noticed,
            ..
        }
    )
}

fn notice(mut stage: Stage, cx: &mut Cx<'_>) -> Stage {
    if let Stage::Proving { proof, since, .. } = &mut stage {
        read_proof(proof, cx);
        *since = Since::Noticed;
    }
    stage
}

/// The elements showing exactly this folded label.
fn labelled(elements: &[Element], label: &Label) -> Vec<Element> {
    elements
        .iter()
        .filter(|element| {
            element
                .target
                .label
                .as_deref()
                .is_some_and(|shown| Label::of(shown) == *label)
        })
        .cloned()
        .collect()
}

/// Sends the next piece of at most `PIECE` characters, cut on character boundaries. A password goes
/// one character a piece, so a field that loses the keys part way gets no more of it.
fn next_piece(step: &Step, into: Element, sent: usize, cx: &mut Cx<'_>) -> Stage {
    let size = if step.secret { 1 } else { PIECE };
    let piece: String = step.words().chars().skip(sent).take(size).collect();
    let sent = sent + piece.chars().count();
    cx.out.push(Effect::TypeText(into.clone(), piece));
    Stage::Typed { into, sent }
}

/// What proves typing counts in the field: matches of the typed words, or, in a password field that
/// reads back masked, its characters.
fn counted(into: &Element, text: &str, words: &str) -> usize {
    if into.kind == ElementKind::Password {
        text.chars().count()
    } else {
        matches_in(text, words)
    }
}

/// The field holds one more match than before, or every character typed into a password field.
fn proves(into: &Element, words: &str, before: usize, text: &str) -> bool {
    let added = if into.kind == ElementKind::Password {
        words.chars().count()
    } else {
        1
    };
    let count = counted(into, text, words);
    // A masked count is exact, and the person's keys there are hidden from the takeover tap.
    if into.kind == ElementKind::Password {
        count == before + added
    } else {
        count >= before + added
    }
}

/// How often `words` appear in `text`, compared folded, so case and punctuation the app changes do not count.
fn matches_in(text: &str, words: &str) -> usize {
    let wanted = fold(words);
    if wanted.is_empty() {
        text.matches(words).count()
    } else {
        fold(text).matches(&wanted).count()
    }
}

/// Starts waiting for the proof; the front app and typed text are read again until they hold. An app
/// may take as long to show a step with a consequence as to open, so the person is not asked sooner.
fn prove(proof: Proof, consequence: bool, cx: &mut Cx<'_>) -> Stage {
    // Looking twice at a heavy page can take longer than a notice does to come.
    let limit = if consequence || matches!(proof, Proof::Front(_) | Proof::Moved(..)) {
        OPEN_LIMIT
    } else if matches!(proof, Proof::Selected(_)) {
        UNSTIRRED
    } else {
        PROOF_LIMIT
    };
    read_proof(&proof, cx);
    let now = cx.now.at;
    Stage::Proving {
        until: now + limit,
        poll: now + POLL,
        proof,
        since: Since::Clean,
    }
}

fn read_proof(proof: &Proof, cx: &mut Cx<'_>) {
    match proof {
        Proof::Front(_) => cx.out.push(Effect::ReadFront),
        Proof::Text(into) => cx.out.push(Effect::ReadText(into.clone())),
        Proof::Focused(_) => cx.out.push(Effect::ReadFocused),
        Proof::Selected(item) => cx.out.push(Effect::ReadSelected(item.clone())),
        Proof::Moved(app, ..) => cx.out.push(Effect::ReadShown(app.clone())),
        Proof::Changed | Proof::Looked => {}
    }
}

/// Elements are paired by what they are, never by place, since a scroll takes most off one edge and
/// brings others in at the other. Still ones, as a toolbar, say nothing; of those that moved, most must
/// have moved the scroll's way, so one carousel or spinner is not enough.
fn moved(way: Scroll, before: &Layout, now: &Layout, shown: &Tops<'_>) -> bool {
    if before.window != now.window {
        return false;
    }
    let (moving, along) = shifts(&unique(&before.targets), shown)
        .filter(|shift| shift.unsigned_abs() > 1)
        .fold((0_usize, 0_usize), |(moving, along), shift| {
            let with = match way {
                Scroll::Down | Scroll::Bottom => shift < 0,
                Scroll::Up | Scroll::Top => shift > 0,
            };
            (moving + 1, along + usize::from(with))
        });
    along >= 2 && along * 4 >= moving * 3
}

/// Whether a look saw the scroll's movement, and whether it agrees with the last look that did.
fn glance(way: Scroll, before: &Layout, last: Option<&Layout>, after: &Layout) -> (bool, bool) {
    let shown = unique(&after.targets);
    let seen = moved(way, before, after, &shown);
    (
        seen,
        seen && last.is_some_and(|last| settled(last, after, &shown)),
    )
}

/// Two looks agree when most of what they share has not moved since the first; a ticker may.
fn settled(before: &Layout, now: &Layout, shown: &Tops<'_>) -> bool {
    let (pairs, still) = shifts(&unique(&before.targets), shown)
        .fold((0_usize, 0_usize), |(pairs, still), shift| {
            (pairs + 1, still + usize::from(shift.unsigned_abs() <= 1))
        });
    before.window == now.window && pairs >= 2 && still * 4 >= pairs * 3
}

/// How far each element both looks show once has moved down.
fn shifts<'a>(was: &'a Tops<'_>, now: &'a Tops<'_>) -> impl Iterator<Item = i32> + 'a {
    now.iter()
        .filter_map(|(key, top)| (*top)?.checked_sub((*was.get(key)?)?))
}

/// The next look, a quarter second after this one ends; the one already planned if the clock cannot go that far.
fn later(poll: Instant, cx: &Cx<'_>) -> Instant {
    cx.now.at.checked_add(LOOK).unwrap_or(poll)
}

type Tops<'a> = HashMap<(Role, Option<&'a str>, u32, u32), Option<i32>>;

/// Each element by role, label and size, with its top; `None` for a key more than one element has.
fn unique(targets: &[Target]) -> Tops<'_> {
    let mut found = HashMap::with_capacity(targets.len());
    for target in targets {
        let bounds = target.bounds;
        found
            .entry((
                target.role,
                target.label.as_deref(),
                bounds.width_pt,
                bounds.height_pt,
            ))
            .and_modify(|top| *top = None)
            .or_insert(Some(bounds.y_pt));
    }
    found
}

/// The app with this id again, or else the one app with this name.
pub(crate) fn same_app<'a>(apps: &'a [App], want: &App) -> Option<&'a App> {
    apps.iter().find(|app| app.id == want.id).or_else(|| {
        let name = fold(want.name.as_str());
        let mut named = apps.iter().filter(|app| fold(app.name.as_str()) == name);
        match (named.next(), named.next()) {
            (Some(one), None) => Some(one),
            _ => None,
        }
    })
}

fn return_key() -> KeyChord {
    KeyChord {
        modifiers: Modifiers {
            command: false,
            option: false,
            control: false,
            shift: false,
        },
        key: Key::named(NamedKey::Return),
    }
}

/// Any notice after a press on a row gives the app the whole limit to show it selected; a notice
/// while paused may be the person's, which costs only the longer wait.
fn stir(stage: &mut Stage) {
    if let Stage::Proving {
        proof: Proof::Selected(_),
        since: since @ Since::Clean,
        until,
        ..
    } = stage
    {
        *since = Since::Noticed;
        *until = until
            .checked_add(PROOF_LIMIT.saturating_sub(UNSTIRRED))
            .unwrap_or(*until);
    }
}

/// A notice proves a step only as soon as it would prove a press; a scroll gets longer only for looking.
fn notice_counts(stage: &Stage, now: Instant) -> bool {
    matches!(
        stage,
        Stage::Proving {
            proof: Proof::Changed,
            since: Since::Clean | Since::Noticed,
            ..
        }
    ) || matches!(
        stage,
        Stage::Proving { proof: Proof::Moved(..), since: Since::Clean | Since::Noticed, until, .. }
            if until.checked_sub(OPEN_LIMIT.saturating_sub(PROOF_LIMIT)).is_some_and(|cut| now < cut)
    )
}

/// Why no element matched, in the person's words.
fn unfound(label: &str, seen: &Seen, unready: bool) -> String {
    if !seen.whole {
        "I could not read all of this window".to_owned()
    } else if unready {
        "This app has not shown me its buttons yet".to_owned()
    } else if seen.elements.is_empty() {
        "This app shows no buttons I can read".to_owned()
    } else {
        format!("Nothing called “{label}” is there")
    }
}
