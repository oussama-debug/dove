use dove_agent::run::{is_quiet, level};

fn samples(values: &[i16]) -> Vec<u8> {
    values
        .iter()
        .flat_map(|value| value.to_le_bytes())
        .collect()
}

#[test]
fn the_level_is_the_root_mean_square_of_the_samples() {
    assert_eq!(level(&samples(&[3_000, -3_000, 3_000, -3_000])), 3_000);
    assert_eq!(level(&samples(&[0, 0, 0, 0])), 0);
    assert_eq!(level(&samples(&[i16::MIN, i16::MIN])), 32_768);
}

#[test]
fn no_samples_and_a_lone_byte_have_no_level() {
    assert_eq!(level(&[]), 0);
    assert_eq!(level(&[0xff]), 0);
}

#[test]
fn quiet_is_measured_against_the_sentence() {
    assert!(!is_quiet(3_000, 3_000));
    assert!(is_quiet(300, 3_000));
    assert!(!is_quiet(300, 400), "a soft voice is not quiet to itself");
    assert!(is_quiet(50, 50), "a near silent room is quiet");
}
