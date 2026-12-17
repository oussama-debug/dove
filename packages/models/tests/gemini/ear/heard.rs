//! Server messages written from the provider's transcription guide, not recorded from the provider.

use dove_models::gemini::ear::{Event, Heard, Mode, Transcript, read};

fn interim(text: &str) -> Heard {
    Heard::Interim(text.to_owned())
}

fn last(text: &str) -> Heard {
    Heard::Final {
        text: text.to_owned(),
        language: None,
    }
}

fn folded(mode: Mode, heard: Vec<Heard>) -> Transcript {
    let mut transcript = Transcript::new(mode);
    for piece in heard {
        transcript.hear(piece);
    }
    transcript
}

#[test]
fn interim_and_final_words_are_read_with_the_language() {
    let message = r#"{ "serverContent": {
        "interimInputTranscription": { "text": "open the rep" },
        "inputTranscription": { "text": "Open the report", "languageCode": "en-US" },
        "turnComplete": true,
        "mood": "new field"
    }}"#;
    assert_eq!(
        read(message),
        Some(vec![
            Event::Heard(interim("open the rep")),
            Event::Heard(Heard::Final {
                text: "Open the report".to_owned(),
                language: Some("en-US".to_owned()),
            }),
            Event::TurnOver,
        ])
    );
}

#[test]
fn a_final_with_no_text_is_an_emptied_transcript_and_an_empty_interim_is_nothing() {
    let message = r#"{ "serverContent": {
        "interimInputTranscription": { "text": "" },
        "inputTranscription": { "languageCode": "" },
        "generationComplete": true
    }}"#;
    assert_eq!(
        read(message),
        Some(vec![Event::Heard(last("")), Event::TurnOver])
    );
}

#[test]
fn setup_going_away_and_usage_are_read_and_the_unknown_is_skipped() {
    assert_eq!(read(r#"{ "setupComplete": {} }"#), Some(vec![Event::Ready]));
    assert_eq!(
        read(r#"{ "goAway": { "timeLeft": "5s" } }"#),
        Some(vec![Event::GoAway])
    );
    assert!(matches!(
        read(r#"{ "usageMetadata": { "promptTokenCount": 25 } }"#).as_deref(),
        Some([Event::Usage(usage)]) if usage.prompt_token_count == 25
    ));
    for skipped in [
        r#"{ "voiceActivity": { "type": "ACTIVITY_START" } }"#,
        r#"{ "serverContent": { "inputTranscription": "not an object" } }"#,
        "{}",
    ] {
        assert_eq!(read(skipped), Some(Vec::new()), "{skipped}");
    }
    assert_eq!(read("not json"), None);
    assert_eq!(read("[1]"), None);
}

#[test]
fn heard_words_are_never_printed() {
    let shown = format!(
        "{:?} {:?}",
        interim("my secret"),
        Heard::Final {
            text: "my secret".to_owned(),
            language: Some("en-US".to_owned()),
        }
    );
    assert!(!shown.contains("secret"), "{shown}");
    let transcript = folded(Mode::Verbatim, vec![last("my secret")]);
    assert!(!format!("{transcript:?}").contains("secret"));
}

#[test]
fn interims_that_are_the_whole_utterance_so_far_replace_each_other() {
    let transcript = folded(
        Mode::Verbatim,
        vec![
            interim("Open"),
            interim("Open the rep"),
            interim("Open the repo"),
            interim("Open the report now"),
        ],
    );
    assert_eq!(transcript.interim(), "Open the report now");
    assert_eq!(transcript.text(), "Open the report now");
}

#[test]
fn interims_that_are_only_the_next_piece_are_joined_as_they_came() {
    let transcript = folded(
        Mode::Verbatim,
        vec![
            interim("Open"),
            interim(" the rep"),
            interim("ort"),
            interim(" now"),
        ],
    );
    assert_eq!(transcript.interim(), "Open the report now");
}

#[test]
fn word_for_word_finals_add_up_and_clear_the_interim() {
    let transcript = folded(
        Mode::Verbatim,
        vec![
            interim("Open the rep"),
            last("Open the report"),
            interim("and go"),
            Heard::Final {
                text: "and go to the news".to_owned(),
                language: Some("en-US".to_owned()),
            },
            last(""),
            interim("then"),
        ],
    );
    assert_eq!(transcript.settled(), "Open the report and go to the news");
    assert_eq!(transcript.interim(), "then");
    assert_eq!(transcript.text(), "Open the report and go to the news then");
    assert_eq!(transcript.language(), Some("en-US"));
}

#[test]
fn smart_finals_replace_the_whole_text_and_an_empty_one_clears_it() {
    let mut transcript = folded(
        Mode::Smart,
        vec![last("Buy milk."), last("Buy milk and eggs.")],
    );
    assert_eq!(transcript.settled(), "Buy milk and eggs.");
    transcript.hear(interim("delete everything"));
    transcript.hear(last(""));
    assert_eq!(transcript.settled(), "");
    assert_eq!(transcript.text(), "");
}
