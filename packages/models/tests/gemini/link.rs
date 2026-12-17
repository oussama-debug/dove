use dove_contract::value::ApiKey;
use dove_models::gemini::{ADDRESS, KEY_HEADER, request};

const MADE_UP_KEY: &str = "made-up-key-0123456789";

fn key() -> ApiKey {
    ApiKey::try_from(MADE_UP_KEY.to_owned())
        .unwrap_or_else(|e| panic!("the made-up key was refused: {e}"))
}

#[test]
fn the_key_travels_in_a_sensitive_header_and_never_in_the_address() {
    let request = request(&key()).unwrap_or_else(|e| panic!("no request: {e:?}"));
    assert_eq!(request.uri().to_string(), ADDRESS);
    assert!(!request.uri().to_string().contains(MADE_UP_KEY));
    let Some(header) = request.headers().get(KEY_HEADER) else {
        panic!("no key header")
    };
    assert_eq!(header.to_str().ok(), Some(MADE_UP_KEY));
    assert!(header.is_sensitive());
    assert!(!format!("{request:?}").contains(MADE_UP_KEY));
}
