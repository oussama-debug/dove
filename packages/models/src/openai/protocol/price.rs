//! What one response cost, from the usage reported with it.
//!
//! Standard-tier prices for the model, in dollars per million tokens for prompts up to 272K input
//! tokens, as listed on <https://developers.openai.com/api/docs/pricing>, read 2026-12-17: input
//! 1.00, cached input 0.05, cache write 1.25 (30 minutes) or 2.50 (12 hours), output 5.00. The fast
//! tier doubles every rate and flex halves it. A prompt over 272K input tokens doubles the input rates
//! and makes output 1.5 times dearer, for the whole response. A dollar per million tokens is a
//! millionth of a dollar per token, so the rates below are in thousandths of a millionth of a dollar
//! per token.

use dove_agent::ports::Dollars;

use crate::openai::protocol::wire::{Served, Usage};

const INPUT: u64 = 1_000;
const CACHED: u64 = 50;
const WRITE_30M: u64 = 1_250;
const WRITE_12H: u64 = 2_500;
const OUTPUT: u64 = 5_000;
const LONG_PROMPT: u64 = 272_000;

/// The decider's prices, as its guide lists them: input 0.10, cache reads 0.01, cache writes 0.125;
/// its output is free.
const DECIDE_INPUT: u64 = 100;
const DECIDE_CACHED: u64 = 10;
const DECIDE_WRITE: u64 = 125;

/// Rounded up to the next millionth of a dollar. Cache writes the report does not split by how long
/// they last, and a tier it does not name, cost the dearest rate, so the running sum is never low.
pub fn cost(usage: &Usage, served: Option<&Served>) -> Dollars {
    let (times, per) = match served {
        Some(Served::Standard) => (1, 1),
        Some(Served::Flex) => (1, 2),
        Some(Served::Fast | Served::Other(_)) | None => (2, 1),
    };
    let long = usage.input_tokens > LONG_PROMPT;
    let (input_times, output_times, output_per) = if long { (2, 3, 2) } else { (1, 1, 1) };
    let input = |rate: u64| rate * times * input_times / per;
    let output = OUTPUT * times * output_times / (per * output_per);

    let details = usage.input_tokens_details.unwrap_or_default();
    let writes = details.cache_write_tokens_details.unwrap_or_default();
    let split = writes.ttl_30m_tokens.saturating_add(writes.ttl_12h_tokens);
    let long_writes = details
        .cache_write_tokens
        .saturating_sub(split)
        .saturating_add(writes.ttl_12h_tokens);
    let uncached = usage
        .input_tokens
        .saturating_sub(details.cached_tokens)
        .saturating_sub(details.cache_write_tokens);

    let thousandths = [
        (uncached, input(INPUT)),
        (details.cached_tokens, input(CACHED)),
        (writes.ttl_30m_tokens, input(WRITE_30M)),
        (long_writes, input(WRITE_12H)),
        (usage.output_tokens, output),
    ]
    .into_iter()
    .fold(0_u64, |sum, (tokens, rate)| {
        sum.saturating_add(tokens.saturating_mul(rate))
    });
    Dollars::from_micros(thousandths.div_ceil(1_000))
}

/// What one decision cost, rounded up to the next millionth of a dollar. Cached and written tokens
/// are counted in the input too.
pub fn decision_cost(usage: &Usage) -> Dollars {
    let details = usage.input_tokens_details.unwrap_or_default();
    let uncached = usage
        .input_tokens
        .saturating_sub(details.cached_tokens)
        .saturating_sub(details.cache_write_tokens);
    let thousandths = [
        (uncached, DECIDE_INPUT),
        (details.cached_tokens, DECIDE_CACHED),
        (details.cache_write_tokens, DECIDE_WRITE),
    ]
    .into_iter()
    .fold(0_u64, |sum, (tokens, rate)| {
        sum.saturating_add(tokens.saturating_mul(rate))
    });
    Dollars::from_micros(thousandths.div_ceil(1_000))
}
