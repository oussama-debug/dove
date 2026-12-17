//! Usage reports written from the API reference's field names, priced at the transcription model's
//! listed rates.

use std::time::Duration;

use dove_agent::ports::Dollars;
use dove_models::gemini::ear::{Event, TOKENS_A_SECOND, cost, estimate, read};
use serde_json::{Value, json};

fn priced(report: &Value) -> Dollars {
    let message = json!({ "usageMetadata": report }).to_string();
    match read(&message).as_deref() {
        Some([Event::Usage(usage)]) => cost(usage),
        other => panic!("not one usage report: {other:?}"),
    }
}

#[test]
fn a_minute_of_listening_costs_what_the_price_page_says() {
    // 60 s at 25 tokens a second is 1,500 sound tokens at 2.50, and 175 text tokens at 15.00:
    // 3,750 + 2,625 millionths of a dollar.
    let report = json!({
        "promptTokenCount": 1_500,
        "promptTokensDetails": [{ "modality": "AUDIO", "tokenCount": 1_500 }],
        "responseTokenCount": 175,
        "responseTokensDetails": [{ "modality": "TEXT", "tokenCount": 175 }],
    });
    assert_eq!(priced(&report), Dollars::from_micros(6_375));
    assert_eq!(
        estimate(Duration::from_secs(60), 175),
        Dollars::from_micros(6_375)
    );
    assert_eq!(TOKENS_A_SECOND * 60, 1_500);
}

#[test]
fn input_of_any_kind_costs_the_sound_rate_and_output_the_text_rate() {
    let report = json!({
        "promptTokenCount": 30,
        "promptTokensDetails": [{ "modality": "TEXT", "tokenCount": 10 }],
        "toolUsePromptTokenCount": 10,
        "responseTokenCount": 10,
        "responseTokensDetails": [{ "modality": "AUDIO", "tokenCount": 10 }],
        "thoughtsTokenCount": 10,
    });
    // 40 x 2.50 in, 20 x 15.00 out.
    assert_eq!(priced(&report), Dollars::from_micros(400));
}

#[test]
fn a_part_of_a_millionth_rounds_up() {
    assert_eq!(
        priced(&json!({ "promptTokenCount": 1 })),
        Dollars::from_micros(3)
    );
    // 1 ms of sound is a part of a token, counted as one.
    assert_eq!(
        estimate(Duration::from_millis(1), 0),
        Dollars::from_micros(3)
    );
    assert_eq!(estimate(Duration::ZERO, 0), Dollars::from_micros(0));
}

#[test]
fn sound_too_long_to_count_saturates_instead_of_wrapping() {
    assert_eq!(
        estimate(Duration::MAX, u64::MAX),
        Dollars::from_micros(u64::MAX.div_ceil(100))
    );
}
