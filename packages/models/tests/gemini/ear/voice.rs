//! Made-up sound for the session: 50 ms pieces, as the microphone gives them, of a loud 440 Hz square
//! tone or of silence. Server messages are written from the provider's transcription guide.

use std::time::{Duration, Instant};

use data_encoding::BASE64;
use dove_runtime::ear::Sound;
use serde_json::{Value, json};

pub const PIECE: Duration = Duration::from_millis(50);
const SAMPLES: u32 = 800;
/// 20 dB below full scale.
const LOUD: i16 = 3_277;

pub fn piece(at: Instant, loud: bool) -> Sound {
    let amplitude = if loud { LOUD } else { 0 };
    let bytes = (0..SAMPLES)
        .flat_map(|n| {
            let up = (n * 880 / 16_000).is_multiple_of(2);
            (if up { amplitude } else { -amplitude }).to_le_bytes()
        })
        .collect();
    Sound::new(bytes, at).unwrap_or_else(|e| panic!("{e}"))
}

/// Pieces for `millis` of sound from `from`, each with the time it was captured.
pub fn stretch(from: Instant, millis: u64, loud: bool) -> impl Iterator<Item = Sound> {
    (0..millis / 50).map(move |n| piece(from + PIECE * u32::try_from(n).unwrap_or(0), loud))
}

pub fn ready() -> String {
    json!({ "setupComplete": {} }).to_string()
}

pub fn interim(text: &str) -> String {
    json!({ "serverContent": { "interimInputTranscription": { "text": text } } }).to_string()
}

pub fn last(text: &str) -> String {
    json!({ "serverContent": { "inputTranscription": { "text": text }, "turnComplete": true } })
        .to_string()
}

pub fn usage(sound_tokens: u64, text_tokens: u64) -> String {
    json!({ "usageMetadata": {
        "promptTokenCount": sound_tokens,
        "responseTokenCount": text_tokens,
    }})
    .to_string()
}

/// What a client message is: `setup`, `activityStart`, `activityEnd`, or `audio`.
pub fn kind(message: &Value) -> &str {
    let realtime = message.get("realtimeInput").and_then(Value::as_object);
    match realtime.and_then(|fields| fields.keys().next()) {
        Some(key) => key,
        None if message.get("setup").is_some() => "setup",
        None => "other",
    }
}

/// The bytes of an `audio` message's sound.
pub fn audio(message: &Value) -> Vec<u8> {
    message
        .pointer("/realtimeInput/audio/data")
        .and_then(Value::as_str)
        .and_then(|data| BASE64.decode(data.as_bytes()).ok())
        .unwrap_or_default()
}
