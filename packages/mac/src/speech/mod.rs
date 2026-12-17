pub(crate) mod heard;

use std::sync::{Arc, Mutex, PoisonError, Weak};
use std::time::Duration;

use dove_agent::ports::{Heard, Speech, SpeechError};
use dove_contract::app::Permission;
use speech::{
    AudioBufferRecognitionRequest, AudioBufferRecognitionTask, RecognitionRequestOptions,
    RecognitionTaskEvent, SpeechRecognizer, Transcription,
};

use crate::speech::heard::{Once, Words, failure};

/// English for now.
const LOCALE: &str = "en-US";
/// Apple advises at most 100 phrases to help recognition.
const MOST_LIKELY: usize = 100;
/// After the microphone closes, the final words must come within this, or the run hears `Interrupted`.
const FINAL_WITHIN: Duration = Duration::from_secs(3);

type Hear = Arc<dyn Fn(Heard) + Send + Sync>;
type Slot = Arc<Mutex<Option<AudioBufferRecognitionTask>>>;

/// One recording: what was heard so far and whether its ending was told.
struct Recording {
    hear: Hear,
    words: Mutex<Words>,
    ended: Once,
}

impl Recording {
    fn end(&self, heard: Heard) {
        if self.ended.take() {
            (self.hear)(heard);
        }
    }

    fn update(&self, transcription: &Transcription) -> String {
        let mut timed = transcription
            .segments
            .iter()
            .filter(|segment| segment.duration > 0.0);
        let first = timed.clone().next().map(|segment| segment.timestamp);
        let last = timed
            .next_back()
            .map(|segment| segment.timestamp + segment.duration);
        let mut words = self.words.lock().unwrap_or_else(PoisonError::into_inner);
        words.update(&transcription.formatted_string, first.zip(last))
    }

    fn final_words(&self, text: String) {
        if text.is_empty() {
            self.end(Heard::Failed(SpeechError::NothingHeard));
        } else {
            self.end(Heard::Final(text));
        }
    }
}

/// On-device speech through `SFSpeechRecognizer`; the sound never leaves the Mac.
#[derive(Default)]
pub struct MacSpeech {
    task: Slot,
    recording: Option<Arc<Recording>>,
}

impl std::fmt::Debug for MacSpeech {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("MacSpeech")
    }
}

impl MacSpeech {
    pub fn new() -> Self {
        Self::default()
    }

    fn stop(&mut self) {
        if let Some(recording) = self.recording.take() {
            recording.ended.take();
        }
        let task = self
            .task
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
        if let Some(task) = task {
            task.cancel();
        }
    }
}

impl Speech for MacSpeech {
    fn start(
        &mut self,
        likely: &[String],
        hear: Box<dyn Fn(Heard) + Send + Sync>,
    ) -> Result<(), SpeechError> {
        self.stop();
        if !SpeechRecognizer::authorization_status().is_authorized() {
            return Err(SpeechError::NotAllowed(Permission::SpeechRecognition));
        }
        let recognizer =
            SpeechRecognizer::with_locale(LOCALE).map_err(|_| SpeechError::Unavailable)?;
        if !recognizer
            .supports_on_device_recognition()
            .map_err(|_| SpeechError::Unavailable)?
        {
            return Err(SpeechError::NoModel);
        }
        let options = RecognitionRequestOptions::new()
            .with_requires_on_device_recognition(true)
            .with_should_report_partial_results(true)
            .with_contextual_strings(likely.iter().take(MOST_LIKELY).map(String::as_str));
        let request = AudioBufferRecognitionRequest::new().with_options(options);
        let recording = Arc::new(Recording {
            hear: Arc::from(hear),
            words: Mutex::default(),
            ended: Once::default(),
        });
        let (heard, slot) = (Arc::clone(&recording), Arc::downgrade(&self.task));
        let task = recognizer
            .start_microphone_task(&request, move |event| on_event(&heard, &slot, event))
            .map_err(|error| start_failure(&error))?;
        *self.task.lock().unwrap_or_else(PoisonError::into_inner) = Some(task);
        self.recording = Some(recording);
        Ok(())
    }

    fn finish(&mut self) {
        if let Some(task) = self
            .task
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .as_ref()
        {
            task.end_audio();
        }
        if let Some(recording) = self.recording.as_ref().map(Arc::clone) {
            std::thread::spawn(move || {
                std::thread::sleep(FINAL_WITHIN);
                recording.end(Heard::Failed(SpeechError::Interrupted));
            });
        }
    }

    fn cancel(&mut self) {
        self.stop();
    }
}

impl Drop for MacSpeech {
    fn drop(&mut self) {
        self.stop();
    }
}

fn on_event(
    recording: &Recording,
    slot: &Weak<Mutex<Option<AudioBufferRecognitionTask>>>,
    event: RecognitionTaskEvent,
) {
    if recording.ended.is_taken() {
        return;
    }
    match event {
        RecognitionTaskEvent::DidHypothesizeTranscription(transcription) => {
            let text = recording.update(&transcription);
            if !text.is_empty() {
                (recording.hear)(Heard::Partial(text));
            }
        }
        RecognitionTaskEvent::DidFinishRecognition(result) => {
            let text = recording.update(&result.best_transcription);
            recording.final_words(text);
        }
        RecognitionTaskEvent::DidFinishSuccessfully(true) => {
            let text = recording
                .words
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .joined();
            recording.final_words(text);
        }
        RecognitionTaskEvent::DidFinishSuccessfully(false) => {
            let error = slot.upgrade().and_then(|slot| {
                let task = slot.lock().unwrap_or_else(PoisonError::into_inner);
                task.as_ref().and_then(AudioBufferRecognitionTask::error)
            });
            let error = error.map_or(SpeechError::Unavailable, |error| {
                failure(&error.domain, error.code)
            });
            recording.end(Heard::Failed(error));
        }
        RecognitionTaskEvent::WasCancelled => {
            recording.end(Heard::Failed(SpeechError::Interrupted))
        }
        RecognitionTaskEvent::DidDetectSpeech
        | RecognitionTaskEvent::FinishedReadingAudio
        | RecognitionTaskEvent::DidProcessAudioDuration(_) => {}
    }
}

fn start_failure(error: &speech::SpeechError) -> SpeechError {
    match error {
        speech::SpeechError::NotAuthorized(_) => {
            SpeechError::NotAllowed(Permission::SpeechRecognition)
        }
        speech::SpeechError::Framework(framework) => failure(&framework.domain, framework.code),
        speech::SpeechError::RecognizerUnavailable(_)
        | speech::SpeechError::AudioLoadFailed(_)
        | speech::SpeechError::RecognitionFailed(_)
        | speech::SpeechError::TimedOut(_)
        | speech::SpeechError::InvalidArgument(_)
        | speech::SpeechError::Unknown { .. }
        | _ => SpeechError::Unavailable,
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex, PoisonError};

    use dove_agent::ports::{Heard, SpeechError};

    use crate::speech::Recording;

    fn recording() -> (Recording, Arc<Mutex<Vec<String>>>) {
        let told = Arc::new(Mutex::new(Vec::new()));
        let sink = Arc::clone(&told);
        let hear = Arc::new(move |heard: Heard| {
            let line = match heard {
                Heard::Partial(words) => format!("partial {words}"),
                Heard::Final(words) => format!("final {words}"),
                Heard::Failed(error) => format!("failed {error:?}"),
            };
            sink.lock()
                .unwrap_or_else(PoisonError::into_inner)
                .push(line);
        });
        (
            Recording {
                hear,
                words: Mutex::default(),
                ended: crate::speech::heard::Once::default(),
            },
            told,
        )
    }

    #[test]
    fn a_recording_with_no_words_says_nothing_was_heard_never_an_empty_final() {
        let (recording, told) = recording();
        recording.final_words(String::new());
        recording.final_words("open notes".to_owned());
        assert_eq!(
            *told.lock().unwrap_or_else(PoisonError::into_inner),
            [format!("failed {:?}", SpeechError::NothingHeard)]
        );
    }

    #[test]
    fn final_words_are_told_once() {
        let (recording, told) = recording();
        recording.final_words("open notes".to_owned());
        recording.end(Heard::Failed(SpeechError::Interrupted));
        assert_eq!(
            *told.lock().unwrap_or_else(PoisonError::into_inner),
            ["final open notes"]
        );
    }
}
