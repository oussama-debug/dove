//! What an answer cost, from the usage the provider reports with it.
//!
//! Paid-tier prices for gemini-4-live, in dollars per million tokens, as listed on
//! <https://aistudio.google.com/docs/pricing>, read 2026-12-15: text in 0.75, sound in 3.00, pictures
//! in 1.00, text out 4.50, sound out 12.00. A dollar per million tokens is a millionth of a dollar per
//! token, so the rates below are in hundredths of a millionth of a dollar per token.

use dove_agent::ports::Dollars;

use super::wire::{Counted, Usage};

const TEXT_IN: u64 = 75;
const SOUND_IN: u64 = 300;
const PICTURE_IN: u64 = 100;
const TEXT_OUT: u64 = 450;
const SOUND_OUT: u64 = 1_200;
/// For tokens the report does not break down, or by a kind it does not name: the dearest rate of that
/// side, so the running sum is never low.
const ANY_IN: u64 = SOUND_IN;
const ANY_OUT: u64 = SOUND_OUT;

/// Rounded up to the next millionth of a dollar.
pub fn cost(usage: &Usage) -> Dollars {
    let prompt = side(
        usage.prompt_token_count,
        &usage.prompt_tokens_details,
        input,
    );
    let tools = side(
        usage.tool_use_prompt_token_count,
        &usage.tool_use_prompt_tokens_details,
        input,
    );
    let response = side(
        usage.response_token_count,
        &usage.response_tokens_details,
        output,
    );
    let thoughts = usage.thoughts_token_count.saturating_mul(TEXT_OUT);
    let hundredths = prompt
        .saturating_add(tools)
        .saturating_add(response)
        .saturating_add(thoughts);
    Dollars::from_micros(hundredths.div_ceil(100))
}

pub(in crate::gemini) fn side(total: u64, details: &[Counted], rate: fn(&str) -> u64) -> u64 {
    let counted: u64 = details.iter().map(|d| d.token_count).sum();
    let priced: u64 = details
        .iter()
        .map(|d| d.token_count.saturating_mul(rate(&d.modality)))
        .sum();
    let rest = total.saturating_sub(counted);
    priced.saturating_add(rest.saturating_mul(rate("")))
}

fn input(modality: &str) -> u64 {
    match modality {
        "TEXT" => TEXT_IN,
        "AUDIO" => SOUND_IN,
        "IMAGE" | "VIDEO" => PICTURE_IN,
        _ => ANY_IN,
    }
}

fn output(modality: &str) -> u64 {
    match modality {
        "TEXT" => TEXT_OUT,
        "AUDIO" => SOUND_OUT,
        _ => ANY_OUT,
    }
}
