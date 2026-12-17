//! Turns the device's own sound into what was asked for: one channel of 16-bit samples at the wanted rate.

use std::collections::VecDeque;
use std::f32::consts::PI;

use dasp_sample::FromSample;

/// Mixes the channels down, filters out what the lower rate cannot carry, and takes the samples at the
/// new rate on straight lines between the old ones.
#[derive(Debug)]
pub struct Converter {
    channels: usize,
    /// Old samples per new one.
    step: f32,
    /// A low-pass filter, empty unless the rate goes down.
    taps: Vec<f32>,
    recent: VecDeque<f32>,
    /// Where the next new sample falls, from `previous` (0) to the sample after it (1).
    at: f32,
    previous: f32,
}

impl Converter {
    pub fn new(from_hz: u32, channels: u16, to_hz: u32) -> Self {
        let to_hz = to_hz.max(1);
        let taps = if to_hz < from_hz {
            low_pass(from_hz, to_hz)
        } else {
            Vec::new()
        };
        Self {
            channels: usize::from(channels.max(1)),
            step: from_hz as f32 / to_hz as f32,
            recent: VecDeque::from(vec![0.0; taps.len()]),
            taps,
            at: 0.0,
            previous: 0.0,
        }
    }

    /// Frames with their channels interleaved in, signed 16-bit little-endian samples out.
    pub fn push(&mut self, frames: &[f32]) -> Vec<u8> {
        let mut out = Vec::new();
        for frame in frames.chunks_exact(self.channels) {
            let mixed = frame.iter().sum::<f32>() / frame.len() as f32;
            self.one(mixed, &mut out);
        }
        out
    }

    /// The sound still inside the filter, which lags by half its length.
    pub fn finish(&mut self) -> Vec<u8> {
        let mut out = Vec::new();
        for _ in 0..self.taps.len() / 2 {
            self.one(0.0, &mut out);
        }
        out
    }

    fn one(&mut self, mixed: f32, out: &mut Vec<u8>) {
        let current = self.filter(mixed);
        while self.at <= 1.0 {
            let sample = self.previous + (current - self.previous) * self.at;
            out.extend(i16::from_sample_(sample.clamp(-1.0, 1.0)).to_le_bytes());
            self.at += self.step;
        }
        self.at -= 1.0;
        self.previous = current;
    }

    fn filter(&mut self, sample: f32) -> f32 {
        if self.taps.is_empty() {
            return sample;
        }
        self.recent.pop_front();
        self.recent.push_back(sample);
        self.recent
            .iter()
            .zip(&self.taps)
            .map(|(x, tap)| x * tap)
            .sum()
    }
}

/// A windowed sinc that passes up to 0.4 of the new rate and stops by half of it, where folding starts.
fn low_pass(from_hz: u32, to_hz: u32) -> Vec<f32> {
    let cutoff = 0.4 * to_hz as f32 / from_hz as f32;
    // A Hamming window needs about 3.3 taps over the edge's width, here 0.1 of the new rate; odd, so
    // the middle is one tap.
    let count = usize::try_from(from_hz.saturating_mul(33).div_ceil(to_hz)).unwrap_or(1) | 1;
    let middle = (count / 2) as f32;
    let last = (count - 1).max(1) as f32;
    let taps: Vec<f32> = (0..count)
        .map(|k| {
            let x = k as f32 - middle;
            let sinc = if x == 0.0 {
                2.0 * cutoff
            } else {
                (2.0 * PI * cutoff * x).sin() / (PI * x)
            };
            sinc * (0.54 - 0.46 * (2.0 * PI * k as f32 / last).cos())
        })
        .collect();
    let gain: f32 = taps.iter().sum();
    taps.into_iter().map(|tap| tap / gain).collect()
}

/// Gathers converted sound into pieces of about 50 ms.
#[derive(Debug)]
pub struct Pieces {
    size: usize,
    ready: Vec<u8>,
}

impl Pieces {
    const PIECE_MS: usize = 50;

    /// For 16-bit samples, one channel, at `rate_hz`.
    pub fn new(rate_hz: u32) -> Self {
        Self {
            size: usize::try_from(rate_hz).unwrap_or(0) * 2 * Self::PIECE_MS / 1000,
            ready: Vec::new(),
        }
    }

    pub fn push(&mut self, sound: &[u8]) -> Option<Vec<u8>> {
        self.ready.extend_from_slice(sound);
        (self.ready.len() >= self.size).then(|| std::mem::take(&mut self.ready))
    }

    /// What is left, however short, so the end of the last word is not lost.
    pub fn finish(&mut self) -> Option<Vec<u8>> {
        (!self.ready.is_empty()).then(|| std::mem::take(&mut self.ready))
    }
}

/// What the start of the sound says about the microphone.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    Watching,
    Sound,
    /// Exact zeros for the whole window: the system gives these while the microphone is not allowed,
    /// and so can a muted one.
    Zeros,
}

#[derive(Debug)]
pub struct Silence {
    left: usize,
    verdict: Verdict,
}

impl Silence {
    /// Long enough for a microphone that is waking up, a wireless one included.
    const WINDOW_MS: usize = 1500;

    pub fn new(rate_hz: u32, channels: u16) -> Self {
        let frames = usize::try_from(rate_hz).unwrap_or(usize::MAX) / 1000 * Self::WINDOW_MS;
        Self {
            left: frames * usize::from(channels.max(1)),
            verdict: Verdict::Watching,
        }
    }

    /// Whether one sample so far was other than zero.
    pub fn heard(&self) -> bool {
        self.verdict == Verdict::Sound
    }

    pub fn watch(&mut self, samples: &[f32]) -> Verdict {
        if self.verdict != Verdict::Watching {
            return self.verdict;
        }
        let seen = &samples[..samples.len().min(self.left)];
        self.left -= seen.len();
        self.verdict = if seen.iter().any(|&s| s != 0.0) {
            Verdict::Sound
        } else if self.left == 0 {
            Verdict::Zeros
        } else {
            Verdict::Watching
        };
        self.verdict
    }
}
