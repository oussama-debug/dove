use std::num::NonZeroU64;

use crate::ParseError;

/// One thing the person asked, numbered in the order it arrived since the app started.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct RequestId(NonZeroU64);

impl RequestId {
    pub const FIRST: Self = Self(NonZeroU64::MIN);

    #[must_use]
    pub const fn next(self) -> Self {
        Self(self.0.saturating_add(1))
    }

    pub const fn get(self) -> u64 {
        self.0.get()
    }

    /// The request with this number, as `get` gave it; `None` for zero.
    pub const fn from_number(number: u64) -> Option<Self> {
        match NonZeroU64::new(number) {
            Some(number) => Some(Self(number)),
            None => None,
        }
    }
}

/// How many requests may run at once: the front lane and the lanes behind it.
pub const LANES: usize = 4;

/// Where a request runs. The front lane may use the pointer and the keyboard; the others act on
/// apps without them, and wait for a lease when they need them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct LaneId(u8);

impl LaneId {
    pub const FRONT: Self = Self(0);

    pub fn new(index: usize) -> Option<Self> {
        u8::try_from(index).ok().filter(|_| index < LANES).map(Self)
    }

    pub fn index(self) -> usize {
        usize::from(self.0)
    }

    pub const fn is_front(self) -> bool {
        self.0 == 0
    }

    pub fn all() -> impl Iterator<Item = Self> {
        (0..LANES).filter_map(Self::new)
    }
}

/// Counts what the eyes saw change. A larger version was read later.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ScreenVersion(u64);

impl ScreenVersion {
    /// Before anything was read.
    pub const NONE: Self = Self(0);

    #[must_use]
    pub const fn next(self) -> Self {
        Self(self.0.saturating_add(1))
    }

    pub const fn get(self) -> u64 {
        self.0
    }
}

/// The id a planner gives one tool call, kept to answer it and to never run it twice.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct CallId(Box<str>);

impl CallId {
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl TryFrom<&str> for CallId {
    type Error = ParseError;

    fn try_from(value: &str) -> Result<Self, Self::Error> {
        let visible = |byte: u8| byte.is_ascii_graphic();
        if (1..=128).contains(&value.len()) && value.bytes().all(visible) {
            Ok(Self(value.into()))
        } else {
            Err(ParseError::CallId)
        }
    }
}
