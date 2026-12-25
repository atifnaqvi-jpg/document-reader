//! P3.11.4 — read aloud (design D5).
//!
//! Local text-to-speech through the OS speech engine: no network, no accounts. The engine sits
//! behind [`SpeechEngine`] so the reading path can be driven by a fake in tests; the shipping
//! [`OsSpeechEngine`] speaks through the Windows speech synthesizer (SAPI) in a child process,
//! so a long page never blocks the IPC thread and stopping is a kill.

use std::sync::Arc;

use crate::model::AppError;

/// One utterance transport: the OS speech engine, or a fake in a test.
pub trait SpeechEngine: Send + Sync {
    /// Begins reading `text` aloud, replacing any utterance in progress.
    fn speak(&self, text: &str) -> Result<(), AppError>;
    /// Stops any utterance in progress. A no-op when nothing is being read.
    fn stop(&self) -> Result<(), AppError>;
}

/// The process-wide read-aloud seam the commands call.
pub struct SpeechService {
    engine: Arc<dyn SpeechEngine>,
}

impl SpeechService {
    pub fn new(engine: Arc<dyn SpeechEngine>) -> Self {
        Self { engine }
    }

    /// Reads `text` aloud. Blank text is refused here rather than handed to the OS, which would
    /// look like a silent success for a page with no text layer.
    pub fn speak(&self, text: &str) -> Result<(), AppError> {
        let text = text.trim();
        if text.is_empty() {
            return Err(AppError::Other(
                "this page has no text to read aloud".to_string(),
            ));
        }
        self.engine.speak(text)
    }

    pub fn stop(&self) -> Result<(), AppError> {
        self.engine.stop()
    }
}

#[cfg(windows)]
mod windows_engine {
    use super::*;
    use std::io::Read;
    use std::io::Write;
    use std::os::windows::process::CommandExt;
    use std::process::{Child, Command, ExitStatus, Stdio};
    use std::sync::{Mutex, OnceLock};
    use std::time::Duration;

    /// Keeps the console window of the child process hidden.
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    const SPEAK_SCRIPT: &str = "Add-Type -AssemblyName System.Speech; \
        $s = New-Object System.Speech.Synthesis.SpeechSynthesizer; \
        $s.Speak([System.IO.File]::ReadAllText($env:DOCUPRO_SPEECH_TEXT, [System.Text.Encoding]::UTF8))";
    const VOICE_SCRIPT: &str = "Add-Type -AssemblyName System.Speech; \
        $s = New-Object System.Speech.Synthesis.SpeechSynthesizer; \
        Write-Output ($s.GetInstalledVoices()).Count";

    struct Utterance {
        child: Child,
        /// The persisted UTF-8 text file the child reads; removed when the utterance ends.
        text: std::path::PathBuf,
    }

    impl Drop for Utterance {
        fn drop(&mut self) {
            let _ = std::fs::remove_file(&self.text);
        }
    }

    pub struct OsSpeechEngine {
        current: Mutex<Option<Utterance>>,
        voices: OnceLock<Result<(), String>>,
    }

    impl OsSpeechEngine {
        pub fn new() -> Self {
            Self {
                current: Mutex::new(None),
                voices: OnceLock::new(),
            }
        }
    }

    impl Default for OsSpeechEngine {
        fn default() -> Self {
            Self::new()
        }
    }

    impl SpeechEngine for OsSpeechEngine {
        fn speak(&self, text: &str) -> Result<(), AppError> {
            stop_current(&self.current);
            if let Err(message) = self.voices.get_or_init(check_voices) {
                return Err(AppError::Other(message.clone()));
            }
            // The text goes through a temp FILE, and the file must be CLOSED before the
            // child starts: a `NamedTempFile` keeps the handle open for its lifetime, and on
            // Windows the child's `[System.IO.File]::ReadAllText` is refused with "the process
            // cannot access the file ... because it is being used by another process" (the
            // 1.9.0 hand test, 2026-12-25). Persist the file (closing it) and hand the child
            // the path; it is removed when the utterance ends.
            let mut file = tempfile::Builder::new()
                .prefix("docupro-speech-")
                .suffix(".txt")
                .tempfile()
                .map_err(|error| {
                    AppError::Other(format!("could not prepare read-aloud text: {error}"))
                })?;
            file.write_all(text.as_bytes())
                .and_then(|_| file.flush())
                .map_err(|error| {
                    AppError::Other(format!("could not write read-aloud text: {error}"))
                })?;
            // `into_temp_path` drops the `File` handle (so the child can open the file) and
            // `keep` stops the TempPath from deleting it; the Utterance removes it on drop.
            let path = file.into_temp_path().keep().map_err(|error| {
                AppError::Other(format!("could not keep read-aloud text: {error}"))
            })?;
            let text_path = path.to_string_lossy().to_string();
            let mut child = Command::new("powershell.exe")
                .args(["-NoProfile", "-Command", SPEAK_SCRIPT])
                .env("DOCUPRO_SPEECH_TEXT", &text_path)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::piped())
                .creation_flags(CREATE_NO_WINDOW)
                .spawn()
                .map_err(|error| {
                    AppError::Other(format!(
                        "could not start the Windows speech engine: {error}"
                    ))
                })?;

            // Drain stderr on its own thread so a chatty child can never block on a full pipe.
            // The 1.9.0 hand test (2026-12-25) found read aloud silent on a machine whose
            // PowerShell speaks: the child's stderr was `Stdio::null()`, so a PowerShell error
            // was invisible and the call returned Ok. Capture it and wait for the child: a
            // non-zero exit or any stderr is reported with the child's own words.
            let mut stderr_pipe = child.stderr.take();
            let stderr = std::thread::spawn(move || {
                let mut bytes = Vec::new();
                if let Some(pipe) = stderr_pipe.as_mut() {
                    let _ = pipe.read_to_end(&mut bytes);
                }
                String::from_utf8_lossy(&bytes).trim().to_string()
            });

            {
                let mut guard = self
                    .current
                    .lock()
                    .map_err(|_| AppError::Other("speech state lock poisoned".to_string()))?;
                *guard = Some(Utterance {
                    child,
                    text: path.clone(),
                });
            }

            // Wait for the utterance to finish, polling so `stop()` can take and kill it.
            enum Poll {
                Stopped,
                Running,
                Exited(ExitStatus),
                Failed(String),
            }
            let status = loop {
                let polled = {
                    let mut guard = match self.current.lock() {
                        Ok(guard) => guard,
                        Err(poisoned) => poisoned.into_inner(),
                    };
                    match guard.as_mut() {
                        Some(utterance) => match utterance.child.try_wait() {
                            Ok(Some(status)) => {
                                guard.take();
                                Poll::Exited(status)
                            }
                            Ok(None) => Poll::Running,
                            Err(error) => Poll::Failed(error.to_string()),
                        },
                        // `stop()` took the utterance: the user asked for it to stop.
                        None => Poll::Stopped,
                    }
                };
                match polled {
                    Poll::Stopped => return Ok(()),
                    Poll::Running => std::thread::sleep(Duration::from_millis(40)),
                    Poll::Exited(status) => break status,
                    Poll::Failed(error) => {
                        return Err(AppError::Other(format!(
                            "could not check the Windows speech engine: {error}"
                        )));
                    }
                }
            };

            let message = stderr.join().unwrap_or_default();
            if status.success() && message.is_empty() {
                Ok(())
            } else {
                Err(AppError::Other(format!(
                    "the Windows speech engine failed ({status}): {message}"
                )))
            }
        }

        fn stop(&self) -> Result<(), AppError> {
            stop_current(&self.current);
            Ok(())
        }
    }

    impl Drop for OsSpeechEngine {
        fn drop(&mut self) {
            stop_current(&self.current);
        }
    }

    fn stop_current(current: &Mutex<Option<Utterance>>) {
        let mut guard = match current.lock() {
            Ok(guard) => guard,
            Err(poisoned) => poisoned.into_inner(),
        };
        if let Some(mut utterance) = guard.take() {
            let _ = utterance.child.kill();
            let _ = utterance.child.wait();
        }
    }

    fn check_voices() -> Result<(), String> {
        let output = Command::new("powershell.exe")
            .args(["-NoProfile", "-Command", VOICE_SCRIPT])
            .stdin(Stdio::null())
            .creation_flags(CREATE_NO_WINDOW)
            .output()
            .map_err(|error| format!("could not start the Windows speech engine: {error}"))?;
        if !output.status.success() {
            return Err(format!(
                "the Windows speech engine could not be queried: {}",
                String::from_utf8_lossy(&output.stderr).trim()
            ));
        }
        let count: usize = String::from_utf8_lossy(&output.stdout)
            .trim()
            .parse()
            .unwrap_or(0);
        if count == 0 {
            return Err("no speech voices are installed on this Windows system".to_string());
        }
        Ok(())
    }
}

#[cfg(windows)]
pub use windows_engine::OsSpeechEngine;

#[cfg(not(windows))]
mod stub_engine {
    use super::*;

    /// The shipping app is Windows-only; elsewhere the engine explains the refusal rather than
    /// pretending a page was read.
    pub struct OsSpeechEngine;

    impl OsSpeechEngine {
        pub fn new() -> Self {
            Self
        }
    }

    impl Default for OsSpeechEngine {
        fn default() -> Self {
            Self::new()
        }
    }

    impl SpeechEngine for OsSpeechEngine {
        fn speak(&self, _text: &str) -> Result<(), AppError> {
            Err(AppError::Other(
                "read aloud uses the Windows speech engine and is not available on this platform"
                    .to_string(),
            ))
        }

        fn stop(&self) -> Result<(), AppError> {
            Ok(())
        }
    }
}

#[cfg(not(windows))]
pub use stub_engine::OsSpeechEngine;
