//! What an ear sends after its setup: the person's sound, and where their speech starts and ends.

use std::slice::Chunks;

use serde_json::json;

use crate::gemini::ear::setup::Detection;
use crate::gemini::wire::realtime;

/// One piece of sound: 16-bit little-endian mono samples at `RATE_HZ`.
pub use crate::gemini::wire::sound;

pub const RATE_HZ: u32 = 16_000;
/// 100 ms of sound at `RATE_HZ`, two bytes a sample.
pub const PIECE_BYTES: usize = 3_200;

#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum SoundError {
    #[error("the sound ends in half a sample")]
    HalfSample,
}

/// Cuts sound into 100 ms pieces, the size the provider asks for; the last piece may be shorter.
pub fn pieces(samples: &[u8]) -> Result<Chunks<'_, u8>, SoundError> {
    if !samples.len().is_multiple_of(2) {
        return Err(SoundError::HalfSample);
    }
    Ok(samples.chunks(PIECE_BYTES))
}

/// Only push to talk marks where speech starts; otherwise the provider hears it.
pub fn speech_starts(detection: Detection) -> Option<String> {
    match detection {
        Detection::Automatic | Detection::Hybrid => None,
        Detection::Manual => Some(realtime(&json!({ "activityStart": {} }))),
    }
}

/// The provider finalizes what it heard at once, with no wait for silence.
pub fn speech_ends(detection: Detection) -> String {
    match detection {
        Detection::Automatic | Detection::Hybrid => realtime(&json!({ "audioStreamEnd": true })),
        Detection::Manual => realtime(&json!({ "activityEnd": {} })),
    }
}
