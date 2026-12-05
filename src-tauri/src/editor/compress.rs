//! Compress/optimise through the bundled `qpdf` sidecar (P3.4, `docs/P3.4-ORGANIZE-COMPRESS-DESIGN.md`).
//!
//! ## Why a subprocess
//!
//! R4 refused a lopdf re-implementation of linearisation and object streams. What is left is the
//! four things that make calling a program safe, and each is owned explicitly here rather than
//! delegated to the defaults of `Command`:
//!
//! 1. **The signature gate** (D-O1, D-O10). A compress destroys an `Intact` signature: measured,
//!    qpdf copies `/ByteRange` verbatim while the file it writes is larger, so the signed range
//!    stops reaching EOF and the signature verifies nowhere. That case is **refused** — not warned,
//!    because a warning implies safe proceeding. An **already-`Damaged`** signature does not refuse
//!    (ruled Q1): it cannot be made worse, and refusing would leave the user unable to repair the
//!    file. That case succeeds and **reports the pre-existing damage**.
//! 2. **Temp-and-rename** (D-O2). Measured: a `/Pages` loop leaves a **0-byte file** at the output
//!    path. So the user's own path is never qpdf's output path — the child writes to a sibling temp
//!    file, and the temp is renamed into place only after a verified verdict.
//! 3. **The deadline** (D-O3). qpdf has no timeout flag, so the bound is ours. On expiry the child
//!    is killed and the caller gets a typed timeout.
//! 4. **The exit-code map** (D-O4). 0 is silent success, 3 is success *with a repair note*, 2 is
//!    failure. Treating 3 as failure refuses documents qpdf repaired; treating it as 0 hides the
//!    repair.
//!
//! ## What this module deliberately does not do
//!
//! It does not resolve `qpdf` through `PATH`. D-O3 forbids it: a `PATH`-resolved `qpdf` is a
//! search-order hijack, and the point of bundling is that the binary is the one we shipped.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use crate::editor::signature::badge::Integrity;
use crate::editor::signature::verify;
use crate::model::AppError;

/// The wall-clock bound on one qpdf run.
///
/// Measured reference (design §3.3): a 400-page document full-compressed in **0.19 s** at ~10 MB
/// RSS; the 16 MB decompression bomb in **0.12 s**. This bound is ~300x the slowest measured real
/// case, so it fires on pathology rather than on work. It exists at all because qpdf offers no
/// timeout of its own, and without it a hang holds a worker thread forever.
pub const DEFAULT_DEADLINE: Duration = Duration::from_secs(60);

/// How often the wait checks whether the child has exited.
///
/// 25 ms against a 60 s deadline is at most 2400 wakeups over the whole bound, and a real document
/// finishes in 0.19 s — about 8 wakeups. A thread per child would cost a thread per compress to
/// save those eight sleeps, and would leave the timeout path without the handle it needs to kill.
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// The compress options the UI exposes.
///
/// A struct rather than a boolean parameter: `compress(bytes, true)` says nothing at a call site
/// about what is true, and the one option here changes pixels irreversibly.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Options {
    /// Pass `--optimize-images`: a **lossy** Flate→JPEG transcode at unchanged dimensions.
    ///
    /// Off by default, by ruling (Q2). §1.6 measured one 600×600 image going 443,162 B → 71,377 B
    /// with its pixel dimensions unchanged: this is where the visible size win comes from, and it
    /// cannot be undone. The UI calls it "lossy image compression (JPEG)" and must not imply that
    /// resolution is reduced, because qpdf has no resampling option at all (R10).
    pub optimize_images: bool,
}

impl Options {
    /// The qpdf flags for these options, in a fixed order.
    ///
    /// Fixed order so a test can assert the exact argument vector. Both the signature gate and the
    /// temp-file rule are claims about *what qpdf was asked to do*, and an option that quietly
    /// stopped being passed would otherwise be invisible.
    pub fn flags(&self) -> Vec<&'static str> {
        let mut flags = vec![
            "--linearize",
            "--object-streams=generate",
            "--compress-streams=y",
            "--recompress-flate",
            "--compression-level=9",
        ];
        if self.optimize_images {
            flags.push("--optimize-images");
        }
        flags
    }
}

/// What a compress did, for the UI to report.
///
/// Every number is measured from the files, never inferred from the flags. A result that reported
/// "optimised" because a flag was set would be a claim about intent rather than about the output —
/// and the design's §8.2 warns that two of the three effects are invisible, so the numbers and the
/// disclosure are the only honest report.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Compressed {
    /// Byte length before the compress.
    pub before: u64,
    /// Byte length after, as written.
    pub after: u64,
    /// Whether `--optimize-images` was passed.
    pub optimize_images: bool,
    /// The signing certificate's subject when the input carried a signature we could read.
    pub signature_subject: Option<String>,
    /// The input signature's integrity, when the input carried a signature.
    pub input_integrity: Option<Integrity>,
    /// qpdf's own stderr when it exited 3, meaning it repaired something to produce the output.
    ///
    /// Surfaced rather than swallowed (D-O4): exit 3 means qpdf found a defect and worked around
    /// it, which is information the user should have. `None` on exit 0.
    pub repair_note: Option<String>,
}

impl Compressed {
    /// The disclosure for an input whose signature was already broken (D-O10, ruled Q1).
    ///
    /// A method rather than a plain field the caller could skip: `None` when there is nothing to
    /// disclose, and a complete sentence when there is. The UI renders this or reports nothing, so
    /// it cannot say "compressed" while silently dropping the damage notice.
    pub fn pre_existing_damage_notice(&self) -> Option<String> {
        if self.input_integrity != Some(Integrity::Damaged) {
            return None;
        }
        Some(match &self.signature_subject {
            Some(subject) => format!(
                "Compressed. The signature on this document was already damaged before this \
                 operation — the compress did not break it, and it could not have repaired it. \
                 Signed by: {subject}"
            ),
            None => "Compressed. The signature on this document was already damaged before this \
                     operation — the compress did not break it, and it could not have repaired it."
                .to_string(),
        })
    }

    /// The honest label for what the size win is, given whether images were re-encoded.
    ///
    /// §8.2 carried by instruction: the visible win is the lossy transcode, and linearization plus
    /// object-stream cleanup are invisible (lossless) gains. Saying only "smaller" would pass every
    /// size test while telling the user nothing true about what was lost.
    pub fn image_treatment(&self) -> &'static str {
        if self.optimize_images {
            "Images re-encoded as JPEG (lossy)"
        } else {
            "Images left untouched (lossless only)"
        }
    }
}

/// What the signature gate decided about an input.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Verdict {
    /// No `/ByteRange` at all: nothing to protect, nothing to disclose.
    Unsigned,
    /// A signature the verifier reads as `Intact` — **refuse the compress** (D-O1).
    Intact {
        subject: Option<String>,
        certification_level: Option<u8>,
    },
    /// A signature that is already broken. Compress, and report it (ruled Q1).
    AlreadyDamaged { subject: Option<String> },
    /// A `/ByteRange` exists but nothing recomputed it, so nothing can be claimed either way.
    ///
    /// Compressing is allowed and the reading is disclosed as *unchecked*. Calling this "damaged"
    /// would be a false accusation about the user's document; calling it "intact" would be a false
    /// promise about its signature.
    NotChecked { subject: Option<String> },
}

impl Verdict {
    /// Whether this verdict forbids the compress. Exactly `Intact`, by ruling Q1.
    pub fn refuses(&self) -> bool {
        matches!(self, Verdict::Intact { .. })
    }
}

/// Reads `bytes` and decides whether a compress may proceed.
pub fn signature_verdict(bytes: &[u8]) -> Result<Verdict, AppError> {
    let Some(reading) = verify::inspect(bytes)? else {
        return Ok(Verdict::Unsigned);
    };
    let subject = reading.signer.as_deref().and_then(subject_of);
    Ok(match reading.integrity {
        Integrity::Intact => Verdict::Intact {
            subject,
            certification_level: reading.certification_level,
        },
        Integrity::Damaged => Verdict::AlreadyDamaged { subject },
        Integrity::NotChecked => Verdict::NotChecked { subject },
    })
}

/// The user-facing refusal for an `Intact` signature (D-O1, design §5.1).
///
/// A sentence rather than a code, because the design's row 11 asserts the *words the user reads*:
/// naming the signer and both honest choices. A typed error with a generic message would pass a
/// "does it refuse?" test and still fail the user.
pub fn intact_refusal(verdict: &Verdict) -> Option<String> {
    let Verdict::Intact {
        subject,
        certification_level,
    } = verdict
    else {
        return None;
    };
    let mut text = String::from(
        "This document is digitally signed, and compressing it would break the signature. \
         DocuPro refuses rather than produce a file that looks signed and is not. Keep the \
         document signed and do not compress it, or remove the signature deliberately and then \
         compress.",
    );
    if let Some(subject) = subject {
        text.push_str(&format!(" Signed by: {subject}."));
    }
    if let Some(level) = certification_level {
        text.push_str(&format!(
            " This document is also certified at P={level}, which a compress would invalidate."
        ));
    }
    Some(text)
}

/// The subject line of a DER certificate, or `None` when it will not parse.
///
/// An unparseable certificate is not a reason to refuse a compress; it is a reason not to claim a
/// name. The refusal still names the *fact* of the signature.
fn subject_of(der: &[u8]) -> Option<String> {
    crate::editor::signature::trust::CertFacts::parse(der)
        .ok()
        .map(|facts| facts.subject)
}

/// Where the bundled compress engine lives: the program, and the directory its DLLs are in.
///
/// **The two are not the same directory, and that is the load-bearing detail of §3.4.** D-O12 puts
/// `qpdf.exe` in `externalBin` because it is a program, and the four DLLs in `resources/` because
/// they are data. In the installed layout those are different directories, so a launch that assumed
/// "the DLLs are beside the executable" would let `qpdf.exe` start and then fail to load
/// `qpdf30.dll`. Keeping the pair in one struct is what makes it impossible to pass one without the
/// other.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Sidecar {
    /// The `qpdf.exe` Tauri's sidecar plumbing resolved. Never `PATH` (D-O3).
    pub executable: PathBuf,
    /// The directory holding `qpdf30.dll` and the MSVC runtime. The child's working directory.
    ///
    /// Windows searches for a DLL in the application directory first, then the system directories,
    /// then the *current* directory. Setting this as the child's working directory is therefore a
    /// real resolution path rather than decoration -- and relying on it is why §3.4 says the launch
    /// "does not depend on that search order" being favourable.
    pub dll_directory: PathBuf,
}

impl Sidecar {
    /// Refuses clearly when the bundle is incomplete, rather than guessing a location.
    ///
    /// Both halves are checked here, so a build that shipped the exe but not its DLLs fails at the
    /// same moment as one that shipped neither -- instead of half working.
    pub fn resolve(
        executable: Option<PathBuf>,
        dll_directory: Option<PathBuf>,
    ) -> Result<Self, AppError> {
        let executable = executable.ok_or_else(|| {
            AppError::CompressUnavailable(
                "the bundled compress engine (qpdf) was not found beside the application; \
                 reinstall DocuPro, or report this if it happens after a clean install"
                    .to_string(),
            )
        })?;
        if !executable.is_file() {
            return Err(AppError::CompressUnavailable(format!(
                "the bundled compress engine is missing from {}",
                executable.display()
            )));
        }
        // Falls back to the executable's own directory, which is right for a development checkout
        // where `externalBin` copies everything into one place. A bundled install passes an explicit
        // directory, so this fallback never silently papers over a packaging mistake there.
        let dll_directory = dll_directory
            .or_else(|| executable.parent().map(Path::to_path_buf))
            .ok_or_else(|| {
                AppError::CompressUnavailable(
                    "the compress engine has no directory to run from".to_string(),
                )
            })?;
        if !dll_directory.is_dir() {
            return Err(AppError::CompressUnavailable(format!(
                "the compress engine's support files are missing from {}",
                dll_directory.display()
            )));
        }
        Ok(Self {
            executable,
            dll_directory,
        })
    }
}

/// Runs the sidecar over `input`, writing to a **sibling temp file**, and returns that temp file.
///
/// The sequence is D-O2's and the order is the point:
///
/// 1. the temp path is created in the input's own directory, so a later rename is same-volume and
///    therefore atomic on Windows;
/// 2. the user's path is never passed to qpdf as an output;
/// 3. exit 0 and exit 3 are both accepted; anything else fails;
/// 4. the temp must exist and be non-empty afterwards;
/// 5. only the caller renames it into place.
///
/// The returned [`TempOutput`] **is** the safety net: it unlinks itself on drop, including on a
/// panic, so a failure anywhere after this point cannot leave a stray temp beside the document.
/// `persist` is the only way it stops being temporary.
pub fn compress_into_temp(
    sidecar: &Sidecar,
    input: &Path,
    options: Options,
    deadline: Duration,
) -> Result<(TempOutput, Option<String>), AppError> {
    let parent = input
        .parent()
        .ok_or_else(|| AppError::Other("document has no parent directory".to_string()))?;

    let temp = TempOutput::new(parent)?;
    let repair_note = run_qpdf(sidecar, input, temp.path(), options, deadline)?;
    Ok((temp, repair_note))
}

/// A temporary output path that deletes itself on drop.
///
/// **Why this is not `NamedTempFile`.** That type keeps the file *open* for as long as it lives, and
/// Windows refuses to let a second writer open a file that is already open. qpdf therefore failed
/// with `open <temp>: Permission denied` and exit 2 -- measured on the first Windows run of row 9
/// (47359248270), which is the run that first executed these rows anywhere. On Unix the open handle
/// is not an obstacle, so every local test passed; the feature was simply broken on the only
/// platform it ships to.
///
/// So the file is created to reserve an unpredictable name, and the handle is closed immediately.
/// The cleanup guarantee is kept by owning the path and removing it in `Drop`, with `persist`
/// consuming `self` so a successful run stops the deletion.
#[derive(Debug)]
pub struct TempOutput {
    path: PathBuf,
    /// Set once the caller has taken ownership of the file, so `Drop` leaves it alone.
    persisted: bool,
}

impl TempOutput {
    fn new(parent: &Path) -> Result<Self, AppError> {
        // `tempfile` picks the name; only the path is kept. The `NamedTempFile` is dropped at the
        // end of this statement, which closes the handle *and* would unlink the file -- so the
        // path is re-created as an empty file first, then the handle is closed.
        let (file, path) = tempfile::Builder::new()
            .prefix(".qpdf-compress-")
            .suffix(".tmp")
            .tempfile_in(parent)
            .map_err(|error| {
                AppError::Other(format!("could not create a temporary file: {error}"))
            })?
            .keep()
            .map_err(|error| {
                AppError::Other(format!(
                    "could not reserve a temporary file: {}",
                    error.error
                ))
            })?;
        // Closing the handle is the entire point: qpdf must be able to open this path itself.
        drop(file);
        Ok(Self {
            path,
            persisted: false,
        })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Keeps the file, renaming it to `target`. Consumes `self`, so the drop-cleanup cannot fire
    /// afterwards and delete what was just installed.
    ///
    /// `fs::rename` is atomic within a volume, and the temp was created as a sibling precisely so
    /// that this is one volume (D-O2).
    pub fn persist(mut self, target: &Path) -> std::io::Result<()> {
        std::fs::rename(&self.path, target)?;
        self.persisted = true;
        Ok(())
    }
}

impl Drop for TempOutput {
    fn drop(&mut self) {
        if !self.persisted {
            let _ = std::fs::remove_file(&self.path);
        }
    }
}

/// Starts the sidecar, retrying briefly on `ETXTBSY`.
///
/// `ETXTBSY` ("Text file busy") means *some* process holds the file open for writing at the instant
/// we `exec` it, and Linux refuses to exec a file with a live writer. The obvious cause is our own
/// unfinished write, but that is not the only one: `fork` shares the parent's descriptor table with
/// every child it creates concurrently, so a test running in parallel that creates a file, or a
/// `cargo` build linking a binary, can put a write descriptor into a child that is still alive when
/// we exec. `posix_spawn` then sees a writer that is not us and fails.
///
/// This is not hypothetical for the suite: `with_a_stub_engine` writes a shell script and immediately
/// execs it, and CI failed with exactly `Text file busy (os error 26)` while the same test passed
/// locally. It cost a green run and looked like a defect in the spawn path.
///
/// The condition is transient by nature -- the foreign descriptor closes when its process exits --
/// so a short bounded retry is the correct answer rather than an error the user sees. Windows has no
/// `ETXTBSY`, so the retry there is unreachable and costs one comparison.
fn spawn_sidecar(
    sidecar: &Sidecar,
    input: &Path,
    output: &Path,
    options: Options,
) -> Result<std::process::Child, AppError> {
    const ATTEMPTS: u32 = 40;
    const DELAY: Duration = Duration::from_millis(25);

    let mut last: Option<std::io::Error> = None;
    for attempt in 0..ATTEMPTS {
        let result = Command::new(&sidecar.executable)
            .arg(input)
            .arg(output)
            .args(options.flags())
            // D-O3: nothing inherited, so a user's `PATH` or proxy settings cannot change what runs.
            .env_clear()
            // §3.4: the DLLs live in `resources/`, the executable in the sidecar directory. The
            // current directory is part of Windows' DLL search order, so this is what makes the
            // split bundle load rather than merely start.
            .current_dir(&sidecar.dll_directory)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn();

        match result {
            Ok(child) => return Ok(child),
            // Only the busy case is worth waiting out; anything else (missing interpreter, no
            // permission) will fail identically in 25 ms and should be reported at once.
            Err(error) if error.raw_os_error() == Some(26) => {
                last = Some(error);
                if attempt + 1 < ATTEMPTS {
                    std::thread::sleep(DELAY);
                }
            }
            Err(error) => {
                return Err(AppError::CompressUnavailable(format!(
                    "could not start the compress engine: {error}"
                )))
            }
        }
    }

    Err(AppError::CompressUnavailable(format!(
        "could not start the compress engine after {} attempts: {}",
        ATTEMPTS,
        last.map(|error: std::io::Error| error.to_string())
            .unwrap_or_else(|| "unknown error".to_string())
    )))
}

/// Runs qpdf from `input` to `output` under `deadline`, mapping the exit code per D-O4.
///
/// On any failure `output` is removed, so a caller cannot rename a half-written file into place.
pub fn run_qpdf(
    sidecar: &Sidecar,
    input: &Path,
    output: &Path,
    options: Options,
    deadline: Duration,
) -> Result<Option<String>, AppError> {
    if input == output {
        return Err(AppError::Other(
            "a compress cannot write over its own input".to_string(),
        ));
    }

    let mut child = spawn_sidecar(sidecar, input, output, options)?;

    let code = wait_with_deadline(&mut child, deadline)?;

    let mut stderr = String::new();
    if let Some(mut pipe) = child.stderr.take() {
        let _ = pipe.read_to_string(&mut stderr);
    }
    let stderr = stderr.trim().to_string();

    match code {
        // Silent success.
        0 => {
            verify_output(output)?;
            Ok(None)
        }
        // Success *with a repair*. Not a failure: qpdf fixed a defect and wrote a valid file.
        3 => {
            verify_output(output)?;
            Ok(Some(if stderr.is_empty() {
                "The compress engine repaired a defect in this file to produce the output."
                    .to_string()
            } else {
                stderr
            }))
        }
        // 2 is the documented error code. Its stderr is the only description of what went wrong.
        code => {
            let _ = std::fs::remove_file(output);
            Err(AppError::CompressFailed(if stderr.is_empty() {
                format!("the compress engine failed with exit code {code}")
            } else {
                format!("the compress engine failed with exit code {code}: {stderr}")
            }))
        }
    }
}

/// Requires the child to have produced a usable file, removing it when it did not.
///
/// A `/Pages` loop was measured to leave a **0-byte file**, and other failures leave no file at
/// all. Neither may be renamed into place, so both are errors here rather than at the call site.
fn verify_output(output: &Path) -> Result<(), AppError> {
    let metadata = std::fs::metadata(output).map_err(|_| {
        AppError::CompressFailed(
            "the compress engine reported success but wrote no output file; the original is \
             unchanged"
                .to_string(),
        )
    })?;
    if metadata.len() == 0 {
        let _ = std::fs::remove_file(output);
        return Err(AppError::CompressFailed(
            "the compress engine wrote an empty file; the original is unchanged".to_string(),
        ));
    }
    Ok(())
}

/// Waits for `child` at most `deadline`, killing it and reporting a typed timeout on expiry.
///
/// `try_wait` in a bounded poll rather than a worker thread: the wait needs `&mut Child` and the
/// kill needs the same handle, so a thread taking ownership of the child would leave the timeout
/// path with no way to stop it.
fn wait_with_deadline(child: &mut Child, deadline: Duration) -> Result<i32, AppError> {
    let started = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return Ok(status.code().unwrap_or(-1)),
            Ok(None) => {
                if started.elapsed() >= deadline {
                    // Kill *then* reap, so the child does not linger as a zombie.
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(AppError::CompressTimedOut(format!(
                        "the compress engine did not finish within {} seconds and was stopped; \
                         the original is unchanged",
                        deadline.as_secs()
                    )));
                }
                std::thread::sleep(POLL_INTERVAL);
            }
            Err(error) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(AppError::CompressFailed(format!(
                    "could not wait for the compress engine: {error}"
                )));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// **The temp path must not be held open when qpdf writes to it.**
    ///
    /// This is the regression guard for the defect the first Windows run found (47359248270):
    /// `NamedTempFile` keeps a handle open, Windows refuses a second writer on an open file, and
    /// qpdf failed with `Permission denied` and exit 2 -- so compress did not work at all on the only
    /// platform it ships to, while every Unix test passed.
    ///
    /// `TempOutput` therefore holds a path and closes the handle. The assertion is that a *second
    /// writer* can create-or-truncate that path, which is exactly what qpdf does and exactly what
    /// failed. It is written as a write rather than as a platform check so it means the same thing
    /// everywhere: on Unix it passes either way, and on Windows it is the real test.
    ///
    /// Deliberately outside `with_a_stub_engine` and ungated: it needs no child process, and a guard
    /// that only ran on one platform could not have caught the bug it exists for.
    #[test]
    fn the_temp_output_is_not_held_open_against_a_second_writer() {
        let dir = tempfile::tempdir().expect("temp dir");
        let temp = TempOutput::new(dir.path()).expect("reserve a temp");
        let path = temp.path().to_path_buf();
        assert!(
            path.is_file(),
            "the temp must exist as a file to reserve it"
        );

        std::fs::write(&path, b"written by someone else")
            .expect("a second writer must be able to open the temp; on Windows an open handle makes this fail with Permission denied, which is the qpdf bug this guards");
        assert_eq!(
            std::fs::read(&path).expect("read back"),
            b"written by someone else"
        );
    }

    /// The default must stay lossless: Q2 made the lossy transcode opt-in, not opt-out.
    #[test]
    fn images_are_left_alone_by_default() {
        assert!(!Options::default().optimize_images);
        assert!(!Options::default().flags().contains(&"--optimize-images"));
        assert_eq!(
            Options::default().flags(),
            vec![
                "--linearize",
                "--object-streams=generate",
                "--compress-streams=y",
                "--recompress-flate",
                "--compression-level=9",
            ]
        );
    }

    #[test]
    fn optimize_images_adds_exactly_one_flag() {
        let with = Options {
            optimize_images: true,
        };
        let without = Options::default();
        assert_eq!(with.flags().len(), without.flags().len() + 1);
        assert_eq!(with.flags().last(), Some(&"--optimize-images"));
        // The lossless flags are not traded away for it.
        for flag in without.flags() {
            assert!(with.flags().contains(&flag));
        }
    }

    /// The refusal set is exactly `Intact` (ruled Q1). Each other verdict is asserted to *not*
    /// refuse, which a single "Intact refuses" test would leave unchecked.
    #[test]
    fn only_an_intact_signature_refuses() {
        let intact = Verdict::Intact {
            subject: Some("CN=Ada".to_string()),
            certification_level: None,
        };
        assert!(intact.refuses());

        assert!(!Verdict::Unsigned.refuses());
        assert!(!Verdict::AlreadyDamaged { subject: None }.refuses());
        assert!(!Verdict::NotChecked { subject: None }.refuses());
    }

    #[test]
    fn the_refusal_names_the_signer_and_both_choices() {
        let verdict = Verdict::Intact {
            subject: Some("CN=Ada Lovelace".to_string()),
            certification_level: None,
        };
        let text = intact_refusal(&verdict).unwrap();
        assert!(text.contains("CN=Ada Lovelace"), "the signer must be named");
        assert!(text.contains("Keep the document signed"));
        assert!(text.contains("remove the signature deliberately"));
        // The refusal must say what is at stake, not merely that something failed.
        assert!(text.contains("would break the signature"));
    }

    #[test]
    fn the_refusal_names_a_certification_level_when_there_is_one() {
        let verdict = Verdict::Intact {
            subject: None,
            certification_level: Some(2),
        };
        let text = intact_refusal(&verdict).unwrap();
        assert!(text.contains("P=2"));
        // No signer is invented when the certificate did not carry one.
        assert!(!text.contains("Signed by:"));
    }

    #[test]
    fn a_non_refusing_verdict_has_no_refusal_text() {
        assert!(intact_refusal(&Verdict::Unsigned).is_none());
        assert!(intact_refusal(&Verdict::AlreadyDamaged { subject: None }).is_none());
        assert!(intact_refusal(&Verdict::NotChecked { subject: None }).is_none());
    }

    /// D-O10: the already-damaged case must produce a disclosure, and the other cases must not.
    #[test]
    fn only_a_damaged_input_produces_a_damage_notice() {
        let base = Compressed {
            before: 10,
            after: 5,
            optimize_images: false,
            signature_subject: Some("CN=Ada".to_string()),
            input_integrity: Some(Integrity::Damaged),
            repair_note: None,
        };
        let notice = base.pre_existing_damage_notice().unwrap();
        assert!(notice.contains("already damaged before this operation"));
        assert!(notice.contains("CN=Ada"));
        // It must not read as though the app broke it.
        assert!(notice.contains("did not break it"));

        for integrity in [Some(Integrity::Intact), Some(Integrity::NotChecked), None] {
            let other = Compressed {
                input_integrity: integrity,
                ..base.clone()
            };
            assert_eq!(other.pre_existing_damage_notice(), None);
        }
    }

    /// §8.2 carried by instruction: the label must distinguish lossless from lossy, and must not
    /// imply the resolution changed.
    #[test]
    fn the_image_treatment_never_claims_downsampling() {
        let lossless = Compressed {
            before: 10,
            after: 5,
            optimize_images: false,
            signature_subject: None,
            input_integrity: None,
            repair_note: None,
        };
        let lossy = Compressed {
            optimize_images: true,
            ..lossless.clone()
        };

        for text in [lossless.image_treatment(), lossy.image_treatment()] {
            let lower = text.to_lowercase();
            assert!(!lower.contains("downsampl"), "forbidden word in {text:?}");
            assert!(
                !lower.contains("resol"),
                "must not imply a resolution change: {text:?}"
            );
        }
        assert!(lossless.image_treatment().contains("lossless"));
        assert!(lossy.image_treatment().contains("lossy"));
        assert!(lossy.image_treatment().contains("JPEG"));
    }

    #[test]
    fn a_missing_sidecar_is_refused_by_name() {
        let error = Sidecar::resolve(None, None).unwrap_err();
        assert!(error.to_string().contains("qpdf"));
        assert!(matches!(error, AppError::CompressUnavailable(_)));

        // A path that does not exist is refused too, rather than handed to `Command`.
        let error =
            Sidecar::resolve(Some(PathBuf::from("/nonexistent/qpdf.exe")), None).unwrap_err();
        assert!(matches!(error, AppError::CompressUnavailable(_)));
    }

    /// §3.4: the exe and its DLLs live in different directories in the installed layout. Resolving
    /// one without checking the other is what makes a half-shipped bundle start and then fail.
    #[test]
    fn a_sidecar_whose_support_directory_is_missing_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let executable = dir.path().join("qpdf.exe");
        std::fs::write(&executable, b"pretend").unwrap();

        let error = Sidecar::resolve(Some(executable.clone()), Some(dir.path().join("nowhere")))
            .unwrap_err();
        assert!(matches!(error, AppError::CompressUnavailable(_)));
        assert!(
            error.to_string().contains("support files"),
            "the refusal must name the missing half: {error}"
        );
    }

    /// With no explicit directory the executable's own is used, which is the development shape where
    /// `externalBin` puts everything in one place.
    #[test]
    fn a_sidecar_falls_back_to_the_executables_own_directory() {
        let dir = tempfile::tempdir().unwrap();
        let executable = dir.path().join("qpdf.exe");
        std::fs::write(&executable, b"pretend").unwrap();

        let sidecar = Sidecar::resolve(Some(executable.clone()), None).unwrap();
        assert_eq!(sidecar.dll_directory, dir.path());
    }

    /// Reaching the real child-process path needs a real executable. This stands a shell script in
    /// for qpdf so the exit-code map, the temp rule and the deadline are all exercised for real --
    /// no mock, and no dependency on a Windows-only binary in a Linux test run.
    #[cfg(unix)]
    mod with_a_stub_engine {
        use super::*;
        use std::io::Write;
        use std::os::unix::fs::PermissionsExt;

        /// Writes a shell script that plays qpdf, and returns its path.
        fn stub(directory: &Path, body: &str) -> PathBuf {
            let path = directory.join("qpdf-stub.sh");
            let mut file = std::fs::File::create(&path).unwrap();
            writeln!(file, "#!/bin/sh\n{body}").unwrap();
            file.flush().unwrap();
            let mut permissions = std::fs::metadata(&path).unwrap().permissions();
            permissions.set_mode(0o755);
            std::fs::set_permissions(&path, permissions).unwrap();
            path
        }

        fn scratch() -> tempfile::TempDir {
            tempfile::tempdir().unwrap()
        }

        /// A sidecar whose "DLL directory" is the stub's own, which is the development-checkout
        /// shape. The split-bundle case (DLLs elsewhere) is covered by
        /// `the_child_runs_from_the_dll_directory_rather_than_the_executables`.
        fn sidecar(stub: &Path) -> Sidecar {
            Sidecar {
                executable: stub.to_path_buf(),
                dll_directory: stub.parent().expect("the stub has a parent").to_path_buf(),
            }
        }

        fn input_with(directory: &Path, bytes: &[u8]) -> PathBuf {
            let path = directory.join("input.pdf");
            std::fs::write(&path, bytes).unwrap();
            path
        }

        /// Exit 0 with a non-empty output is silent success.
        #[test]
        fn exit_zero_is_success_with_no_note() {
            let dir = scratch();
            let stub = stub(dir.path(), "printf 'ok' > \"$2\"\nexit 0");
            let input = input_with(dir.path(), b"original");
            let output = dir.path().join("out.pdf");

            let note = run_qpdf(
                &sidecar(&stub),
                &input,
                &output,
                Options::default(),
                DEFAULT_DEADLINE,
            )
            .unwrap();
            assert_eq!(note, None);
            assert_eq!(std::fs::read(&output).unwrap(), b"ok");
        }

        /// Exit 3 is success *with a repair note* (D-O4), and the note is qpdf's own stderr.
        #[test]
        fn exit_three_is_success_carrying_the_repair_note() {
            let dir = scratch();
            let stub = stub(
                dir.path(),
                "printf 'recovered xref\\n' >&2\nprintf 'repaired' > \"$2\"\nexit 3",
            );
            let input = input_with(dir.path(), b"original");
            let output = dir.path().join("out.pdf");

            let note = run_qpdf(
                &sidecar(&stub),
                &input,
                &output,
                Options::default(),
                DEFAULT_DEADLINE,
            )
            .unwrap();
            assert_eq!(note.as_deref(), Some("recovered xref"));
            // The repaired output is kept: exit 3 is not a failure.
            assert_eq!(std::fs::read(&output).unwrap(), b"repaired");
        }

        /// Exit 2 is failure, its stderr is quoted, and the output is removed.
        #[test]
        fn exit_two_is_failure_and_removes_the_output() {
            let dir = scratch();
            let stub = stub(
                dir.path(),
                "printf 'bad /Pages loop\\n' >&2\nprintf 'partial' > \"$2\"\nexit 2",
            );
            let input = input_with(dir.path(), b"original");
            let output = dir.path().join("out.pdf");

            let error = run_qpdf(
                &sidecar(&stub),
                &input,
                &output,
                Options::default(),
                DEFAULT_DEADLINE,
            )
            .unwrap_err();
            assert!(matches!(error, AppError::CompressFailed(_)));
            assert!(error.to_string().contains("exit code 2"));
            assert!(error.to_string().contains("bad /Pages loop"));
            assert!(!output.exists(), "a failed run must not leave output");
        }

        /// A 0-byte output is a failure even with exit 0: that is the measured `/Pages`-loop shape.
        #[test]
        fn an_empty_output_is_a_failure_even_on_exit_zero() {
            let dir = scratch();
            let stub = stub(dir.path(), ": > \"$2\"\nexit 0");
            let input = input_with(dir.path(), b"original");
            let output = dir.path().join("out.pdf");

            let error = run_qpdf(
                &sidecar(&stub),
                &input,
                &output,
                Options::default(),
                DEFAULT_DEADLINE,
            )
            .unwrap_err();
            assert!(matches!(error, AppError::CompressFailed(_)));
            assert!(error.to_string().contains("empty file"));
            assert!(!output.exists());
        }

        /// Success with no output at all is a failure, not a silent no-op.
        #[test]
        fn a_missing_output_is_a_failure() {
            let dir = scratch();
            let stub = stub(dir.path(), "exit 0");
            let input = input_with(dir.path(), b"original");
            let output = dir.path().join("out.pdf");

            let error = run_qpdf(
                &sidecar(&stub),
                &input,
                &output,
                Options::default(),
                DEFAULT_DEADLINE,
            )
            .unwrap_err();
            assert!(matches!(error, AppError::CompressFailed(_)));
            assert!(error.to_string().contains("no output file"));
        }

        /// A child that never exits is killed at the deadline and reported as a typed timeout.
        ///
        /// The stub sleeps far past the bound, so the test asserts the timeout path rather than
        /// relying on the machine's speed.
        #[test]
        fn a_hung_child_is_killed_and_reported_as_a_timeout() {
            let dir = scratch();
            let stub = stub(dir.path(), "sleep 30\nexit 0");
            let input = input_with(dir.path(), b"original");
            let output = dir.path().join("out.pdf");

            let started = std::time::Instant::now();
            let error = run_qpdf(
                &sidecar(&stub),
                &input,
                &output,
                Options::default(),
                Duration::from_millis(150),
            )
            .unwrap_err();
            assert!(matches!(error, AppError::CompressTimedOut(_)));
            assert!(error.to_string().contains("did not finish"));
            // The bound is real: the call returned long before the stub's 30 s sleep ended.
            assert!(
                started.elapsed() < Duration::from_secs(10),
                "the deadline did not shorten the wait"
            );
            assert!(!output.exists());
        }

        /// The child receives exactly input, output and the flags, in that order.
        #[test]
        fn the_child_receives_input_output_and_flags_in_order() {
            let dir = scratch();
            // Record argv into the output file, then produce something non-empty.
            let stub = stub(dir.path(), "printf '%s ' \"$@\" > \"$2\"");
            let input = input_with(dir.path(), b"original");
            let output = dir.path().join("out.pdf");
            let options = Options {
                optimize_images: true,
            };

            run_qpdf(&sidecar(&stub), &input, &output, options, DEFAULT_DEADLINE).unwrap();

            let recorded = std::fs::read_to_string(&output).unwrap();
            let expected = format!(
                "{} {} {} ",
                input.display(),
                output.display(),
                options.flags().join(" ")
            );
            assert_eq!(recorded, expected);
        }

        /// **§3.4's load-bearing detail.** The installed layout puts `qpdf.exe` in the sidecar
        /// directory and its DLLs in `resources/`. If the child ran from the executable's
        /// **The `ETXTBSY` retry is load-bearing.** Reproduced deliberately: hold the stub open for
        /// writing from this process, then spawn it. Linux refuses to exec a file with a live writer,
        /// so without the retry this fails exactly as CI did.
        ///
        /// The handle is dropped mid-flight, which is the real situation -- the foreign writer is
        /// another process that exits. If the retry were removed, this test would fail with
        /// `Text file busy (os error 26)` and no other test would.
        ///
        /// Unix-only: Windows has no `ETXTBSY`, so there is nothing to reproduce there and a
        /// `cfg(windows)` variant would be a test of a branch that cannot run.
        #[cfg(unix)]
        #[test]
        fn a_briefly_busy_sidecar_is_retried_rather_than_reported() {
            let root = scratch();
            let stub_path = stub(root.path(), "printf ok > \"$2\"");
            let input = input_with(root.path(), b"original");
            let output = root.path().join("out.pdf");
            let sidecar = Sidecar {
                executable: stub_path.clone(),
                dll_directory: root.path().to_path_buf(),
            };

            // A live writer on the executable, released shortly after the spawn begins. `File` holds
            // it for writing until dropped; 60 ms is well inside the retry window and far longer
            // than any single attempt.
            let writer = std::fs::OpenOptions::new()
                .write(true)
                .open(&stub_path)
                .expect("the stub is writable");
            let released = std::thread::spawn(move || {
                std::thread::sleep(Duration::from_millis(60));
                drop(writer);
            });

            let result = run_qpdf(
                &sidecar,
                &input,
                &output,
                Options::default(),
                DEFAULT_DEADLINE,
            );
            released.join().expect("the releaser joins");

            result.expect("a briefly busy sidecar must be retried, not reported");
            // The child really ran, so this is a spawn that succeeded rather than one that gave up
            // in a way the code above did not notice.
            assert_eq!(std::fs::read_to_string(&output).unwrap(), "ok");
        }

        /// directory it would start and then fail to load `qpdf30.dll` -- a defect that only shows
        /// up on a packaged build. Here the stub records its own working directory, which is the
        /// only way to assert this without Windows.
        #[test]
        fn the_child_runs_from_the_dll_directory_not_the_executables() {
            let root = scratch();
            let exe_dir = root.path().join("sidecar");
            let dll_dir = root.path().join("resources").join("qpdf");
            std::fs::create_dir_all(&exe_dir).unwrap();
            std::fs::create_dir_all(&dll_dir).unwrap();

            // `pwd` is the working directory the parent chose. The `stub` helper drops the file
            // handle before returning: a script still open for writing fails to exec with ETXTBSY.
            let stub_path = stub(&exe_dir, "pwd > \"$2\"");

            let input = input_with(root.path(), b"original");
            let output = root.path().join("out.pdf");
            let sidecar = Sidecar {
                executable: stub_path,
                dll_directory: dll_dir.clone(),
            };

            run_qpdf(
                &sidecar,
                &input,
                &output,
                Options::default(),
                DEFAULT_DEADLINE,
            )
            .unwrap();

            let ran_from = std::fs::read_to_string(&output).unwrap();
            // macOS reports /private/var for /var; compare canonicalised forms so the assertion is
            // about the directory rather than the platform's symlink spelling.
            assert_eq!(
                std::fs::canonicalize(ran_from.trim()).unwrap(),
                std::fs::canonicalize(&dll_dir).unwrap(),
                "the child must run from the DLL directory, or a split bundle cannot load"
            );
        }

        /// **D-O3:** the child inherits nothing, so no user environment variable can change what runs.
        ///
        /// Asserted by setting a sentinel variable in our own process and having the stub report its
        /// own environment. Without `.env_clear()` the stub would see it -- and a `PATH` or proxy
        /// variable reaching qpdf is exactly what D-O3 forbids. This closes the gap the mutation run
        /// recorded: the mutant that deleted `.env_clear()` previously survived, because nothing
        /// observed the child's environment at all.
        #[test]
        fn the_child_inherits_no_environment_variables() {
            let dir = scratch();
            // Report the whole environment to the output file. `env` is POSIX; `set` would work on
            // Windows but this module is already `cfg(unix)` behind its stub, so `env` is the right
            // tool and there is no second code path to keep in step.
            let stub_path = stub(dir.path(), "env > \"$2\"");
            let input = input_with(dir.path(), b"original");
            let output = dir.path().join("out.pdf");

            // A sentinel in *our* environment. `std::env::set_var` is safe here because the variable
            // is unique to this test and nothing else reads it.
            let sentinel = "DOCUPRO_COMPRESS_LEAK_CANARY";
            std::env::set_var(sentinel, "1");

            // A parent variable *is* the realistic case: the app runs in the user's session, so
            // anything they exported is in scope.
            let result = run_qpdf(
                &sidecar(&stub_path),
                &input,
                &output,
                Options::default(),
                DEFAULT_DEADLINE,
            );
            std::env::remove_var(sentinel);

            // The stub exits 0 with a non-empty file, so this is a success path.
            result.expect("the stub reports its environment and exits 0");
            let child_environment = std::fs::read_to_string(&output).unwrap();
            assert!(
                !child_environment.contains(sentinel),
                "the child saw {sentinel} from our own environment, so `env_clear` is not in \
                 effect; the child's environment was:\n{child_environment}"
            );
        }

        /// D-O2: the temp file lives beside the input, so the later rename is same-volume.
        #[test]
        fn the_temp_file_sits_beside_the_document() {
            let dir = scratch();
            let stub = stub(dir.path(), "printf 'compressed' > \"$2\"");
            let input = input_with(dir.path(), b"original");

            let (temp, _) = compress_into_temp(
                &sidecar(&stub),
                &input,
                Options::default(),
                DEFAULT_DEADLINE,
            )
            .unwrap();

            assert_eq!(temp.path().parent().unwrap(), dir.path());
            assert_eq!(std::fs::read(temp.path()).unwrap(), b"compressed");
            // The user's file is untouched until the caller persists.
            assert_eq!(std::fs::read(&input).unwrap(), b"original");
        }

        /// The temp is removed on drop, so a failure after the run leaves no stray file.
        #[test]
        fn the_temp_file_is_removed_when_it_is_not_persisted() {
            let dir = scratch();
            let stub = stub(dir.path(), "printf 'compressed' > \"$2\"");
            let input = input_with(dir.path(), b"original");

            let path = {
                let (temp, _) = compress_into_temp(
                    &sidecar(&stub),
                    &input,
                    Options::default(),
                    DEFAULT_DEADLINE,
                )
                .unwrap();
                temp.path().to_path_buf()
            };
            assert!(
                !path.exists(),
                "an unfinalised temp must not survive its scope"
            );
        }

        /// Persist replaces the original in one rename.
        #[test]
        fn persisting_replaces_the_original() {
            let dir = scratch();
            let stub = stub(dir.path(), "printf 'compressed' > \"$2\"");
            let input = input_with(dir.path(), b"original");

            let (temp, _) = compress_into_temp(
                &sidecar(&stub),
                &input,
                Options::default(),
                DEFAULT_DEADLINE,
            )
            .unwrap();
            temp.persist(&input).unwrap();

            assert_eq!(std::fs::read(&input).unwrap(), b"compressed");
        }

        /// Even when qpdf writes a valid file, a failing exit code must not leave it behind.
        #[test]
        fn a_valid_looking_output_from_a_failing_run_is_still_removed() {
            let dir = scratch();
            let stub = stub(dir.path(), "printf 'plausible' > \"$2\"\nexit 1");
            let input = input_with(dir.path(), b"original");
            let output = dir.path().join("out.pdf");

            assert!(run_qpdf(
                &sidecar(&stub),
                &input,
                &output,
                Options::default(),
                DEFAULT_DEADLINE
            )
            .is_err());
            assert!(!output.exists());
        }
    }
}
