use std::collections::{HashSet, VecDeque};
use std::fmt;
use std::future::{Future, pending, poll_fn};
use std::pin::pin;
use std::sync::Arc;
use std::task::Poll;
use std::time::{Duration, Instant};

use dove_contract::app::Permission;
use dove_contract::live::Observation;
use dove_contract::run::{Failure, Instruction, RunEvent, TranscriptStage};
use dove_contract::value::RunId;
use dove_runtime::ear::{
    Capture, Captured, Ear, Edge, Gate, Heard, Listening, Microphone, MicrophoneFault, Phrase,
    Sound, Vocabulary, Why,
};
use tokio::sync::watch;

use crate::engine::Launch;

/// Sound kept while none goes to the ear, so the start of words said at the press is not lost.
const RING: Duration = Duration::from_millis(300);

/// How the person is heard; the composition root picks each part.
pub struct Speech {
    pub ear: Box<dyn Ear>,
    pub microphone: Box<dyn Microphone>,
    /// The most names the ear takes in its vocabulary.
    pub vocabulary_limit: usize,
    pub settings: Listen,
}

impl fmt::Debug for Speech {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("Speech")
            .field("vocabulary_limit", &self.vocabulary_limit)
            .field("settings", &self.settings)
            .finish_non_exhaustive()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Listen {
    /// Words said with no key held are heard too; holding the key always works.
    pub always: bool,
    /// After speech ends, how long its final words are awaited before it ends with what came.
    pub final_wait: Duration,
}

impl Default for Listen {
    fn default() -> Self {
        Self {
            always: true,
            final_wait: Duration::from_secs(5),
        }
    }
}

/// What hearing asks of the bridge, in order.
#[derive(Debug)]
pub enum Heeded {
    Show(RunEvent),
    /// Final words, asked as a request shown by `run` since speech began at `at`.
    Ask {
        words: Instruction,
        at: Instant,
        run: RunId,
    },
    /// The microphone stopped for this.
    Deaf(MicrophoneFault),
}

/// Something hearing waits on happened.
#[derive(Debug)]
pub enum Woke {
    Captured(Option<Captured>),
    Heard(Option<Heard>),
    Due,
}

/// Turns the person's sound into requests: each utterance is shown as a run from the moment it starts,
/// and its final words are asked once it ends.
#[derive(Debug)]
pub struct Hearing {
    runs: Runs,
    ears: Option<Ears>,
}

/// Gives each utterance its own run.
#[derive(Debug)]
struct Runs {
    launch: Launch,
    given: u64,
}

impl Runs {
    fn fresh(&mut self) -> RunId {
        self.given = self.given.saturating_add(1);
        self.launch.utterance(self.given)
    }
}

struct Ears {
    ear: Box<dyn Ear>,
    microphone: Box<dyn Microphone>,
    limit: usize,
    settings: Listen,
    screen: watch::Receiver<Arc<Observation>>,
    capture: Option<Capture>,
    session: Option<Listening>,
    /// The session was asked to make its words final and end, for a key let go.
    stopping: bool,
    gate: Gate,
    ring: VecDeque<Sound>,
    utterance: Option<Utterance>,
    heard_before: bool,
}

impl fmt::Debug for Ears {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("Ears")
            .field("settings", &self.settings)
            .field("capturing", &self.capture.is_some())
            .field("listening", &self.session.is_some())
            .field("stopping", &self.stopping)
            .field("utterance", &self.utterance)
            .finish_non_exhaustive()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Hold {
    /// Heard with no key held: it ends when speech does.
    Free,
    Held,
    /// The key was let go: it ends when the ear has made its words final.
    LetGo,
}

struct Utterance {
    run: RunId,
    at: Instant,
    hold: Hold,
    words: String,
    speaking: bool,
    due: Option<Instant>,
}

/// The words are the person's, so only their size is shown.
impl fmt::Debug for Utterance {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("Utterance")
            .field("run", &self.run)
            .field("hold", &self.hold)
            .field("words", &self.words.len())
            .field("speaking", &self.speaking)
            .finish_non_exhaustive()
    }
}

impl Hearing {
    /// With no `speech`, nothing is heard and each press is told speech is unavailable. Otherwise the
    /// microphone opens at once and stays open, so no word is lost to its start.
    pub fn new(
        launch: Launch,
        speech: Option<Speech>,
        screen: watch::Receiver<Arc<Observation>>,
    ) -> Self {
        let ears = speech.map(|speech| Ears {
            capture: Some(speech.microphone.capture()),
            ear: speech.ear,
            microphone: speech.microphone,
            limit: speech.vocabulary_limit,
            settings: speech.settings,
            screen,
            session: None,
            stopping: false,
            gate: Gate::new(),
            ring: VecDeque::new(),
            utterance: None,
            heard_before: false,
        });
        Self {
            runs: Runs { launch, given: 0 },
            ears,
        }
    }

    /// Waits for the next thing to hear; with no ear, forever.
    pub async fn next(&mut self) -> Woke {
        let Some(ears) = self.ears.as_mut() else {
            return pending().await;
        };
        let due = ears.utterance.as_ref().and_then(|utterance| utterance.due);
        let Ears {
            capture, session, ..
        } = ears;
        let mut captured = pin!(async {
            match capture.as_mut() {
                Some(capture) => capture.next().await,
                None => pending().await,
            }
        });
        let mut heard = pin!(async {
            match session.as_mut() {
                Some(session) => session.heard().await,
                None => pending().await,
            }
        });
        let mut due = pin!(async {
            match due {
                Some(due) => tokio::time::sleep_until(due.into()).await,
                None => pending().await,
            }
        });
        poll_fn(|context| {
            if let Poll::Ready(captured) = captured.as_mut().poll(context) {
                return Poll::Ready(Woke::Captured(captured));
            }
            if let Poll::Ready(heard) = heard.as_mut().poll(context) {
                return Poll::Ready(Woke::Heard(heard));
            }
            due.as_mut().poll(context).map(|()| Woke::Due)
        })
        .await
    }

    pub fn woke(&mut self, woke: Woke, now: Instant, out: &mut Vec<Heeded>) {
        let Some(ears) = self.ears.as_mut() else {
            return;
        };
        match woke {
            Woke::Captured(Some(Captured::Sound(sound))) => {
                ears.sound(sound, &mut self.runs, now, out);
            }
            Woke::Captured(Some(Captured::Failed(fault))) => ears.deaf(fault, out),
            Woke::Captured(None) => ears.deaf(MicrophoneFault::Unavailable, out),
            Woke::Heard(Some(heard)) => ears.heard(heard, &mut self.runs, out),
            Woke::Heard(None) => ears.forget(),
            Woke::Due => ears.due(now, out),
        }
    }

    /// The key is pressed: what is said from now is one request, until the key is let go.
    pub fn speak(&mut self, at: Instant, out: &mut Vec<Heeded>) {
        let run = self.runs.fresh();
        let Some(ears) = self.ears.as_mut() else {
            out.push(Heeded::Show(RunEvent::Started { run }));
            let failure = Failure::SpeechUnavailable {};
            out.push(Heeded::Show(RunEvent::Failed { run, failure }));
            return;
        };
        ears.press(run, at, out);
    }

    /// The key is let go: `keep` asks with the words said, otherwise they are thrown away.
    pub fn end_speech(&mut self, keep: bool, at: Instant, out: &mut Vec<Heeded>) {
        if let Some(ears) = self.ears.as_mut() {
            ears.let_go(keep, at, out);
        }
    }

    /// Stops the utterance `run` shows, if it is not a request yet; false when it is not one.
    pub fn stop(&mut self, run: RunId, out: &mut Vec<Heeded>) -> bool {
        let Some(ears) = self.ears.as_mut() else {
            return false;
        };
        if ears
            .utterance
            .as_ref()
            .is_none_or(|utterance| utterance.run != run)
        {
            return false;
        }
        ears.utterance = None;
        ears.forget();
        out.push(Heeded::Show(RunEvent::Stopped {
            run,
            not_done: None,
        }));
        true
    }
}

impl Ears {
    fn sound(&mut self, sound: Sound, runs: &mut Runs, now: Instant, out: &mut Vec<Heeded>) {
        for edge in self.gate.hear(&sound) {
            match edge {
                Edge::Started(at) => self.started(at, runs, out),
                Edge::Ended(_) => self.ended(now),
            }
        }
        if self.feeding() {
            self.feed(sound);
        } else {
            self.keep(sound);
        }
    }

    fn started(&mut self, at: Instant, runs: &mut Runs, out: &mut Vec<Heeded>) {
        if let Some(utterance) = self.utterance.as_mut() {
            utterance.speaking = true;
            if utterance.hold == Hold::Free {
                utterance.due = None;
            }
            return;
        }
        if !self.settings.always || self.stopping {
            return;
        }
        self.begin(runs.fresh(), at, Hold::Free, out);
    }

    fn ended(&mut self, now: Instant) {
        if let Some(utterance) = self.utterance.as_mut() {
            utterance.speaking = false;
            if utterance.hold == Hold::Free {
                utterance.due = Some(now + self.settings.final_wait);
            }
        }
    }

    fn begin(&mut self, run: RunId, at: Instant, hold: Hold, out: &mut Vec<Heeded>) {
        self.utterance = Some(Utterance {
            run,
            at,
            hold,
            words: String::new(),
            speaking: self.gate.speaking(),
            due: None,
        });
        out.push(Heeded::Show(RunEvent::Started { run }));
        out.push(Heeded::Show(RunEvent::Listening { run }));
        let vocabulary = self.vocabulary();
        if let Some(session) = self.session.as_ref() {
            // A session that ended is heard as ended, and the next one reads the screen itself.
            match session.vocabulary(vocabulary) {
                Ok(()) | Err(_) => {}
            }
        }
    }

    fn press(&mut self, run: RunId, at: Instant, out: &mut Vec<Heeded>) {
        if self.capture.is_none() {
            self.capture = Some(self.microphone.capture());
        }
        match self.utterance.as_mut() {
            Some(utterance) if utterance.hold == Hold::Free => {
                utterance.hold = Hold::Held;
                utterance.due = None;
                return;
            }
            Some(_) => {
                self.finish(out);
                self.forget();
            }
            None if self.stopping => self.forget(),
            None => {}
        }
        self.begin(run, at, Hold::Held, out);
        self.flush();
    }

    fn let_go(&mut self, keep: bool, at: Instant, out: &mut Vec<Heeded>) {
        let Some(utterance) = self.utterance.as_mut() else {
            return;
        };
        if utterance.hold != Hold::Held {
            return;
        }
        if !keep {
            let run = utterance.run;
            self.utterance = None;
            self.forget();
            out.push(Heeded::Show(RunEvent::Stopped {
                run,
                not_done: None,
            }));
            return;
        }
        utterance.hold = Hold::LetGo;
        utterance.due = Some(at + self.settings.final_wait);
        let stopped = self.session.as_ref().map(Listening::stop);
        match stopped {
            Some(Ok(())) => self.stopping = true,
            Some(Err(_)) | None => {
                self.session = None;
                self.finish(out);
            }
        }
    }

    fn heard(&mut self, heard: Heard, runs: &mut Runs, out: &mut Vec<Heeded>) {
        match heard {
            Heard::Interim(phrase) => self.interim(&phrase, out),
            Heard::Final(phrase) => self.final_words(&phrase, runs, out),
            Heard::Ended(Why::Stopped) => {
                self.session = None;
                self.stopping = false;
                self.finish(out);
            }
            Heard::Ended(Why::Failed(_)) => {
                self.session = None;
                self.stopping = false;
                if let Some(utterance) = self.utterance.as_ref()
                    && utterance.words.trim().is_empty()
                {
                    let run = utterance.run;
                    self.utterance = None;
                    let failure = Failure::SpeechUnavailable {};
                    out.push(Heeded::Show(RunEvent::Failed { run, failure }));
                } else {
                    self.finish(out);
                }
            }
        }
    }

    fn interim(&mut self, phrase: &Phrase, out: &mut Vec<Heeded>) {
        let Some(utterance) = self.utterance.as_ref() else {
            return;
        };
        if phrase.text().trim().is_empty() {
            return;
        }
        self.heard_before = true;
        // A guess covers the words made final since its utterance began at the ear.
        let text = if phrase.text().starts_with(utterance.words.as_str()) {
            phrase.text().to_owned()
        } else {
            joined(&utterance.words, phrase.text())
        };
        out.push(partial(utterance.run, text));
    }

    fn final_words(&mut self, phrase: &Phrase, runs: &mut Runs, out: &mut Vec<Heeded>) {
        if phrase.text().trim().is_empty() {
            return;
        }
        self.heard_before = true;
        if self.utterance.is_none() {
            if !self.settings.always {
                return;
            }
            // Words that came after their utterance was given up on are still asked.
            let at = phrase.spoken().unwrap_or_else(Instant::now);
            self.begin(runs.fresh(), at, Hold::Free, out);
        }
        let Some(utterance) = self.utterance.as_mut() else {
            return;
        };
        utterance.words = joined(&utterance.words, phrase.text());
        if utterance.hold == Hold::Free && !utterance.speaking {
            self.finish(out);
        } else {
            out.push(partial(utterance.run, utterance.words.clone()));
        }
    }

    fn due(&mut self, now: Instant, out: &mut Vec<Heeded>) {
        let Some(utterance) = self.utterance.as_ref() else {
            return;
        };
        if utterance.due.is_none_or(|due| now < due) {
            return;
        }
        if utterance.hold == Hold::LetGo {
            self.forget();
        }
        self.finish(out);
    }

    fn deaf(&mut self, fault: MicrophoneFault, out: &mut Vec<Heeded>) {
        self.capture = None;
        out.push(Heeded::Deaf(fault));
        let Some(utterance) = self.utterance.as_ref() else {
            return;
        };
        if utterance.hold == Hold::Free || !utterance.words.trim().is_empty() {
            return self.finish(out);
        }
        let run = utterance.run;
        self.utterance = None;
        self.forget();
        let failure = match fault {
            MicrophoneFault::NotAllowed | MicrophoneFault::Silent => Failure::PermissionMissing {
                permission: Permission::Microphone,
            },
            MicrophoneFault::NoDevice | MicrophoneFault::Unavailable => {
                Failure::SpeechUnavailable {}
            }
        };
        out.push(Heeded::Show(RunEvent::Failed { run, failure }));
    }

    /// Ends the utterance: its words are asked; with none, a held one says nothing was heard and
    /// one heard with no key held ends quietly.
    fn finish(&mut self, out: &mut Vec<Heeded>) {
        let Some(utterance) = self.utterance.take() else {
            return;
        };
        let run = utterance.run;
        let words = utterance.words.trim();
        if words.is_empty() {
            out.push(Heeded::Show(match utterance.hold {
                Hold::Free => RunEvent::Stopped {
                    run,
                    not_done: None,
                },
                Hold::Held | Hold::LetGo => RunEvent::Failed {
                    run,
                    failure: Failure::NothingHeard {
                        heard_words_before: self.heard_before,
                    },
                },
            }));
            return;
        }
        match Instruction::try_from(words.to_owned()) {
            Ok(words) => out.push(Heeded::Ask {
                words,
                at: utterance.at,
                run,
            }),
            Err(_) => out.push(Heeded::Show(RunEvent::Failed {
                run,
                failure: Failure::SpeechNotUnderstood { heard: None },
            })),
        }
    }

    /// Whatever the session still hears belongs to no utterance: it is let go, and sound is kept
    /// until the next one opens.
    fn forget(&mut self) {
        self.session = None;
        self.stopping = false;
    }

    fn feeding(&self) -> bool {
        if self.stopping {
            return false;
        }
        self.settings.always
            || self
                .utterance
                .as_ref()
                .is_some_and(|utterance| utterance.hold == Hold::Held)
    }

    fn feed(&mut self, sound: Sound) {
        self.flush();
        if let Some(session) = self.session.as_ref() {
            // A session that ended is heard as ended; this piece goes with it.
            match session.hear(sound) {
                Ok(()) | Err(_) => {}
            }
        }
    }

    /// Opens a session if none is open, and gives it the sound kept, oldest first.
    fn flush(&mut self) {
        let session = match self.session.take() {
            Some(session) => session,
            None => self.ear.listen(self.vocabulary()),
        };
        for sound in self.ring.drain(..) {
            match session.hear(sound) {
                Ok(()) | Err(_) => {}
            }
        }
        self.session = Some(session);
    }

    fn keep(&mut self, sound: Sound) {
        self.ring.push_back(sound);
        let mut kept: Duration = self.ring.iter().map(Sound::duration).sum();
        while kept > RING
            && let Some(oldest) = self.ring.pop_front()
        {
            kept = kept.saturating_sub(oldest.duration());
        }
    }

    /// The names on the screen, likeliest first: each window's app and title, frontmost first, then
    /// the labels in the focused window, the focused one first.
    fn vocabulary(&self) -> Vocabulary {
        let screen = Arc::clone(&*self.screen.borrow());
        let windows = screen.windows.iter().flat_map(|window| {
            [
                Some(window.app.name.as_str()),
                window.title.as_ref().map(|title| title.as_str()),
            ]
        });
        let focused = screen.elements.iter().filter(|element| element.focused);
        let others = screen.elements.iter().filter(|element| !element.focused);
        let labels = focused
            .chain(others)
            .map(|element| element.label.as_ref().map(|label| label.as_str()));
        let mut seen = HashSet::new();
        windows
            .chain(labels)
            .flatten()
            .map(str::trim)
            .filter(|term| !term.is_empty() && seen.insert(term.to_lowercase()))
            .take(self.limit)
            .collect()
    }
}

/// One space between pieces that do not bring their own, as the ear joins them.
fn joined(before: &str, more: &str) -> String {
    let mut all = String::with_capacity(before.len() + more.len() + 1);
    all.push_str(before);
    if !all.is_empty()
        && !all.ends_with(char::is_whitespace)
        && !more.starts_with(char::is_whitespace)
    {
        all.push(' ');
    }
    all.push_str(more);
    all
}

fn partial(run: RunId, text: String) -> Heeded {
    Heeded::Show(RunEvent::Transcript {
        run,
        text,
        stage: TranscriptStage::Partial,
    })
}
