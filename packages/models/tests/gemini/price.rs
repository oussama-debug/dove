//! Usage reports written from the API reference's field names, not recorded from the provider.

use dove_agent::ports::Dollars;
use dove_models::gemini::{Event, cost, read};
use serde_json::{Value, json};

fn priced(report: &Value) -> Dollars {
    let message = json!({ "usageMetadata": report }).to_string();
    match read(&message).as_deref() {
        Some([Event::Usage(usage)]) => cost(usage),
        other => panic!("not one usage report: {other:?}"),
    }
}

#[test]
fn each_kind_of_token_has_its_listed_price() {
    let report = json!({
        "promptTokenCount": 3_000_000,
        "promptTokensDetails": [
            { "modality": "TEXT", "tokenCount": 1_000_000 },
            { "modality": "AUDIO", "tokenCount": 1_000_000 },
            { "modality": "IMAGE", "tokenCount": 1_000_000 },
        ],
        "responseTokenCount": 2_000_000,
        "responseTokensDetails": [
            { "modality": "TEXT", "tokenCount": 1_000_000 },
            { "modality": "AUDIO", "tokenCount": 1_000_000 },
        ],
    });
    // 0.75 + 3.00 + 1.00 in, 4.50 + 12.00 out.
    assert_eq!(priced(&report), Dollars::from_micros(21_250_000));
}

#[test]
fn thinking_and_tool_prompts_are_counted_too() {
    let report = json!({
        "toolUsePromptTokenCount": 100,
        "toolUsePromptTokensDetails": [{ "modality": "TEXT", "tokenCount": 100 }],
        "thoughtsTokenCount": 100,
    });
    // 100 x 0.75 and 100 x 4.50 millionths of a dollar.
    assert_eq!(priced(&report), Dollars::from_micros(525));
}

#[test]
fn tokens_not_broken_down_or_of_an_unknown_kind_cost_the_dearest_rate() {
    let report = json!({
        "promptTokenCount": 20,
        "promptTokensDetails": [{ "modality": "SMELL", "tokenCount": 10 }],
        "responseTokenCount": 10,
    });
    // 20 x 3.00 in, 10 x 12.00 out.
    assert_eq!(priced(&report), Dollars::from_micros(180));
}

#[test]
fn a_part_of_a_millionth_rounds_up() {
    let report = json!({ "promptTokenCount": 1, "promptTokensDetails": [{ "modality": "TEXT", "tokenCount": 1 }] });
    assert_eq!(priced(&report), Dollars::from_micros(1));
}
