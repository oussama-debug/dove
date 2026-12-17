use std::time::Instant;

use crate::ear::Sound;
use crate::ear::sound::lasting;

/// Samples in one frame the gate judges: 10 ms.
const FRAME: usize = 160;
const FRAME_SAMPLES: f64 = 160.0;
/// Loud frames in a row before speech counts as started, so a click is not speech.
const ATTACK: u32 = 3;
/// Quiet frames in a row before speech counts as ended, so the pauses between words are not ends.
const HANGOVER: u32 = 60;
/// Levels in decibels of full scale. Speech starts this far above the room and ends below
/// the lower mark, so a voice near one mark does not flicker.
const START_OVER_FLOOR: f64 = 15.0;
const END_OVER_FLOOR: f64 = 8.0;
/// However quiet the room, these are the least levels that start and keep speech.
const START_LEAST: f64 = -45.0;
const END_LEAST: f64 = -52.0;
/// The room's level drops at once to a quieter frame and rises this much a frame, so a steady hum
/// becomes the room within seconds and ends any speech it started.
const FLOOR_RISE: f64 = 0.05;
const FLOOR_LEAST: f64 = -80.0;
const SILENT: f64 = -100.0;

/// Where speech starts and ends, as captured: the first loud frame, and the end of the last one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Edge {
    Started(Instant),
    Ended(Instant),
}

/// Hears where the person speaks from the loudness of their sound alone, with nothing sent anywhere.
#[derive(Debug)]
pub struct Gate {
    floor: f64,
    speaking: bool,
    /// Loud frames in a row while quiet, and when the first began.
    loud: u32,
    loud_since: Option<Instant>,
    /// Quiet frames in a row while speaking, and when the first began.
    quiet: u32,
    quiet_since: Option<Instant>,
    /// The frame being summed, which a piece of sound may end before it is whole.
    energy: f64,
    counted: usize,
    frame_start: Option<Instant>,
}

impl Default for Gate {
    fn default() -> Self {
        Self::new()
    }
}

impl Gate {
    pub const fn new() -> Self {
        Self {
            floor: FLOOR_LEAST,
            speaking: false,
            loud: 0,
            loud_since: None,
            quiet: 0,
            quiet_since: None,
            energy: 0.0,
            counted: 0,
            frame_start: None,
        }
    }

    pub const fn speaking(&self) -> bool {
        self.speaking
    }

    /// The edges in this piece, in order.
    pub fn hear(&mut self, sound: &Sound) -> Vec<Edge> {
        let mut edges = Vec::new();
        for (index, sample) in sound.samples().enumerate() {
            let start = *self
                .frame_start
                .get_or_insert_with(|| sound.at() + lasting(index));
            let value = f64::from(sample) / 32_768.0;
            self.energy += value * value;
            self.counted += 1;
            if self.counted == FRAME {
                let level = decibels(self.energy / FRAME_SAMPLES);
                self.energy = 0.0;
                self.counted = 0;
                self.frame_start = None;
                edges.extend(self.frame(level, start));
            }
        }
        edges
    }

    fn frame(&mut self, level: f64, start: Instant) -> Option<Edge> {
        let edge = if self.speaking {
            self.while_speaking(level, start)
        } else {
            self.while_quiet(level, start)
        };
        self.floor = (self.floor + FLOOR_RISE).min(level).max(FLOOR_LEAST);
        edge
    }

    fn while_quiet(&mut self, level: f64, start: Instant) -> Option<Edge> {
        if level < (self.floor + START_OVER_FLOOR).max(START_LEAST) {
            self.loud = 0;
            self.loud_since = None;
            return None;
        }
        let since = *self.loud_since.get_or_insert(start);
        self.loud += 1;
        if self.loud < ATTACK {
            return None;
        }
        self.speaking = true;
        self.loud = 0;
        self.loud_since = None;
        Some(Edge::Started(since))
    }

    fn while_speaking(&mut self, level: f64, start: Instant) -> Option<Edge> {
        if level >= (self.floor + END_OVER_FLOOR).max(END_LEAST) {
            self.quiet = 0;
            self.quiet_since = None;
            return None;
        }
        let since = *self.quiet_since.get_or_insert(start);
        self.quiet += 1;
        if self.quiet < HANGOVER {
            return None;
        }
        self.speaking = false;
        self.quiet = 0;
        self.quiet_since = None;
        Some(Edge::Ended(since))
    }
}

fn decibels(power: f64) -> f64 {
    if power > 0.0 {
        (10.0 * power.log10()).max(SILENT)
    } else {
        SILENT
    }
}
