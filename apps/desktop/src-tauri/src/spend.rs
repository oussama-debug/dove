//! What the model has cost so far, kept in one small file as a whole number of millionths of a dollar,
//! so the total is known across restarts. Nothing is ever refused for it.

use std::fs;
use std::io;
use std::num::ParseIntError;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

use dove_agent::ports::{
    Abilities, Busy, CallId, Dollars, Model, ModelError, Outcome, Said, Screen, Session, Turn, Why,
};

/// What was spent before the file existed: the checks already run by hand.
pub const FIRST: Dollars = Dollars::from_micros(20_000);

/// Why the file's sum is not known.
#[derive(Debug, thiserror::Error)]
pub enum SpentError {
    #[error("the spent sum could not be read")]
    Unread(#[source] io::Error),
    #[error("the spent sum is not a number")]
    Garbled(#[source] ParseIntError),
}

/// The sum the file holds; no file yet is `FIRST`.
pub fn spent(read: io::Result<String>) -> Result<Dollars, SpentError> {
    match read {
        Ok(text) => text
            .trim()
            .parse()
            .map(Dollars::from_micros)
            .map_err(SpentError::Garbled),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(FIRST),
        Err(e) => Err(SpentError::Unread(e)),
    }
}

/// The file's text for a sum.
pub fn written(spent: Dollars) -> String {
    spent.micros().to_string()
}

/// The model, with each cost it reports added to the file and to the sentence being timed.
pub struct Metered {
    model: Box<dyn Model>,
    file: Arc<Path>,
    /// `None` when the file holds a sum that could not be read, so it is never written over.
    spent: Arc<Mutex<Option<Dollars>>>,
}

impl std::fmt::Debug for Metered {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("Metered")
    }
}

impl Metered {
    /// Starts from the sum in `file`.
    pub fn new(model: Box<dyn Model>, file: PathBuf) -> Self {
        let before = spent(fs::read_to_string(&file))
            .inspect_err(|e| {
                let cause = std::error::Error::source(e).map(ToString::to_string);
                crate::log(&format!(
                    "{e} ({}); costs are not saved until the file is fixed",
                    cause.unwrap_or_default()
                ));
            })
            .ok();
        Self {
            model,
            file: Arc::from(file),
            spent: Arc::new(Mutex::new(before)),
        }
    }
}

impl Model for Metered {
    fn abilities(&self) -> Abilities {
        let abilities = self.model.abilities();
        crate::model_hears(abilities.sound.is_some());
        abilities
    }

    fn open(&self, hear: Box<dyn Fn(Said) + Send + Sync>) -> Result<Box<dyn Session>, ModelError> {
        let (file, spent) = (Arc::clone(&self.file), Arc::clone(&self.spent));
        // Everything this session hears or sends is timed with the run it opened for.
        let record = crate::session_record();
        let metered = move |said: Said| {
            let kind = match &said {
                Said::Used(cost) => {
                    used(&file, &spent, *cost, false, record);
                    None
                }
                Said::Estimated(cost) => {
                    used(&file, &spent, *cost, true, record);
                    Some("estimated")
                }
                Said::Plan { .. } => {
                    crate::planned(record);
                    Some("plan")
                }
                Said::Ask { .. } => Some("ask"),
                Said::Say(_) => Some("say"),
                Said::Done { .. } => Some("done"),
                Said::Ended => Some("ended"),
                Said::Replied => Some("replied"),
                Said::Answering => Some("answering"),
                Said::Failed(_) => Some("failed"),
                Said::Ready | Said::Heard(_) => None,
            };
            if let Some(kind) = kind {
                crate::model_said(record, kind);
            }
            hear(said);
        };
        let rate = self.model.abilities().sound.map(|sound| sound.rate_hz);
        let session = self.model.open(Box::new(metered))?;
        Ok(Box::new(Sounded {
            session,
            rate,
            record,
        }))
    }
}

/// The session, with how much of the person's sound it was sent written to the sentence being timed.
struct Sounded {
    session: Box<dyn Session>,
    rate: Option<u32>,
    record: crate::timings::Record,
}

impl Session for Sounded {
    fn send(&mut self, turn: Turn) -> Result<(), ModelError> {
        match (&turn, self.rate) {
            (Turn::Sound(bytes), Some(rate)) => {
                crate::sound_sent(self.record, sound_ms(bytes.len(), rate));
            }
            (Turn::Pause, _) => crate::phrase_ended(self.record),
            (Turn::SpeechEnds(hush), _) => crate::speech_ended(self.record, *hush),
            (
                Turn::Words {
                    elements,
                    whole,
                    cut,
                    ..
                }
                | Turn::Screen {
                    elements,
                    whole,
                    cut,
                    ..
                },
                _,
            ) => crate::model_shown(self.record, elements, *whole, *cut),
            (Turn::Sound(_), None) | (Turn::Picture(_) | Turn::SpeechStarts, _) => {}
        }
        self.session.send(turn)
    }

    fn settle(
        &mut self,
        call: CallId,
        outcome: Outcome,
        screen: Option<Screen>,
    ) -> Result<(), ModelError> {
        crate::tagged("settle", "kind", settled(&outcome));
        if let Some(screen) = &screen {
            crate::model_shown(self.record, &screen.elements, screen.whole, screen.cut);
        }
        self.session.settle(call, outcome, screen)
    }

    fn cancel(&mut self) {
        self.session.cancel();
    }
}

/// What became of a plan, as its kind: why it failed, or how it went.
pub const fn settled(outcome: &Outcome) -> &'static str {
    match outcome {
        Outcome::Done => "done",
        Outcome::Failed { why, .. } => match why {
            Why::NoSuchElement => "no_such_element",
            Why::NoSuchApp => "no_such_app",
            Why::Changed => "changed",
            Why::NotAllowed => "not_allowed",
            Why::NeverTouched => "never_touched",
            Why::Unanswered => "unanswered",
            Why::Unclear => "unclear",
            Why::Unlisted => "unlisted",
            Why::Mismatch => "mismatch",
            Why::Repeated => "repeated",
            Why::Busy(busy) => match busy {
                Busy::Starting => "busy_starting",
                Busy::Reading => "busy_reading",
                Busy::Acting => "busy_acting",
                Busy::Asking => "busy_asking",
                Busy::Paused => "held_paused",
                Busy::Closed => "busy_closed",
            },
        },
        Outcome::Typed { .. } => "typed",
        Outcome::Changed { .. } => "changed_unknown",
        Outcome::Unconfirmed { .. } => "unconfirmed",
        Outcome::Denied { .. } => "denied",
        Outcome::Stopped => "stopped",
    }
}

/// Milliseconds in this many bytes of mono 16-bit sound at `rate_hz`.
pub fn sound_ms(bytes: usize, rate_hz: u32) -> u64 {
    let bytes = u64::try_from(bytes).unwrap_or(u64::MAX);
    let per_second = u64::from(rate_hz).saturating_mul(2);
    bytes
        .saturating_mul(1000)
        .checked_div(per_second)
        .unwrap_or(0)
}

/// Adds a cost and writes the new sum at once, through a second file so a crash never leaves half a number.
/// The lock is held while writing, so an older sum never lands after a newer one.
fn used(
    file: &Path,
    spent: &Mutex<Option<Dollars>>,
    cost: Dollars,
    estimated: bool,
    record: crate::timings::Record,
) {
    crate::cost(record, cost, estimated);
    let mut spent = spent.lock().unwrap_or_else(PoisonError::into_inner);
    let Some(sum) = spent.map(|before| before.plus(cost)) else {
        return;
    };
    *spent = Some(sum);
    let next = file.with_extension("next");
    let saved = file
        .parent()
        .map_or(Ok(()), fs::create_dir_all)
        .and_then(|()| fs::write(&next, written(sum)))
        .and_then(|()| fs::rename(&next, file));
    if let Err(e) = saved {
        crate::log(&format!("the spent sum was not saved: {e}"));
    }
}
