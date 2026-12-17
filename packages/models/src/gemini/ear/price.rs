//! What listening cost.
//!
//! Paid-tier prices for gemini-transcribe-live-1, as listed on
//! <https://ai.google.dev/gemini-api/docs/pricing>, read 2026-12-17: sound in 2.50 and text out 15.00
//! dollars per million tokens, with 25 tokens for each second of sound. The rates below are in
//! hundredths of a millionth of a dollar per token.

use std::time::Duration;

use dove_agent::ports::Dollars;

use crate::gemini::price::side;
use crate::gemini::wire::Usage;

const SOUND_IN: u64 = 250;
const TEXT_OUT: u64 = 1_500;
pub const TOKENS_A_SECOND: u64 = 25;

/// Every input token is priced as sound, the only input listed, so text such as the vocabulary is
/// never priced low. Rounded up to the next millionth of a dollar.
pub fn cost(usage: &Usage) -> Dollars {
    let prompt = side(
        usage.prompt_token_count,
        &usage.prompt_tokens_details,
        |_| SOUND_IN,
    );
    let tools = side(
        usage.tool_use_prompt_token_count,
        &usage.tool_use_prompt_tokens_details,
        |_| SOUND_IN,
    );
    let response = side(
        usage.response_token_count,
        &usage.response_tokens_details,
        |_| TEXT_OUT,
    );
    let thoughts = usage.thoughts_token_count.saturating_mul(TEXT_OUT);
    hundredths(
        prompt
            .saturating_add(tools)
            .saturating_add(response)
            .saturating_add(thoughts),
    )
}

/// For when no usage report comes: the sound heard, and the text tokens heard back.
pub fn estimate(sound: Duration, text_tokens: u64) -> Dollars {
    let millis = u64::try_from(sound.as_millis()).unwrap_or(u64::MAX);
    let sound_tokens = millis.saturating_mul(TOKENS_A_SECOND).div_ceil(1_000);
    hundredths(
        sound_tokens
            .saturating_mul(SOUND_IN)
            .saturating_add(text_tokens.saturating_mul(TEXT_OUT)),
    )
}

const fn hundredths(of_a_millionth: u64) -> Dollars {
    Dollars::from_micros(of_a_millionth.div_ceil(100))
}
