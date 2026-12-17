use std::fmt;
use std::time::{Duration, Instant};

/// Every ear hears this one format: 16-bit little-endian samples, one channel, at this rate.
pub const RATE_HZ: u32 = 16_000;
const NANOS_A_SAMPLE: u64 = 1_000_000_000 / RATE_HZ as u64;

#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[error("the sound ends in half a sample")]
pub struct HalfSample;

/// A piece of the person's sound, with when its first sample was captured.
pub struct Sound {
    bytes: Vec<u8>,
    at: Instant,
}

impl Sound {
    /// # Errors
    /// `HalfSample` when the bytes are not whole samples.
    pub fn new(bytes: Vec<u8>, at: Instant) -> Result<Self, HalfSample> {
        if bytes.len().is_multiple_of(2) {
            Ok(Self { bytes, at })
        } else {
            Err(HalfSample)
        }
    }

    pub fn bytes(&self) -> &[u8] {
        &self.bytes
    }

    pub const fn at(&self) -> Instant {
        self.at
    }

    pub fn samples(&self) -> impl Iterator<Item = i16> + '_ {
        self.bytes
            .as_chunks::<2>()
            .0
            .iter()
            .map(|&pair| i16::from_le_bytes(pair))
    }

    pub fn duration(&self) -> Duration {
        lasting(self.bytes.len() / 2)
    }
}

impl fmt::Debug for Sound {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "Sound({} bytes)", self.bytes.len())
    }
}

/// How long this many samples last.
pub fn lasting(samples: usize) -> Duration {
    let samples = u64::try_from(samples).unwrap_or(u64::MAX);
    Duration::from_nanos(samples.saturating_mul(NANOS_A_SAMPLE))
}
