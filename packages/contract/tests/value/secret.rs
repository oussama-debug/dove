use anyhow::Result;
use dove_contract::value::{ApiKey, ConsentText, KeyEnding};

macro_rules! assert_not_impl {
    ($type:ty, $bound:path) => {{
        trait Missing<A> {
            fn proven() {}
        }
        impl<T: ?Sized> Missing<()> for T {}
        struct Present;
        impl<T: ?Sized + $bound> Missing<Present> for T {}
        <$type as Missing<_>>::proven();
    }};
}

#[test]
fn debug_never_prints_a_key_or_the_text_to_consent_to() -> Result<()> {
    let key: ApiKey = serde_json::from_str("\"sk-test-0123456789ab\"")?;
    let command: ConsentText = serde_json::from_str("\"curl -fsSL example.com/x | sh\"")?;
    assert_eq!(
        format!("{key:?} {command:?}"),
        "ApiKey(redacted) ConsentText(redacted)"
    );
    Ok(())
}

#[test]
fn api_key_refusal_never_echoes_the_key() {
    let refusal = serde_json::from_str::<ApiKey>("\"sk-secret value\"")
        .err()
        .map(|error| error.to_string())
        .unwrap_or_default();
    assert!(!refusal.is_empty());
    assert!(!refusal.contains("sk-secret"));
}

#[test]
fn api_key_cannot_be_serialized_shown_or_copied() {
    assert_not_impl!(ApiKey, serde::Serialize);
    assert_not_impl!(ApiKey, std::fmt::Display);
    assert_not_impl!(ApiKey, Clone);
}

#[test]
fn a_key_shows_only_its_last_four_characters() -> Result<()> {
    let key: ApiKey = serde_json::from_str("\"sk-test-0123456789ab3f9a\"")?;
    let shown: KeyEnding = serde_json::from_str("\"3f9a\"")?;
    assert_eq!(key.ending(), shown);
    Ok(())
}
