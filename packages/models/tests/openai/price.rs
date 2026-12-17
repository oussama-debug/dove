//! Usage reports in the reference's shape, priced by the pricing page's figures.

use dove_agent::ports::Dollars;
use dove_models::openai::{InputDetails, Served, Usage, Writes, cost, decision_cost};

fn usage(input: u64, output: u64) -> Usage {
    Usage {
        input_tokens: input,
        output_tokens: output,
        ..Usage::default()
    }
}

#[test]
fn the_reference_example_at_each_tier() {
    // 139 x 1.00 in and 438 x 5.00 out, in millionths of a dollar.
    let example = usage(139, 438);
    let cases = [
        (Some(Served::Standard), 2_329),
        (Some(Served::Fast), 4_658),
        (Some(Served::Flex), 1_165),
        (Some(Served::Other("made_up".into())), 4_658),
        (None, 4_658),
    ];
    for (served, micros) in cases {
        assert_eq!(
            cost(&example, served.as_ref()),
            Dollars::from_micros(micros),
            "{served:?}"
        );
    }
}

#[test]
fn cached_and_newly_cached_tokens_have_their_own_prices() {
    let report = Usage {
        input_tokens_details: Some(input_details(100_000, 50_000, Some((20_000, 10_000)))),
        ..usage(200_000, 10_000)
    };
    // 50K x 1.00 + 100K x 0.05 + 20K x 1.25 + (10K + 20K not split) x 2.50 + 10K x 5.00.
    assert_eq!(
        cost(&report, Some(&Served::Standard)),
        Dollars::from_micros(205_000)
    );
}

fn input_details(cached: u64, written: u64, split: Option<(u64, u64)>) -> InputDetails {
    InputDetails {
        cached_tokens: cached,
        cache_write_tokens: written,
        cache_write_tokens_details: split.map(|(short, long)| Writes {
            ttl_30m_tokens: short,
            ttl_12h_tokens: long,
        }),
    }
}

#[test]
fn a_long_prompt_makes_the_whole_response_dearer() {
    let long = usage(300_000, 1_000);
    // 300K x 2.00 + 1K x 7.50, and twice that when fast.
    assert_eq!(
        cost(&long, Some(&Served::Standard)),
        Dollars::from_micros(607_500)
    );
    assert_eq!(
        cost(&long, Some(&Served::Fast)),
        Dollars::from_micros(1_215_000)
    );
    let edge = usage(272_000, 0);
    assert_eq!(
        cost(&edge, Some(&Served::Standard)),
        Dollars::from_micros(272_000)
    );
}

#[test]
fn a_part_of_a_millionth_rounds_up() {
    let report = Usage {
        input_tokens_details: Some(input_details(1, 0, None)),
        ..usage(1, 0)
    };
    assert_eq!(
        cost(&report, Some(&Served::Standard)),
        Dollars::from_micros(1)
    );
}

#[test]
fn a_decision_pays_for_its_input_only() {
    let report = Usage {
        input_tokens_details: Some(input_details(1_000, 1_000, None)),
        ..usage(3_000, 500)
    };
    // 1K x 0.10 + 1K cached x 0.01 + 1K written x 0.125; the 500 out are free.
    assert_eq!(decision_cost(&report), Dollars::from_micros(235));
    assert_eq!(decision_cost(&usage(1, 0)), Dollars::from_micros(1));
}
