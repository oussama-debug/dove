use dove_agent::ports::{Captured, MicrophoneError};

#[test]
fn captured_sound_shows_only_its_length() {
    assert_eq!(
        format!("{:?}", Captured::Sound(vec![7; 1600])),
        "Sound(1600 bytes)"
    );
    assert_eq!(
        format!("{:?}", Captured::Failed(MicrophoneError::NotAllowed)),
        "Failed(NotAllowed)"
    );
}
