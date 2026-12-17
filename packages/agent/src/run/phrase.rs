use std::collections::VecDeque;

use dove_contract::run::RunEvent;

use crate::ports::{SoundFormat, Turn};
use crate::run::engine::{Cx, Run, Speech};
use crate::run::line::Exchange;
use crate::run::loudness::level;
use crate::run::think::Phrase;

/// Kept sound between phrases is quiet for the room as it was heard, so a short lead-in is enough; it stays far
/// below what a model's session may hold while it connects again.
const KEPT_S: usize = 2;

/// The quiet after a phrase ended, sent when the next words start; its oldest pieces go first.
#[derive(Default)]
pub(crate) struct Kept {
    pieces: VecDeque<Vec<u8>>,
    size: usize,
    /// In bytes: the format is mono 16-bit samples by its contract. Nothing is kept until it is known.
    limit: usize,
}

impl Kept {
    pub(crate) fn hear(&mut self, format: SoundFormat) {
        let rate = usize::try_from(format.rate_hz).unwrap_or(usize::MAX);
        self.limit = rate.saturating_mul(2 * KEPT_S);
    }

    fn keep(&mut self, piece: Vec<u8>) {
        self.size = self.size.saturating_add(piece.len());
        self.pieces.push_back(piece);
        while self.size > self.limit {
            let Some(oldest) = self.pieces.pop_front() else {
                break;
            };
            self.size = self.size.saturating_sub(oldest.len());
        }
    }

    /// The loudest piece kept, so words kept below a bar since lowered are not lost.
    pub(crate) fn loudest(&self) -> u32 {
        self.pieces
            .iter()
            .map(|piece| level(piece))
            .max()
            .unwrap_or(0)
    }

    pub(crate) fn take(&mut self) -> VecDeque<Vec<u8>> {
        self.size = 0;
        std::mem::take(&mut self.pieces)
    }
}

impl Run {
    /// Each piece of the person's sound. While the key is held, a short quiet after words ends a
    /// phrase, so the model can act on it while the person goes on; no words are dropped.
    pub(crate) fn sound(&mut self, bytes: Vec<u8>, cx: &mut Cx<'_>) {
        if !std::mem::replace(&mut self.sounded, true) {
            cx.emit(RunEvent::Listening { run: self.id });
        }
        let level = level(&bytes);
        if self.phrase == Some(Phrase::Between) && self.trail.opens(level) {
            self.trail.fresh();
            self.reopen(cx);
        }
        self.trail.heard(level, cx.now.at);
        match self.phrase {
            Some(Phrase::Open | Phrase::Ending) => self.tell(Turn::Sound(bytes), cx),
            Some(Phrase::Between) => self.kept.keep(bytes),
            Some(Phrase::Listing | Phrase::Heard) | None => {}
        }
        if self.phrase == Some(Phrase::Open) && self.holding() && self.trail.paused(cx.now.at) {
            self.seal(Exchange::Phrase, cx);
        }
    }

    /// A new phrase, or a late one after key up: the sound kept since the last one goes out first.
    pub(crate) fn reopen(&mut self, cx: &mut Cx<'_>) {
        self.phrase = Some(if self.speech == Speech::Open {
            Phrase::Open
        } else {
            Phrase::Ending
        });
        for piece in self.kept.take() {
            self.tell(Turn::Sound(piece), cx);
        }
    }
}
