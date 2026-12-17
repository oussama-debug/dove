use anyhow::{Result, bail};
use dove_contract::value::ApiKey;
use dove_models::openai::{ADDRESS, upgrade};

const MADE_UP_KEY: &str = "made-up-key-0123456789";

#[test]
fn the_key_travels_as_a_sensitive_bearer_header_and_never_in_the_address() -> Result<()> {
    let key = ApiKey::try_from(MADE_UP_KEY.to_owned())?;
    let Ok(request) = upgrade(&key) else {
        bail!("no request");
    };
    assert_eq!(request.uri().to_string(), ADDRESS);
    let Some(header) = request.headers().get("authorization") else {
        bail!("no key header");
    };
    assert_eq!(
        header.to_str().ok(),
        Some(format!("Bearer {MADE_UP_KEY}").as_str())
    );
    assert!(header.is_sensitive());
    assert!(!request.uri().to_string().contains(MADE_UP_KEY));
    assert!(!format!("{request:?}").contains(MADE_UP_KEY));
    Ok(())
}
