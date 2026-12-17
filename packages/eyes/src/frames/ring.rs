use std::collections::VecDeque;
use std::sync::Arc;

use dove_contract::live::{DisplayId, Frame};

/// How many recent frames are kept, from every display together.
pub const RING: usize = 8;

/// The most recent frames, oldest first.
#[derive(Debug, Default)]
pub struct FrameRing {
    frames: VecDeque<Arc<Frame>>,
}

impl FrameRing {
    pub fn push(&mut self, frame: Arc<Frame>) {
        if self.frames.len() == RING {
            self.frames.pop_front();
        }
        self.frames.push_back(frame);
    }

    pub fn latest(&self, display: DisplayId) -> Option<&Arc<Frame>> {
        self.frames
            .iter()
            .rev()
            .find(|frame| frame.display == display)
    }

    /// The frames taken after `number`, oldest first.
    pub fn after(&self, number: u64) -> impl Iterator<Item = &Arc<Frame>> {
        self.frames
            .iter()
            .filter(move |frame| frame.number > number)
    }
}
