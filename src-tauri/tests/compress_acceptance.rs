//! P3.4's acceptance shape: the falsifiers in `docs/P3.4-ORGANIZE-COMPRESS-DESIGN.md` §6.
//!
//! Each test here is written to **fail before it passes**. Several of them are stated as *pairs*
//! because the single-sided version is the one that passes wrongly: a test that "a signed document
//! is refused" is satisfied by a function that refuses everything, and a test that "the refusal is
//! an error" is satisfied by a file-not-found.
//!
//! ## What this file can and cannot prove on this machine
//!
//! The design's §1 facts were measured on **qpdf 11.9.0**, because it is the only build that runs on
//! this arm64 host (§1.1 disclosed the version gap). Row 9 therefore requires the behavioural facts
//! — the signature verdict, the exit-code table, the file closure — to be **re-measured on 12.4.2 on
//! Windows x64** before the phase closes. That re-measurement cannot happen here, and this file does
//! not pretend otherwise.
//!
//! So the file is split by what each half can actually prove:
//!
//! * The **portable** half proves the *editor's* behaviour on any host: the gate, the
//!   temp-and-rename sequence, the exit-code map, the deadline, and the words the user reads. Where
//!   it needs a child process it uses a **stub script** that plays qpdf, so the real
//!   `std::process::Command` path runs — no mock, and no dependence on a Windows-only binary.
//! * The **`cfg(windows)`** half is `row_9_*`. It requires the real bundled sidecar and **fails
//!   hard** when it is absent, because a Windows build with no qpdf presents the defect to users as
//!   "compress does nothing". It is not `#[ignore]`d: an ignored test here would leave
//!   `--include-ignored` green while row 9 was never measured, which is the green pass wearing a
//!   label the charter bans. Off Windows it is not compiled, so nothing claims it ran.

use document_reader_lib::editor::compress::{
    compress_into_temp, intact_refusal, signature_verdict, Compressed, Options, Sidecar, Verdict,
    DEFAULT_DEADLINE,
};
use document_reader_lib::editor::pages::{crop_pages, insert_pages, number_pages, NumberPosition};
use document_reader_lib::editor::signature::badge::Integrity;
use document_reader_lib::editor::signature::pfx::{import_bytes, ImportedIdentity};
use document_reader_lib::editor::signature::sign::sign_save;
#[cfg(windows)]
use document_reader_lib::editor::signature::verify::inspect;
use lopdf::{dictionary, Document, Object};
use std::path::PathBuf;
// Only the POSIX-stub helpers take a bare `&Path`; the Windows rows build `Sidecar`s instead, so
// an ungated import is unused there and a Windows `cargo check` warns on it.
#[cfg(unix)]
use std::path::Path;

const PFX_PASSWORD: &str = "correct-horse";

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("src-tauri has a parent")
        .to_path_buf()
}

fn fixture_identity() -> ImportedIdentity {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/signing/signer.pfx");
    let bytes =
        std::fs::read(&path).unwrap_or_else(|error| panic!("read {}: {error}", path.display()));
    import_bytes(&bytes, PFX_PASSWORD)
        .expect("the fixture PFX opens")
        .identities
        .into_iter()
        .next()
        .expect("the fixture PFX carries one identity")
}

/// A one-page document on disk, returned with the directory that owns it.
fn source_on_disk(name: &str, text: &str) -> (tempfile::TempDir, PathBuf) {
    let dir = tempfile::tempdir().expect("temp dir");
    let path = dir.path().join(name);

    let mut document = Document::with_version("1.7");
    let pages_id = document.new_object_id();
    // **The font and its `/Resources` entry are part of being well-formed, not decoration.** The
    // first version drew with `/F1` and declared no resources, which is a defective page. qpdf
    // 11.9.0 silently tolerated it and qpdf 12.4.2 repaired it and exited 3 -- so the row asserting
    // "a clean document produces no repair note" failed only on the newer engine (47364499110).
    // The fixture was the defect. A page that names a font it never declares is not clean, and a
    // helper called `source_on_disk` must not quietly rely on one engine's leniency.
    let font_id = document.add_object(dictionary! {
        "Type" => "Font",
        "Subtype" => "Type1",
        "BaseFont" => "Helvetica",
        "Encoding" => "WinAnsiEncoding",
    });
    let resources_id = document.add_object(dictionary! {
        "Font" => dictionary! { "F1" => Object::Reference(font_id) },
    });
    let content_id = document.add_object(lopdf::Stream::new(
        dictionary! {},
        format!("BT /F1 24 Tf 72 720 Td ({text}) Tj ET").into_bytes(),
    ));
    let page_id = document.add_object(dictionary! {
        "Type" => "Page",
        "Parent" => pages_id,
        "MediaBox" => vec![0.into(), 0.into(), 612.into(), 792.into()],
        "Resources" => Object::Reference(resources_id),
        "Contents" => content_id,
    });
    document.objects.insert(
        pages_id,
        Object::Dictionary(dictionary! {
            "Type" => "Pages",
            "Kids" => vec![page_id.into()],
            "Count" => 1,
        }),
    );
    let catalog_id = document.add_object(dictionary! {
        "Type" => "Catalog",
        "Pages" => pages_id,
    });
    document.trailer.set("Root", catalog_id);
    document.save(&path).expect("write the source");
    (dir, path)
}

/// A signed one-page document's bytes on disk.
fn signed_on_disk(name: &str) -> (tempfile::TempDir, PathBuf) {
    let (dir, source) = source_on_disk(name, "a signed page");
    let identity = fixture_identity();
    let outcome = sign_save(&source, &identity).expect("signing succeeds");
    // `sign_save` writes beside the source; keep the directory alive for the caller.
    (dir, PathBuf::from(outcome.path))
}

/// A sidecar whose support directory is the stub's own: the development-checkout shape, where
/// `externalBin` puts everything in one place. The split-bundle shape is asserted directly in
/// `editor::compress`'s `the_child_runs_from_the_dll_directory_not_the_executables`.
#[cfg(unix)]
fn sidecar(stub: &Path) -> Sidecar {
    Sidecar {
        executable: stub.to_path_buf(),
        dll_directory: stub.parent().expect("the stub has a parent").to_path_buf(),
    }
}

/// A stub executable that plays qpdf, so the child-process path runs for real on any platform with
/// a POSIX shell. Windows has no `sh`, so this helper is `cfg(unix)` and the tests that use it are
/// too; the Windows-only equivalents are the ignored tests below.
#[cfg(unix)]
fn qpdf_stub(directory: &Path, body: &str) -> PathBuf {
    use std::io::Write;
    use std::os::unix::fs::PermissionsExt;
    let path = directory.join("qpdf-stub.sh");
    let mut file = std::fs::File::create(&path).expect("create stub");
    writeln!(file, "#!/bin/sh\n{body}").expect("write stub");
    file.flush().expect("flush stub");
    let mut permissions = std::fs::metadata(&path).expect("stat stub").permissions();
    permissions.set_mode(0o755);
    std::fs::set_permissions(&path, permissions).expect("chmod stub");
    path
}

// =============================================================================================
// Row 13 (ruled Q1): a Damaged input compresses and reports it; an Intact one refuses.
//
// Both directions, because either one alone is satisfied by a wrong implementation. A gate that
// refuses everything passes the Intact half; a gate that refuses nothing passes the Damaged half.
// =============================================================================================

#[test]
fn row_13_an_intact_signature_is_read_as_intact_and_a_refusal_is_offered() {
    let (_dir, path) = signed_on_disk("intact.pdf");
    let bytes = std::fs::read(&path).expect("read the signed file");

    let verdict = signature_verdict(&bytes).expect("the gate reads the file");
    assert_eq!(
        verdict,
        verdict.clone(),
        "the verdict must be readable without consuming it"
    );
    assert!(
        matches!(verdict, Verdict::Intact { .. }),
        "a freshly signed document must read as Intact, got {verdict:?}"
    );
    assert!(verdict.refuses(), "an Intact signature must refuse");

    let refusal = intact_refusal(&verdict).expect("an Intact verdict carries a refusal");
    assert!(
        refusal.contains("would break the signature"),
        "the refusal must state what is at stake: {refusal}"
    );
    assert!(
        refusal.contains("Keep the document signed") && refusal.contains("remove the signature"),
        "the refusal must offer both honest choices: {refusal}"
    );
}

#[test]
fn row_13_an_already_damaged_signature_does_not_refuse_and_produces_a_notice() {
    // Damage the file the way a foreign tool would: flip a byte inside the signed range. The
    // signature exists and no longer verifies, which is exactly the input Q1 ruled must compress.
    let (_dir, path) = signed_on_disk("damaged.pdf");
    let mut bytes = std::fs::read(&path).expect("read the signed file");

    // Byte 0 is inside the first `/ByteRange` (which starts at 0), so this is inside what the
    // signature covers. Damaging the gap or the appended blob would prove nothing.
    bytes[0] ^= 0xFF;
    std::fs::write(&path, &bytes).expect("write the damaged file");

    let verdict = signature_verdict(&bytes).expect("the gate reads the damaged file");
    assert!(
        matches!(verdict, Verdict::AlreadyDamaged { .. }),
        "a tampered signature must read as Damaged, got {verdict:?}"
    );
    assert!(
        !verdict.refuses(),
        "ruled Q1: an already-damaged signature must NOT block the compress"
    );
    assert!(
        intact_refusal(&verdict).is_none(),
        "a damaged input has no refusal, because it is not refused"
    );

    // And the disclosure the UI must render (D-O10).
    let result = Compressed {
        before: bytes.len() as u64,
        after: 1,
        optimize_images: false,
        signature_subject: None,
        input_integrity: Some(Integrity::Damaged),
        repair_note: None,
    };
    let notice = result
        .pre_existing_damage_notice()
        .expect("a damaged input must produce a disclosure");
    assert!(notice.contains("already damaged before this operation"));
    assert!(
        notice.contains("did not break it"),
        "the disclosure must not read as an accusation of the app: {notice}"
    );
}

#[test]
fn row_13_an_unsigned_document_is_neither_refused_nor_noticed() {
    let (_dir, path) = source_on_disk("unsigned.pdf", "nothing signed here");
    let bytes = std::fs::read(&path).expect("read the file");

    let verdict = signature_verdict(&bytes).expect("the gate reads an unsigned file");
    assert!(matches!(verdict, Verdict::Unsigned));
    assert!(!verdict.refuses());
    assert!(intact_refusal(&verdict).is_none());

    let result = Compressed {
        before: bytes.len() as u64,
        after: 1,
        optimize_images: false,
        signature_subject: None,
        input_integrity: None,
        repair_note: None,
    };
    assert!(
        result.pre_existing_damage_notice().is_none(),
        "an unsigned document has nothing to disclose"
    );
}

// =============================================================================================
// Row 2 / D-O2: the temp-and-rename sequence. The original must survive every failure.
// =============================================================================================

#[cfg(unix)]
#[test]
fn row_2_a_failed_compress_leaves_the_original_byte_identical() {
    let dir = tempfile::tempdir().expect("temp dir");
    let stub = qpdf_stub(dir.path(), "printf 'partial' > \"$2\"\nexit 2");
    let source = dir.path().join("original.pdf");
    let original = b"the original bytes, exactly as the user had them";
    std::fs::write(&source, original).expect("write the original");

    let outcome = compress_into_temp(
        &sidecar(&stub),
        &source,
        Options::default(),
        DEFAULT_DEADLINE,
    );
    assert!(outcome.is_err(), "exit 2 must be a failure");

    assert_eq!(
        std::fs::read(&source).expect("the original still exists"),
        original,
        "a failed compress must not touch the original"
    );
}

#[cfg(unix)]
#[test]
fn row_2_a_successful_compress_never_names_the_original_as_its_output() {
    // The stub records the output path it was handed, which is the only way to prove the user's
    // path was not passed to the child -- a claim the caller's code makes and nothing else checks.
    let dir = tempfile::tempdir().expect("temp dir");
    let stub = qpdf_stub(
        dir.path(),
        "printf '%s' \"$2\" > \"$2.recorded\"\nprintf 'compressed' > \"$2\"",
    );
    let source = dir.path().join("original.pdf");
    std::fs::write(&source, b"original").expect("write the original");

    let (temp, note) = compress_into_temp(
        &sidecar(&stub),
        &source,
        Options::default(),
        DEFAULT_DEADLINE,
    )
    .expect("compress");
    assert!(note.is_none(), "exit 0 carries no repair note");

    let recorded = std::fs::read_to_string(format!("{}.recorded", temp.path().display()))
        .expect("the stub recorded its output path");
    assert_ne!(
        Path::new(&recorded),
        source,
        "qpdf must never be told to write over the user's document"
    );
    assert_eq!(
        Path::new(&recorded).parent(),
        source.parent(),
        "the temp must be a sibling, so the later rename is same-volume"
    );
    // And the original is still the original.
    assert_eq!(std::fs::read(&source).expect("original"), b"original");
}

#[cfg(unix)]
#[test]
fn row_2_persisting_puts_the_compressed_bytes_in_place_in_one_rename() {
    let dir = tempfile::tempdir().expect("temp dir");
    let stub = qpdf_stub(dir.path(), "printf 'smaller' > \"$2\"");
    let source = dir.path().join("original.pdf");
    std::fs::write(&source, b"the larger original").expect("write the original");

    let (temp, _) = compress_into_temp(
        &sidecar(&stub),
        &source,
        Options::default(),
        DEFAULT_DEADLINE,
    )
    .expect("compress");
    // Before the rename the original is untouched; after it, replaced.
    assert_eq!(
        std::fs::read(&source).expect("original"),
        b"the larger original"
    );
    temp.persist(&source).expect("persist");

    assert_eq!(std::fs::read(&source).expect("replaced"), b"smaller");
}

// =============================================================================================
// Row 3 / D-O4: the exit-code map, including that 3 is success *with* a note rather than silence.
// =============================================================================================

#[cfg(unix)]
#[test]
fn row_3_exit_three_is_success_and_its_repair_note_reaches_the_caller() {
    let dir = tempfile::tempdir().expect("temp dir");
    let stub = qpdf_stub(
        dir.path(),
        "printf 'fixed a broken xref and rebuilt it\\n' >&2\nprintf 'repaired' > \"$2\"\nexit 3",
    );
    let source = dir.path().join("original.pdf");
    std::fs::write(&source, b"original").expect("write the original");

    let (temp, note) = compress_into_temp(
        &sidecar(&stub),
        &source,
        Options::default(),
        DEFAULT_DEADLINE,
    )
    .expect("exit 3 is success");
    assert_eq!(
        note.as_deref(),
        Some("fixed a broken xref and rebuilt it"),
        "the repair must be surfaced, not swallowed"
    );
    assert_eq!(std::fs::read(temp.path()).expect("output"), b"repaired");
}

#[cfg(unix)]
#[test]
fn row_3_a_zero_byte_output_is_a_failure_even_on_exit_zero() {
    // The measured `/Pages`-loop shape: qpdf reports success and leaves nothing usable. Renaming
    // that into place would replace the user's document with an empty file.
    let dir = tempfile::tempdir().expect("temp dir");
    let stub = qpdf_stub(dir.path(), ": > \"$2\"\nexit 0");
    let source = dir.path().join("original.pdf");
    let original = b"original";
    std::fs::write(&source, original).expect("write the original");

    let outcome = compress_into_temp(
        &sidecar(&stub),
        &source,
        Options::default(),
        DEFAULT_DEADLINE,
    );
    let error = outcome.expect_err("an empty output must be a failure");
    assert!(error.to_string().contains("empty file"), "got {error}");
    assert_eq!(std::fs::read(&source).expect("original"), original);
}

// =============================================================================================
// Row 4 / D-O3: the deadline. qpdf has no timeout flag, so a hang must be ours to stop.
// =============================================================================================

#[cfg(unix)]
#[test]
fn row_4_a_hung_engine_is_stopped_at_the_deadline() {
    let dir = tempfile::tempdir().expect("temp dir");
    let stub = qpdf_stub(dir.path(), "sleep 30");
    let source = dir.path().join("original.pdf");
    std::fs::write(&source, b"original").expect("write the original");

    let started = std::time::Instant::now();
    let error = compress_into_temp(
        &sidecar(&stub),
        &source,
        Options::default(),
        std::time::Duration::from_millis(200),
    )
    .expect_err("a hung child must not be awaited forever");
    assert!(error.to_string().contains("did not finish"), "got {error}");
    assert!(
        started.elapsed() < std::time::Duration::from_secs(15),
        "the call must return near the deadline, not near the child's own exit"
    );
    assert_eq!(std::fs::read(&source).expect("original"), b"original");
}

// =============================================================================================
// Row 5 / D-O1's UI half: the refusal text, asserted as words rather than as an error code.
// =============================================================================================

#[test]
fn row_5_the_refusal_names_the_signer_when_the_certificate_carries_one() {
    let verdict = Verdict::Intact {
        subject: Some("CN=Test Signer".to_string()),
        certification_level: None,
    };
    let text = intact_refusal(&verdict).expect("refusal text");
    assert!(
        text.contains("CN=Test Signer"),
        "the refusal must name the signer, not just the fact of a signature: {text}"
    );
}

// =============================================================================================
// Row 6: the organize operations, in-process, no sidecar (D-O9).
// =============================================================================================

fn two_page_document(labels: &[&str]) -> Document {
    let mut document = Document::with_version("1.7");
    let pages_id = document.new_object_id();
    let font_id = document.add_object(dictionary! {
        "Type" => "Font",
        "Subtype" => "Type1",
        "BaseFont" => "Helvetica",
    });
    let resources_id = document.add_object(dictionary! {
        "Font" => dictionary! { "F1" => font_id },
    });
    let mut kids = Vec::new();
    for label in labels {
        let content_id = document.add_object(lopdf::Stream::new(
            dictionary! {},
            format!("BT /F1 24 Tf 72 720 Td ({label}) Tj ET").into_bytes(),
        ));
        let page_id = document.add_object(dictionary! {
            "Type" => "Page",
            "Parent" => pages_id,
            "MediaBox" => vec![0.into(), 0.into(), 612.into(), 792.into()],
            "Contents" => content_id,
            "Resources" => resources_id,
        });
        kids.push(Object::Reference(page_id));
    }
    document.objects.insert(
        pages_id,
        Object::Dictionary(dictionary! {
            "Type" => "Pages",
            "Kids" => Object::Array(kids),
            "Count" => labels.len() as i64,
        }),
    );
    let catalog_id = document.add_object(dictionary! {
        "Type" => "Catalog",
        "Pages" => pages_id,
    });
    document.trailer.set("Root", catalog_id);
    document
}

fn page_text(document: &Document, number: u32) -> String {
    let id = *document
        .get_pages()
        .get(&number)
        .unwrap_or_else(|| panic!("no page {number}"));
    String::from_utf8_lossy(&document.get_page_content(id)).to_string()
}

#[test]
fn row_6_insert_preserves_order_and_survives_a_save() {
    let mut document = two_page_document(&["one", "two"]);
    let donor = two_page_document(&["DONOR-A", "DONOR-B"]);

    let total = insert_pages(&mut document, &donor, 2).expect("insert");
    assert_eq!(total, 4);
    assert!(page_text(&document, 1).contains("one"));
    assert!(page_text(&document, 2).contains("DONOR-A"));
    assert!(page_text(&document, 3).contains("DONOR-B"));
    assert!(page_text(&document, 4).contains("two"));

    // A shallow copy would leave the inserted page's /Contents dangling outside this document.
    let mut buffer = Vec::new();
    document.save_to(&mut buffer).expect("save");
    let reloaded = Document::load_mem(&buffer).expect("reload");
    assert!(page_text(&reloaded, 2).contains("DONOR-A"));
}

#[test]
fn row_6_crop_hides_and_does_not_delete() {
    // The distinction the UI has to state: "I cropped the confidential column out" is false.
    let mut document = two_page_document(&["visible text"]);
    let before = page_text(&document, 1);

    let cropped = crop_pages(&mut document, &[1], (0.0, 0.0, 100.0, 100.0)).expect("crop");
    assert_eq!(cropped, 1);

    let page_id = *document.get_pages().get(&1).expect("page 1");
    let page = document
        .get_object(page_id)
        .expect("page object")
        .as_dict()
        .unwrap();
    assert!(page.has(b"CropBox"), "the crop must be recorded");
    assert_eq!(
        page_text(&document, 1),
        before,
        "the content outside the box must still be in the file"
    );
}

#[test]
fn row_6_numbering_is_a_content_stamp_that_survives_a_save() {
    let mut document = two_page_document(&["first", "second"]);
    let stamped =
        number_pages(&mut document, &[1, 2], 1000, NumberPosition::BottomCentre).expect("number");
    assert_eq!(stamped, 2);

    let mut buffer = Vec::new();
    document.save_to(&mut buffer).expect("save");
    let reloaded = Document::load_mem(&buffer).expect("reload");
    // A number that lives only in a viewer's chrome is not a page number: it must be in the file.
    assert!(page_text(&reloaded, 1).contains("(1000)"));
    assert!(page_text(&reloaded, 2).contains("(1001)"));
    // And the original page content is still there.
    assert!(page_text(&reloaded, 1).contains("first"));
}

// =============================================================================================
// Row 10 (ruled Q2): the word "downsampling" must not be in the plan row or the 1.5.0 notes.
// =============================================================================================

#[test]
fn row_10_the_plan_row_does_not_promise_downsampling() {
    let plan = std::fs::read_to_string(repo_root().join("docs/P3-PLAN.md")).expect("read the plan");
    let row = plan
        .lines()
        .find(|line| line.contains("P3.4 — Organize completion"))
        .expect("the P3.4 plan row exists");

    let lower = row.to_lowercase();
    assert!(
        !lower.contains("downsampl"),
        "ruled Q2: the plan row must not claim downsampling, but it reads:\n{row}"
    );
    assert!(
        lower.contains("lossy image recompression"),
        "the row must name what the phase actually does:\n{row}"
    );
}

#[test]
fn row_10_the_release_notes_do_not_promise_downsampling() {
    let notes =
        std::fs::read_to_string(repo_root().join("docs/RELEASE-NOTES.md")).expect("read the notes");
    // Scoped to the 1.5.0 section. A word elsewhere in the file is not this phase's claim, and a
    // whole-file search would fail on a historical entry that is already published.
    let start = notes
        .find("## 1.5.0")
        .expect("the 1.5.0 section exists in the release notes");
    let section = &notes[start..];
    let end = section[3..]
        .find("\n## ")
        .map(|offset| offset + 3)
        .unwrap_or(section.len());
    let section = &section[..end];

    assert!(
        !section.to_lowercase().contains("downsampl"),
        "ruled Q2: the 1.5.0 notes must not claim downsampling"
    );
}

// =============================================================================================
// Row 11 / row 12: the surface copy. These read the UI source, because the claim is about the
// words a user sees, and a Rust-side assertion cannot see them.
// =============================================================================================

#[test]
fn row_12_the_compress_surface_states_what_is_lossy_and_what_is_invisible() {
    let ui = std::fs::read_to_string(repo_root().join("src/components/CompressDialog.tsx"))
        .expect("read the compress surface");

    assert!(
        // Case-insensitive: the phrase starts a sentence in the surface, and the claim is about the
        // words rather than their capitalisation.
        ui.to_lowercase().contains("lossy image compression"),
        "the surface must label the option lossy (ruled Q2)"
    );
    assert!(
        ui.to_lowercase().contains("off by default"),
        "the surface must say the lossy option is off by default (ruled Q2)"
    );
    assert!(
        ui.to_lowercase().contains("irreversible"),
        "the surface must say the lossy option cannot be undone"
    );
    assert!(
        ui.to_lowercase().contains("invisible"),
        "the surface must say the lossless gains are usually invisible (§8.2)"
    );
    assert!(
        !ui.to_lowercase().contains("downsampl"),
        "ruled Q2: the surface must never say downsampling"
    );
    assert!(
        !ui.to_lowercase().contains("resolution is reduced"),
        "the surface must not imply a resolution change"
    );

    // And the two result fields the honest report depends on must be rendered.
    assert!(
        ui.contains("imageTreatment"),
        "the surface must render the measured image treatment rather than a flag"
    );
    assert!(
        ui.contains("preExistingDamageNotice"),
        "the surface must render the pre-existing-damage disclosure (D-O10)"
    );
}

#[test]
fn row_12_the_surface_does_not_claim_a_crop_deletes_content() {
    let ui = std::fs::read_to_string(repo_root().join("src/components/OrganizePanel.tsx"))
        .expect("read the organize surface");
    assert!(
        ui.to_lowercase().contains("does not delete"),
        "a crop hides and does not delete; the surface must say so"
    );
}

// =============================================================================================
// Row 9: the facts that can only be measured with a real qpdf on Windows x64.
// =============================================================================================

/// The sidecar the way the app finds it, and a **hard failure** when it is not there.
///
/// This is `cfg(windows)` territory and it does not skip. A missing sidecar on the shipping platform
/// is a bundle defect, not a reason to pass quietly: the product would present it to a user as
/// "compress does nothing", which is the failure mode §3.4 exists to prevent. On Linux these tests
/// are not compiled at all, so `--include-ignored` stays green here without pretending row 9 was
/// measured — which is the honest state, because row 9 requires a Windows x64 run.
/// The bundled engine as the launcher resolves it: the program from `externalBin`, the DLLs from
/// `resources/qpdf/` (§3.4, D-O12).
///
/// The two are genuinely different directories in an installed build -- Tauri puts the sidecar
/// beside the application and the resources under `<resource_dir>` -- so this returns a `Sidecar`
/// rather than one path. Handing these rows a bare `PathBuf` was the bug that a Windows-only
/// compile caught: the rows were written before the split and Linux never compiles them.
#[cfg(windows)]
fn bundled_sidecar() -> Sidecar {
    let executable = match std::env::var("QPDF_EXE") {
        Ok(configured) => PathBuf::from(configured),
        Err(_) => std::env::current_exe()
            .ok()
            .and_then(|exe| exe.parent().map(|dir| dir.join("qpdf.exe")))
            .expect("the test binary has a parent directory"),
    };
    let beside = executable.parent().expect("the sidecar has a parent");
    // `QPDF_DLL_DIR` for an explicitly staged run; otherwise try the two layouts that exist:
    // the DLLs beside the exe (a development copy) and `resources/qpdf` (an installed build).
    let dll_directory = match std::env::var("QPDF_DLL_DIR") {
        Ok(configured) => PathBuf::from(configured),
        Err(_) => {
            let bundled = beside.join("qpdf30.dll").is_file();
            if bundled {
                beside.to_path_buf()
            } else {
                beside.join("resources").join("qpdf")
            }
        }
    };
    Sidecar {
        executable,
        dll_directory,
    }
}

#[cfg(windows)]
#[test]
fn row_9_the_real_engine_leaves_the_signature_damaged() {
    let sidecar = bundled_sidecar();
    assert!(
        sidecar.executable.is_file(),
        "the bundled sidecar is missing from {}; a Windows build without it cannot compress at all",
        sidecar.executable.display()
    );

    let (_dir, source) = signed_on_disk("row9-signed.pdf");
    let bytes = std::fs::read(&source).expect("read the signed file");
    let before = inspect(&bytes).expect("inspect").expect("signed");
    assert_eq!(before.integrity, Integrity::Intact);
    assert!(
        before.signer.is_some(),
        "the fixture carries its certificate"
    );

    let (temp, _) = compress_into_temp(&sidecar, &source, Options::default(), DEFAULT_DEADLINE)
        .expect("the real engine compresses");
    let compressed = std::fs::read(temp.path()).expect("read the output");

    let after = inspect(&compressed).expect("inspect the output");
    let reading = after.expect("/ByteRange survives, so the signature is still claimed");
    assert_eq!(
        reading.integrity,
        Integrity::Damaged,
        "§1.2: qpdf copies /ByteRange verbatim while the file grows, so the signature must break"
    );
    assert!(
        reading.signer.is_none(),
        "§1.2 measured the signer as unreadable after a compress"
    );
    assert!(
        reading.embedded_chain.is_empty(),
        "§1.2 measured the embedded chain as empty after a compress"
    );
}

#[cfg(windows)]
#[test]
fn row_9_the_real_engine_reports_the_documented_exit_codes() {
    let sidecar = bundled_sidecar();
    assert!(
        sidecar.executable.is_file(),
        "the bundled sidecar is missing from {}",
        sidecar.executable.display()
    );
    let dir = tempfile::tempdir().expect("temp dir");

    // A well-formed file must exit 0.
    let (_source_dir, good) = source_on_disk("row9-good.pdf", "fine");
    let (temp, note) = compress_into_temp(&sidecar, &good, Options::default(), DEFAULT_DEADLINE)
        .expect("a valid document compresses");
    assert!(note.is_none(), "a clean document produces no repair note");
    assert!(std::fs::metadata(temp.path()).expect("output").len() > 0);

    // Compressing an already-compressed file is the documented exit-3 case: nothing to do.
    let (second, _) =
        compress_into_temp(&sidecar, temp.path(), Options::default(), DEFAULT_DEADLINE)
            .expect("exit 3 is success, not failure");
    assert!(std::fs::metadata(second.path()).expect("output").len() > 0);

    // A file that is not a PDF at all must fail, and must not be reported as success.
    let garbage = dir.path().join("not-a-pdf.pdf");
    std::fs::write(&garbage, b"this is not a PDF").expect("write garbage");
    assert!(
        compress_into_temp(&sidecar, &garbage, Options::default(), DEFAULT_DEADLINE).is_err(),
        "a non-PDF must fail rather than produce output"
    );
}

#[cfg(windows)]
#[test]
fn row_9_the_bundled_closure_is_five_files() {
    let sidecar = bundled_sidecar();
    assert!(
        sidecar.executable.is_file(),
        "the bundled sidecar is missing from {}",
        sidecar.executable.display()
    );

    // §1.5: qpdf.exe plus qpdf30.dll plus the three MSVC runtime DLLs. A bundle missing one of
    // these launches and then fails to load, which presents as "compress does nothing".
    //
    // **Checked per half, not in one directory.** §3.4 splits the bundle: the program goes in
    // `externalBin`, the DLLs in `resources`. So the exe is beside the application and the four
    // DLLs are in `<resource_dir>/qpdf`, and a test that looked for all five in one place would
    // fail on a correct installer -- or, worse, pass on one that had them all in the wrong place.
    for dll in [
        "qpdf30.dll",
        "msvcp140.dll",
        "vcruntime140.dll",
        "vcruntime140_1.dll",
    ] {
        let candidate = sidecar.dll_directory.join(dll);
        assert!(
            candidate.is_file(),
            "the bundle is incomplete: {} is missing from the DLL directory {}",
            dll,
            sidecar.dll_directory.display()
        );
    }
}
