//! Server messages written from the API reference, not recorded from the provider.

use dove_models::gemini::{Event, read};

#[test]
fn a_message_the_reference_describes_is_read_in_order() {
    let message = r#"{
        "serverContent": { "outputTranscription": { "text": "Opening Jotter." }, "turnComplete": true },
        "usageMetadata": { "totalTokenCount": 3 }
    }"#;
    let Some(events) = read(message) else {
        panic!("not read")
    };
    assert!(matches!(
        events.as_slice(),
        [Event::Content { heard: None, said: Some(said), voiced: false, turn_complete: true, interrupted: false }, Event::Usage(_)] if said == "Opening Jotter."
    ));
}

#[test]
fn a_handle_counts_only_when_the_session_can_be_resumed() {
    let resumable =
        r#"{ "sessionResumptionUpdate": { "newHandle": "made-up-handle", "resumable": true } }"#;
    assert_eq!(
        read(resumable),
        Some(vec![Event::Handle(Some("made-up-handle".to_owned()))])
    );
    let not_now =
        r#"{ "sessionResumptionUpdate": { "newHandle": "made-up-handle", "resumable": false } }"#;
    assert_eq!(read(not_now), Some(vec![Event::Handle(None)]));
    let empty = r#"{ "sessionResumptionUpdate": { "resumable": true } }"#;
    assert_eq!(read(empty), Some(vec![Event::Handle(None)]));
}

#[test]
fn what_the_reference_does_not_describe_is_skipped_and_only_non_json_is_refused() {
    let skipped = [
        (r#"{ "somethingNew": {} }"#, Vec::new()),
        (r#"{}"#, Vec::new()),
        (
            r#"{ "serverContent": { "turnComplete": "yes" } }"#,
            Vec::new(),
        ),
        (
            r#"{ "serverContent": { "turnComplete": true, "mood": "happy" } }"#,
            vec![Event::Content {
                heard: None,
                said: None,
                voiced: false,
                turn_complete: true,
                interrupted: false,
            }],
        ),
    ];
    for (message, events) in skipped {
        assert_eq!(read(message), Some(events), "{message}");
    }
    assert_eq!(read("not json"), None);
    assert_eq!(read("[1, 2]"), None);
}

#[test]
fn the_persons_speech_as_the_provider_understood_it_is_read() {
    let message = r#"{ "serverContent": { "inputTranscription": { "text": "open notes" } } }"#;
    assert_eq!(
        read(message),
        Some(vec![Event::Content {
            heard: Some("open notes".to_owned()),
            said: None,
            voiced: false,
            turn_complete: false,
            interrupted: false,
        }])
    );
}
