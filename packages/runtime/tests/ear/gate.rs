//! The gate on made-up sound: 440 Hz square tones at set levels, and digital silence.

use std::time::{Duration, Instant};

use anyhow::Result;
use dove_runtime::ear::{Edge, Gate, RATE_HZ, Sound, lasting};

/// Square-wave amplitudes whose power is this many decibels of full scale.
const MINUS_10_DB: i16 = 10_362;
const MINUS_20_DB: i16 = 3_277;
const MINUS_25_DB: i16 = 1_843;
/// Between where speech ends and where it starts, after silence.
const MINUS_48_DB: i16 = 130;

fn tone(millis: u32, amplitude: i16) -> Vec<i16> {
    (0..millis * 16)
        .map(|n| {
            if (n * 880 / RATE_HZ).is_multiple_of(2) {
                amplitude
            } else {
                -amplitude
            }
        })
        .collect()
}

fn silence(millis: u32) -> Vec<i16> {
    tone(millis, 0)
}

/// The edges heard in `sound` fed in pieces of `piece` samples, as times from its start.
fn edges(sound: &[Vec<i16>], piece: usize) -> Result<Vec<(bool, Duration)>> {
    let start = Instant::now();
    let all: Vec<i16> = sound.concat();
    let mut gate = Gate::new();
    let mut heard = Vec::new();
    for (index, chunk) in all.chunks(piece).enumerate() {
        let bytes = chunk.iter().flat_map(|s| s.to_le_bytes()).collect();
        let at = start + lasting(index * piece);
        for edge in gate.hear(&Sound::new(bytes, at)?) {
            heard.push(match edge {
                Edge::Started(at) => (true, at - start),
                Edge::Ended(at) => (false, at - start),
            });
        }
    }
    Ok(heard)
}

const FIFTY_MS: usize = RATE_HZ as usize / 20;

fn ms(millis: u64) -> Duration {
    Duration::from_millis(millis)
}

#[test]
fn silence_is_never_speech() -> Result<()> {
    assert_eq!(edges(&[silence(5_000)], FIFTY_MS)?, []);
    Ok(())
}

#[test]
fn a_word_between_silences_starts_and_ends_where_its_sound_does() -> Result<()> {
    let heard = edges(
        &[silence(1_000), tone(1_000, MINUS_20_DB), silence(1_000)],
        FIFTY_MS,
    )?;
    assert_eq!(heard, [(true, ms(1_000)), (false, ms(2_000))]);
    Ok(())
}

#[test]
fn a_click_is_not_speech() -> Result<()> {
    let heard = edges(
        &[silence(1_000), tone(20, MINUS_10_DB), silence(1_000)],
        FIFTY_MS,
    )?;
    assert_eq!(heard, []);
    Ok(())
}

#[test]
fn a_pause_between_words_does_not_end_speech() -> Result<()> {
    let heard = edges(
        &[
            silence(1_000),
            tone(500, MINUS_20_DB),
            silence(400),
            tone(500, MINUS_20_DB),
            silence(1_000),
        ],
        FIFTY_MS,
    )?;
    assert_eq!(heard, [(true, ms(1_000)), (false, ms(2_400))]);
    Ok(())
}

#[test]
fn a_level_between_the_marks_keeps_speech_but_never_starts_it() -> Result<()> {
    assert_eq!(
        edges(
            &[silence(1_000), tone(2_000, MINUS_48_DB), silence(1_000)],
            FIFTY_MS
        )?,
        [],
        "too quiet to start speech"
    );
    let heard = edges(
        &[
            silence(1_000),
            tone(500, MINUS_20_DB),
            tone(1_000, MINUS_48_DB),
            silence(1_000),
        ],
        FIFTY_MS,
    )?;
    assert_eq!(heard, [(true, ms(1_000)), (false, ms(2_500))]);
    Ok(())
}

#[test]
fn a_steady_hum_is_let_go_and_never_starts_speech_again() -> Result<()> {
    let heard = edges(&[silence(500), tone(40_000, MINUS_20_DB)], FIFTY_MS)?;
    let [(true, started), (false, ended)] = heard.as_slice() else {
        panic!("not one start and one end: {heard:?}");
    };
    assert_eq!(*started, ms(500));
    assert!(*ended < ms(15_000), "the hum was speech until {ended:?}");
    Ok(())
}

#[test]
fn pieces_of_any_size_give_the_same_edges() -> Result<()> {
    let sound = [
        silence(700),
        tone(800, MINUS_25_DB),
        silence(300),
        tone(400, MINUS_25_DB),
        silence(1_200),
    ];
    let even = edges(&sound, FIFTY_MS)?;
    assert_eq!(even.len(), 2);
    for piece in [1, 159, 593, 16_000] {
        assert_eq!(edges(&sound, piece)?, even, "pieces of {piece} samples");
    }
    Ok(())
}
