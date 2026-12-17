//! Tones computed here; nothing recorded.

use std::f32::consts::PI;

use dove_mac::{Converter, Pieces, Silence, Verdict};

const FROM_HZ: u32 = 48_000;
const TO_HZ: u32 = 16_000;

/// One second of a tone at half of full scale, the same on both channels, handed over 10 ms at a time.
fn converted(tone_hz: f32) -> Vec<f32> {
    let mut converter = Converter::new(FROM_HZ, 2, TO_HZ);
    let frames: Vec<f32> = (0..FROM_HZ)
        .flat_map(|n| {
            let sample = 0.5 * (2.0 * PI * tone_hz * n as f32 / FROM_HZ as f32).sin();
            [sample, sample]
        })
        .collect();
    let bytes: Vec<u8> = frames
        .chunks(960)
        .flat_map(|piece| converter.push(piece))
        .collect();
    bytes
        .as_chunks::<2>()
        .0
        .iter()
        .map(|&pair| f32::from(i16::from_le_bytes(pair)) / 32_768.0)
        .collect()
}

/// The amplitude of one frequency, past the filter's first tenth of a second.
fn strength(samples: &[f32], tone_hz: f32) -> f32 {
    let settled = &samples[1600..];
    let (re, im) = settled
        .iter()
        .enumerate()
        .fold((0.0, 0.0), |(re, im), (n, s)| {
            let phase = 2.0 * PI * tone_hz * n as f32 / TO_HZ as f32;
            (re + s * phase.cos(), im + s * phase.sin())
        });
    2.0 * (re * re + im * im).sqrt() / settled.len() as f32
}

#[test]
fn a_voice_tone_comes_out_mono_at_the_new_rate_and_its_strength() {
    let samples = converted(1_000.0);
    assert!(samples.len().abs_diff(16_000) <= 1, "{}", samples.len());
    let kept = strength(&samples, 1_000.0);
    assert!((0.45..0.55).contains(&kept), "{kept}");
}

#[test]
fn a_tone_above_what_the_new_rate_carries_does_not_fold_back() {
    // At 16 kHz, 12 kHz would fold onto 4 kHz.
    let samples = converted(12_000.0);
    let folded = strength(&samples, 4_000.0);
    assert!(folded < 0.005, "{folded}");
}

#[test]
fn only_exact_zeros_for_a_second_and_a_half_mean_no_sound() {
    let mut silent = Silence::new(FROM_HZ, 1);
    assert_eq!(silent.watch(&[0.0; 70_000]), Verdict::Watching);
    assert!(!silent.heard());
    assert_eq!(silent.watch(&[0.0; 2_000]), Verdict::Zeros);
    assert!(!silent.heard());
    let mut quiet = Silence::new(FROM_HZ, 1);
    let mut piece = vec![0.0; 71_999];
    piece[71_998] = 1.0e-7;
    assert_eq!(quiet.watch(&piece), Verdict::Sound);
    assert_eq!(quiet.watch(&[0.0; 96_000]), Verdict::Sound);
    assert!(quiet.heard());
}

#[test]
fn what_the_filter_still_holds_comes_out_when_finished() {
    let mut converter = Converter::new(FROM_HZ, 1, TO_HZ);
    let mut click = vec![0.0; 4_800];
    click.push(0.9);
    let loud = |bytes: Vec<u8>| {
        bytes
            .as_chunks::<2>()
            .0
            .iter()
            .any(|&pair| i16::from_le_bytes(pair).unsigned_abs() > 1_000)
    };
    assert!(!loud(converter.push(&click)));
    assert!(loud(converter.finish()));
}

#[test]
fn the_last_piece_comes_out_however_short() {
    let mut pieces = Pieces::new(TO_HZ);
    assert_eq!(pieces.push(&[1; 960]), None);
    assert_eq!(pieces.push(&[2; 640]).map(|p| p.len()), Some(1_600));
    assert_eq!(pieces.push(&[3; 100]), None);
    assert_eq!(pieces.finish(), Some(vec![3; 100]));
    assert_eq!(pieces.finish(), None);
}
