use std::time::Duration;

use crate::clock::Mark;

/// The speed dove promises, each checked by the benchmark and never claimed before it is
/// measured.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Target {
    /// A command the reflex knows, from the end of speech to the act.
    KnownCommand,
    /// From the end of speech to the planner's first tool call.
    FirstCall,
    /// From an act to the screen showing it.
    Observed,
    /// From the stop to everything stopped.
    Stop,
    /// From the key or the first word to the island on the screen.
    Island,
}

impl Target {
    pub const ALL: [Self; 5] = [
        Self::KnownCommand,
        Self::FirstCall,
        Self::Observed,
        Self::Stop,
        Self::Island,
    ];

    pub const fn from(self) -> Mark {
        match self {
            Self::KnownCommand | Self::FirstCall => Mark::SpeechEnded,
            Self::Observed => Mark::ActSent,
            Self::Stop => Mark::StopAsked,
            Self::Island => Mark::SpeechStarted,
        }
    }

    pub const fn to(self) -> Mark {
        match self {
            Self::KnownCommand => Mark::ActSent,
            Self::FirstCall => Mark::FirstCall,
            Self::Observed => Mark::Observed,
            Self::Stop => Mark::Stopped,
            Self::Island => Mark::IslandShown,
        }
    }

    pub const fn quantile(self) -> Quantile {
        match self {
            Self::FirstCall | Self::Observed => Quantile::P50,
            Self::KnownCommand | Self::Island => Quantile::P95,
            Self::Stop => Quantile::Max,
        }
    }

    pub const fn limit(self) -> Duration {
        match self {
            Self::KnownCommand => Duration::from_millis(250),
            Self::FirstCall => Duration::from_millis(900),
            Self::Observed => Duration::from_millis(150),
            Self::Stop => Duration::from_millis(50),
            Self::Island => Duration::from_millis(16),
        }
    }

    pub fn check(self, samples: &mut [Duration]) -> Verdict {
        match quantile(samples, self.quantile()) {
            None => Verdict::NoSamples,
            Some(value) if value <= self.limit() => Verdict::Within(value),
            Some(value) => Verdict::Over(value),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Quantile {
    P50,
    P95,
    Max,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    Within(Duration),
    Over(Duration),
    NoSamples,
}

/// The nearest-rank quantile: the smallest sample at or above that share of the samples.
pub fn quantile(samples: &mut [Duration], quantile: Quantile) -> Option<Duration> {
    samples.sort_unstable();
    let count = samples.len();
    let percent = match quantile {
        Quantile::P50 => 50,
        Quantile::P95 => 95,
        Quantile::Max => 100,
    };
    let rank = count.saturating_mul(percent).div_ceil(100).max(1);
    samples.get(rank.saturating_sub(1)).copied()
}
