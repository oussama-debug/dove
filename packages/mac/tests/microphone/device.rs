use cpal::ErrorKind;
use dove_agent::ports::MicrophoneError;
use dove_mac::trouble;

#[test]
fn glitches_go_on_and_everything_else_ends_the_sound() {
    let kinds = [
        (ErrorKind::Xrun, None),
        (ErrorKind::DeviceChanged, None),
        (ErrorKind::RealtimeDenied, None),
        (
            ErrorKind::PermissionDenied,
            Some(MicrophoneError::NotAllowed),
        ),
        (
            ErrorKind::DeviceNotAvailable,
            Some(MicrophoneError::NoDevice),
        ),
        (ErrorKind::DeviceBusy, Some(MicrophoneError::Unavailable)),
        (
            ErrorKind::HostUnavailable,
            Some(MicrophoneError::Unavailable),
        ),
        (ErrorKind::InvalidInput, Some(MicrophoneError::Unavailable)),
        (
            ErrorKind::ResourceExhausted,
            Some(MicrophoneError::Unavailable),
        ),
        (
            ErrorKind::StreamInvalidated,
            Some(MicrophoneError::Unavailable),
        ),
        (
            ErrorKind::UnsupportedConfig,
            Some(MicrophoneError::Unavailable),
        ),
        (
            ErrorKind::UnsupportedOperation,
            Some(MicrophoneError::Unavailable),
        ),
    ];
    for (kind, ending) in kinds {
        assert_eq!(trouble(kind), ending, "{kind:?}");
    }
}
