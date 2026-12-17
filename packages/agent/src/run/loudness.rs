//! How loud a piece of sound is, and whether it is quiet for the sentence it belongs to.

/// Below this a piece is quiet however soft the sentence and however still the room.
const FLOOR: u32 = 100;
/// A piece this many times softer than the sentence's loudest is quiet.
const SOFTER: u32 = 8;
/// A run of this many pieces in a row is how the room is heard: one near-silent piece, from a
/// buffer partly empty or a gain still settling, is not the room, while a gap in speech is longer.
const RUN: usize = 5;
/// A room's own sound stays within this many times itself over a run; speech starting or stopping
/// in a run does not, so such a run is not the room.
const STEADY: u32 = 2;
/// Sound this many times the room's opens a phrase: low, as a phrase not opened loses its words,
/// and a room seldom swells to twice its own loudest in a quiet run.
const OPENS: u32 = 2;
/// Words stand this many times above the room; a phrase ends only on a quiet below it, so a soft
/// voice between the two bars keeps its phrase open rather than ending it.
const SPEAKS: u32 = 4;

/// The root mean square of mono, signed 16-bit little-endian samples; 0 for no samples.
pub fn level(piece: &[u8]) -> u32 {
    let (sum, count) = piece
        .as_chunks::<2>()
        .0
        .iter()
        .map(|pair| i64::from(i16::from_le_bytes(*pair)).unsigned_abs())
        .fold((0_u64, 0_u64), |(sum, count), sample| {
            (sum.saturating_add(sample * sample), count + 1)
        });
    sum.checked_div(count)
        .map_or(0, |mean| u32::try_from(mean.isqrt()).unwrap_or(u32::MAX))
}

/// The room's own sound: the quietest steady run of pieces in the hold, as speech always has gaps.
/// A run counts at its loudest. Exact silence is no signal, a microphone starting or muted, never the room.
#[derive(Debug, Default)]
pub(crate) struct Room {
    recent: [u32; RUN],
    heard: usize,
    quietest: Option<u32>,
}

impl Room {
    pub(crate) fn hear(&mut self, level: u32) {
        if level == 0 {
            return;
        }
        self.recent.rotate_left(1);
        if let Some(last) = self.recent.last_mut() {
            *last = level;
        }
        self.heard = self.heard.saturating_add(1);
        let low = self.recent.iter().copied().min().unwrap_or(level);
        let high = self.recent.iter().copied().max().unwrap_or(level);
        if self.heard >= RUN && high <= low.saturating_mul(STEADY) {
            self.quietest = Some(self.quietest.map_or(high, |quietest| quietest.min(high)));
        }
    }

    /// Loud enough to open a phrase.
    pub(crate) fn opens(&self, level: u32) -> bool {
        level >= self.bar(OPENS)
    }

    /// Below the bar for words.
    pub(crate) fn quiet(&self, level: u32) -> bool {
        level < self.below()
    }

    pub(crate) fn below(&self) -> u32 {
        self.bar(SPEAKS)
    }

    /// The floor, or this many times the room when the room is louder.
    fn bar(&self, times: u32) -> u32 {
        self.quietest
            .map_or(FLOOR, |quietest| quietest.saturating_mul(times).max(FLOOR))
    }
}

/// Quiet against the loudest piece of the same sentence, so a soft voice and a loud one end alike.
pub const fn is_quiet(level: u32, loudest: u32) -> bool {
    level < FLOOR || level.saturating_mul(SOFTER) < loudest
}
