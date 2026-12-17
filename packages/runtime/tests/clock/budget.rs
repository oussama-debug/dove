use std::time::Duration;

use dove_runtime::clock::{Mark, Quantile, Target, Verdict, quantile};

fn ms(values: &[u64]) -> Vec<Duration> {
    values.iter().copied().map(Duration::from_millis).collect()
}

#[test]
fn quantiles_take_the_nearest_rank() {
    let mut hundred: Vec<Duration> = (1..=100).rev().map(Duration::from_millis).collect();
    assert_eq!(
        quantile(&mut hundred, Quantile::P50),
        Some(Duration::from_millis(50))
    );
    assert_eq!(
        quantile(&mut hundred, Quantile::P95),
        Some(Duration::from_millis(95))
    );
    assert_eq!(
        quantile(&mut hundred, Quantile::Max),
        Some(Duration::from_millis(100))
    );
    assert_eq!(
        quantile(&mut ms(&[7]), Quantile::P50),
        Some(Duration::from_millis(7))
    );
    assert_eq!(quantile(&mut [], Quantile::P95), None);
}

#[test]
fn the_targets_are_the_promised_ones() {
    let promised = [
        (
            Target::KnownCommand,
            Mark::SpeechEnded,
            Mark::ActSent,
            Quantile::P95,
            250,
        ),
        (
            Target::FirstCall,
            Mark::SpeechEnded,
            Mark::FirstCall,
            Quantile::P50,
            900,
        ),
        (
            Target::Observed,
            Mark::ActSent,
            Mark::Observed,
            Quantile::P50,
            150,
        ),
        (
            Target::Stop,
            Mark::StopAsked,
            Mark::Stopped,
            Quantile::Max,
            50,
        ),
        (
            Target::Island,
            Mark::SpeechStarted,
            Mark::IslandShown,
            Quantile::P95,
            16,
        ),
    ];
    assert_eq!(promised.len(), Target::ALL.len());
    for (target, from, to, share, limit) in promised {
        assert_eq!(target.from(), from);
        assert_eq!(target.to(), to);
        assert_eq!(target.quantile(), share);
        assert_eq!(target.limit(), Duration::from_millis(limit));
    }
}

#[test]
fn one_slow_stop_breaks_the_stop_target() {
    assert_eq!(
        Target::Stop.check(&mut ms(&[3, 4, 49])),
        Verdict::Within(Duration::from_millis(49))
    );
    assert_eq!(
        Target::Stop.check(&mut ms(&[3, 4, 51])),
        Verdict::Over(Duration::from_millis(51))
    );
    assert_eq!(Target::Stop.check(&mut []), Verdict::NoSamples);
}
