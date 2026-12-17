//! Setup messages checked against the shape in the provider's transcription guide.

use dove_models::gemini::ear::{Detection, MODEL, Mode, Setup, SetupError, VOCABULARY_LIMIT};
use serde_json::{Value, json};

fn sent(setup: &Setup) -> Value {
    serde_json::from_str(&setup.message()).unwrap_or_else(|e| panic!("not JSON: {e}"))
}

fn built(builder: dove_models::gemini::ear::SetupBuilder) -> Setup {
    builder.build().unwrap_or_else(|e| panic!("refused: {e}"))
}

#[test]
fn by_default_it_hears_word_for_word_in_any_language_with_the_providers_own_detection() {
    let setup = built(Setup::builder(MODEL));
    assert_eq!(setup.mode(), Mode::Verbatim);
    assert_eq!(setup.detection(), Detection::Automatic);
    assert_eq!(
        sent(&setup),
        json!({ "setup": {
            "model": "models/gemini-transcribe-live-1",
            "generationConfig": { "responseModalities": ["TEXT"] },
            "inputAudioTranscription": { "mode": "VERBATIM" },
        }})
    );
}

#[test]
fn push_to_talk_turns_the_providers_detection_off_and_smart_is_only_when_asked() {
    let setup = built(
        Setup::builder(MODEL)
            .languages(["en-US", "fr-FR"])
            .vocabulary(["Priya Raman", "Ortiz"])
            .mode(Mode::Smart)
            .detection(Detection::Manual),
    );
    assert_eq!(
        sent(&setup),
        json!({ "setup": {
            "model": "models/gemini-transcribe-live-1",
            "generationConfig": { "responseModalities": ["TEXT"] },
            "realtimeInputConfig": { "automaticActivityDetection": { "disabled": true } },
            "inputAudioTranscription": {
                "languageCodes": ["en-US", "fr-FR"],
                "customVocabulary": ["Priya Raman", "Ortiz"],
                "mode": "SMART",
            },
        }})
    );
}

#[test]
fn hybrid_detection_sends_the_same_setup_as_automatic() {
    let automatic = built(Setup::builder(MODEL)).message();
    let hybrid = built(Setup::builder(MODEL).detection(Detection::Hybrid)).message();
    assert_eq!(automatic, hybrid);
}

#[test]
fn nothing_but_hearing_is_ever_set_up() {
    let message = built(Setup::builder(MODEL).detection(Detection::Manual)).message();
    for absent in [
        "tools",
        "systemInstruction",
        "outputAudioTranscription",
        "contextWindowCompression",
        "sessionResumption",
        "AUDIO",
    ] {
        assert!(!message.contains(absent), "{absent}");
    }
}

#[test]
fn vocabulary_is_trimmed_repeated_terms_count_once_and_empty_ones_go() {
    let setup = built(Setup::builder(MODEL).vocabulary([
        "  Priya   Raman ",
        "ortiz",
        "",
        "   ",
        "Ortiz",
        "priya raman",
    ]));
    assert_eq!(setup.vocabulary(), ["Priya Raman", "ortiz"]);
}

#[test]
fn vocabulary_keeps_the_first_thousand_distinct_terms() {
    let terms: Vec<String> = (0..VOCABULARY_LIMIT + 5)
        .map(|n| format!("term{n}"))
        .collect();
    let setup = built(Setup::builder(MODEL).vocabulary(terms.iter().map(String::as_str)));
    assert_eq!(setup.vocabulary().len(), VOCABULARY_LIMIT);
    assert_eq!(
        setup.vocabulary().first().map(String::as_str),
        Some("term0")
    );
    assert_eq!(
        setup.vocabulary().last().map(String::as_str),
        Some("term999")
    );
}

#[test]
fn language_codes_are_checked_trimmed_and_counted_once() {
    let setup = built(Setup::builder(MODEL).languages([" en-US", "en-us", "zh-Hant-TW", "yue"]));
    assert_eq!(setup.languages(), ["en-US", "zh-Hant-TW", "yue"]);
    for bad in [
        "",
        "e",
        "english",
        "en_US",
        "en-",
        "en-toolongsubtag",
        "e1-US",
    ] {
        assert_eq!(
            Setup::builder(MODEL).languages([bad]).build(),
            Err(SetupError::Language(bad.to_owned())),
            "{bad}"
        );
    }
}

#[test]
fn a_model_name_that_cannot_be_one_is_refused() {
    for bad in ["", "models/x", "Gemini", "a b"] {
        assert_eq!(Setup::builder(bad).build(), Err(SetupError::Model), "{bad}");
    }
}
