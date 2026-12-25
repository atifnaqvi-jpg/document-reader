//! P3.11.4 — read aloud.
//!
//! The OS speech engine sits behind the `SpeechEngine` seam so the reading path can be driven by
//! a fake: the same test proves the page's text is handed to the engine, that an empty page is
//! refused before the OS is asked, and that stopping reaches the engine.

use document_reader_lib::model::AppError;
use document_reader_lib::speech::{SpeechEngine, SpeechService};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

#[derive(Default)]
struct FakeSpeech {
    spoken: Mutex<Vec<String>>,
    stops: AtomicUsize,
    failure: Mutex<Option<String>>,
}

impl SpeechEngine for FakeSpeech {
    fn speak(&self, text: &str) -> Result<(), AppError> {
        if let Some(message) = self.failure.lock().expect("failure lock").take() {
            return Err(AppError::Other(message));
        }
        self.spoken
            .lock()
            .expect("spoken lock")
            .push(text.to_string());
        Ok(())
    }

    fn stop(&self) -> Result<(), AppError> {
        self.stops.fetch_add(1, Ordering::SeqCst);
        Ok(())
    }
}

fn service() -> (Arc<FakeSpeech>, SpeechService) {
    let fake = Arc::new(FakeSpeech::default());
    let engine: Arc<dyn SpeechEngine> = fake.clone();
    (fake, SpeechService::new(engine))
}

#[test]
fn read_aloud_hands_the_page_text_to_the_speech_engine() {
    let (fake, speech) = service();
    speech
        .speak("  The first page read aloud.\n")
        .expect("the fake engine accepts the text");
    assert_eq!(
        fake.spoken.lock().expect("spoken lock").as_slice(),
        ["The first page read aloud."]
    );
}

#[test]
fn an_empty_page_is_refused_without_calling_the_speech_engine() {
    let (fake, speech) = service();
    for blank in ["", "   ", "\n\t "] {
        let error = speech
            .speak(blank)
            .expect_err("a page with no text cannot be read aloud");
        assert!(
            error.to_string().to_lowercase().contains("text"),
            "the refusal must say there is no text: {error}"
        );
    }
    assert!(fake.spoken.lock().expect("spoken lock").is_empty());
}

#[test]
fn stopping_a_reading_reaches_the_speech_engine() {
    let (fake, speech) = service();
    speech.stop().expect("the fake engine stops");
    assert_eq!(fake.stops.load(Ordering::SeqCst), 1);
}

#[test]
fn an_os_speech_failure_is_reported_not_swallowed() {
    let (fake, speech) = service();
    *fake.failure.lock().expect("failure lock") =
        Some("no speech voices are installed".to_string());
    let error = speech
        .speak("Some page text")
        .expect_err("the engine's failure must reach the caller");
    assert!(error.to_string().contains("no speech voices are installed"));
}
