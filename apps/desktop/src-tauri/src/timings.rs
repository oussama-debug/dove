//! One line a run for `timings.log`, with no words: the kind of each step in order, and
//! milliseconds from key down to the island drawn for that press, how long the key was held, from
//! key up to the final words, from the final words to the first act, and from that act to the run's
//! end, then how it ended and the kind of its check or failure (with why, for a step not done), how
//! the sentence came, from key up to the model's first plan, how much sound went to the model, the
//! kind of each answer it gave, what it cost (`~` when estimated), how many plans it gave, the kind
//! of each step that went badly, how many lines each list the model was shown had (`+` when items
//! were left out), from the first words heard to the first act, and how many steps started while
//! the key was still held, then how many phrases ended while the key was held, and from the engine's
//! pause detector the longest quiet after words and the level below which the room was quiet. A missing
//! step is written `-`. A cost that comes after the line is
//! written gets its own line at the next press.
//!
//! Each record belongs to one run: a press opens one, the run it starts takes it, and every fact goes
//! to its own run's record, so a run a new press stops is written with its own numbers.

use std::time::{Duration, Instant};

use dove_agent::ports::{Cut, Dollars, Hush, Shown};
use dove_contract::run::Role;
use dove_contract::run::{Check, RunEvent, TranscriptStage};

/// Which record a fact from a model session belongs to: the one open when the session opened.
pub type Record = u64;

/// Every run's record until its line is written.
#[derive(Debug)]
pub struct Timings {
    /// Oldest first.
    open: Vec<Sentence>,
    next: Record,
    /// The person's sound goes to the model, for every sentence of this launch.
    voice: bool,
    /// The record last written, and when: a cost for it after that is late.
    ended: Option<(Record, Instant)>,
    late: Option<Late>,
}

#[derive(Debug, Default)]
struct Sentence {
    id: Record,
    /// The run's id as the contract writes it; `None` until the run the press started is heard.
    run: Option<String>,
    pressed: Option<(u64, Instant)>,
    island: Option<Duration>,
    released: Option<Instant>,
    heard: Option<Instant>,
    /// The kind of each step started, in order.
    steps: Vec<String>,
    /// The kind of each step that went badly: retried for a reason, or its result unknown.
    bad: Vec<String>,
    /// Each list the model was shown: its lines, `+` when some were left out.
    lists: Vec<String>,
    /// When the first step started.
    acted: Option<Instant>,
    /// When the first words of the person were heard, before they were final.
    words: Option<Instant>,
    /// Steps started while the key was still held.
    held: u32,
    /// What the run waited on the person for, in order: `card`, `question` or `pause`.
    waits: Vec<&'static str>,
    sound_ms: u64,
    phrases: u32,
    hush: Option<Hush>,
    /// The kind of each answer the model gave, in order.
    said: Vec<String>,
    planned: Option<Instant>,
    /// How many plans the model gave, one a round of the loop.
    rounds: u32,
    cost: Dollars,
    /// Some of the cost is the app's own estimate, as the provider's count never came.
    estimated: bool,
}

impl Default for Timings {
    fn default() -> Self {
        Self::new()
    }
}

impl Timings {
    pub const fn new() -> Self {
        Self {
            open: Vec::new(),
            next: 0,
            voice: false,
            ended: None,
            late: None,
        }
    }

    fn opened(&mut self, run: Option<String>, pressed: Option<(u64, Instant)>) {
        self.next += 1;
        self.open.push(Sentence {
            id: self.next,
            run,
            pressed,
            ..Sentence::default()
        });
    }

    fn of(&mut self, record: Record) -> Option<&mut Sentence> {
        self.open.iter_mut().find(|sentence| sentence.id == record)
    }

    /// A press opens a new record; `at_ms` is the time the bar page was told. A press that started no
    /// run is dropped. Returns the line for a cost that came after a written line.
    pub fn press(&mut self, at_ms: u64, now: Instant) -> Option<String> {
        self.open
            .retain(|sentence| sentence.run.is_some() || sentence.pressed.is_none());
        self.opened(None, Some((at_ms, now)));
        self.late.take().map(|late| {
            format!(
                "sentence_cost late_ms={} cost={}",
                late.took.as_millis(),
                priced(late.cost, late.estimated)
            )
        })
    }

    /// The bar drew for the press it names; a draw for an earlier press, or none, is not timed.
    pub fn drawn(&mut self, for_press_ms: Option<u64>, now: Instant) {
        for sentence in &mut self.open {
            if let Some((at_ms, at)) = sentence.pressed
                && sentence.island.is_none()
                && for_press_ms == Some(at_ms)
            {
                sentence.island = Some(now.duration_since(at));
            }
        }
    }

    /// Spoken sentences go to the model as sound, not through dictation.
    pub const fn voice(&mut self, voice: bool) {
        self.voice = voice;
    }

    /// The key went up: the newest press's.
    pub fn release(&mut self, now: Instant) {
        let newest = self.open.iter_mut().rev().find(|s| s.pressed.is_some());
        if let Some(sentence) = newest {
            sentence.released.get_or_insert(now);
        }
    }

    /// The record a model session opened now belongs to: the newest run's, since the engine opens a
    /// session for the run it has just started.
    pub fn session(&self) -> Record {
        self.open
            .iter()
            .rev()
            .find(|sentence| sentence.run.is_some())
            .map_or(Record::MAX, |sentence| sentence.id)
    }

    /// The kind of an answer the model gave, as `plan` or `ask`; `early_` before the key was let go.
    pub fn said(&mut self, record: Record, kind: &'static str) {
        if let Some(sentence) = self.of(record) {
            let early = sentence.pressed.is_some() && sentence.released.is_none();
            sentence.said.push(if early {
                format!("early_{kind}")
            } else {
                kind.to_owned()
            });
        }
    }

    /// Milliseconds of the person's sound sent to the model.
    pub fn sound(&mut self, record: Record, ms: u64) {
        if let Some(sentence) = self.of(record) {
            sentence.sound_ms = sentence.sound_ms.saturating_add(ms);
        }
    }

    /// A phrase ended while the key was held.
    pub fn paused(&mut self, record: Record) {
        if let Some(sentence) = self.of(record) {
            sentence.phrases = sentence.phrases.saturating_add(1);
        }
    }

    /// The speech ended, with what the pause detector heard in the hold.
    pub fn hushed(&mut self, record: Record, hush: Hush) {
        if let Some(sentence) = self.of(record) {
            sentence.hush = Some(hush);
        }
    }

    /// The model was shown a list of this many lines; `whole` is false when some were left out.
    pub fn shown(&mut self, record: Record, lines: usize, whole: bool) {
        if let Some(sentence) = self.of(record) {
            let part = if whole { "" } else { "+" };
            sentence.lists.push(format!("{lines}{part}"));
        }
    }

    /// A plan from the model; the first one is timed.
    pub fn planned(&mut self, record: Record, now: Instant) {
        if let Some(sentence) = self.of(record) {
            sentence.planned.get_or_insert(now);
            sentence.rounds = sentence.rounds.saturating_add(1);
        }
    }

    /// What the model reported a run cost, or what the app estimated it cost. Once its line is written,
    /// it is late, and gets its own line at the next press.
    pub fn cost(&mut self, record: Record, cost: Dollars, estimated: bool, now: Instant) {
        if let Some(sentence) = self.of(record) {
            sentence.cost = sentence.cost.plus(cost);
            sentence.estimated |= estimated;
            return;
        }
        let ended = self.ended.filter(|(ended, _)| *ended == record);
        let late = self.late.get_or_insert(Late {
            took: Duration::ZERO,
            cost: Dollars::from_micros(0),
            estimated: false,
        });
        if let Some((_, at)) = ended {
            late.took = now.saturating_duration_since(at);
        }
        late.cost = late.cost.plus(cost);
        late.estimated |= estimated;
    }

    /// Returns the line when the event ends its run.
    pub fn hear(&mut self, event: &RunEvent, now: Instant) -> Option<String> {
        let run = run_of(event)?;
        if let RunEvent::Started { .. } = event {
            let pressed = self
                .open
                .iter_mut()
                .rev()
                .find(|s| s.run.is_none() && s.pressed.is_some());
            match pressed {
                Some(sentence) => sentence.run = Some(run),
                None => self.opened(Some(run), None),
            }
            return None;
        }
        let at = self
            .open
            .iter()
            .position(|s| s.run.as_deref() == Some(run.as_str()))?;
        let (end, why) = if let RunEvent::Finished { check, .. } = event {
            ("finished", ended(check))
        } else if let RunEvent::Stopped { .. } = event {
            ("stopped", "-".to_owned())
        } else if let RunEvent::Failed { failure, .. } = event {
            ("failed", kind(failure))
        } else {
            if let Some(sentence) = self.open.get_mut(at) {
                sentence.note(event, now);
            }
            return None;
        };
        let done = self.open.remove(at);
        self.ended = Some((done.id, now));
        Some(done.line(end, &why, self.voice, now))
    }
}

impl Sentence {
    /// What an event that does not end the run tells about it.
    fn note(&mut self, event: &RunEvent, now: Instant) {
        if let RunEvent::Transcript {
            stage: TranscriptStage::Final,
            ..
        } = event
        {
            self.heard.get_or_insert(now);
        }
        if let RunEvent::Transcript {
            stage: TranscriptStage::Partial,
            ..
        } = event
        {
            self.words.get_or_insert(now);
        }
        if let RunEvent::StepStarted { action, .. } = event {
            if self.pressed.is_some() && self.released.is_none() {
                self.held = self.held.saturating_add(1);
            }
            self.acted.get_or_insert(now);
            self.steps.push(kind(action));
        }
        let waited = [
            (matches!(event, RunEvent::ApprovalNeeded { .. }), "card"),
            (matches!(event, RunEvent::QuestionAsked { .. }), "question"),
            (matches!(event, RunEvent::Paused { .. }), "pause"),
        ];
        self.waits.extend(
            waited
                .into_iter()
                .find_map(|(was, kind)| was.then_some(kind)),
        );
        if let RunEvent::StepRetried { reason, .. } = event {
            self.bad.push(kind(reason));
        }
        if let RunEvent::ResultUnknown { .. } = event {
            self.bad.push("unknown".to_owned());
        }
    }

    fn line(&self, end: &str, why: &str, voice: bool, now: Instant) -> String {
        format!(
            "sentence steps={} island_ms={} held_ms={} final_ms={} act_ms={} proof_ms={} end={end} why={why} via={} plan_ms={} sound_ms={} said={} cost={} rounds={} bad={} lists={} words_act_ms={} held_steps={} waits={} phrases={} quiet_ms={} quiet_below={}",
            listed(&self.steps),
            shown(self.island),
            shown(between(self.pressed.map(|(_, at)| at), self.released)),
            shown(between(self.released, self.heard)),
            shown(between(self.heard, self.acted)),
            shown(between(self.acted, Some(now))),
            match (self.pressed, voice) {
                (None, _) => "typed",
                (Some(_), true) => "voice",
                (Some(_), false) => "dictation",
            },
            shown(between(self.released, self.planned)),
            self.sound_ms,
            listed(&self.said),
            priced(self.cost, self.estimated),
            self.rounds,
            listed(&self.bad),
            listed(&self.lists),
            shown(between(self.words, self.acted)),
            self.held,
            listed(&self.waits),
            self.phrases,
            self.hush
                .map_or_else(|| "-".to_owned(), |hush| hush.quiet.as_millis().to_string()),
            self.hush
                .map_or_else(|| "-".to_owned(), |hush| hush.below.to_string()),
        )
    }
}

/// One line for each list the model is shown, counts only: its lines, the menu commands and text
/// fields among them, the characters of their labels and what is near them, whether none was left
/// out, and how many of the window's items and of the menu commands were left out for want of room.
pub fn tally(elements: &[Shown], whole: bool, cut: Cut) -> String {
    let count = |role: Role| elements.iter().filter(|shown| shown.role == role).count();
    let chars: usize = elements
        .iter()
        .map(|shown| {
            shown
                .label
                .as_ref()
                .map_or(0, |label| label.as_str().chars().count())
                + shown
                    .around
                    .labels()
                    .iter()
                    .map(|near| near.as_str().chars().count())
                    .sum::<usize>()
        })
        .sum();
    format!(
        "list lines={} menu_items={} fields={} label_chars={chars} whole={} window_cut={} menu_cut={}",
        elements.len(),
        count(Role::MenuItem),
        count(Role::TextField),
        if whole { "yes" } else { "no" },
        cut.window,
        cut.menus,
    )
}

/// The run an event belongs to, as the contract writes its id.
fn run_of(event: &RunEvent) -> Option<String> {
    serde_json::to_value(event)
        .ok()?
        .get("run")?
        .as_str()
        .map(str::to_owned)
}

/// A cost that came after its sentence's line was written.
#[derive(Debug)]
struct Late {
    /// From the line to the last late cost.
    took: Duration,
    cost: Dollars,
    estimated: bool,
}

/// A cost, with `~` before it when some of it is an estimate.
fn priced(cost: Dollars, estimated: bool) -> String {
    format!("{}{cost}", if estimated { "~" } else { "" })
}

/// How a check ended, by its kind; a step not done adds why, as a word: `not_done.partly_typed`.
fn ended(check: &Check) -> String {
    if let Check::NotDone { reason, .. } = check {
        return format!("{}.{}", kind(check), kind(reason));
    }
    kind(check)
}

/// The value's own kind, as the contract names it; never its words or names.
fn kind(value: &impl serde::Serialize) -> String {
    serde_json::to_value(value)
        .ok()
        .and_then(|value| {
            let name = value.as_str().or_else(|| value.get("kind")?.as_str());
            name.map(str::to_owned)
        })
        .unwrap_or_else(|| "-".to_owned())
}

/// Kinds in order, joined by commas; none is `-`.
fn listed(kinds: &[impl AsRef<str>]) -> String {
    if kinds.is_empty() {
        return "-".to_owned();
    }
    kinds
        .iter()
        .map(AsRef::as_ref)
        .collect::<Vec<_>>()
        .join(",")
}

fn between(from: Option<Instant>, to: Option<Instant>) -> Option<Duration> {
    to?.checked_duration_since(from?)
}

fn shown(took: Option<Duration>) -> String {
    took.map_or_else(|| "-".to_owned(), |took| took.as_millis().to_string())
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use anyhow::Result;
    use dove_contract::run::{
        Action, Check, Failure, NotDoneReason, RetryReason, Role, RunEvent, TranscriptStage,
    };
    use dove_contract::value::{Around, Point, RunId, ShortText, StepId};
    use uuid::Uuid;

    use dove_agent::ports::{Cut, Dollars, Hush, Shown, Text};

    use crate::timings::{Timings, tally};

    const ESTIMATED: bool = true;
    const BEFORE: bool = true;

    fn ms(start: Instant, at: u64) -> Instant {
        start + Duration::from_millis(at)
    }

    fn run(n: u128) -> RunId {
        RunId::new(Uuid::from_u128(n))
    }

    fn started(run: RunId) -> RunEvent {
        RunEvent::Started { run }
    }

    fn stopped(run: RunId) -> RunEvent {
        RunEvent::Stopped {
            run,
            not_done: None,
        }
    }

    fn step(run: RunId) -> RunEvent {
        RunEvent::StepStarted {
            run,
            step: StepId::new(1),
            action: Action::Move {
                to: Point { x_pt: 1, y_pt: 2 },
            },
            around: Around::none(),
        }
    }

    fn finished(run: RunId) -> Result<RunEvent> {
        let what = ShortText::try_from("the words on the screen".to_owned())?;
        Ok(RunEvent::Finished {
            run,
            summary: "the summary".to_owned(),
            check: Check::Seen { what },
        })
    }

    #[test]
    fn a_spoken_sentence_gives_one_line_with_each_time_and_no_words() -> Result<()> {
        let (start, run) = (Instant::now(), run(1));
        let mut timings = Timings::new();
        timings.press(1000, start);
        timings.hear(&started(run), start);
        let record = timings.session();
        timings.drawn(Some(1000), ms(start, 40));
        timings.release(ms(start, 900));
        let said = RunEvent::Transcript {
            run,
            text: "the person's words".to_owned(),
            stage: TranscriptStage::Final,
        };
        assert_eq!(timings.hear(&said, ms(start, 1150)), None);
        timings.planned(record, ms(start, 1100));
        timings.cost(
            record,
            Dollars::from_micros(400),
            !ESTIMATED,
            ms(start, 1100),
        );
        timings.planned(record, ms(start, 2100));
        timings.cost(
            record,
            Dollars::from_micros(20),
            !ESTIMATED,
            ms(start, 2100),
        );
        assert_eq!(timings.hear(&step(run), ms(start, 1180)), None);
        assert_eq!(timings.hear(&step(run), ms(start, 1300)), None);
        timings.sound(record, 250);
        timings.sound(record, 250);
        timings.said(record, "plan");
        timings.said(record, "ask");
        let line = timings.hear(&finished(run)?, ms(start, 1600));
        assert_eq!(
            line.as_deref(),
            Some(
                "sentence steps=move,move island_ms=40 held_ms=900 final_ms=250 act_ms=30 proof_ms=420 end=finished why=seen via=dictation plan_ms=200 sound_ms=500 said=plan,ask cost=$0.000420 rounds=2 bad=- lists=- words_act_ms=- held_steps=0 waits=- phrases=0 quiet_ms=- quiet_below=-"
            )
        );
        let line = line.unwrap_or_default();
        assert!(
            !line.contains("person's") && !line.contains("summary"),
            "{line}"
        );
        Ok(())
    }

    #[test]
    fn a_step_that_went_badly_and_each_list_shown_are_counted_by_kind() {
        let (start, run) = (Instant::now(), run(1));
        let mut timings = Timings::new();
        timings.hear(&started(run), start);
        let record = timings.session();
        timings.shown(record, 12, true);
        timings.shown(record, 40, false);
        let retried = RunEvent::StepRetried {
            run,
            step: StepId::new(1),
            reason: RetryReason::Gone,
        };
        timings.hear(&retried, ms(start, 10));
        let line = timings
            .hear(&stopped(run), ms(start, 20))
            .unwrap_or_default();
        assert!(line.contains(" bad=gone lists=12,40+ "), "{line}");
    }

    #[test]
    fn a_run_stopped_by_a_new_press_is_written_with_its_own_numbers() {
        let start = Instant::now();
        let (first, second) = (run(1), run(2));
        let mut timings = Timings::new();
        timings.voice(true);
        timings.press(1000, start);
        timings.hear(&started(first), start);
        let one = timings.session();
        timings.release(ms(start, 800));
        timings.sound(one, 800);
        timings.said(one, "plan");
        timings.press(2000, ms(start, 1000));
        timings.hear(&started(second), ms(start, 1020));
        let two = timings.session();
        timings.sound(two, 300);
        // The first run may still be stopping when the key comes up again.
        timings.release(ms(start, 1300));
        let old = timings.hear(&stopped(first), ms(start, 1310));
        let new = timings.hear(&stopped(second), ms(start, 1400));
        assert_eq!(
            old.as_deref(),
            Some(
                "sentence steps=- island_ms=- held_ms=800 final_ms=- act_ms=- proof_ms=- end=stopped why=- via=voice plan_ms=- sound_ms=800 said=plan cost=$0.000000 rounds=0 bad=- lists=- words_act_ms=- held_steps=0 waits=- phrases=0 quiet_ms=- quiet_below=-"
            )
        );
        assert_eq!(
            new.as_deref(),
            Some(
                "sentence steps=- island_ms=- held_ms=300 final_ms=- act_ms=- proof_ms=- end=stopped why=- via=voice plan_ms=- sound_ms=300 said=- cost=$0.000000 rounds=0 bad=- lists=- words_act_ms=- held_steps=0 waits=- phrases=0 quiet_ms=- quiet_below=-"
            )
        );
    }

    #[test]
    fn a_draw_for_an_earlier_press_is_not_timed_and_a_typed_run_says_so() {
        let (start, run) = (Instant::now(), run(1));
        let mut timings = Timings::new();
        timings.press(1000, start);
        timings.hear(&started(run), start);
        timings.drawn(Some(900), ms(start, 5));
        timings.drawn(None, ms(start, 6));
        let line = timings.hear(&stopped(run), ms(start, 50));
        assert!(
            line.as_deref().is_some_and(
                |line| line.contains(" island_ms=- ") && line.contains(" via=dictation ")
            ),
            "{line:?}"
        );
        timings.hear(&started(self::run(2)), ms(start, 60));
        let typed = timings.hear(&stopped(self::run(2)), ms(start, 70));
        assert!(typed.is_some_and(|line| line.contains(" via=typed ")));
    }

    #[test]
    fn a_failed_run_names_its_failure_kind_and_a_step_of_unknown_result() {
        let (start, run) = (Instant::now(), run(1));
        let mut timings = Timings::new();
        timings.hear(&started(run), start);
        let unknown = RunEvent::ResultUnknown {
            run,
            step: StepId::new(1),
            action: Action::Move {
                to: Point { x_pt: 1, y_pt: 2 },
            },
        };
        timings.hear(&unknown, ms(start, 10));
        let failed = RunEvent::Failed {
            run,
            failure: Failure::Offline {},
        };
        let line = timings.hear(&failed, ms(start, 50)).unwrap_or_default();
        assert!(
            line.contains(" why=offline ") && line.contains(" bad=unknown "),
            "{line}"
        );
    }

    #[test]
    fn a_step_not_done_names_why_without_its_words() -> Result<()> {
        let (start, run) = (Instant::now(), run(1));
        let mut timings = Timings::new();
        timings.hear(&started(run), start);
        let why = ShortText::try_from("the words of the ending".to_owned())?;
        let finished = RunEvent::Finished {
            run,
            summary: "the summary".to_owned(),
            check: Check::NotDone {
                why,
                reason: NotDoneReason::PartlyTyped,
            },
        };
        let line = timings.hear(&finished, ms(start, 50)).unwrap_or_default();
        assert!(line.contains(" why=not_done.partly_typed "), "{line}");
        assert!(!line.contains("ending"), "{line}");
        Ok(())
    }

    #[test]
    fn a_cost_counted_by_estimate_is_marked() {
        let (start, run) = (Instant::now(), run(1));
        let mut timings = Timings::new();
        timings.hear(&started(run), start);
        let record = timings.session();
        timings.cost(record, Dollars::from_micros(30), !ESTIMATED, ms(start, 100));
        timings.cost(record, Dollars::from_micros(20), ESTIMATED, ms(start, 200));
        let line = timings.hear(&stopped(run), ms(start, 300));
        assert!(
            line.as_deref()
                .is_some_and(|line| line.contains(" cost=~$0.000050 ")),
            "{line:?}"
        );
    }

    #[test]
    fn a_cost_after_its_line_is_written_at_the_next_press_even_once_another_run_started() {
        let start = Instant::now();
        let mut timings = Timings::new();
        timings.hear(&started(run(1)), start);
        let old = timings.session();
        assert!(timings.hear(&stopped(run(1)), ms(start, 500)).is_some());
        timings.hear(&started(run(2)), ms(start, 600));
        timings.cost(old, Dollars::from_micros(40), !ESTIMATED, ms(start, 700));
        timings.cost(old, Dollars::from_micros(10), ESTIMATED, ms(start, 800));
        let line = timings.hear(&stopped(run(2)), ms(start, 900));
        assert!(
            line.as_deref()
                .is_some_and(|line| line.contains(" cost=$0.000000 ")),
            "{line:?}"
        );
        assert_eq!(
            timings.press(5000, ms(start, 4000)).as_deref(),
            Some("sentence_cost late_ms=300 cost=~$0.000050")
        );
        assert_eq!(timings.press(6000, ms(start, 5000)), None);
    }

    #[test]
    fn a_step_started_while_the_key_is_held_is_counted_and_timed_from_the_first_words() {
        let (start, run) = (Instant::now(), run(1));
        let mut timings = Timings::new();
        timings.press(1000, start);
        timings.hear(&started(run), start);
        let partial = RunEvent::Transcript {
            run,
            text: "the person's words".to_owned(),
            stage: TranscriptStage::Partial,
        };
        timings.hear(&partial, ms(start, 300));
        timings.hear(&partial, ms(start, 400));
        timings.hear(&step(run), ms(start, 700));
        timings.release(ms(start, 900));
        timings.hear(&step(run), ms(start, 1000));
        let line = timings
            .hear(&stopped(run), ms(start, 1100))
            .unwrap_or_default();
        assert!(line.contains(" words_act_ms=400 held_steps=1 "), "{line}");
    }

    #[test]
    fn a_pause_the_run_waited_on_is_named_with_no_reason() {
        let (start, run) = (Instant::now(), run(1));
        let mut timings = Timings::new();
        timings.press(1000, start);
        timings.hear(&started(run), start);
        let paused = RunEvent::Paused {
            run,
            reason: dove_contract::run::PauseReason::PersonTookOver {},
        };
        timings.hear(&paused, ms(start, 300));
        let line = timings
            .hear(&stopped(run), ms(start, 1100))
            .unwrap_or_default();
        assert!(line.contains(" waits=pause "), "{line}");
    }

    #[test]
    fn a_list_shown_is_counted_by_kind_with_no_words() -> Result<()> {
        let around = Around::try_from(vec![ShortText::try_from("File".to_owned())?])?;
        let shown = |number, role, label: &str| Shown {
            number,
            role,
            label: Some(Text::new(label.to_owned())),
            around: around.clone(),
            place: None,
        };
        let elements = [
            shown(1, Role::TextField, "Message"),
            shown(2, Role::Row, "Chat"),
            shown(3, Role::MenuItem, "New"),
        ];
        let cut = Cut {
            window: 4,
            menus: 70,
        };
        assert_eq!(
            tally(&elements, false, cut),
            "list lines=3 menu_items=1 fields=1 label_chars=26 whole=no window_cut=4 menu_cut=70"
        );
        Ok(())
    }

    #[test]
    fn a_hold_says_its_phrase_ends_and_what_the_engines_pause_detector_heard() {
        let (start, run) = (Instant::now(), run(1));
        let mut timings = Timings::new();
        timings.press(1000, start);
        timings.hear(&started(run), start);
        let record = timings.session();
        timings.paused(record);
        timings.hushed(
            record,
            Hush {
                quiet: Duration::from_millis(600),
                below: 800,
            },
        );
        let line = timings
            .hear(&stopped(run), ms(start, 2000))
            .unwrap_or_default();
        assert!(
            line.ends_with(" phrases=1 quiet_ms=600 quiet_below=800"),
            "{line}"
        );
    }

    /// One `plan` answer, given before or after the key is let go.
    fn said_once_heard(before_release: bool) -> Option<String> {
        let (start, run) = (Instant::now(), run(1));
        let mut timings = Timings::new();
        timings.press(1000, start);
        timings.hear(&started(run), start);
        let record = timings.session();
        if before_release {
            timings.said(record, "plan");
        }
        timings.release(ms(start, 900));
        if !before_release {
            timings.said(record, "plan");
        }
        timings.hear(&stopped(run), ms(start, 950))
    }

    #[test]
    fn an_answer_before_the_key_is_let_go_is_marked_early() {
        let line = said_once_heard(BEFORE);
        assert!(
            line.as_deref()
                .is_some_and(|line| line.contains(" said=early_plan ")),
            "{line:?}"
        );
    }

    #[test]
    fn an_answer_after_the_key_is_let_go_is_not_marked() {
        let line = said_once_heard(!BEFORE);
        assert!(
            line.as_deref()
                .is_some_and(|line| line.contains(" said=plan ")),
            "{line:?}"
        );
    }
}
