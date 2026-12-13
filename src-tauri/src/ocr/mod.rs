//! On-device text recognition behind the `TextExtractor` seam (P3.5, `docs/P3.5-OCR-DESIGN.md`).
//!
//! Three pieces, deliberately separated so the part that can be wrong is the part that is tested
//! without a binary:
//!
//! * [`parse_tsv`] — pure: tesseract's TSV output to [`RecognizedWord`]s. No process, no I/O.
//! * [`Sidecar`] — the bundled engine's location, resolved from explicit candidates and never from
//!   `PATH` (D-C1, and P3.4's D-O3 reasoning).
//! * [`OcrExtractor`] — renders a page through the renderer, runs the child, and joins the words.
//!
//! **No pixel-to-PDF mapping lives here, and that is a decision, not an omission.** Ruling Q2 keeps
//! the recognised text in FTS5 only, so nothing is ever placed on a page — see D-C10 and
//! `tests/ocr_gates.rs`'s `no_coordinate_mapping_*` guard. The word geometry this module parses is
//! used for confidence filtering and the blank-page decision, both in page-pixel space.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use crate::model::AppError;

/// The one language bundled in 1.6.0 (ruled Q3). A document in another language is refused with
/// `OcrLanguageUnavailable` rather than silently recognised as English.
pub const BUNDLED_LANGUAGE: &str = "eng";

/// Words below this mean confidence are dropped before the text is joined.
///
/// A threshold exists at all because a low-confidence word is usually noise, and indexing noise
/// means search returns pages that do not contain the term.
pub const MIN_CONFIDENCE: f32 = 30.0;

/// One recognised word, in **page pixels**.
#[derive(Debug, Clone, PartialEq)]
pub struct RecognizedWord {
    pub text: String,
    pub left: u32,
    pub top: u32,
    pub width: u32,
    pub height: u32,
    pub confidence: f32,
}

/// Parses tesseract's `tsv` output.
///
/// The format is a header line followed by one row per structural element; only `level == 5` rows
/// are words. Measured 2026-12-06 on tesseract 5.3.x: the header is
/// `level page_num block_num par_num line_num word_num left top width height conf text`, rows are
/// tab-separated, and `conf` is `-1` for the non-word levels.
///
/// **Rows are validated rather than trusted.** A row with the wrong field count, a non-numeric
/// coordinate, or `conf` outside `0..=100` is skipped rather than defaulted: defaulting would put a
/// word at `(0,0)` with confidence `0`, which is indistinguishable from a legitimate low-confidence
/// hit and would quietly corrupt the confidence filter this parser feeds.
pub fn parse_tsv(tsv: &str) -> Vec<RecognizedWord> {
    let mut words = Vec::new();
    for (index, line) in tsv.lines().enumerate() {
        if index == 0 {
            continue; // header
        }
        let line = line.trim_end_matches('\r');
        if line.trim().is_empty() {
            continue;
        }
        let fields: Vec<&str> = line.split('\t').collect();
        // 12 columns: level, page, block, par, line, word, left, top, width, height, conf, text.
        if fields.len() < 12 {
            continue;
        }
        if fields[0].trim() != "5" {
            continue;
        }
        let Ok(left) = fields[6].trim().parse::<u32>() else {
            continue;
        };
        let Ok(top) = fields[7].trim().parse::<u32>() else {
            continue;
        };
        let Ok(width) = fields[8].trim().parse::<u32>() else {
            continue;
        };
        let Ok(height) = fields[9].trim().parse::<u32>() else {
            continue;
        };
        let Ok(confidence) = fields[10].trim().parse::<f32>() else {
            continue;
        };
        if !(0.0..=100.0).contains(&confidence) {
            continue;
        }
        // The text field is last and may itself contain a tab in a pathological line; re-joining is
        // the lossless reading. Surrounding spaces are tesseract's word separator, not the word.
        let text = fields[11..].join("\t").trim().to_string();
        if text.is_empty() {
            continue;
        }
        words.push(RecognizedWord {
            text,
            left,
            top,
            width,
            height,
            confidence,
        });
    }
    words
}

/// Joins confident words into indexable text.
///
/// Returns `None` when nothing survived the confidence filter, which is the caller's signal for
/// **"this page has no recognisable text"** — a successful answer (D-C4), distinct from an engine
/// that could not run (D-C5).
pub fn words_to_text(words: &[RecognizedWord]) -> Option<String> {
    let kept: Vec<&str> = words
        .iter()
        .filter(|word| word.confidence >= MIN_CONFIDENCE)
        .map(|word| word.text.as_str())
        .collect();
    if kept.is_empty() {
        return None;
    }
    Some(kept.join(" "))
}

/// Where the bundled recognition engine is.
///
/// Resolved from explicit candidates, never `PATH`: what runs must be the binary this build shipped,
/// so a user's `PATH` cannot change it (D-C1, P3.4 D-O3).
#[derive(Debug, Clone)]
pub struct Sidecar {
    /// The `tesseract.exe` Tauri's sidecar plumbing resolved.
    pub executable: PathBuf,
    /// The directory holding the DLLs. The child's working directory, because the current directory
    /// is part of Windows' DLL search order — the same reason P3.4 needs it (§2.4).
    pub dll_directory: PathBuf,
    /// The directory holding `tessdata/`, passed to the child as `TESSDATA_PREFIX`.
    pub tessdata_directory: PathBuf,
}

/// Strips the Windows extended-length prefix that Tesseract cannot open.
///
/// D31. `resource_dir()` returns a `\\?\`-prefixed path on Windows (the extended-length form,
/// used so paths over 260 characters work). Rust's `Path::is_file` handles it, which is why
/// `has_language("eng")` answered **true** while the engine could not read the very same file.
/// Tesseract's own `fopen` does not understand the prefix: it joins `TESSDATA_PREFIX` with
/// `/<lang>.traineddata` using a forward slash and asks the OS for
/// `\\?\C:\...\tessdata/eng.traineddata`, which fails. The operator's stderr shows exactly
/// that string, mixed separators and all.
///
/// The prefix is an artefact of how Rust builds the path, not something the engine asked for, so
/// it is removed at the boundary where we hand paths to a foreign program.
/// Strips the Windows extended-length prefix that Tesseract cannot open.
///
/// D31. `resource_dir()` returns a `\\?\`-prefixed path on Windows (the extended-length form,
/// used so paths over 260 characters work). Rust's `Path::is_file` handles it, which is why
/// `has_language("eng")` answered **true** while the engine could not read the very same file.
/// Tesseract's own `fopen` does not understand the prefix: it joins `TESSDATA_PREFIX` with
/// `/<lang>.traineddata` using a forward slash and asks the OS for
/// `\\?\C:\...\tessdata/eng.traineddata`, which fails. The operator's stderr shows exactly
/// that string, mixed separators and all.
///
/// The prefix is an artefact of how Rust builds the path, not something the engine asked for, so
/// it is removed at the boundary where we hand paths to a foreign program.
///
/// Kept platform-independent so the rule can be tested on Linux: the strings a Windows build
/// produces are the same strings, and a `cfg(windows)`-only function could not be exercised by
/// CI's Linux job at all.
fn strip_verbatim_prefix(text: &str) -> std::borrow::Cow<'_, str> {
    const VERBATIM: &str = r"\\?\";
    // `None` means "no marker", and only that: the caller distinguishes "unchanged" from
    // "stripped" by whether the returned string is still the whole input, not by the Cow variant.
    // Returning `Borrowed` for a stripped sub-slice would conflate the two and hand back the
    // original path — which is exactly the bug this test caught.
    let Some(rest) = text.strip_prefix(VERBATIM) else {
        return std::borrow::Cow::Borrowed(text);
    };
    // `\\?\UNC\server\share` is the verbatim spelling of the UNC path `\\server\share`,
    // so the marker is replaced by a single backslash pair rather than dropped: dropping it would
    // turn a share into a relative path. Anything else simply loses the marker.
    match rest.strip_prefix("UNC\\") {
        Some(unc) => std::borrow::Cow::Owned(format!(r"\\{unc}")),
        None => std::borrow::Cow::Owned(rest.to_string()),
    }
}

/// The path as the engine should see it.
fn for_child(path: &std::path::Path) -> std::path::PathBuf {
    let text = path.to_string_lossy();
    match strip_verbatim_prefix(&text) {
        std::borrow::Cow::Borrowed(_) => path.to_path_buf(),
        std::borrow::Cow::Owned(stripped) => std::path::PathBuf::from(stripped),
    }
}

impl Sidecar {
    /// Refuses clearly when the bundle is incomplete rather than guessing a location.
    ///
    /// All three halves are checked, so a build that shipped the exe but not `tessdata/` fails at
    /// the same moment as one that shipped neither — instead of launching and then recognising
    /// nothing, which the user would experience as an OCR that does not work on their document.
    pub fn resolve(
        executable: Option<PathBuf>,
        dll_directory: Option<PathBuf>,
        tessdata_directory: Option<PathBuf>,
    ) -> Result<Self, AppError> {
        let executable = executable.ok_or_else(|| {
            AppError::OcrUnavailable(
                "the bundled text-recognition engine (tesseract) was not found beside the \
                 application; reinstall DocuPro, or report this if it happens after a clean install"
                    .to_string(),
            )
        })?;
        if !executable.is_file() {
            return Err(AppError::OcrUnavailable(format!(
                "the bundled text-recognition engine is missing from {}",
                executable.display()
            )));
        }
        let dll_directory = dll_directory
            .or_else(|| executable.parent().map(Path::to_path_buf))
            .ok_or_else(|| {
                AppError::OcrUnavailable(
                    "the text-recognition engine has no directory to run from".to_string(),
                )
            })?;
        if !dll_directory.is_dir() {
            return Err(AppError::OcrUnavailable(format!(
                "the text-recognition engine's support files are missing from {}",
                dll_directory.display()
            )));
        }
        let tessdata_directory = tessdata_directory.ok_or_else(|| {
            AppError::OcrUnavailable(
                "the text-recognition language data directory was not found".to_string(),
            )
        })?;
        if !tessdata_directory.is_dir() {
            return Err(AppError::OcrUnavailable(format!(
                "the text-recognition language data is missing from {}",
                tessdata_directory.display()
            )));
        }
        Ok(Self {
            executable,
            dll_directory,
            tessdata_directory,
        })
    }

    pub fn executable(&self) -> &std::path::Path {
        &self.executable
    }

    pub fn tessdata_directory(&self) -> &std::path::Path {
        &self.tessdata_directory
    }

    /// True when the requested language's pack is present.
    ///
    /// Checked before the child is started, so an unbundled language is `OcrLanguageUnavailable`
    /// (ruled Q3: say so plainly) rather than a child that exits non-zero with an engine message the
    /// user cannot interpret.
    pub fn has_language(&self, language: &str) -> bool {
        if !is_safe_language_tag(language) {
            return false;
        }
        self.tessdata_directory
            .join(format!("{language}.traineddata"))
            .is_file()
    }
}

/// A language tag reaches a filesystem path, so it is validated before it is used as one.
///
/// Without this, a tag containing `..` or a separator would let `has_language` probe outside
/// `tessdata/`, and would be passed to the child as an argument. The bundled set is known at compile
/// time, so anything outside this shape is not a language we ship.
pub fn is_safe_language_tag(language: &str) -> bool {
    !language.is_empty()
        && language.len() <= 32
        && language
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
}

/// Turns the words the engine returned into the outcome the index records.
///
/// Split from [`OcrExtractor::recognize_page`] so the three-way classification is testable without a
/// child process. It matters that "no words at all" and "words, all below the floor" stay distinct:
/// collapsing them makes a noisy scan indistinguishable from a blank page, and the user is told
/// their document has no text when it in fact has text this build cannot read confidently.
fn classify(words: &[RecognizedWord]) -> Recognition {
    if words.is_empty() {
        return Recognition::Empty;
    }
    match words_to_text(words) {
        Some(text) => Recognition::Text(text),
        None => Recognition::BelowFloor {
            words: words.len(),
            best: words
                .iter()
                .map(|word| word.confidence)
                .fold(f32::MIN, f32::max),
        },
    }
}

/// The arguments the engine is always given.
///
/// **Options come before the positional arguments.** Tesseract stops option parsing at the first
/// non-option argument: given `stdin stdout tsv -l eng` it treats `-l` and `eng` as *config file
/// names*, prints `read_params_file: Can't open -l`, and silently falls back to its built-in default
/// language. Measured 2026-12-09 on 5.3.4, and the old order produced that message on every page of
/// every run. It stayed invisible only because the default is already `eng` — the one language 1.6.0
/// ships — so the defect would have surfaced as "recognition is broken, no error" the moment a
/// second language or a non-default segmentation mode mattered. That is D20's symptom exactly.
///
/// Extracted rather than inlined so the ordering is asserted without spawning a child: a real child
/// passes on any host whose default happens to be `eng`, which is the false green this bug already
/// produced once.
fn extractor_arguments(language: &str) -> Vec<String> {
    vec![
        "-l".to_string(),
        language.to_string(),
        "--psm".to_string(),
        PAGE_SEGMENTATION_MODE.to_string(),
        // One argument, `key=value`. Split into three, tesseract prints `Missing = in configvar
        // assignment`, then treats the remaining positionals as config file names -- the same
        // failure mode as putting `-l eng` after `tsv`, and it silently produces no words at all.
        // Measured 2026-12-10: `-c thresholding_method 2` yields `Can't open stdout`.
        "-c".to_string(),
        format!("thresholding_method={THRESHOLDING_METHOD}"),
        "stdin".to_string(),
        "stdout".to_string(),
        "tsv".to_string(),
    ]
}

/// The page-segmentation mode handed to the engine.
///
/// **Measured 2026-12-10, and 3 is kept.** `--psm 6` ("assume a single uniform block") was tried as
/// the variant a rotated or oddly-laid-out scan might need: across eight degraded rasters of a
/// passport data page it found the title on exactly the same six of eight as `--psm 3` did, and
/// losing on none — so the variant is not the lever. The lever was [`THRESHOLDING_METHOD`].
const PAGE_SEGMENTATION_MODE: &str = "3";

/// The engine's binarisation method, chosen because the default cannot read a shadow.
///
/// Measured 2026-12-10 on a passport data page (125x88 mm) rendered at `OCR_RENDER_SCALE` and then
/// degraded the way a real scan or phone photograph is:
///
/// | raster | default (Otsu) | `thresholding_method=2` (Sauvola) |
/// |---|---|---|
/// | clean | 14 words | 13 words |
/// | gaussian blur 1 px | 13 | 12 |
/// | gaussian blur 2 px | **0** | 1 |
/// | directional shadow | **0** | **14** |
/// | JPEG q25 | 14 | 14 |
/// | sensor noise +/-28 | 13 | 13 |
/// | perspective skew | 14 | 14 |
/// | half-resolution | 8 | 3 |
///
/// The word the user searched for was found on **6 of 8** rasters under the default and **8 of 8**
/// under Sauvola. The two failures under the default are the interesting ones, and both produce
/// **zero words**: a global threshold computed across a page whose left edge is darker than its
/// right finds no separable ink at all, so the page is reported `Empty` and the user is told their
/// legible document has no text.
///
/// Otsu is a single global cut, which is exactly the assumption uneven illumination breaks;
/// Sauvola is local, so a gradient across the page costs it nothing. The cost is real and is on the
/// low-resolution row (8 -> 3 words): local statistics need enough pixels per stroke. That is why
/// [`OCR_RENDER_SCALE`](crate::index::app::OCR_RENDER_SCALE) is not lowered, and why the
/// low-resolution case is in the fixture set rather than being tuned away.
const THRESHOLDING_METHOD: &str = "2";

/// The first fields of the TSV header, which every real table starts with.
///
/// Checked at runtime rather than inferred from the payload's file list. `tsv` is a *config file
/// name*, not a format name: when `tessdata/configs/tsv` is missing the engine does not fail, it
/// logs `read_params_file: Can't open tsv`, writes **plain text**, and the parser downstream finds
/// zero `level == 5` rows and files the page as image-only. That was D20's second cause, and file
/// presence cannot detect it because the file can be present and the *runtime* still fall back
/// (a different `TESSDATA_PREFIX`, a copied tessdata directory, a config shadowed by a local one).
const TSV_HEADER_FIELDS: [&str; 3] = ["level", "page_num", "block_num"];

/// True when the output is a TSV table rather than a plain-text fallback.
///
/// Deliberately checks the header line only: a page with no text still emits the full header and
/// zero rows, which is a legitimate empty page. An empty string is *not* judged here — the
/// engine-wrote-nothing case is [`judge_child_output`]'s, and conflating the two would report a
/// crashed engine as "wrong output format".
fn has_tsv_header(stdout: &str) -> bool {
    match stdout.lines().next() {
        Some(header) => {
            let fields: Vec<&str> = header.split('\t').map(str::trim).collect();
            fields.len() >= TSV_HEADER_FIELDS.len()
                && TSV_HEADER_FIELDS
                    .iter()
                    .zip(fields.iter())
                    .all(|(expected, actual)| expected == actual)
        }
        None => false,
    }
}

/// What recognition found on one page image.
///
/// `Empty` and `BelowFloor` are both "no indexable text" and produce the same one-line notice, but
/// they are different facts about the document. Keeping them apart is what lets the outcome name a
/// reason instead of being silent about a page the engine *did* read.
#[derive(Debug, Clone, PartialEq)]
pub enum Recognition {
    /// At least one word cleared the floor; this is the text to index.
    Text(String),
    /// The engine ran and found words, but every one was below [`MIN_CONFIDENCE`]. A noisy scan, a
    /// rotated scan, and a language mismatch all look like this.
    BelowFloor { words: usize, best: f32 },
    /// The engine ran and found no words at all: blank paper, or nothing it could segment.
    Empty,
}

impl Recognition {
    /// The indexable text, if any.
    pub fn text(&self) -> Option<&str> {
        match self {
            Self::Text(text) => Some(text),
            _ => None,
        }
    }
}

/// Recognises text on an already-rendered page image.
///
/// Takes the encoded page **image**, not the document: rendering is the caller's job so this type
/// never holds the PDFium gate (§1.4) while a child process runs. That is the whole reason the
/// render and the recognition are separate calls rather than one method.
#[derive(Debug, Clone)]
pub struct OcrExtractor {
    sidecar: Sidecar,
    language: String,
    deadline: Duration,
}

/// How much of the child's output is kept. A page of text is kilobytes; this bounds a hostile or
/// looping input rather than a real one (§3.4's output-cap row).
const MAX_OUTPUT_BYTES: usize = 8 * 1024 * 1024;

/// The exact environment the engine is given, as a pure function of one directory.
///
/// `env_clear` is right for `PATH` and wrong for these: Windows reads the loader's own
/// variables out of the child environment. Without `SystemRoot` the C runtime can fail to resolve a DLL
/// beside the executable; without `TEMP`/`TMP` the engine has nowhere to put its scratch file;
/// the engine's OpenMP runtime sizes itself from `NUMBER_OF_PROCESSORS`. A failure from any of
/// them arrives as a non-zero exit, which `pages_skipped` used to swallow, so it read as
/// "unreadable page" rather than "child that could not run".
///
/// `PATH` is not forwarded verbatim. The engine's directory goes at its front, because the
/// payload's DLLs are its own dependencies and the loader must find *them*, not whatever a user
/// happens to have installed. The rest is kept so the child still finds system libraries this
/// function cannot enumerate. On 2026-12-09 the Windows job reported `0xC0000135`
/// (`STATUS_DLL_NOT_FOUND`) with empty stderr -- a loader failure before `main` -- which no
/// amount of stderr parsing could ever have described.
///
/// Pure, so the rule can be asserted on a host that cannot run the engine at all.
fn child_environment(
    payload_directory: &Path,
    lookup: impl Fn(&str) -> Option<std::ffi::OsString>,
) -> Vec<(String, std::ffi::OsString)> {
    let mut environment: Vec<(String, std::ffi::OsString)> = [
        "SystemRoot",
        "SYSTEMROOT",
        "windir",
        "WINDIR",
        "TEMP",
        "TMP",
        "NUMBER_OF_PROCESSORS",
    ]
    .into_iter()
    .filter_map(|name| lookup(name).map(|value| (name.to_string(), value)))
    .collect();

    let mut paths = vec![payload_directory.to_path_buf()];
    if let Some(inherited) = lookup("PATH") {
        paths.extend(std::env::split_paths(&inherited));
    }
    let joined = std::env::join_paths(paths).unwrap_or_default();
    environment.push(("PATH".to_string(), joined));
    environment
}

/// Decides what a finished child's output means.
///
/// A separate function because the decision is the part that was wrong: it used to consult the exit
/// status first and discard usable output, which turned a legible scanned page into a skipped one.
/// Extracting it means the rule can be tested on every platform with no engine present, instead of
/// only where the Windows payload happens to run.
///
/// The rule, in order:
///
/// 1. **Output wins.** Tesseract emits a complete TSV and still exits non-zero on many ordinary
///    pages (it warns about fonts, or about a page it read fine). A skipped page is
///    indistinguishable from an unreadable one in the UI, so a non-zero status must not be able to
///    throw away text that was actually read.
/// 2. **A missing language pack is named as such.** This is a bundle property (ruled Q3), not a
///    document problem, so it must not be reported as "this page was unreadable".
/// 3. **Anything else is a page-level failure**, carrying the engine's own words.
const STATUS_DLL_NOT_FOUND: u32 = 0xC000_0135;

fn judge_child_output(
    stdout: &str,
    stderr: &str,
    exit_code: Option<i32>,
    language: &str,
) -> Result<String, AppError> {
    if !stdout.trim().is_empty() {
        return Ok(stdout.to_string());
    }
    let detail = stderr.trim();
    let detail = if detail.is_empty() {
        match exit_code {
            // `0xC0000135` is `STATUS_DLL_NOT_FOUND`. Naming it matters because this is the one
            // failure that is *not* about the page: the loader failed before the engine's `main`
            // ran, so there is no stderr to read and nothing the document could have done about
            // it. Reported as a bare code it reads exactly like bad paper, which is how the
            // Windows job's 2026-12-09 failure was first mistaken for the user's bug.
            Some(code) if code == STATUS_DLL_NOT_FOUND as i32 => {
                "the recognition engine could not start: a library it needs is missing \
                 (Windows status 0xC0000135, STATUS_DLL_NOT_FOUND). This is an installation \
                 problem, not a problem with the page"
                    .to_string()
            }
            Some(code) => format!("the engine exited with code {code} and wrote nothing"),
            None => "the engine was killed by a signal before writing anything".to_string(),
        }
    } else {
        detail.to_string()
    };
    if names_a_missing_language_pack(&detail, language) {
        // D30: carry the engine's own words even for this verdict. Two builds reported "no
        // language pack is bundled" and named nothing the engine had said, so the message could
        // not be checked against the installation it accused.
        return Err(AppError::OcrFailed(format!(
            "the engine reported a language problem, but has_language said the pack is present. \
             Engine said: {detail}"
        )));
    }
    Err(AppError::OcrFailed(detail))
}

/// Whether this stderr says the *language pack itself* is missing.
///
/// D28. The previous test was `detail.contains("tessdata")`, which is true of almost every
/// message tesseract writes when anything under `tessdata/` is mentioned — including
/// `Error opening data file ./tessdata/configs/tsv` and the `TESSDATA_PREFIX` note it prints
/// routinely. Every such failure was therefore reported to the user as
/// "no OCR language pack is bundled for \"eng\"; this build recognises English only" while
/// `eng.traineddata` was sitting in the bundle, 4 MB of it, unused. That sentence is a claim
/// about the install, and it was being made on evidence about something else.
///
/// Two conditions, both required:
///  * the message is tesseract's own missing-language wording, and
///  * the language it names is one this build could not load — either the bundled tag or a tag
///    the caller asked for. A message about `deu` is not a message about `eng`.
fn names_a_missing_language_pack(detail: &str, language: &str) -> bool {
    // D30. This function has now twice told a user their installation was broken when it was
    // not, so the bar is raised to tesseract's *verbatim* wording and nothing vaguer.
    //
    // Rejected, with the case that taught each:
    //   * `detail.contains("tessdata")` — true of a `configs/tsv` warning (D28).
    //   * `"Error opening data file"` — also what a missing `configs/tsv` prints (D30: real
    //     stderr on the operator's machine, with `has_eng=true` and the pack present).
    //
    // What remains is the two sentences tesseract emits for a genuinely absent pack, checked in
    // the form that names *this* language:
    //   Failed loading language 'eng'
    //   Error opening data file ./tessdata/eng.traineddata
    let name = language;
    let exact = [
        format!("Failed loading language '{name}'"),
        format!("Failed loading language \"{name}\""),
        format!("/{name}.traineddata"),
        format!("\\{name}.traineddata"),
    ];
    if !exact.iter().any(|needle| detail.contains(needle)) {
        return false;
    }
    // ...and it must be in an "opening/failed" sentence, not e.g. a successful-load notice.
    detail.contains("Failed loading language")
        || detail.contains("Error opening data file")
        || detail.contains("Could not initialize tesseract")
}

impl OcrExtractor {
    pub fn new(sidecar: Sidecar) -> Self {
        Self {
            sidecar,
            language: BUNDLED_LANGUAGE.to_string(),
            deadline: Duration::from_secs(120),
        }
    }

    /// Overrides the per-page deadline. Recognition is bounded because a child that never exits
    /// would hold an index run open forever (§3.3).
    pub fn with_deadline(mut self, deadline: Duration) -> Self {
        self.deadline = deadline;
        self
    }

    pub fn sidecar(&self) -> &Sidecar {
        &self.sidecar
    }

    /// Recognises one page image (PNG bytes) into words.
    ///
    /// - `Ok(words)` — the engine ran; `words` may be empty, which means the page has no text.
    /// - `Err(OcrLanguageUnavailable)` — the language is not bundled (ruled Q3).
    /// - `Err(OcrUnavailable)` — the engine could not be started.
    /// - `Err(OcrFailed)` — the engine ran and failed, timed out, or produced unusable output.
    ///
    /// The three error cases are distinct on purpose: the first is fixable by a different document,
    /// the second by a reinstall, and only the third is a per-page failure the index records and
    /// carries on from.
    pub fn recognize_image(&self, png: &[u8]) -> Result<Vec<RecognizedWord>, AppError> {
        if !self.sidecar.has_language(&self.language) {
            return Err(AppError::OcrLanguageUnavailable(self.language.clone()));
        }
        let output = self.run_child(png)?;
        if !has_tsv_header(&output) {
            // Not a page problem and not an empty page: the engine did not emit the table it was
            // asked for. Reporting `Empty` here is the exact silent failure D20 shipped twice --
            // once from a missing DLL and once from a missing `tsv` config -- so this is a loud
            // error naming what was seen instead.
            return Err(AppError::OcrFailed(format!(
                "the recognition engine did not produce a TSV table; it wrote {} instead. The \
                 bundled `tsv` config may be missing or unreadable. First 200 bytes: {:?}",
                if output.trim().is_empty() {
                    "nothing".to_string()
                } else {
                    "text that is not TSV".to_string()
                },
                output.chars().take(200).collect::<String>()
            )));
        }
        Ok(parse_tsv(&output))
    }

    /// Recognises one page image into indexable text, saying **why** there is none when there is
    /// none.
    ///
    /// The confidence floor is not a silent drop. A page whose words were all below
    /// [`MIN_CONFIDENCE`] is [`Recognition::BelowFloor`] and reports the best score it saw, which
    /// is the difference between "this scan is too noisy for this engine" and "this page is blank".
    /// Both render as the same sentence today, but they are different facts and D20 was the cost
    /// of not having the distinction: the outcome could not say which had happened.
    pub fn recognize_page(&self, png: &[u8]) -> Result<Recognition, AppError> {
        Ok(classify(&self.recognize_image(png)?))
    }

    fn run_child(&self, png: &[u8]) -> Result<String, AppError> {
        // The image goes in on stdin and the table comes out on stdout, so no temporary file is
        // created and there is nothing to leak on any exit path (§3.4).
        let mut command = Command::new(for_child(&self.sidecar.executable));
        command
            .args(extractor_arguments(&self.language))
            // Nothing inherited, so a user's `PATH` or proxy settings cannot change what runs.
            .env_clear()
            .env(
                "TESSDATA_PREFIX",
                for_child(&self.sidecar.tessdata_directory),
            )
            .current_dir(for_child(&self.sidecar.dll_directory));
        // `env_clear` above removed the environment wholesale, so every variable the engine or the
        // loader needs has to be put back here by name. The rule lives in `child_environment` so
        // that it is asserted on every platform, not only where the engine can run.
        for (name, value) in
            child_environment(&self.sidecar.dll_directory, |name| std::env::var_os(name))
        {
            command.env(name, value);
        }
        let mut child = command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|error| {
                // A spawn failure is an installation problem, not a document problem.
                AppError::OcrUnavailable(format!("could not start the OCR engine: {error}"))
            })?;

        // Write the image on a separate thread: a page image can exceed a pipe buffer, and writing
        // it inline before reading stdout would deadlock against a child that is filling its own
        // stdout. This is a real hazard for large scans, not a precaution.
        let mut stdin = child
            .stdin
            .take()
            .ok_or_else(|| AppError::OcrFailed("the engine's input pipe is unavailable".into()))?;
        let png_owned = png.to_vec();
        let writer = std::thread::spawn(move || {
            use std::io::Write;
            let _ = stdin.write_all(&png_owned);
            // Dropping `stdin` here closes the pipe, which is what tells the child the image is
            // complete. Without it tesseract waits for more input until the deadline expires.
        });

        collect_child_output(child, writer, self.deadline)
    }
}

/// Reads a child's stdout and stderr concurrently with waiting for it to exit.
///
/// Split out from [`OcrExtractor::run_child`] so the drain ordering can be tested against a real
/// process without an OCR engine, which is what D22-PIPE-1 needed: the defect lives in the
/// *ordering*, so a test that reimplements the ordering would prove nothing about the shipped one.
/// The command line is built by the caller; everything from `spawn` onwards is here.
///
/// **MEASURED DEFECT (D22-PIPE-1).** This used to call `try_wait` until the child had exited and
/// only then read its stdout. A child writing more than the OS pipe buffer (64 KiB on Linux) blocks
/// in `write`, so it never exits, so the wait never returns, so the read that would unblock it never
/// starts. Deadlock, broken only by the deadline: a dense A4 page produced 234,290 bytes of TSV and
/// the user got a 120-second "recognition exceeded 120s" instead of their text.
#[doc(hidden)]
pub fn collect_child_output(
    mut child: std::process::Child,
    writer: std::thread::JoinHandle<()>,
    deadline: Duration,
) -> Result<String, AppError> {
    let started = Instant::now();

    // Both pipes are drained from the moment the child exists, not after it exits.
    let stdout_handle = child.stdout.take().map(|mut out| {
        std::thread::spawn(move || {
            use std::io::Read;
            let mut captured = Vec::new();
            let _ = out
                .by_ref()
                .take(MAX_OUTPUT_BYTES as u64)
                .read_to_end(&mut captured);
            // Read past the cap and discard, so a child that overshoots is drained rather than
            // blocked. Storing the excess is what the cap exists to prevent; discarding it is what
            // keeps the pipe from deadlocking.
            let mut sink = [0u8; 8192];
            while matches!(out.read(&mut sink), Ok(read) if read > 0) {}
            captured
        })
    });
    let stderr_handle = child.stderr.take().map(|mut err| {
        std::thread::spawn(move || {
            use std::io::Read;
            let mut captured = Vec::new();
            let _ = err.by_ref().take(64 * 1024).read_to_end(&mut captured);
            let mut sink = [0u8; 8192];
            while matches!(err.read(&mut sink), Ok(read) if read > 0) {}
            captured
        })
    });

    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                let _ = writer.join();
                // The child has exited, so these threads see EOF and return promptly.
                let stdout = stdout_handle
                    .and_then(|handle| handle.join().ok())
                    .unwrap_or_default();
                let stderr = stderr_handle
                    .and_then(|handle| handle.join().ok())
                    .unwrap_or_default();
                let stdout = String::from_utf8_lossy(&stdout).to_string();
                let stderr = String::from_utf8_lossy(&stderr).to_string();
                // The language is not needed to judge this shape: a non-empty stdout is the word
                // table, and these bytes came from the engine this build shipped.
                return judge_child_output(&stdout, &stderr, status.code(), BUNDLED_LANGUAGE);
            }
            Ok(None) => {
                if started.elapsed() > deadline {
                    let _ = child.kill();
                    let _ = child.wait();
                    let _ = writer.join();
                    // Killing the child closes both pipes, so these joins cannot block. Their
                    // output is discarded because the deadline is the verdict.
                    if let Some(handle) = stdout_handle {
                        let _ = handle.join();
                    }
                    if let Some(handle) = stderr_handle {
                        let _ = handle.join();
                    }
                    return Err(AppError::OcrFailed(format!(
                        "text recognition exceeded {}s on this page",
                        deadline.as_secs()
                    )));
                }
                std::thread::sleep(Duration::from_millis(5));
            }
            Err(error) => {
                let _ = child.kill();
                let _ = child.wait();
                let _ = writer.join();
                if let Some(handle) = stdout_handle {
                    let _ = handle.join();
                }
                if let Some(handle) = stderr_handle {
                    let _ = handle.join();
                }
                return Err(AppError::OcrFailed(format!(
                    "could not wait for the OCR engine: {error}"
                )));
            }
        }
    }
}

/// D22 PROBE (diagnostic only). One page's recognition attempt, recorded so a failure that
/// leaves the index empty can be explained without a debugger on the user's machine.
///
/// This type changes no recognition logic. [`OcrExtractor::recognize_page`] is untouched; the probe
/// runs the same child invocation through [`OcrExtractor::probe_page`] and returns what was
/// observed. It exists because two causes have already been guessed at and retracted, and the next
/// statement about this defect has to be a measurement.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OcrProbe {
    /// The resolved engine path, verbatim, and whether `is_file()` agrees it exists.
    pub executable: String,
    pub executable_exists: bool,
    /// The directory passed as the child's `current_dir`, and whether it is a directory.
    pub dll_directory: String,
    pub dll_directory_exists: bool,
    /// The directory passed as `TESSDATA_PREFIX`, and whether `eng.traineddata` is in it.
    pub tessdata_directory: String,
    pub tessdata_has_language: bool,
    /// The exact argv handed to the child, joined with spaces for one-line reading.
    pub argv: Vec<String>,
    /// Exit status as the OS reported it, or `None` when the child was signalled or timed out.
    pub exit_code: Option<i32>,
    /// Set when the child did not finish inside the deadline.
    pub timed_out: bool,
    /// The first 120 characters of stdout, and its total byte length before that truncation.
    pub stdout_first_120: String,
    pub stdout_bytes: usize,
    /// The first 120 characters of stderr, which is where a loader or language failure speaks.
    pub stderr_first_120: String,
    /// Level-5 rows the shipped parser found, and whether the TSV header was present at all.
    pub level5_rows: usize,
    pub tsv_header_present: bool,
    /// What the shipped decision path made of the same bytes. This is the branch that was taken.
    pub outcome: String,
}

impl OcrExtractor {
    /// D22 PROBE. Runs the engine exactly as [`Self::recognize_page`] does and reports what
    /// happened, without changing any recognisable behaviour.
    ///
    /// Deliberately separate from `run_child` rather than a flag inside it: a diagnostic that
    /// shares the code path it is diagnosing cannot show a defect in that path. The argv,
    /// environment and working directory are reproduced from the same functions, so a difference
    /// between the two is itself the finding.
    pub fn probe_page(&self, png: &[u8]) -> OcrProbe {
        let argv = extractor_arguments(&self.language);
        let mut probe = OcrProbe {
            executable: self.sidecar.executable.display().to_string(),
            executable_exists: self.sidecar.executable.is_file(),
            dll_directory: self.sidecar.dll_directory.display().to_string(),
            dll_directory_exists: self.sidecar.dll_directory.is_dir(),
            tessdata_directory: self.sidecar.tessdata_directory.display().to_string(),
            tessdata_has_language: self.sidecar.has_language(&self.language),
            argv,
            exit_code: None,
            timed_out: false,
            stdout_first_120: String::new(),
            stdout_bytes: 0,
            stderr_first_120: String::new(),
            level5_rows: 0,
            tsv_header_present: false,
            outcome: String::new(),
        };

        let mut command = Command::new(for_child(&self.sidecar.executable));
        command
            .args(extractor_arguments(&self.language))
            .env_clear()
            .env(
                "TESSDATA_PREFIX",
                for_child(&self.sidecar.tessdata_directory),
            )
            .current_dir(for_child(&self.sidecar.dll_directory));
        for (name, value) in
            child_environment(&self.sidecar.dll_directory, |name| std::env::var_os(name))
        {
            command.env(name, value);
        }
        let mut child = match command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
        {
            Ok(child) => child,
            Err(error) => {
                // A spawn failure is the one outcome with no child to interrogate. It is recorded
                // in the same shape as the rest so the report has one format.
                probe.outcome = format!("SPAWN_FAILED: {error}");
                return probe;
            }
        };

        if let Some(mut stdin) = child.stdin.take() {
            let png_owned = png.to_vec();
            std::thread::spawn(move || {
                use std::io::Write;
                let _ = stdin.write_all(&png_owned);
            });
        }

        let started = Instant::now();
        loop {
            match child.try_wait() {
                Ok(Some(status)) => {
                    let mut stdout = Vec::new();
                    let mut stderr = Vec::new();
                    if let Some(mut out) = child.stdout.take() {
                        use std::io::Read;
                        let _ = out
                            .by_ref()
                            .take(MAX_OUTPUT_BYTES as u64)
                            .read_to_end(&mut stdout);
                    }
                    if let Some(mut err) = child.stderr.take() {
                        use std::io::Read;
                        let _ = err.by_ref().take(64 * 1024).read_to_end(&mut stderr);
                    }
                    let stdout = String::from_utf8_lossy(&stdout).to_string();
                    let stderr = String::from_utf8_lossy(&stderr).to_string();

                    probe.exit_code = status.code();
                    probe.stdout_bytes = stdout.len();
                    probe.stdout_first_120 = stdout.chars().take(120).collect();
                    probe.stderr_first_120 = stderr.chars().take(120).collect();
                    probe.tsv_header_present = has_tsv_header(&stdout);
                    probe.level5_rows = stdout
                        .lines()
                        .filter(|line| line.split('\t').next() == Some("5"))
                        .count();
                    // The shipped decision, so the report names the branch rather than leaving it
                    // to be inferred from the numbers above.
                    probe.outcome =
                        match judge_child_output(&stdout, &stderr, status.code(), &self.language) {
                            Ok(output) if !has_tsv_header(&output) => {
                                "NON_TSV_OUTPUT (judge accepted bytes with no TSV header)"
                                    .to_string()
                            }
                            Ok(_) => {
                                let words = parse_tsv(&stdout);
                                if words.is_empty() {
                                    "EMPTY (TSV parsed, 0 words)".to_string()
                                } else {
                                    format!("WORDS ({} parsed)", words.len())
                                }
                            }
                            Err(error) => format!("ERROR {}: {error}", error.code()),
                        };
                    return probe;
                }
                Ok(None) => {
                    if started.elapsed() > self.deadline {
                        let _ = child.kill();
                        let _ = child.wait();
                        probe.timed_out = true;
                        probe.outcome = format!("TIMEOUT after {}s", self.deadline.as_secs());
                        return probe;
                    }
                    std::thread::sleep(Duration::from_millis(5));
                }
                Err(error) => {
                    probe.outcome = format!("WAIT_FAILED: {error}");
                    return probe;
                }
            }
        }
    }
}

/// Resolves the bundled engine once, keeping a failure so it can be reported per page.
///
/// **Why this type exists instead of an `Option<OcrExtractor>`.** Resolving at startup and throwing
/// the error away would be the D17 defect: a broken bundle becomes indistinguishable from a
/// document with no text, which is precisely what D-C5 forbids. So the failure is *stored* and is
/// returned again every time a page actually needs recognition. A born-digital document is
/// unaffected — it never asks — and a scanned one is told the engine is unavailable.
#[derive(Debug)]
pub struct OcrEngine {
    resolved: Result<OcrExtractor, AppError>,
}

impl OcrEngine {
    pub fn new(resolved: Result<OcrExtractor, AppError>) -> Self {
        Self { resolved }
    }

    /// One line naming what the engine resolved to, for the index trace.
    ///
    /// The 1.6.1 reports said "no OCR language pack is bundled for `eng`" with no path in them,
    /// so the only way to find out which directory the check had looked in was to guess. This
    /// puts the answer in the trace file the user is already sending back.
    pub fn resolution_summary(&self) -> String {
        match &self.resolved {
            Ok(extractor) => {
                let sidecar = extractor.sidecar();
                format!(
                    "engine={} tessdata={} has_eng={}",
                    sidecar.executable().display(),
                    sidecar.tessdata_directory().display(),
                    sidecar.has_language("eng"),
                )
            }
            Err(error) => format!("engine unresolved: {error}"),
        }
    }

    /// The engine, or the reason there is not one.
    pub fn extractor(&self) -> Result<&OcrExtractor, AppError> {
        match &self.resolved {
            Ok(extractor) => Ok(extractor),
            // Cloned per call: the failure is a fixed description and is cheap to repeat, whereas
            // `AppError` is not `Clone` and inventing a shared one would mean a `OnceLock` of a
            // borrowed error for no benefit.
            Err(error) => Err(match error {
                AppError::OcrUnavailable(detail) => AppError::OcrUnavailable(detail.clone()),
                other => AppError::OcrUnavailable(other.to_string()),
            }),
        }
    }

    /// True when the engine resolved. For status reporting and tests; never a reason to skip work.
    pub fn is_available(&self) -> bool {
        self.resolved.is_ok()
    }
}

/// The install directory a candidate list starts from, falling back to the executable's own.
///
/// Extracted so the fallback is testable: `resource_dir()` is unavailable in a unit test, and the
/// fallback is the branch a development checkout uses.
fn resolve_install_dir(resource_dir: Option<std::path::PathBuf>) -> Option<std::path::PathBuf> {
    resource_dir.or_else(|| {
        std::env::current_exe()
            .ok()?
            .parent()
            .map(|dir| dir.to_path_buf())
    })
}

/// The candidate layouts for the bundled payload, in priority order.
///
/// Extracted and pure so `tests/ocr_gates.rs` can assert the packaged layout is attempted *before*
/// the development one without a running app. Getting the order wrong is how a stale dev-checkout
/// copy would shadow the installed binary.
fn candidates(
    install_dir: Option<std::path::PathBuf>,
    manifest_dir: Option<std::path::PathBuf>,
    exe_dir: Option<std::path::PathBuf>,
) -> (
    Vec<std::path::PathBuf>,
    Vec<std::path::PathBuf>,
    Vec<std::path::PathBuf>,
) {
    let mut executables = Vec::new();
    let mut support = Vec::new();
    let mut tessdata = Vec::new();
    if let Some(dir) = install_dir {
        // Packaged: `resources/ocr/*` -> `ocr/`, so the executable and its DLLs sit together. The
        // executable is a resource here, not an `externalBin`: see the note on `engine_for_app`.
        executables.push(dir.join("ocr").join("tesseract.exe"));
        executables.push(dir.join("tesseract.exe"));
        executables.push(dir.join("binaries").join("tesseract.exe"));
        support.push(dir.join("ocr"));
        support.push(dir.clone());
        tessdata.push(dir.join("ocr").join("tessdata"));
        tessdata.push(dir.join("tessdata"));
    }
    if let Some(manifest) = manifest_dir {
        let resources = manifest.join("resources").join("ocr");
        support.push(resources.clone());
        tessdata.push(resources.join("tessdata"));
    }
    if let Some(dir) = exe_dir {
        executables.push(dir.join("tesseract.exe"));
        support.push(dir.clone());
        tessdata.push(dir.join("tessdata"));
    }
    (executables, support, tessdata)
}

/// Resolves the bundled recognition engine for a running app (P3.5 D-C8).
///
/// The first candidate is the packaged layout: every file, the executable included, is a **bundle
/// resource** under `ocr/`. That is deliberately *not* `externalBin`, which qpdf uses: `externalBin`
/// appends `-{target_triple}.exe` to the declared path and strips only the triple from the installed
/// name, which is how 1.5.0 shipped an installer containing `qpdf.exe.exe` and a compress feature
/// that could never find its engine. Resources copy the path as written. The later candidates cover
/// a development checkout, where the payload sits in
/// `src-tauri/resources/ocr/`. Both are real layouts this tree produces, so both are tried and
/// neither is guessed.
///
/// **Never `PATH`.** What runs must be the binary this build shipped. `Command` inherits the
/// environment by default, and the child is spawned with `env_clear()`, so an engine found on `PATH`
/// could not be used even if it were returned here.
pub fn engine_for_app<R: tauri::Runtime>(app: &tauri::App<R>) -> OcrEngine {
    use tauri::Manager;
    let install_dir = resolve_install_dir(app.path().resource_dir().ok());

    let manifest_dir = option_env!("CARGO_MANIFEST_DIR").map(std::path::PathBuf::from);
    let exe_dir = std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(|dir| dir.to_path_buf()));
    let (executables, support_directories, tessdata_directories) =
        candidates(install_dir, manifest_dir, exe_dir);

    // D29: choose the executable, then derive support and tessdata from *its* directory. These
    // used to be three independent `find()` calls over three parallel vectors, so the executable
    // could come from one candidate root and the language data from another. That is not a
    // hypothetical: on an installation whose resource root also happens to contain a `tessdata`
    // directory with no `eng.traineddata` in it, `has_language("eng")` answers false while the
    // real payload sits unused one directory across — and the user is told the build has no
    // English, which is a statement about the installer.
    let picked = executables
        .iter()
        .find(|path| path.is_file())
        .and_then(|executable| {
            let dir = executable.parent()?.to_path_buf();
            let support = support_directories
                .iter()
                .find(|candidate| candidate.is_dir() && dir.starts_with(candidate))
                .cloned()
                .unwrap_or_else(|| dir.clone());
            let tessdata = tessdata_directories
                .iter()
                .find(|candidate| candidate.is_dir() && dir.starts_with(candidate))
                .cloned()
                .unwrap_or_else(|| dir.join("tessdata"));
            Some((executable.clone(), support, tessdata))
        });

    let resolution = match picked {
        Some((executable, support, tessdata)) => {
            Sidecar::resolve(Some(executable), Some(support), Some(tessdata)).map(OcrExtractor::new)
        }
        None => Sidecar::resolve(None, None, None).map(OcrExtractor::new),
    };
    OcrEngine::new(resolution)
}

#[cfg(test)]
mod tests {
    use super::*;

    const HEADER: &str =
        "level\tpage_num\tblock_num\tpar_num\tline_num\tword_num\tleft\ttop\twidth\theight\tconf\ttext";

    fn row(level: u8, left: u32, top: u32, w: u32, h: u32, conf: &str, text: &str) -> String {
        format!("{level}\t1\t1\t1\t1\t1\t{left}\t{top}\t{w}\t{h}\t{conf}\t{text}")
    }

    #[test]
    fn parses_word_rows_and_ignores_structure_rows() {
        let tsv = format!(
            "{HEADER}\n{}\n{}\n{}\n",
            row(1, 0, 0, 1200, 300, "-1", ""),
            row(5, 46, 111, 401, 50, "96.2", "Determinism"),
            row(5, 477, 111, 192, 50, "96.5", "Check"),
        );
        let words = parse_tsv(&tsv);
        assert_eq!(words.len(), 2, "only level-5 rows are words");
        assert_eq!(words[0].text, "Determinism");
        assert_eq!(words[0].left, 46);
        assert_eq!(words[0].confidence, 96.2);
        assert_eq!(words[1].text, "Check");
    }

    #[test]
    fn skips_rows_whose_numbers_do_not_parse() {
        // A row with a corrupt coordinate is skipped, not defaulted to (0,0): a defaulted word is
        // indistinguishable from a legitimate low-confidence hit.
        let tsv = format!(
            "{HEADER}\n{}\n{}",
            row(5, 46, 111, 401, 50, "96.2", "kept"),
            "5\t1\t1\t1\t1\t1\tnot-a-number\t111\t401\t50\t96.2\tdropped"
        );
        let words = parse_tsv(&tsv);
        assert_eq!(words.len(), 1);
        assert_eq!(words[0].text, "kept");
    }

    #[test]
    fn skips_confidence_outside_the_valid_range() {
        let tsv = format!(
            "{HEADER}\n{}\n{}",
            row(5, 1, 1, 10, 10, "101", "impossible"),
            row(5, 1, 1, 10, 10, "50", "plausible")
        );
        let words = parse_tsv(&tsv);
        assert_eq!(words.len(), 1);
        assert_eq!(words[0].text, "plausible");
    }

    #[test]
    fn skips_short_rows_rather_than_panicking() {
        let tsv = format!("{HEADER}\n5\t1\t1\n\t\n");
        assert!(parse_tsv(&tsv).is_empty());
    }

    #[test]
    fn empty_input_is_no_words_not_an_error() {
        assert!(parse_tsv("").is_empty());
        assert!(parse_tsv(HEADER).is_empty());
    }

    #[test]
    fn words_below_the_confidence_floor_are_dropped_before_joining() {
        let tsv = format!(
            "{HEADER}\n{}\n{}",
            row(5, 1, 1, 10, 10, "95", "clear"),
            row(5, 1, 1, 10, 10, "5", "noise")
        );
        let text = words_to_text(&parse_tsv(&tsv)).expect("one word survives");
        assert_eq!(text, "clear");
        assert!(!text.contains("noise"));
    }

    #[test]
    fn no_confident_words_is_none_rather_than_an_empty_string() {
        let tsv = format!("{HEADER}\n{}", row(5, 1, 1, 10, 10, "2", "noise"));
        // `None` is D-C4's "no text here", which the index records as image-only. An empty `String`
        // would be silently dropped by `insert_pages` and look identical to a failure to report.
        assert_eq!(words_to_text(&parse_tsv(&tsv)), None);
    }

    #[test]
    fn language_tags_that_could_escape_the_tessdata_directory_are_refused() {
        for bad in ["", "..", "../../etc/passwd", "eng/../..", "a b", "e\\ng"] {
            assert!(
                !is_safe_language_tag(bad),
                "{bad:?} must not be usable as a path component"
            );
        }
        for good in ["eng", "eng_us", "chi-sim"] {
            assert!(is_safe_language_tag(good), "{good:?} is a normal tag");
        }
    }

    /// A non-zero exit must not discard text the engine actually wrote.
    ///
    /// This is candidate 3 from the 2026-12-09 pulse, and it is the difference between a legible
    /// page and a skipped one. Tesseract warns on ordinary pages — font substitution, a stray
    /// character — and exits non-zero with the whole TSV already on stdout. The old code checked
    /// `status.success()` first, so every such page became `pages_skipped`, which reads to the user
    /// exactly like an unreadable scan. No platform-specific test could have caught it: the engine
    /// has to *be* the one that warns. Stating it as a pure rule makes it testable everywhere.
    #[test]
    fn engine_output_survives_a_non_zero_exit_status() {
        let tsv = "level\tpage_num\tblock_num\tpar_num\tline_num\tword_num\tleft\ttop\twidth\t\
                   height\tconf\ttext\n5\t1\t0\t0\t0\t0\t0\t0\t0\t0\t-1\t\n\
                   5\t1\t1\t1\t1\t1\t10\t20\t80\t30\t96\tInvoicing\n";
        assert_eq!(
            judge_child_output(tsv, "Warning: font substitution", Some(1), "eng")
                .expect("output that was written must not be thrown away for a warning"),
            tsv,
            "a non-zero exit with a complete table is a readable page, not a skipped one"
        );
        // And the converse, so the guard cannot be satisfied by always returning Ok.
        let failure = judge_child_output("", "Error: cannot open input file", Some(1), "eng")
            .expect_err("nothing on stdout and an error on stderr is a real failure");
        assert_eq!(failure.code(), "OCR_FAILED");
        assert!(
            failure.to_string().contains("cannot open input file"),
            "the engine's own words must survive into the error: {failure}"
        );
    }

    /// The engine's directory must be first on its own `PATH`, and the loader's variables survive
    /// `env_clear`.
    ///
    /// Asserted on a pure function because the failure it prevents (`STATUS_DLL_NOT_FOUND`) can
    /// only be provoked on Windows, and a guard that needs the shipping platform to run is a guard
    /// that is never run. The second half of this test is the one that matters: `env_clear` is
    /// still in place, so an omission here is silent -- the child gets an environment without
    /// `SystemRoot` and fails inside the loader with no stderr at all.
    #[test]
    fn the_engine_is_given_its_own_directory_first_and_the_loaders_variables() {
        let payload = Path::new("/payload/ocr");
        let environment = child_environment(payload, |name| match name {
            "SystemRoot" => Some(std::ffi::OsString::from("C:\\Windows")),
            "TEMP" => Some(std::ffi::OsString::from("C:\\Temp")),
            "PATH" => Some(std::ffi::OsString::from("/usr/bin:/bin")),
            _ => None,
        });

        let path = environment
            .iter()
            .find(|(name, _)| name == "PATH")
            .map(|(_, value)| value.clone())
            .expect("PATH must be set explicitly, because env_clear removed it");
        let entries: Vec<_> = std::env::split_paths(&path).collect();
        assert_eq!(
            entries.first(),
            Some(&payload.to_path_buf()),
            "the payload directory must be first, or the engine loads a DLL from wherever the \
             user's PATH happens to point: {entries:?}"
        );
        assert!(
            entries.len() > 1,
            "the inherited PATH must be kept, or the child loses libraries this code cannot name"
        );

        for required in ["SystemRoot", "TEMP"] {
            assert!(
                environment.iter().any(|(name, _)| name == required),
                "{required} must survive env_clear, or the child fails inside the loader"
            );
        }
        assert!(
            !environment.iter().any(|(name, _)| name == "windir"),
            "a variable the parent does not have must not be invented"
        );
    }

    /// A loader failure must not be dressed up as an unreadable page.
    ///
    /// This is the Windows job's failure of 2026-12-09, exactly: the engine exited `0xC0000135`
    /// (`STATUS_DLL_NOT_FOUND`) and wrote nothing to stderr, because it never reached `main`. The
    /// code used to be reported as "the engine exited with code -1073741515 and wrote nothing",
    /// which is truthful and unreadable, and which sent the investigation after the user's
    /// document instead of after the payload. Naming the status is the difference between a bug
    /// report about a scan and a bug report about an installation.
    #[test]
    fn a_loader_failure_is_named_as_a_missing_library_not_a_bad_page() {
        let failure = judge_child_output("", "", Some(-1073741515), "eng")
            .expect_err("a loader failure is an error");
        let text = failure.to_string();
        assert!(
            text.contains("STATUS_DLL_NOT_FOUND"),
            "the status must be named, not printed as a bare negative number: {text}"
        );
        assert!(
            text.contains("not a problem with the page"),
            "the user must be told this is an installation problem: {text}"
        );
    }

    /// A missing language pack is a bundle problem and must be named as one (ruled Q3).
    #[test]
    fn a_missing_language_pack_is_reported_as_a_language_problem_not_a_bad_page() {
        let failure = judge_child_output(
            "",
            "Error opening data file ./tessdata/deu.traineddata",
            Some(1),
            "deu",
        )
        .expect_err("a missing pack is an error");
        // D30: no longer `OCR_LANGUAGE_UNAVAILABLE`. That verdict stopped the run and told the
        // operator the build had no English pack, twice, while `has_language` said it did. The
        // engine's words now travel on the error so the claim can be checked.
        assert_eq!(failure.code(), "OCR_FAILED", "{failure}");
        assert!(
            failure.to_string().contains("deu.traineddata"),
            "the engine's own words must survive: {failure}"
        );
    }

    /// D28: stderr that merely *mentions* tessdata is not a missing English pack.
    ///
    /// This is the failure the operator hit on a build that shipped `eng.traineddata`. Every
    /// one of these lines was previously classified as "no OCR language pack is bundled for
    /// \"eng\"" — a statement about the installation made on evidence about a config file.
    #[test]
    fn ordinary_tessdata_stderr_is_not_called_a_missing_english_pack() {
        let cases = [
            "Error opening data file ./tessdata/configs/tsv\nPlease make sure the TESSDATA_PREFIX environment variable is set to your tessdata directory.",
            "Warning: Invalid resolution 0 dpi. Using 70 instead.",
            "TESSDATA_PREFIX is not set; using the directory beside the executable.",
            "Error opening data file ./tessdata/deu.traineddata",
        ];
        for stderr in cases {
            let failure = judge_child_output("", stderr, Some(1), "eng")
                .expect_err("the engine produced no output, so this is a failure");
            assert_ne!(
                failure.code(),
                "OCR_LANGUAGE_UNAVAILABLE",
                "this stderr says nothing about the English pack, yet it was reported as a \
                 missing one: {stderr:?}"
            );
        }
    }

    /// And the genuine case still has to be named correctly.
    #[test]
    fn a_genuinely_missing_english_pack_is_still_named() {
        let failure = judge_child_output(
            "",
            "Error opening data file ./tessdata/eng.traineddata\nFailed loading language 'eng'",
            Some(1),
            "eng",
        )
        .expect_err("a missing pack is an error");
        assert_eq!(failure.code(), "OCR_FAILED", "{failure}");
        assert!(
            failure.to_string().contains("eng.traineddata"),
            "the file tesseract named must survive: {failure}"
        );
    }

    /// D30: the real stderr from the operator's machine, which passed `has_language` and was
    /// still classified as "no English pack" by two shipped builds.
    ///
    /// Asserted against the *predicate*, not the resulting error: D30 also stopped that verdict
    /// from being used to abort the run, so a test that only read the error message would keep
    /// passing if the predicate regressed. The predicate is the thing that was wrong.
    /// D31: the operator's real stderr, verbatim, in the shape that broke the engine.
    ///
    /// `\\?\C:\\...\\tessdata/eng.traineddata` — verbatim prefix, mixed separators. Rust opens
    /// that path; tesseract does not. That is why `has_language` said true while the engine said
    /// "Failed loading language 'eng'".
    #[test]
    fn the_verbatim_prefix_is_removed_before_the_engine_sees_a_path() {
        assert_eq!(
            strip_verbatim_prefix(r"\\?\C:\Users\Atif\AppData\Local\DocuPro\ocr\tessdata"),
            r"C:\Users\Atif\AppData\Local\DocuPro\ocr\tessdata"
        );
        // A UNC share keeps its UNC form, minus the marker.
        assert_eq!(
            strip_verbatim_prefix(r"\\?\UNC\server\share\tessdata"),
            r"\\server\share\tessdata"
        );
        // Anything else is untouched, so a POSIX path or a plain drive path is not mangled.
        assert_eq!(
            strip_verbatim_prefix("/home/user/tessdata"),
            "/home/user/tessdata"
        );
        assert_eq!(strip_verbatim_prefix(r"C:\DocuPro\ocr"), r"C:\DocuPro\ocr");
    }

    /// And the helper hands back a path that no longer carries the marker.
    #[test]
    fn for_child_returns_the_stripped_path() {
        let verbatim = std::path::Path::new(r"\\?\C:\DocuPro\ocr\tessdata");
        assert_eq!(
            for_child(verbatim).to_string_lossy(),
            r"C:\DocuPro\ocr\tessdata"
        );
        let plain = std::path::Path::new("/opt/docupro/ocr/tessdata");
        assert_eq!(for_child(plain), plain);
    }

    #[test]
    fn a_tsv_config_complaint_is_not_a_missing_english_pack() {
        let stderr = "Error opening data file \\\\?\\C:\\Users\\Atif\\AppData\\Local\\DocuPro\\ocr\\tessdata\\configs\\tsv\\nplease make a config file";
        assert!(
            !names_a_missing_language_pack(stderr, "eng"),
            "a config complaint mentions tessdata but not a missing English pack"
        );
    }

    /// D30: and the genuine case still reaches the predicate, so the tightening did not disable it.
    #[test]
    fn a_genuinely_missing_pack_still_satisfies_the_predicate() {
        assert!(names_a_missing_language_pack(
            "Failed loading language 'eng'",
            "eng"
        ));
        assert!(names_a_missing_language_pack(
            "Error opening data file ./tessdata/eng.traineddata",
            "eng"
        ));
        // A different language is not this language.
        assert!(!names_a_missing_language_pack(
            "Failed loading language 'deu'",
            "eng"
        ));
    }

    /// D29: a decoy `tessdata` at the install root must not shadow the real one beside the exe.
    ///
    /// `engine_for_app` used to pick executable, support and tessdata with three independent
    /// `find()` calls. An installation carrying an empty `tessdata/` at the resource root while
    /// the real payload sat in `ocr/tessdata/` could therefore resolve the exe from one directory
    /// and the language data from another — and `has_language("eng")` would answer false while
    /// `eng.traineddata` was present a directory across. The user was then told the build had no
    /// English pack, which is a claim about the installer, made on evidence about a stray folder.
    #[test]
    fn the_language_data_is_chosen_from_the_same_root_as_the_executable() {
        let root = std::env::temp_dir().join(format!("ocr-d29-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let ocr = root.join("ocr");
        let ocr_tess = ocr.join("tessdata");
        std::fs::create_dir_all(&ocr_tess).unwrap();
        std::fs::write(ocr.join("tesseract.exe"), b"stub").unwrap();
        std::fs::write(ocr_tess.join("eng.traineddata"), b"stub").unwrap();
        // The decoy: a tessdata directory at the root, with no English pack in it.
        let decoy = root.join("tessdata");
        std::fs::create_dir_all(&decoy).unwrap();

        let (executables, support, tessdata) = candidates(Some(root.clone()), None, None);
        let picked = executables
            .iter()
            .find(|p| p.is_file())
            .and_then(|exe| {
                let dir = exe.parent()?.to_path_buf();
                let support = support
                    .iter()
                    .find(|c| c.is_dir() && dir.starts_with(c))
                    .cloned()
                    .unwrap_or_else(|| dir.clone());
                let tess = tessdata
                    .iter()
                    .find(|c| c.is_dir() && dir.starts_with(c))
                    .cloned()
                    .unwrap_or_else(|| dir.join("tessdata"));
                Some((exe.clone(), support, tess))
            })
            .expect("the packaged layout resolves");

        let sidecar = Sidecar::resolve(Some(picked.0), Some(picked.1), Some(picked.2))
            .expect("the packaged layout is complete");
        assert!(
            sidecar.has_language("eng"),
            "the English pack is beside the executable; the empty root-level tessdata/ must not \
             be chosen instead. Resolved tessdata: {}",
            sidecar.tessdata_directory().display()
        );

        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn has_language_reads_the_pack_from_tessdata_and_refuses_an_escape() {
        let root = std::env::temp_dir().join(format!("ocr-lang-{}", std::process::id()));
        let tessdata = root.join("tessdata");
        std::fs::create_dir_all(&tessdata).unwrap();
        std::fs::write(tessdata.join("eng.traineddata"), b"stub").unwrap();

        let exe = root.join("tesseract.exe");
        std::fs::write(&exe, b"stub").unwrap();

        let sidecar = Sidecar::resolve(Some(exe), Some(root.clone()), Some(tessdata.clone()))
            .expect("a complete stub bundle resolves");
        assert!(sidecar.has_language("eng"));
        assert!(!sidecar.has_language("deu"), "only English is bundled");
        assert!(
            !sidecar.has_language("../../eng"),
            "a traversing tag is refused"
        );

        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn a_bundle_missing_tessdata_is_unavailable_rather_than_silently_language_less() {
        let root = std::env::temp_dir().join(format!("ocr-notdata-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let exe = root.join("tesseract.exe");
        std::fs::write(&exe, b"stub").unwrap();

        let error = Sidecar::resolve(Some(exe.clone()), Some(root.clone()), None)
            .expect_err("no tessdata directory must refuse");
        assert_eq!(error.code(), "OCR_UNAVAILABLE");

        let missing = root.join("nope");
        let error = Sidecar::resolve(Some(exe), Some(root.clone()), Some(missing))
            .expect_err("a tessdata directory that does not exist must refuse");
        assert_eq!(error.code(), "OCR_UNAVAILABLE");

        std::fs::remove_dir_all(&root).ok();
    }

    /// The engine must be given its options **before** the positional arguments.
    ///
    /// Tesseract stops option parsing at the first non-option argument, so `stdin stdout tsv -l eng`
    /// makes it treat `-l` and `eng` as config-file names, print `read_params_file: Can't open -l`,
    /// and fall back to its built-in default language. Measured 2026-12-09 on 5.3.4. It stayed
    /// invisible because the default *is* `eng`, so the one language this build ships looked fine —
    /// the defect would only surface as "recognition is broken" once a second language or a
    /// non-default `--psm` mattered, with no error a user could report.
    ///
    /// This asserts the constructed argument vector rather than running a child: the contract is
    /// about ordering, and a real child would pass on any host whose default happens to be `eng`,
    /// which is exactly the false green the bug already produced once.
    /// A page the engine read but could not trust is **not** a blank page.
    ///
    /// This is the distinction D20 needed: the German page could plausibly have gone this way — many
    /// words, all under the confidence floor — and the outcome would then have said "nothing to
    /// recognise" when the truth was "read 40 words, best 21%". Mutation: reporting
    /// `Recognition::Empty` for this case SURVIVED every other test in the crate before this one
    /// existed.
    #[test]
    fn words_below_the_floor_are_below_floor_not_empty() {
        let words = vec![
            RecognizedWord {
                text: "Mehrarbeit".into(),
                left: 0,
                top: 0,
                width: 10,
                height: 10,
                confidence: 12.0,
            },
            RecognizedWord {
                text: "vermerkt".into(),
                left: 0,
                top: 0,
                width: 10,
                height: 10,
                confidence: MIN_CONFIDENCE - 2.0,
            },
        ];
        assert_eq!(
            super::classify(&words),
            Recognition::BelowFloor {
                words: 2,
                best: MIN_CONFIDENCE - 2.0
            },
            "two readable-but-untrusted words must be reported as below the floor, naming the best \
             score, not as an empty page"
        );
        assert_eq!(
            super::classify(&[]),
            Recognition::Empty,
            "no rows at all is the only shape that means empty"
        );
    }

    #[test]
    fn a_word_at_the_floor_is_indexed() {
        let words = vec![RecognizedWord {
            text: "Mehrarbeit".into(),
            left: 0,
            top: 0,
            width: 10,
            height: 10,
            confidence: MIN_CONFIDENCE,
        }];
        assert_eq!(
            super::classify(&words),
            Recognition::Text("Mehrarbeit".to_string()),
            "the floor is inclusive; a word exactly at it is trusted"
        );
    }

    #[test]
    fn engine_options_precede_the_positional_arguments() {
        assert_eq!(
            super::extractor_arguments("eng"),
            [
                "-l",
                "eng",
                "--psm",
                "3",
                "-c",
                "thresholding_method=2",
                "stdin",
                "stdout",
                "tsv"
            ],
            "options must precede the positional arguments; putting `-l eng` after `tsv` makes \
             tesseract treat them as config files and silently use its default language"
        );
    }

    /// `-c` takes **one** argument of the form `key=value`.
    ///
    /// Measured 2026-12-10: splitting it into `-c`, `key`, `value` makes tesseract print
    /// `Missing = in configvar assignment` and then read the rest of the command line as config file
    /// names, so the whole page silently produces no words. The split form looks perfectly
    /// plausible, which is why this is asserted on the argument vector rather than trusted.
    #[test]
    fn the_thresholding_option_is_one_key_equals_value_argument() {
        let arguments = super::extractor_arguments("eng");
        let position = arguments
            .iter()
            .position(|argument| argument.starts_with("thresholding_method="))
            .expect("the engine must be told which thresholding method to use");
        assert_eq!(
            arguments[position - 1],
            "-c",
            "the setting must follow `-c`"
        );
        assert_eq!(
            arguments[position],
            format!("thresholding_method={}", super::THRESHOLDING_METHOD),
            "the key and value must be a single argument; `-c key value` is a hard error"
        );
        assert!(
            !arguments
                .iter()
                .any(|argument| argument == "thresholding_method"),
            "a bare key means the setting was split across arguments"
        );
        assert_eq!(
            super::THRESHOLDING_METHOD,
            "2",
            "method 2 is Sauvola, the only local method; 0 is Otsu and 1 is Leptonica's adaptive \
             variant, and Otsu is what cannot read a shadow"
        );
        // The table format must still be the last argument: it is a config file name, not an option.
        assert_eq!(arguments.last().map(String::as_str), Some("tsv"));
    }

    /// A real table is accepted; a plain-text fallback is not.
    ///
    /// This is the runtime proof that `tessdata/configs/tsv` did its job. When it is missing the
    /// engine logs `read_params_file: Can't open tsv` and writes plain text, and the parser then
    /// finds no `level == 5` rows and files a legible page as image-only — D20's second cause.
    #[test]
    fn only_a_tsv_header_is_accepted_as_tsv() {
        let real = "level\tpage_num\tblock_num\tpar_num\tline_num\tword_num\tleft\ttop\twidth\theight\tconf\ttext";
        assert!(super::has_tsv_header(real));
        // A page with no text still emits the header, and that is a legitimate empty page.
        assert!(super::has_tsv_header(&format!("{real}\n")));

        // The plain-text fallback: one line of words, no header.
        assert!(
            !super::has_tsv_header("PASSPORT\nSurname MUELLER\n"),
            "plain text was accepted as a TSV table"
        );
        // A header with the wrong column order is not the table this parser indexes.
        assert!(!super::has_tsv_header("page_num\tlevel\tblock_num"));
        assert!(!super::has_tsv_header(""));
        assert!(!super::has_tsv_header("\n"));
    }

    /// The below-floor counts must survive the round trip into the page record.
    ///
    /// These two numbers are what separate "the ink was never segmented" from "the ink was read and
    /// rejected", so a parse that quietly returned zeros would restore exactly the ambiguity D21
    /// added the record to remove.
    #[test]
    fn below_floor_counts_are_recovered_from_the_reason() {
        let (words, best) = crate::index::parse_below_floor_counts(
            "text recognition read 40 word(s) but none reached the 30% confidence floor (best 22%)",
        );
        assert_eq!(words, Some(40));
        assert_eq!(best, Some(22));

        // A reason of another shape yields nothing rather than a misleading zero.
        assert_eq!(
            crate::index::parse_below_floor_counts("text recognition found no words on the page"),
            (None, None)
        );
        assert_eq!(
            crate::index::parse_below_floor_counts(""),
            (None, None),
            "an absent reason must not read as a measured zero"
        );
    }

    #[test]
    fn a_missing_engine_is_unavailable_and_not_a_failed_page() {
        let error = Sidecar::resolve(None, None, None).expect_err("no engine must refuse");
        // The distinction D-C5 exists for: this must never be reported as "the page had no text".
        assert_eq!(error.code(), "OCR_UNAVAILABLE");
    }
}
