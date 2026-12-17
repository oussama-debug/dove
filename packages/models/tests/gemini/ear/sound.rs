//! Sound and speech marks, as the provider's transcription guide shows them.

use data_encoding::BASE64;
use dove_models::gemini::ear::{
    Detection, PIECE_BYTES, RATE_HZ, SoundError, pieces, sound, speech_ends, speech_starts,
};
use serde_json::{Value, json};

fn parsed(text: &str) -> Value {
    serde_json::from_str(text).unwrap_or_else(|e| panic!("not JSON: {e}"))
}

#[test]
fn sound_goes_as_base64_16_bit_samples_at_16_khz() {
    let samples = [1_u8, 2, 3, 4];
    assert_eq!(
        parsed(&sound(&samples)),
        json!({ "realtimeInput": { "audio": {
            "mimeType": "audio/pcm;rate=16000",
            "data": BASE64.encode(&samples),
        }}})
    );
    assert_eq!(RATE_HZ, 16_000);
}

#[test]
fn sound_is_cut_into_100_ms_pieces_with_a_shorter_last_one() {
    let samples = vec![0_u8; PIECE_BYTES * 2 + 10];
    let Ok(cut) = pieces(&samples) else {
        panic!("refused")
    };
    let sizes: Vec<usize> = cut.map(<[u8]>::len).collect();
    assert_eq!(sizes, [3_200, 3_200, 10]);
    assert_eq!(pieces(&[]).map(Iterator::count), Ok(0));
}

#[test]
fn sound_that_ends_in_half_a_sample_is_refused() {
    assert_eq!(pieces(&[0, 0, 0]).err(), Some(SoundError::HalfSample));
}

#[test]
fn push_to_talk_marks_both_ends_of_speech() {
    assert_eq!(
        speech_starts(Detection::Manual).map(|m| parsed(&m)),
        Some(json!({ "realtimeInput": { "activityStart": {} } }))
    );
    assert_eq!(
        parsed(&speech_ends(Detection::Manual)),
        json!({ "realtimeInput": { "activityEnd": {} } })
    );
}

#[test]
fn with_the_providers_detection_on_only_the_end_of_the_stream_is_sent() {
    for detection in [Detection::Automatic, Detection::Hybrid] {
        assert_eq!(speech_starts(detection), None);
        assert_eq!(
            parsed(&speech_ends(detection)),
            json!({ "realtimeInput": { "audioStreamEnd": true } })
        );
    }
}
