//! P3.5 / D-C8: the bundled recognition payload, its record, and the bundle declaration.
//!
//! Modelled on `tests/qpdf_bundle.rs`, because that file already learned this lesson: the record is
//! a markdown table, so a `contains` check would be satisfied by a stray mention. Every hash here is
//! extracted per row and compared against a fresh SHA-256 of the file on disk.
//!
//! **Three states, kept distinct.** The payload is fetched rather than vendored
//! (`scripts/fetch-tesseract.ps1`), so a fresh checkout has no files. Collapsing "absent" into "pass"
//! is the silent skip the charter bans:
//!
//! * **absent** — the record must still be present, complete and self-consistent; the test says the
//!   bytes were not verified. It does not claim they were.
//! * **present and recorded** — every file hashes to its recorded value: verified.
//! * **present but unrecorded, or recorded but disagreeing** — **failure**. This is the state that
//!   matters: bytes changed and the record did not.
//!
//! The bundle *declaration* is guarded unconditionally, because `tauri.conf.json` is committed and a
//! wrong declaration ships a broken installer even when no payload is present here.

use serde_json::Value;
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

fn src_tauri() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn repo_root() -> PathBuf {
    src_tauri()
        .parent()
        .expect("src-tauri has a parent")
        .to_path_buf()
}

fn ocr_dir() -> PathBuf {
    src_tauri().join("resources/ocr")
}

fn record() -> String {
    let path = ocr_dir().join("PROVENANCE.md");
    std::fs::read_to_string(&path)
        .unwrap_or_else(|error| panic!("cannot read {}: {error}", path.display()))
}

fn sha256_hex(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    format!("{:x}", hasher.finalize())
}

/// The ten files recognition needs, with the bytes measured from the pinned installer.
///
/// Named here as well as in the record because this is the list the *code* depends on. A file that
/// appears on disk but not in this list, or the reverse, is a drift the record alone would not catch.
const PAYLOAD: &[(&str, u64)] = &[
    ("iconv.dll", 33792),
    ("icudt64.dll", 27547648),
    ("icuin64.dll", 2583059),
    ("icuuc64.dll", 1631763),
    ("libarchive-13.dll", 776211),
    ("libbz2-1.dll", 71168),
    ("libcurl-4.dll", 570880),
    ("libgcc_s_seh-1.dll", 609852),
    ("libgif-7.dll", 39955),
    ("libidn2-0.dll", 148992),
    ("libintl-8.dll", 132608),
    ("libjbig-2.dll", 57344),
    ("libjpeg-8.dll", 414720),
    ("liblept-5.dll", 12166848),
    ("liblz4-1.dll", 124416),
    ("liblzma-5.dll", 148480),
    ("liblzo2-2.dll", 139795),
    ("libnghttp2-14.dll", 140800),
    ("libopenjp2.dll", 384000),
    ("libpng16-16.dll", 219648),
    ("libstdc++-6.dll", 26283190),
    ("libtesseract-5.dll", 111242096),
    ("libtiff-5.dll", 451072),
    ("libunistring-2.dll", 1829888),
    ("libwebp-7.dll", 426496),
    ("libwinpthread-1.dll", 376596),
    ("libxml2-2.dll", 1255424),
    ("libzstd-1.dll", 802323),
    ("tesseract.exe", 1401776),
    ("zlib1.dll", 91136),
    ("tessdata/eng.traineddata", 4_113_088),
    ("tessdata/configs/tsv", 22),
];

/// Every `| \`file\` | bytes | licence |` row in the record's payload table.
fn recorded_payload(record: &str) -> BTreeMap<String, u64> {
    let mut rows = BTreeMap::new();
    for line in record.lines() {
        let line = line.trim();
        if !line.starts_with('|') {
            continue;
        }
        let cells: Vec<&str> = line.trim_matches('|').split('|').map(str::trim).collect();
        if cells.len() < 2 {
            continue;
        }
        let Some(name) = cells[0].strip_prefix('`').and_then(|c| c.strip_suffix('`')) else {
            continue;
        };
        // Only rows whose second cell is a plain number: the header, the separator and any prose
        // row fail this and fall out.
        let Ok(bytes) = cells[1].replace(',', "").parse::<u64>() else {
            continue;
        };
        rows.insert(name.to_string(), bytes);
    }
    rows
}

/// Every `| \`file\` | \`hash\` |` row in the record's `## Hashes` table.
///
/// The table is identified by the heading above it rather than by position, so a row cannot migrate
/// between tables unnoticed.
fn recorded_hashes(record: &str) -> BTreeMap<String, String> {
    let mut hashes = BTreeMap::new();
    let mut in_hash_table = false;
    for line in record.lines() {
        if line.trim_start().starts_with("## Hashes") {
            in_hash_table = true;
            continue;
        }
        if in_hash_table && line.trim_start().starts_with("## ") {
            in_hash_table = false;
        }
        if !in_hash_table {
            continue;
        }
        let cells: Vec<&str> = line
            .trim()
            .trim_matches('|')
            .split('|')
            .map(str::trim)
            .collect();
        if cells.len() < 2 {
            continue;
        }
        let Some(name) = cells[0].strip_prefix('`').and_then(|c| c.strip_suffix('`')) else {
            continue;
        };
        let value = cells[1].trim_matches('`');
        // The separator row `|---|---|` has no backticks, so it falls out here rather than as an
        // empty hash that would then compare unequal to every real one.
        if value.len() == 64 && value.chars().all(|c| c.is_ascii_hexdigit()) {
            hashes.insert(name.to_string(), value.to_string());
        }
    }
    hashes
}

fn base_config() -> Value {
    let path = src_tauri().join("tauri.conf.json");
    let text = std::fs::read_to_string(&path)
        .unwrap_or_else(|error| panic!("cannot read {}: {error}", path.display()));
    serde_json::from_str(&text).expect("tauri.conf.json is not valid JSON")
}

/// The bundle a **Windows build** actually produces: the base config with
/// `tauri.windows.conf.json` overlaid, exactly as Tauri merges them.
///
/// This distinction is not pedantry. The recognition payload is Windows-only, like `pdfium.dll` and
/// qpdf, so its globs live in the overlay. Declaring them in the base config is what made CI fail on
/// *both* platforms: the Linux job built a config demanding `resources/ocr/*.dll` with no payload in
/// a fresh checkout, and `tauri-build` fails the build script rather than warning. Nothing downstream
/// of that can run, so no test result from those commits meant anything.
fn windows_config() -> Value {
    let mut merged = base_config();
    let path = src_tauri().join("tauri.windows.conf.json");
    let text = std::fs::read_to_string(&path)
        .unwrap_or_else(|error| panic!("cannot read {}: {error}", path.display()));
    let overlay: Value =
        serde_json::from_str(&text).expect("tauri.windows.conf.json is not valid JSON");

    let base_bundle = merged["bundle"]
        .as_object_mut()
        .expect("base config must have a bundle object");
    for (key, value) in overlay["bundle"]
        .as_object()
        .expect("the overlay must have a bundle object")
    {
        match (base_bundle.get_mut(key), value) {
            // Tauri merges the resource maps key-by-key rather than replacing the whole object, so
            // a `fonts/` entry in the base and a `qpdf/` entry in the overlay both survive.
            (Some(Value::Object(base_map)), Value::Object(overlay_map)) => {
                for (inner_key, inner_value) in overlay_map {
                    base_map.insert(inner_key.clone(), inner_value.clone());
                }
            }
            _ => {
                base_bundle.insert(key.clone(), value.clone());
            }
        }
    }
    merged
}

#[test]
fn the_record_names_exactly_the_files_the_build_ships() {
    let recorded = recorded_payload(&record());
    let expected: BTreeMap<String, u64> =
        PAYLOAD.iter().map(|(n, s)| (n.to_string(), *s)).collect();

    let missing: Vec<&String> = expected
        .keys()
        .filter(|k| !recorded.contains_key(*k))
        .collect();
    let extra: Vec<&String> = recorded
        .keys()
        .filter(|k| !expected.contains_key(*k))
        .collect();

    assert!(
        missing.is_empty() && extra.is_empty(),
        "the record and the build disagree about which files are shipped. Missing from the \
         record: {missing:?}. Recorded but not shipped (or renamed): {extra:?}. A record that \
         drifts from the payload is worse than none, because it reads as verified."
    );

    for (name, expected_bytes) in &expected {
        let recorded_bytes = recorded[name];
        assert_eq!(
            *expected_bytes, recorded_bytes,
            "{name}: the record says {recorded_bytes} bytes, the measured payload is \
             {expected_bytes}. A size edited to match a different build is how a substituted \
             binary would get through."
        );
    }
}

#[test]
fn the_recorded_total_is_the_sum_of_its_rows() {
    let rows = recorded_payload(&record());
    let sum: u64 = rows.values().sum();
    assert_eq!(
        sum, 196_215_086,
        "the thirty-two entries must total 196,215,086 B, the figure the release notes and the design both \
         quote. Summed from the record: {sum}."
    );
}

#[test]
fn the_record_names_every_licence_family_the_payload_carries() {
    let text = record().to_lowercase();

    // Four families, not one. Tesseract is Apache-2.0, Leptonica BSD-2, ICU Unicode, and the MinGW
    // runtime is GPL-3.0 *with the GCC runtime exception* — stating that one without the exception
    // would be actively misleading, because the exception is what makes shipping it alongside a
    // proprietary product permissible at all.
    for (family, why) in [
        ("apache-2.0", "tesseract and its language data"),
        ("bsd-2-clause", "Leptonica"),
        ("unicode", "ICU"),
        ("gpl-3.0 with gcc runtime exception", "the MinGW runtime"),
    ] {
        assert!(
            text.contains(family),
            "the record does not name {family} ({why}). Every family in the payload has to be \
             stated: a licence notice that covers three of four components is a notice the user \
             cannot rely on."
        );
    }

    assert!(
        !text.contains("gpl-3.0 only") && !text.contains("gpl v3 only"),
        "the record must not describe the MinGW runtime as plain GPL. It ships under GPL-3.0 WITH \
         the GCC runtime exception, and the exception is the only reason a binary built with that \
         toolchain can be distributed next to this product."
    );
}

#[test]
fn the_record_has_a_hash_row_for_every_file_it_ships() {
    let text = record();
    let payload = recorded_payload(&text);
    let hashes = recorded_hashes(&text);

    let unhashed: Vec<&String> = payload
        .keys()
        .filter(|name| !hashes.contains_key(*name))
        .collect();

    assert!(
        unhashed.is_empty(),
        "these files are in the payload table but have no SHA-256: {unhashed:?}. A size alone \
         catches a truncated download; it does not catch a substituted binary, and pinning a \
         version is only meaningful if the bytes are the bytes."
    );

    let extra: Vec<&String> = hashes
        .keys()
        .filter(|name| !payload.contains_key(*name))
        .collect();
    assert!(
        extra.is_empty(),
        "these files have a hash row but are not in the payload table: {extra:?}. A hash for a \
         file the build does not ship reads as verification of something nobody checked."
    );
}

/// The payload is either absent, or present and verified. Never "present and hoped for".
#[test]
fn the_payload_is_either_absent_or_verified() {
    let hashes = recorded_hashes(&record());
    assert!(
        !hashes.is_empty(),
        "the record has no hash rows to verify against"
    );

    let present: Vec<&str> = PAYLOAD
        .iter()
        .map(|(name, _)| *name)
        .filter(|name| ocr_dir().join(name).is_file())
        .collect();

    if present.is_empty() {
        // Absent is a legitimate state in a fresh checkout, and this branch says so rather than
        // passing silently. The declaration and the record are still checked by the other tests.
        println!(
            "ocr: payload absent ({} files fetched on Windows by scripts/fetch-tesseract.ps1); \
             record verified structurally only, NOT against bytes",
            PAYLOAD.len()
        );
        return;
    }

    let mut mismatched = Vec::new();
    for name in &present {
        let bytes = std::fs::read(ocr_dir().join(name))
            .unwrap_or_else(|error| panic!("cannot read {name}: {error}"));
        let actual = sha256_hex(&bytes);
        let expected = hashes
            .get(*name)
            .unwrap_or_else(|| panic!("{name} is on disk but has no recorded hash"));
        if &actual != expected {
            mismatched.push(format!("{name}: recorded {expected}, actual {actual}"));
        }
    }

    assert!(
        mismatched.is_empty(),
        "the payload on disk does not match the record:\n  {}\n\
         This is the state that matters: the bytes changed and the record did not. Either restore \
         the pinned files or update the record deliberately, with the release notes.",
        mismatched.join("\n  ")
    );

    let absent: Vec<&str> = PAYLOAD
        .iter()
        .map(|(name, _)| *name)
        .filter(|name| !ocr_dir().join(name).is_file())
        .collect();
    assert!(
        absent.is_empty(),
        "a partial payload is worse than none: the build would link a launcher whose DLLs are \
         half present, and the failure would appear at runtime rather than here. Missing: \
         {absent:?}"
    );
}

/// The bundle must declare the executable and its data, and must not use `externalBin`.
///
/// `externalBin` appends `-{target_triple}.exe` to the declared path and derives the installed name
/// by stripping only the triple. That is how 1.5.0 shipped an installer containing `qpdf.exe.exe`
/// and a feature that could not find its own engine. Resources copy the path as written, so
/// `tesseract.exe` lands as `tesseract.exe` — which is exactly what `engine_for_app` looks for.
#[test]
fn the_bundle_declares_the_payload_as_resources_not_a_sidecar() {
    let config = windows_config();
    let resources = config["bundle"]["resources"]
        .as_object()
        .expect("bundle.resources must exist; the payload has to be declared somewhere");

    let declared: Vec<&String> = resources.keys().collect();

    assert!(
        declared.iter().any(|key| key.contains("resources/ocr/")),
        "bundle.resources declares nothing under resources/ocr/, so the payload would not be \
         bundled at all. Declared: {declared:?}"
    );
    assert!(
        declared.iter().any(|key| key.contains("tessdata")),
        "bundle.resources does not declare the language data. `*` does not recurse, so \
         `resources/ocr/*.dll` does not reach `resources/ocr/tessdata/eng.traineddata` — the \
         payload would install without the data and fail at the first recognition."
    );

    if let Some(binaries) = config["bundle"]["externalBin"].as_array() {
        let names: Vec<&str> = binaries.iter().filter_map(|v| v.as_str()).collect();
        assert!(
            !names.iter().any(|name| name.contains("tesseract")),
            "tesseract must not be declared as an `externalBin`: the triple-suffixing rule renames \
             the installed file and the runtime lookup then fails. Declared: {names:?}"
        );
    }
}

/// What the resolver looks for must be what the bundler installs.
///
/// This is the cross-file check that the 1.5.0 defect lacked: the layout guard passed, the fetch
/// script passed, and the runtime still looked for a name nothing installed. `engine_for_app`
/// resolves `ocr/tesseract.exe` beside the resource directory, so that is the mapping that has to
/// exist.
#[test]
fn the_resource_mapping_installs_the_executable_where_the_resolver_looks() {
    let config = windows_config();
    let resources = config["bundle"]["resources"]
        .as_object()
        .expect("bundle.resources must exist");

    let mapping = resources
        .iter()
        .find(|(key, _)| key.contains("resources/ocr/") && key.ends_with("*.exe"))
        .map(|(_, value)| value.as_str().unwrap_or_default())
        .expect("bundle.resources must map the executable");

    assert_eq!(
        mapping, "ocr/",
        "the executable must install into `ocr/`, because `engine_for_app` resolves \
         `<resource_dir>/ocr/tesseract.exe`. It is mapped to {mapping:?} instead."
    );
}

/// The fetch script's hash table must be the record's hash table.
///
/// Two copies of a hash is two places to drift. This holds them together so editing one fails here
/// rather than producing a build that verifies against a table nobody ships.
#[test]
fn the_fetch_script_agrees_with_the_record() {
    let script_path = src_tauri().join("../scripts/fetch-tesseract.ps1");
    let script = std::fs::read_to_string(&script_path)
        .unwrap_or_else(|error| panic!("cannot read {}: {error}", script_path.display()));
    let record = record();
    let hashes = recorded_hashes(&record);

    for (name, hash) in &hashes {
        assert!(
            script.contains(hash),
            "scripts/fetch-tesseract.ps1 does not contain the recorded hash for {name}. The \
             script verifies before writing, so a stale script installs bytes the record then \
             rejects — or, worse, a script with the right hash and the wrong record passes here \
             and ships."
        );
        // The script writes the bare name for payload files, so the row must name it too.
        let bare = name.rsplit('/').next().unwrap_or(name);
        assert!(
            script.contains(bare),
            "scripts/fetch-tesseract.ps1 never mentions {bare}"
        );
    }
}

/// A size floor is not verification, so the script must not claim it is.
#[test]
fn the_fetch_script_verifies_hashes_and_does_not_silently_run_the_installer() {
    let script_path = src_tauri().join("../scripts/fetch-tesseract.ps1");
    let script = std::fs::read_to_string(&script_path)
        .unwrap_or_else(|error| panic!("cannot read {}: {error}", script_path.display()));

    assert!(
        script.contains("SHA256") || script.contains("Sha256"),
        "the fetch script must compute a SHA-256. Without it the payload is whatever the network \
         handed over."
    );
    assert!(
        script.contains("throw"),
        "the fetch script has no failure path. A script that cannot fail is one that reports \
         success for a hash mismatch."
    );

    // The installer is NSIS and is not extractable without executing it. A build script that runs a
    // downloaded 53 MB third-party installer as part of `cargo` is not something to add quietly.
    for forbidden in ["Start-Process", "Invoke-Expression", "iex ", "& $Tarball"] {
        assert!(
            !script.contains(forbidden),
            "the fetch script must not execute the downloaded installer (`{forbidden}` found). \
             Extraction goes through -SourceDir so the bytes are verified before anything runs."
        );
    }
}

/// The record has to survive being parsed: a table row with the wrong shape silently drops a file.
#[test]
fn every_payload_row_in_the_record_parses_as_a_file_name_and_a_size() {
    let text = record();
    let rows = recorded_payload(&text);
    assert_eq!(
        rows.len(),
        PAYLOAD.len(),
        "the record's payload table parsed {} rows but the build ships {}. A row with an extra \
         column, or a name without backticks, is skipped by the parser and therefore unverified.",
        rows.len(),
        PAYLOAD.len()
    );
    for (name, _) in PAYLOAD {
        assert!(
            !Path::new(name).is_absolute(),
            "{name} must be a relative path inside resources/ocr"
        );
    }
}

/// A page's stored `/Rotate` is applied when recognition rasterises it.
///
/// The release notes make this claim in the section a user reads, so it is measured here rather
/// than inferred from the renderer's defaults. It matters because recognition works on a raster:
/// a scan stored with `/Rotate 90` and rasterised unrotated is fed to tesseract sideways, and a
/// page recogniser given sideways text either returns nothing or returns confident nonsense. The
/// user-visible symptom would be "OCR does not work on my scanned documents" for a whole class of
/// scanners, with no error to point at.
///
/// Measured on the real path (`PdfProvider::render_page_at`, the call `extract_page_for_index`
/// makes), not on a reimplementation of it: 612x792 stays 612x792 at `/Rotate 0` and becomes
/// 792x612 at `/Rotate 90`. Asserting the transposition is stronger than asserting "no error" —
/// a renderer that ignored `/Rotate` would succeed and still be wrong.
///
/// What this does **not** prove: that tesseract reads a rotated page better than an upright one,
/// which would need a real scanned fixture and an accuracy measurement. It proves the raster handed
/// to the engine is upright, which is the property this tree controls. Mutation: adding a spurious
/// `Degrees90` correction is CAUGHT; asking pdfium-render for `PdfPageRenderRotation::None` is not,
/// because that setting means "apply no *extra* rotation" — PDFium still applies the page's own
/// `/Rotate`, and a test cannot distinguish those two states. Recorded so the gap is not mistaken
/// for coverage.
#[test]
#[ignore = "requires a real PDFium library; `cargo test -- --include-ignored` after fetching it"]
fn a_stored_rotation_is_applied_before_recognition_rasterises_the_page() {
    use document_reader_lib::model::AppError;
    use document_reader_lib::provider::PdfProvider;

    fn page_with_rotation(rotate: i64) -> Vec<u8> {
        use lopdf::dictionary;
        let mut document = lopdf::Document::with_version("1.7");
        let pages_id = document.new_object_id();
        let content_id = document.add_object(lopdf::Stream::new(
            lopdf::Dictionary::new(),
            Vec::<u8>::new(),
        ));
        let mut page = dictionary! {
            "Type" => "Page",
            "MediaBox" => vec![0.into(), 0.into(), 612.into(), 792.into()],
            "Contents" => content_id,
            "Resources" => dictionary! {},
        };
        if rotate != 0 {
            page.set("Rotate", rotate);
        }
        let page_id = document.add_object(page);
        document.objects.insert(
            pages_id,
            lopdf::Object::Dictionary(dictionary! {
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
        let mut bytes = Vec::new();
        document.save_to(&mut bytes).unwrap();
        bytes
    }

    let dir = std::env::temp_dir().join(format!("ocr-rotation-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();

    let render = |rotate: i64| -> Result<(u32, u32), String> {
        let path = dir.join(format!("rot{rotate}.pdf"));
        std::fs::write(&path, page_with_rotation(rotate)).map_err(|e| e.to_string())?;
        match PdfProvider::render_page_at(&path, 0, 1.0) {
            Ok(page) => Ok((page.width, page.height)),
            Err(AppError::PdfiumUnavailable(error)) => Err(format!("PDFIUM_UNAVAILABLE: {error}")),
            Err(other) => Err(format!("render failed: {other}")),
        }
    };

    let upright = match render(0) {
        Ok(size) => size,
        // Ignored rather than skipped when the engine is absent, so a plain `cargo test` does not
        // fail; but under `--include-ignored` an unavailable engine is a failure, not a pass.
        Err(error) => panic!("{error}"),
    };
    assert_eq!(
        upright,
        (612, 792),
        "the control page must render at its MediaBox size"
    );

    let turned = match render(90) {
        Ok(size) => size,
        Err(error) => panic!("{error}"),
    };
    assert_eq!(
        turned,
        (792, 612),
        "a /Rotate 90 page must rasterise with its axes swapped, so recognition is fed upright \
         text. Got {turned:?}, which is the unrotated size — the rotation was ignored."
    );

    let _ = std::fs::remove_dir_all(&dir);
}

/// D20: the shipped pipeline, end to end, on an image-only page whose text is known.
///
/// **This is the test that did not exist when 1.6.0 shipped.** Every other test in this file reads
/// files and asserts facts *about* them; none indexed a scanned page and searched it. The result
/// was a release whose central claim had never been executed on any platform.
///
/// It drives `index_document_with_ocr` — the entry point the command layer calls — with a real
/// `OcrEngine` built from a real `Sidecar`, over a committed image-only fixture, and then searches
/// the real FTS5 index for a word printed on the page. Nothing is stubbed: the engine is a
/// tesseract child process, the raster comes from PDFium, and the assertion is on what
/// `search::query` returns.
///
/// **Why the fixture is English.** The bundled engine is `eng` (ruled Q3), so a German fixture would
/// prove only what a language mismatch does. `ocr-scan-english.pdf` carries the word *Mehrarbeit*
/// inside English body text — the exact string the user typed. If this test cannot find it the
/// defect is in this tree; if it can, then the German document is a language-coverage question and
/// the outcome must say so out loud instead of saying nothing.
#[test]
#[ignore = "requires PDFium (PDFIUM_LIBRARY_PATH) and the fetched recognition payload"]
fn d20_a_scanned_page_becomes_searchable_end_to_end() {
    use document_reader_lib::db::search;
    use document_reader_lib::index::app::index_document_with_ocr;
    use document_reader_lib::index::IndexService;
    use document_reader_lib::render::RenderService;

    // Fetched, not vendored, so absence is a *skip with a reason* rather than a pass.
    let Some(engine) = runnable_engine() else {
        return;
    };

    let db = document_reader_lib::db::Db::open_in_memory().expect("in-memory database");
    let render = std::sync::Arc::new(RenderService::new());
    let service = IndexService::new();

    let path = src_tauri().join("tests/fixtures/ocr-scan-english.pdf");
    let entry = db
        .with(|connection| document_reader_lib::library::open_and_import(connection, &path, 1))
        .expect("import the image-only fixture");
    let doc_id = entry.meta.id.clone();

    // The fixture must genuinely have no text layer, or this row measures extraction and reports
    // it as recognition.
    let layer = render
        .extract_text(Path::new(&entry.path), None, 0)
        .expect("extract the text layer");
    assert!(
        layer.trim().is_empty(),
        "the fixture has a text layer, so it does not exercise recognition: {layer:?}"
    );

    let summary = index_document_with_ocr(None, &db, &render, Some(&engine), &service, &doc_id)
        .expect("index the scanned fixture");

    // The accounting invariant: one image-only page reaches exactly one bucket.
    let counted = summary.pages_recognized + summary.pages_image_only + summary.pages_skipped;
    assert_eq!(
        counted, 1,
        "one image-only page must be accounted for exactly once; got {summary:?}"
    );
    assert_eq!(
        summary.pages_recognized,
        1,
        "the page is legible, so recognition must read it rather than reporting nothing. \
         Summary {summary:?}; the engine said: {}",
        summary
            .skipped_reason
            .as_deref()
            .unwrap_or("(nothing was recorded — the failure was swallowed)")
    );

    // The user-facing assertion: the word they typed returns a hit, on the page it is printed on.
    let hits = db
        .with(|connection| search::query(connection, "Mehrarbeit", 10))
        .expect("search the index");
    assert!(
        !hits.is_empty(),
        "searching for a word printed on the scanned page returned nothing. Summary {summary:?} \
         claims {} page(s) were recognised.",
        summary.pages_recognized
    );
    assert_eq!(hits[0].page, 0, "the hit must point at the page it is on");
}

/// D21 cause 5: the engine must emit a real TSV table, proved at **runtime**.
///
/// File presence cannot answer this. `tsv` is a config file name, so a missing or unreadable
/// `tessdata/configs/tsv` makes the engine log `read_params_file: Can't open tsv` and write plain
/// text — exit status 0, no error, and the parser downstream finds zero `level == 5` rows and files
/// a perfectly legible page as image-only. That was D20's second cause, shipped twice.
///
/// This row reads the engine's actual first line and asserts the header, so it fails on the
/// fallback instead of reporting an empty page.
#[test]
#[ignore = "requires PDFium (PDFIUM_LIBRARY_PATH) and the fetched recognition payload"]
fn a_page_the_engine_reads_produces_a_tsv_table() {
    let Some(engine) = runnable_engine() else {
        return;
    };
    let extractor = engine
        .extractor()
        .expect("the engine must build an extractor");

    // A raster with unambiguous text, so the row is about the *format* of the reply and not about
    // whether this particular page is legible.
    let png = render_fixture_page("ocr-scan-english.pdf");
    let words = extractor
        .recognize_image(&png)
        .expect("the engine must return a TSV table, not plain text");

    assert!(
        !words.is_empty(),
        "the engine produced a header but no words for a page of clean body text; the tsv config \
         is present but is not producing a word-level table"
    );
    // Every word the parser returns came from a `level == 5` row, which only exists in a real table.
    let confident = words.iter().any(|word| word.confidence >= 30.0);
    assert!(
        confident,
        "no word cleared the floor on a clean raster; the table was parsed but the confidences are \
         wrong"
    );
}

/// D21 cause 2, the failing class: a decorated colour passport page is searchable.
///
/// The two older fixtures are clean white pages of uniform body text, and that is precisely why
/// they passed while the user's document did not: a clean synthetic render exercises the one input
/// the pipeline is best at. This page is 125x88 mm, tinted, bordered, rosetted, with a large
/// tracked title and an MRZ — the document the user actually opened.
///
/// It drives the same entry point `d20` does, so a failure here is the product's, not the test's.
#[test]
#[ignore = "requires PDFium (PDFIUM_LIBRARY_PATH) and the fetched recognition payload"]
fn d21_a_decorated_passport_page_is_searchable() {
    let hits = search_passport_fixture("ocr-scan-passport.pdf");
    assert!(
        hits >= 1,
        "searching for PASSPORT on a legible passport data page returned nothing"
    );
}

/// D21, the measured regression: the same page under a directional shadow.
///
/// Under the engine's default thresholding this raster yields **zero words** — not a degraded
/// reading, none at all — because a single global cut cannot separate ink from paper when one edge
/// of the page is darker than the other. The product then reports the page as blank, which is the
/// "search returns nothing and nothing says why" shape D20 and D21 share.
///
/// With `thresholding_method=2` (Sauvola, local) the same raster yields 27 words including the
/// title. This row is the guard on that setting: revert [`THRESHOLDING_METHOD`] to the default and
/// it fails.
#[test]
#[ignore = "requires PDFium (PDFIUM_LIBRARY_PATH) and the fetched recognition payload"]
fn d21_an_unevenly_lit_page_still_recognises_its_title() {
    let Some(engine) = runnable_engine() else {
        return;
    };
    let extractor = engine
        .extractor()
        .expect("the engine must build an extractor");
    let png = std::fs::read(src_tauri().join("tests/fixtures/ocr-scan-passport-shadow.png"))
        .expect("the shadowed passport raster must be committed");

    let words = extractor
        .recognize_image(&png)
        .expect("recognition must run on the shadowed raster");
    assert!(
        !words.is_empty(),
        "the shadowed page produced no words at all. This is the default global threshold \
         failing: ink and paper are not separable by one cut across a gradient"
    );
    let kept = words
        .iter()
        .filter(|word| word.confidence >= 30.0)
        .map(|word| word.text.to_uppercase())
        .collect::<Vec<_>>()
        .join(" ");
    assert!(
        kept.contains("PASSPORT"),
        "the title was not read on the shadowed page; kept words were {kept:?}"
    );
}

/// When the engine answers in plain text, the page must fail loudly rather than read as empty.
///
/// **This is the row the D21 investigation was missing.** The header check existed and the unit test
/// proved the predicate, but nothing drove the *page* path with a fallback reply, so removing the
/// enforcement left every test green (measured: mutation M39b, `if false && !has_tsv_header(..)`,
/// not caught). A predicate that is never consulted is not a guard.
///
/// A stub engine stands in for tesseract so the case runs on any platform with a POSIX shell: it
/// prints the plain-text reply the real engine produces when `tessdata/configs/tsv` cannot be read.
/// The correct outcome is `OcrFailed` naming the fallback — never `Empty`, which is the silent
/// version that shipped.
#[cfg(unix)]
#[test]
fn plain_text_from_the_engine_fails_the_page_instead_of_emptying_it() {
    use document_reader_lib::ocr::{OcrEngine, OcrExtractor, Sidecar};

    let directory = std::env::temp_dir().join(format!("ocr-tsv-fallback-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&directory);
    std::fs::create_dir_all(directory.join("tessdata")).expect("create tessdata");
    // `has_language` reads this file, so the engine must be considered runnable before the reply
    // can be judged. Empty is fine: the stub answers, so its contents are never parsed.
    std::fs::write(directory.join("tessdata/eng.traineddata"), b"stub").expect("eng file");

    let stub = directory.join("tesseract-stub.sh");
    {
        use std::io::Write;
        use std::os::unix::fs::PermissionsExt;
        let mut file = std::fs::File::create(&stub).expect("create stub");
        // The real fallback: words, no header.
        writeln!(file, "#!/bin/sh\nprintf 'PASSPORT\\nSurname MUELLER\\n'").expect("write");
        file.flush().expect("flush");
        let mut permissions = std::fs::metadata(&stub).expect("stat").permissions();
        permissions.set_mode(0o755);
        std::fs::set_permissions(&stub, permissions).expect("chmod");
    }

    let engine = OcrEngine::new(
        Sidecar::resolve(
            Some(stub.clone()),
            Some(directory.clone()),
            Some(directory.join("tessdata")),
        )
        .map(OcrExtractor::new),
    );
    let extractor = engine.extractor().expect("the stub resolves as an engine");

    let error = extractor
        .recognize_image(b"not a real png; the stub ignores stdin")
        .expect_err("a plain-text reply must not be accepted as a TSV table");
    let message = format!("{error}");
    assert!(
        message.contains("TSV"),
        "the failure must name what went wrong, not read as a page problem: {message}"
    );
    assert!(
        message.contains("PASSPORT"),
        "the first bytes of the reply must be quoted so the cause is diagnosable: {message}"
    );

    let _ = std::fs::remove_dir_all(&directory);
}

/// Rasterises a fixture page the way the product does: through PDFium at `OCR_RENDER_SCALE`.
fn render_fixture_page(name: &str) -> Vec<u8> {
    document_reader_lib::provider::PdfProvider::render_page_at(
        &src_tauri().join("tests/fixtures").join(name),
        0,
        document_reader_lib::index::app::OCR_RENDER_SCALE,
    )
    .expect("render the fixture page")
    .bytes
}

/// Imports, indexes and searches a fixture, returning the number of hits for "PASSPORT".
///
/// Shared so the two passport rows differ only in the document, not in how they drive the pipeline.
fn search_passport_fixture(name: &str) -> usize {
    use document_reader_lib::db::search;
    use document_reader_lib::index::app::index_document_with_ocr;
    use document_reader_lib::index::IndexService;
    use document_reader_lib::render::RenderService;

    let Some(engine) = runnable_engine() else {
        return 0;
    };
    let db = document_reader_lib::db::Db::open_in_memory().expect("in-memory database");
    let render = std::sync::Arc::new(RenderService::new());
    let service = IndexService::new();
    let path = src_tauri().join("tests/fixtures").join(name);
    let entry = db
        .with(|connection| document_reader_lib::library::open_and_import(connection, &path, 1))
        .expect("import the fixture");
    let doc_id = entry.meta.id.clone();

    // Image-only, or this measures extraction and reports it as recognition.
    let layer = render
        .extract_text(Path::new(&entry.path), None, 0)
        .expect("extract the text layer");
    assert!(
        layer.trim().is_empty(),
        "{name} has a text layer, so it does not exercise recognition: {layer:?}"
    );

    let summary = index_document_with_ocr(None, &db, &render, Some(&engine), &service, &doc_id)
        .expect("index the fixture");
    assert_eq!(
        summary.pages_recognized, 1,
        "the page is legible, so recognition must read it. Summary {summary:?}; per page: {:?}",
        summary.page_outcomes
    );

    db.with(|connection| search::query(connection, "PASSPORT", 10))
        .expect("search the index")
        .len()
}

/// The engine this host can actually run, or `None` with the reason printed.
///
/// The fetched payload is the **Windows** bundle: `tesseract.exe`, plus the DLLs it needs. On Linux
/// the files are present, so a presence check alone says "available" and the spawn then fails with
/// `Permission denied (os error 13)`. That is a true fact about this host, not a defect in the
/// pipeline, so it is a stated skip — never a quiet pass. Set `OCR_EXE`/`OCR_TESSDATA` to run these
/// rows against a native engine, which is what the Linux verification of D20 did.
fn runnable_engine() -> Option<document_reader_lib::ocr::OcrEngine> {
    use document_reader_lib::ocr::{OcrEngine, OcrExtractor, Sidecar};

    let payload = src_tauri().join("resources/ocr");
    let executable = std::env::var("OCR_EXE")
        .map(PathBuf::from)
        .unwrap_or_else(|_| payload.join("tesseract.exe"));
    let tessdata = std::env::var("OCR_TESSDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|_| payload.join("tessdata"));
    let engine = OcrEngine::new(
        Sidecar::resolve(
            Some(executable.clone()),
            Some(payload.clone()),
            Some(tessdata),
        )
        .map(OcrExtractor::new),
    );
    if !engine.is_available() {
        // A skip that returns `None` is reported by libtest as `ok`, so on a job whose whole purpose
        // is to prove the pipeline works this reads as a pass and the evidence is a lie. Setting
        // `OCR_REQUIRE_ENGINE=1` turns the skip into a failure, and the release job sets it: that
        // is what makes "the artifact was tested end to end" a checked claim rather than a hope.
        if std::env::var("OCR_REQUIRE_ENGINE").is_ok_and(|value| value == "1") {
            panic!(
                "OCR_REQUIRE_ENGINE=1 but the recognition payload is not usable at {}. The \
                 installer would ship without the end-to-end proof having run.",
                payload.display()
            );
        }
        eprintln!(
            "OCR_UNAVAILABLE: the recognition payload is not at {}; not verified",
            payload.display()
        );
        return None;
    }
    // `is_available` checks that the payload resolves, not that this kernel can exec the file.
    let windows_binary_on_unix = !cfg!(windows)
        && executable
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("exe"));
    if windows_binary_on_unix {
        if std::env::var("OCR_REQUIRE_ENGINE").is_ok_and(|value| value == "1") {
            panic!(
                "OCR_REQUIRE_ENGINE=1 but {} is a Windows executable and this is not Windows; the \
                 end-to-end proof cannot run here",
                executable.display()
            );
        }
        eprintln!(
            "OCR_UNAVAILABLE: {} is a Windows executable and this is not Windows; set OCR_EXE to a \
             native engine to run this row",
            executable.display()
        );
        return None;
    }
    Some(engine)
}

/// A mixed document must stay useful: the English page is searchable whatever its neighbour did.
///
/// This is the user's contract. Some pages are English and some are German, and their requirement is
/// that DocuPro reads the English pages and says plainly what it could not read — not that it gives
/// up on the document, and not that it reports success and shows nothing.
///
/// Measured 2026-12-09 on the Linux engine (5.3.4) with the bundled `eng` model: **both** pages are
/// recognised, the German one included, at mean confidence 93.1 against a 30 floor. So the ruling's
/// premise — "German pages land BelowFloor or Empty" — does not hold against clean synthetic German
/// text, and this row does not assert it. What it asserts is the part that is true regardless of
/// where the floor falls: the English page returns a hit, the two pages are attributed to their own
/// page numbers, and the summary accounts for every page with a reason for any page it skipped.
///
/// The German page is therefore NOT asserted to fail. A real photographed contract may well fall
/// under the floor, and that case is covered by the classification tests rather than by pretending
/// this fixture reproduces it.
#[test]
#[ignore = "requires PDFium (PDFIUM_LIBRARY_PATH) and the fetched recognition payload"]
fn a_mixed_language_scan_stays_searchable_on_its_english_page() {
    use document_reader_lib::db::search;
    use document_reader_lib::index::app::index_document_with_ocr;
    use document_reader_lib::index::IndexService;
    use document_reader_lib::render::RenderService;

    let Some(engine) = runnable_engine() else {
        return;
    };

    let db = document_reader_lib::db::Db::open_in_memory().expect("in-memory database");
    let render = std::sync::Arc::new(RenderService::new());
    let service = IndexService::new();
    let path = src_tauri().join("tests/fixtures/ocr-scan-mixed.pdf");
    let entry = db
        .with(|connection| document_reader_lib::library::open_and_import(connection, &path, 1))
        .expect("import the mixed fixture");
    let doc_id = entry.meta.id.clone();

    let layer = render
        .extract_text(Path::new(&entry.path), None, 0)
        .expect("extract the text layer");
    assert!(
        layer.trim().is_empty(),
        "the fixture has a text layer, so it does not exercise recognition: {layer:?}"
    );

    let summary = index_document_with_ocr(None, &db, &render, Some(&engine), &service, &doc_id)
        .expect("index the mixed fixture");

    // Every page reaches exactly one bucket, and none of them is silently dropped.
    assert_eq!(
        summary.pages_text
            + summary.pages_recognized
            + summary.pages_image_only
            + summary.pages_skipped,
        2,
        "both pages must be accounted for exactly once: {summary:?}"
    );
    assert!(
        summary.pages_recognized >= 1,
        "the English page is legible, so it must be recognised whatever the German page did. \
         Summary {summary:?}; the engine said: {}",
        summary
            .skipped_reason
            .as_deref()
            .unwrap_or("(nothing was recorded)")
    );

    // The user-facing fact: a word printed on the English page returns a hit, on that page.
    let hits = db
        .with(|connection| search::query(connection, "Invoicing", 10))
        .expect("search the index");
    assert!(
        !hits.is_empty(),
        "searching for a word printed on the English page of a mixed document returned nothing. \
         Summary {summary:?}"
    );
    assert_eq!(
        hits[0].page, 0,
        "the hit must point at the English page it is printed on, not at its German neighbour"
    );

    // And the other side of the same requirement: nothing is skipped without a stated reason.
    if summary.pages_skipped > 0 {
        assert!(
            summary.skipped_reason.is_some(),
            "a page was skipped and the reason was not recorded: {summary:?}"
        );
    }
}

/// The event names the backend emits must be the ones the frontend listens for.
///
/// These cross a process boundary as bare strings with nothing type-checking them, which is the
/// P3.4 defect shape exactly: `getIndexStatus` existed, was correct, and had no consumer, so nothing
/// noticed. D20 is the same failure one level down — the run *stored* the outcome that explains an
/// empty search, and no event ever carried it to the pane.
///
/// Reading the TypeScript source is deliberate: a Rust constant asserting against itself proves
/// nothing, and a test that imported the TS would need a bundler in the Rust test binary.
#[test]
fn the_terminal_status_event_name_matches_what_the_frontend_listens_for() {
    let backend = std::fs::read_to_string(src_tauri().join("src/index/app.rs"))
        .expect("the backend event constants live here");
    let frontend = std::fs::read_to_string(repo_root().join("src/api/types.ts"))
        .expect("the frontend event constants live here");
    let hook = std::fs::read_to_string(repo_root().join("src/hooks/useIndexStatus.ts"))
        .expect("the hook is where an event becomes visible");

    for (name, listener) in [
        ("PROGRESS_EVENT", "INDEX_PROGRESS_EVENT"),
        ("STATUS_EVENT", "INDEX_STATUS_EVENT"),
    ] {
        let value = backend
            .lines()
            .find_map(|line| {
                line.trim()
                    .strip_prefix(&format!("pub const {name}: &str = "))
            })
            .unwrap_or_else(|| panic!("{name} is not declared in the backend"));
        let (quoted, _) = value
            .split_once(';')
            .expect("a constant ends with a semicolon");
        assert!(
            frontend.contains(&format!("export const {listener} = {quoted};")),
            "{listener} in src/api/types.ts does not mirror the backend's {name} ({quoted})"
        );
        assert!(
            hook.contains("listen<") && hook.contains(listener),
            "{listener} is defined but useIndexStatus.ts does not listen for it, so the event nothing \
             carries would be replaced by an event nothing reads"
        );
    }
}

/// D20's counting invariant, stated without an engine: a page with no text layer reaches exactly
/// one of the three outcomes on **every** path through the decision, including the failing one.
///
/// `absorb_page` has one arm per variant, so this is a property of the types today. It is asserted
/// anyway because the failure it prevents is silent and was reported by a user: a summary of all
/// zeroes renders as *nothing at all* in the pane, which is indistinguishable from a born-digital
/// document that correctly says nothing.
#[test]
fn every_page_reaches_exactly_one_outcome() {
    use document_reader_lib::index::{run, PageText};
    use document_reader_lib::model::AppError;

    let db = document_reader_lib::db::Db::open_in_memory().expect("in-memory database");
    let descriptions = [
        "text layer",
        "recognition",
        "nothing to recognise",
        "per-page failure",
    ];
    let pages = 3u32;

    for description in descriptions {
        // Built per call rather than cloned: `AppError` is not `Clone`, and reusing one would mean
        // the failure path was never constructed twice.
        let outcome = || match description {
            "text layer" => Ok(PageText::Text("text".into())),
            "recognition" => Ok(PageText::Recognized("word".into())),
            "nothing to recognise" => Ok(PageText::ImageOnly { reason: None }),
            _ => Err(AppError::OcrFailed("engine exited 1".into())),
        };
        let summary = run(
            &db,
            &format!("d20-{description}"),
            pages,
            |_| outcome(),
            || false,
            |_| {},
        )
        .expect("a per-page outcome must not abort the run");
        let counted = summary.pages_text
            + summary.pages_recognized
            + summary.pages_image_only
            + summary.pages_skipped;
        assert_eq!(
            counted, pages,
            "{description}: {counted} of {pages} pages were counted. An uncounted page is \
             invisible to every surface, which is the silence reported on 1.6.0. Summary: {summary:?}"
        );
    }

    // All three counters zero must be unreachable for a document that had pages, because the pane
    // renders nothing at all for that shape.
    let scanned = run(
        &db,
        "d20-all-image-only",
        pages,
        |_| Ok(PageText::ImageOnly { reason: None }),
        || false,
        |_| {},
    )
    .expect("run");
    assert!(
        scanned.pages_recognized + scanned.pages_image_only + scanned.pages_skipped > 0,
        "a scan that produced nothing must still say so; all-zero counts render as silence"
    );
}

/// D21: the run records an outcome **per page**, not only a document total.
///
/// Before this, `image_only_reason` kept only the *first* such page, so a document whose pages failed
/// in two different ways reported one of them and dropped the rest — eight pages of a mixed scan
/// became a sentence about page 0. A user reporting "search finds nothing" cannot say which page or
/// why, and neither could we.
///
/// The counts carried with each page are the point: `words: 0` means the ink was never segmented,
/// while `words: 40, best: 22` means it was read and rejected by the floor. Those need different
/// fixes, and this row is what makes the record able to tell them apart.
#[test]
fn each_page_records_its_own_outcome() {
    use document_reader_lib::index::{run, PageOutcome, PageText};

    let db = document_reader_lib::db::Db::open_in_memory().expect("in-memory database");
    // Page 0: a text layer. Page 1: a legible scanned page. Page 2: read, all below the floor.
    // Page 3: the engine found nothing at all. Four distinct outcomes, one document.
    let summary = run(
        &db,
        "d21-per-page",
        4,
        |page| {
            Ok(match page {
                0 => PageText::Text("born digital".into()),
                1 => PageText::Recognized("legible".into()),
                2 => PageText::ImageOnly {
                    reason: Some(
                        "text recognition read 40 word(s) but none reached the 30% confidence \
                         floor (best 22%)"
                            .into(),
                    ),
                },
                _ => PageText::ImageOnly {
                    reason: Some("text recognition found no words on the page".into()),
                },
            })
        },
        || false,
        |_| {},
    )
    .expect("run the index");

    assert_eq!(
        summary.page_outcomes.len(),
        4,
        "every page must record an outcome; got {:?}",
        summary.page_outcomes
    );
    // In page order, so a report can name the page that failed.
    let pages: Vec<u32> = summary
        .page_outcomes
        .iter()
        .map(PageOutcome::page)
        .collect();
    assert_eq!(pages, vec![0, 1, 2, 3], "outcomes must be in page order");

    match &summary.page_outcomes[2] {
        PageOutcome::Nothing {
            words_seen,
            best_confidence,
            ..
        } => {
            assert_eq!(
                *words_seen,
                Some(40),
                "the word count must reach the record"
            );
            assert_eq!(
                *best_confidence,
                Some(22),
                "the best score must reach the record"
            );
        }
        other => panic!("page 2 was read but rejected, so it must be Nothing: {other:?}"),
    }
    match &summary.page_outcomes[3] {
        PageOutcome::Nothing {
            words_seen,
            best_confidence,
            ..
        } => {
            assert_eq!(
                *words_seen, None,
                "the engine saw no words, so the count must be absent rather than zero: a zero \
                 would read as a measured 'no words' and hide the difference from a parse failure"
            );
            assert_eq!(*best_confidence, None);
        }
        other => panic!("page 3 had nothing to read: {other:?}"),
    }
}

/// This is the guard for the failure that made P3.5's CI red on both commits. `tauri.conf.json` is
/// shared by every target; `tauri.windows.conf.json` is overlaid on Windows only. Declaring
/// `resources/ocr/*.dll` in the shared file made the *Linux* job demand a 188 MB Windows payload
/// that a fresh checkout never has, and `tauri-build` treats an unmatched resource glob as a
/// fatal build-script error:
///
/// ```text
/// glob pattern resources/ocr/*.dll path not found or didn't match any files.
/// ```
///
/// The build script runs before fmt, clippy and every test, so the whole job died with nothing
/// measured. The lesson is the one this tree keeps relearning: a path CI exercises must be the path
/// a user receives. Here it was worse than divergent -- CI could not build at all.
///
/// The rule, stated positively: a resource glob belongs in the base config only if a fresh checkout
/// can satisfy it. `fonts/` is vendored, so it can. Everything fetched at build time is Windows-only
/// today, so it belongs in the overlay.
#[test]
fn the_windows_only_payload_is_not_declared_in_the_base_config() {
    let base = base_config();
    let resources = base["bundle"]["resources"]
        .as_object()
        .expect("bundle.resources must exist");

    for key in resources.keys() {
        let fetched = key.starts_with("resources/ocr/")
            || key.starts_with("resources/qpdf/")
            || key.contains("pdfium");
        assert!(
            !fetched,
            "`{key}` is in tauri.conf.json, which every platform builds. That payload is fetched on \
             Windows only, so a Linux runner has no file to match and the build script fails before \
             any test runs. Declare it in tauri.windows.conf.json. Declared in base: {:?}",
            resources.keys().collect::<Vec<_>>()
        );
    }
}

/// Every non-system DLL a PE file names in its **static** import table, lowercased.
///
/// Deliberately static-only. `tesseract.exe` has an empty delay-import directory (verified: RVA 0,
/// size 0), so a file it names here is demanded by the loader before `main` runs — which is exactly
/// the failure that produced an empty stderr and exit `0xC0000135`. A delay-loaded name would be
/// resolved lazily and would *not* explain a pre-`main` abort, so treating the two the same would
/// turn this guard into a false alarm generator.
fn static_imports(bytes: &[u8]) -> Vec<String> {
    const SYSTEM: &[&str] = &[
        "advapi32",
        "bcrypt",
        "comctl32",
        "comdlg32",
        "crypt32",
        "gdi32",
        "iphlpapi",
        "kernel32",
        "kernelbase",
        "msvcrt",
        "ntdll",
        "ole32",
        "oleaut32",
        "psapi",
        "rpcrt4",
        "secur32",
        "shell32",
        "shlwapi",
        "user32",
        "userenv",
        "version",
        "winmm",
        "winspool",
        "ws2_32",
        "wldap32",
        "imm32",
        "setupapi",
        "dbghelp",
        "oleacc",
        "uxtheme",
        "dwmapi",
    ];

    let u16_at = |at: usize| -> Option<u16> {
        bytes
            .get(at..at + 2)
            .map(|s| u16::from_le_bytes([s[0], s[1]]))
    };
    let u32_at = |at: usize| -> Option<u32> {
        bytes
            .get(at..at + 4)
            .map(|s| u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
    };

    let pe = u32_at(0x3C).expect("no DOS header") as usize;
    assert_eq!(&bytes[pe..pe + 4], b"PE\0\0", "not a PE image");
    let sections = u16_at(pe + 6).expect("no section count") as usize;
    let optional = pe + 24;
    let magic = u16_at(optional).expect("no optional header");
    // Data directory 1 (the import table) sits after 112 bytes of PE32+ header, or 96 of PE32.
    let directories = optional + if magic == 0x20B { 112 } else { 96 };
    let import_rva = u32_at(directories + 8).expect("no import directory") as usize;
    if import_rva == 0 {
        return Vec::new();
    }

    let table = optional + if magic == 0x20B { 240 } else { 216 };
    let section_at = |index: usize| -> (usize, usize, usize) {
        let at = table + index * 40;
        let virtual_size = u32_at(at + 8).expect("truncated section") as usize;
        let virtual_address = u32_at(at + 12).expect("truncated section") as usize;
        let raw = u32_at(at + 20).expect("truncated section") as usize;
        (virtual_address, virtual_size, raw)
    };
    let to_offset = |rva: usize| -> Option<usize> {
        (0..sections).find_map(|index| {
            let (virtual_address, virtual_size, raw) = section_at(index);
            (rva >= virtual_address && rva < virtual_address + virtual_size.max(1))
                .then(|| raw + (rva - virtual_address))
        })
    };

    let mut names = Vec::new();
    let mut entry = to_offset(import_rva).expect("import directory is not mapped");
    loop {
        // A descriptor is 20 bytes; an all-zero one terminates the table.
        if bytes.get(entry..entry + 20).is_none_or(|d| d == [0u8; 20]) {
            break;
        }
        let name_rva = u32_at(entry + 12).expect("truncated import descriptor") as usize;
        if name_rva == 0 {
            break;
        }
        let at = to_offset(name_rva).expect("import name is not mapped");
        let end = bytes[at..]
            .iter()
            .position(|&b| b == 0)
            .map(|offset| at + offset)
            .expect("import name is not terminated");
        let name = String::from_utf8_lossy(&bytes[at..end]).to_ascii_lowercase();
        let stem = name.trim_end_matches(".dll");
        if !SYSTEM.contains(&stem) && !stem.starts_with("api-ms-") && !stem.starts_with("ext-ms-") {
            names.push(name);
        }
        entry += 20;
    }
    names
}

/// The payload must be import-closed: every non-system DLL its binaries name must be shipped.
///
/// This is the guard the previous payload needed and did not have. A pinned list of filenames can
/// only prove that the files *on* the list are present — it is silent about a file that was never
/// on the list, and a list missing an entry is exactly as self-consistent as one that is complete.
/// The payload shipped eight DLLs while `tesseract.exe` and `libtesseract-5.dll` both statically
/// import `libarchive-13.dll` and `libcurl-4.dll`; both were absent, so the engine could never start
/// on Windows and every scanned page reported "unreadable". Nothing in the suite could see it,
/// because nothing asked the binaries what they need.
///
/// Reading the imports makes the *binaries* the source of truth and the file list a thing to check
/// against them, which is the only arrangement that can notice an omission.
#[test]
fn every_dll_the_payload_binaries_import_is_shipped() {
    let directory = ocr_dir();
    let present: Vec<&str> = PAYLOAD
        .iter()
        .map(|(name, _)| *name)
        .filter(|name| directory.join(name).is_file())
        .collect();
    if present.is_empty() {
        println!(
            "ocr: payload absent ({} files fetched on Windows); import closure NOT checked",
            PAYLOAD.len()
        );
        return;
    }

    let shipped: BTreeMap<String, ()> = PAYLOAD
        .iter()
        .filter(|(name, _)| name.ends_with(".dll") || name.ends_with(".exe"))
        .map(|(name, _)| (name.to_ascii_lowercase(), ()))
        .collect();

    let mut unsatisfied: Vec<String> = Vec::new();
    for (name, _) in PAYLOAD {
        if !(name.ends_with(".dll") || name.ends_with(".exe")) {
            continue;
        }
        let path = directory.join(name);
        if !path.is_file() {
            continue;
        }
        let bytes = std::fs::read(&path).unwrap_or_else(|e| panic!("cannot read {name}: {e}"));
        for imported in static_imports(&bytes) {
            if !shipped.contains_key(&imported) {
                unsatisfied.push(format!("{name} imports {imported}"));
            }
        }
    }

    unsatisfied.sort();
    unsatisfied.dedup();
    assert!(
        unsatisfied.is_empty(),
        "the payload is not import-closed, so the engine cannot start on Windows and every page \
         will be reported unreadable. These imports have no file in the payload:\n  {}\n\
         Add the missing files to PAYLOAD, to the record's tables, and to \
         scripts/fetch-tesseract.ps1 — all three, or the drift simply moves.",
        unsatisfied.join("\n  ")
    );
}

/// The release job must **prove** the end-to-end OCR path ran, not merely count passes.
///
/// D21 was shipped by a job that reported `1267 passed, 0 ignored` and never executed the one test
/// that opens a scanned page and searches it. Two separate mechanisms allowed that, and this guard
/// covers both because each is invisible on its own:
///
/// 1. `runnable_engine()` returns `None` when the payload is unusable, and a test body that returns
///    early is reported by libtest as **ok** — a skip that counts toward the floor. `OCR_REQUIRE_ENGINE=1`
///    makes that a failure, so the flag must be present in the job that builds the installer.
/// 2. A pass *count* never names which tests passed. The job must therefore assert `d20`'s own
///    result line, or a rename or a filter can silently drop it while the count stays satisfied.
///
/// Both assertions are anchored on the step that carries `--include-ignored`; the plain `cargo test`
/// step above it legitimately ignores these rows.
#[test]
fn the_release_job_requires_the_end_to_end_ocr_proof() {
    let path = repo_root().join(".github/workflows/release-windows.yml");
    let workflow = std::fs::read_to_string(&path).expect("read the release workflow");

    // The step that runs the included suite, sliced whole. The slice must start at the step's
    // `- name:` line, not at the `run:` line: the `env:` block sits *above* `run:`, so starting at
    // `run:` hides exactly the setting this guard exists to find. Measured 2026-12-10 — the first
    // version of this guard did that and reported the flag missing when it was present.
    let anchor = workflow
        .find("cargo test -- --include-ignored")
        .expect("the release workflow must run the included suite");
    let step_start = workflow[..anchor]
        .rfind("\n      - name:")
        .expect("the included-suite run must be inside a step");
    let after = &workflow[anchor..];
    let step_end = after.find("\n      - name:").unwrap_or(after.len());
    let step = &workflow[step_start..anchor + step_end];

    assert!(
        step.contains("OCR_REQUIRE_ENGINE"),
        "the step that runs --include-ignored must set OCR_REQUIRE_ENGINE, or a test whose engine \
         is unavailable returns early and is reported as ok, counting toward the floor. That is \
         exactly how 1.6.0 shipped an installer whose OCR never ran."
    );
    // The *assertion*, as one contiguous string, not a bare mention of the test name.
    //
    // `d20_a_scanned...` also appears in the assertion's failure message, so `contains(name)` stayed
    // true when the check was disabled: measured twice, first as `$true` and then as `-notmatch`
    // satisfied by the unrelated TSV check. Both are the vacuous-guard failure this codebase has
    // already paid for twice, so the anchor is the whole expression the step must contain.
    assert!(
        step.contains("-notmatch \"d20_a_scanned_page_becomes_searchable_end_to_end"),
        "the step must assert d20's own result line as a -notmatch on the test name; a bare \
         mention of the name, or a pass count, does not prove the row ran"
    );
    assert!(
        step.contains("-notmatch \"a_page_the_engine_reads_produces_a_tsv_table"),
        "the step must assert the runtime TSV-header row the same way"
    );
    // CI carries the same claim and must carry the same proof. `both_windows_workflows_run_the_tests
    // _with_the_same_environment` forces the flag into both jobs, but the *result-line* assertions
    // are not symmetric — and it was `ci.yml` that reported this suite green while D21 reproduced,
    // so the job that got it wrong is the one that must be pinned.
    let ci = std::fs::read_to_string(repo_root().join(".github/workflows/ci.yml"))
        .expect("read the ci workflow");
    assert!(
        ci.contains("OCR_REQUIRE_ENGINE"),
        "ci.yml must set OCR_REQUIRE_ENGINE too: it is the job that reported the OCR suite green \
         while a legible scanned page was unsearchable"
    );
    assert!(
        ci.contains("d20_a_scanned_page_becomes_searchable_end_to_end")
            && ci.contains("a_page_the_engine_reads_produces_a_tsv_table"),
        "ci.yml must assert the OCR rows by name; a pass count does not prove they ran"
    );
}

/// The release workflow's payload check must name exactly the files `PAYLOAD` declares.
///
/// This list is a *third* copy of the same facts, after `PAYLOAD` and the record, and it is the one
/// that actually ships: it runs on the Windows job, where the payload is real and the installer is
/// built. A stale copy here is therefore the most expensive kind of drift — the two upstream
/// copies can be right while the workflow checks a smaller set and passes.
///
/// It is also the copy that this defect went through. `$expected` listed ten files, the fetch
/// script fetched ten, and `tesseract.exe` needed thirty; every check agreed and the installer was
/// broken. Comparison runs over both directions, so an addition upstream and an addition here are
/// each caught.
#[test]
fn the_release_workflow_checks_every_file_the_payload_declares() {
    let path = src_tauri()
        .parent()
        .expect("src-tauri has a parent")
        .join(".github/workflows/release-windows.yml");
    let workflow = std::fs::read_to_string(&path)
        .unwrap_or_else(|error| panic!("cannot read {}: {error}", path.display()));

    let start = workflow
        .find("- name: Verify the recognition payload is complete")
        .expect("the workflow no longer verifies the recognition payload; the guard it provided is gone");
    let tail = &workflow[start..];
    // Skip this step's own `- name:` line, or the region collapses to nothing and the test passes
    // on an empty list — which is what a first version of this test did.
    let end = tail[1..]
        .find("- name:")
        .expect("the payload step is the last step in the workflow")
        + 1;
    let step = &tail[..end];

    // Entries are written `"ocr\name.dll",` — backslash paths, because the step runs in PowerShell
    // on Windows. Quoted, so a bare mention in a comment cannot satisfy the check.
    let mut named: Vec<String> = step
        .lines()
        .filter_map(|line| {
            let trimmed = line.trim();
            // The last element of a PowerShell array carries no trailing comma, and PowerShell
            // rejects one if present — so both shapes must parse. Requiring `",` silently dropped
            // the final entry, which is the very position a newly added file occupies.
            let quoted = trimmed
                .strip_prefix('"')?
                .strip_suffix("\",")
                .or_else(|| trimmed.strip_prefix('"')?.strip_suffix('"'))?;
            // PowerShell paths use a backslash; PAYLOAD uses a forward slash for the one nested
            // file. Normalising before comparing keeps the check about *which* files, not how the
            // step happens to spell them.
            quoted
                .strip_prefix("ocr\\")
                .map(|name| name.replace('\\', "/"))
        })
        .collect();
    named.sort();

    let mut declared: Vec<String> = PAYLOAD.iter().map(|(name, _)| name.to_string()).collect();
    declared.sort();

    assert_eq!(
        named, declared,
        "the release workflow does not check the same files the payload declares. On the left, \
         what the Windows job would verify; on the right, what the gate says is shipped. A \
         workflow that checks fewer files than are shipped reports a complete payload while the \
         installer is missing one, and the user reads the result as a broken feature."
    );
}

/// Every file `PAYLOAD` declares must be matched by one of the bundle's `resources` globs.
///
/// `PAYLOAD` and the bundle are separate statements of the same set, and only the second one
/// decides what reaches the user. `tessdata/configs/tsv` is 22 bytes and was in neither: the
/// payload list omitted it, and the bundle's `tessdata/*.traineddata` cannot recurse into
/// `tessdata/configs/`. The engine was therefore installed without the file that makes `tsv` an
/// output format, and tesseract fell back to plain text — with a `read_params_file: Can't open
/// tsv` line on stderr that the reader never surfaces. The indexer parsed TSV, found no rows, and
/// called the page image-only. That is the same shape as the missing DLLs: not a crash, a
/// fallback that reports success.
///
/// The comparison is glob-against-name, written here rather than pulled from a crate so that the
/// match is auditable: `*` matches within one path segment and does not cross `/`.
#[test]
fn every_payload_file_is_reachable_through_a_declared_bundle_glob() {
    let config = windows_config();
    let resources = config["bundle"]["resources"]
        .as_object()
        .expect("bundle.resources must exist");

    // A file is bundled when some source pattern matches the payload name. `PAYLOAD` names are
    // relative to `resources/ocr/`, so the patterns are stripped to the same base; the destination
    // (right-hand side) only says where the file lands and is not part of the question.
    let patterns: Vec<&str> = resources
        .keys()
        .filter_map(|key| key.strip_prefix("resources/ocr/"))
        .collect();

    let unreachable: Vec<&str> = PAYLOAD
        .iter()
        .map(|(name, _)| *name)
        .filter(|name| !patterns.iter().any(|pattern| glob_matches(pattern, name)))
        .collect();

    assert!(
        unreachable.is_empty(),
        "the payload ships files that bundle.resources does not copy, so they would be fetched and \
         then silently left out of the installer: {unreachable:?}. Declared patterns: {patterns:?}. \
         A glob does not recurse, so `tessdata/*.traineddata` cannot reach `tessdata/configs/tsv`."
    );

    // The specific regression, named, so the failure says what breaks rather than only that a set
    // differs. `tsv` is a *config file* whose content is `tessedit_create_tsv 1`; without it the
    // engine writes plain text and the TSV parser sees nothing.
    let tsv = ocr_dir().join("tessdata/configs/tsv");
    if tsv.is_file() {
        let body = std::fs::read_to_string(&tsv).expect("read the tsv config");
        assert!(
            body.contains("tessedit_create_tsv"),
            "resources/ocr/tessdata/configs/tsv exists but does not enable TSV output: {body:?}. \
             The engine would accept the name and print plain text, which the parser reads as a \
             page with no words."
        );
    }
}

/// `*` matches any run of characters except `/`; every other character is literal.
fn glob_matches(pattern: &str, name: &str) -> bool {
    let mut parts = pattern.split('*');
    let Some(first) = parts.next() else {
        return pattern == name;
    };
    if !name.starts_with(first) {
        return false;
    }
    let mut rest = &name[first.len()..];
    let tail: Vec<&str> = parts.collect();
    for (index, part) in tail.iter().enumerate() {
        if part.is_empty() {
            // A trailing `*` consumes the rest, but only within one segment.
            return index + 1 == tail.len() && !rest.contains('/');
        }
        match rest.find(part) {
            Some(position) => {
                // The skipped run must not cross a directory boundary.
                if rest[..position].contains('/') {
                    return false;
                }
                rest = &rest[position + part.len()..];
            }
            None => return false,
        }
    }
    rest.is_empty()
}

/// A PowerShell array literal rejects a trailing comma, and a `shell: pwsh` step that fails to
/// parse never checks anything.
///
/// `$expected = @( "a", "b", )` is a ParserError, not an empty third element: PowerShell reports
/// "Missing expression after ','" and the step exits 1 before the first `Test-Path`. The release
/// job hit exactly this at `d5049c8` — one comma after `"ocr\tessdata\eng.traineddata"`, left
/// behind when the list grew — and the build stopped at "Verify the recognition payload is
/// complete" with the payload itself complete and correct.
///
/// Nothing caught it, because the sibling test above reads the same lines as *text*: it greps for
/// quoted names and compares sets, which a trailing comma does not disturb. A guard that never
/// executes its subject cannot prove the subject runs. This one checks the shape the interpreter
/// refuses, so the failure lands in CI rather than in the only job that produces an installer.
#[test]
fn every_powershell_array_literal_is_syntactically_valid() {
    let root = src_tauri()
        .parent()
        .expect("src-tauri has a parent")
        .to_path_buf();
    let mut offenders: Vec<String> = Vec::new();

    let mut files: Vec<std::path::PathBuf> = std::fs::read_dir(root.join(".github/workflows"))
        .expect("read the workflows directory")
        .filter_map(|entry| entry.ok().map(|entry| entry.path()))
        .filter(|path| {
            path.extension()
                .is_some_and(|ext| ext == "yml" || ext == "yaml")
        })
        .collect();
    if let Ok(scripts) = std::fs::read_dir(root.join("scripts")) {
        files.extend(
            scripts
                .filter_map(|entry| entry.ok().map(|entry| entry.path()))
                .filter(|path| path.extension().is_some_and(|ext| ext == "ps1")),
        );
    }

    for path in files {
        let text = std::fs::read_to_string(&path).expect("read a workflow or PowerShell script");
        let lines: Vec<&str> = text.lines().collect();
        for (index, line) in lines.iter().enumerate() {
            // Only a line that ends the array entry, and only when the next thing that is not a
            // blank or a comment is the closing parenthesis.
            if !line.trim_end().ends_with(',') {
                continue;
            }
            let Some(next) = lines[index + 1..].iter().find(|candidate| {
                let trimmed = candidate.trim();
                !trimmed.is_empty() && !trimmed.starts_with('#')
            }) else {
                continue;
            };
            let next = next.trim();
            if next.starts_with(')') || next.starts_with(") ") || next == ")" {
                offenders.push(format!(
                    "{}:{}: trailing comma before `{next}`",
                    path.strip_prefix(&root).unwrap_or(&path).display(),
                    index + 1
                ));
            }
        }
    }

    assert!(
        offenders.is_empty(),
        "a trailing comma inside `@( ... )` is a ParserError in PowerShell: the step exits before it \
         runs a single check, so the job fails with a message about syntax while the thing it was \
         meant to verify is fine. Offenders: {offenders:#?}"
    );
}

/// DIAGNOSTIC (D22): which branch does a *layered* scan take, and does the pane say anything?
///
/// This test asserts the *diagnosis*, not the fix. The product rule for a page that carries a
/// text layer which cannot answer the search is an open question for the user, so nothing here
/// privileges one answer: it records what the code does today and proves that the silence the
/// user reported is reachable from a fixture.
///
/// The hypothesis it tests, quoted from `extract_page_for_index`:
///
/// ```text
/// let text = extract_page(render, entry, content_hash, page)?;
/// if !text.trim().is_empty() { return Ok(PageText::Text(text)); }
/// ```
///
/// Recognition is reached only when the extracted layer is **completely** empty. Every other OCR
/// fixture in this file is image-only by construction -- `search_passport_fixture` even asserts the
/// layer is empty before it measures anything -- so no test built on them can reach the case a
/// real scan presents: a mostly-image page carrying one stamp, one MRZ line, or a scanner's own
/// OCR layer. If the layer is non-empty the `Text` branch is taken, recognition never runs, and a
/// word plainly visible on the page is never indexed.
///
/// The fixture `ocr-scan-passport-layered.pdf` is the passport raster plus a single unrelated stamp
/// line, so the layer is non-empty but cannot contain what the test searches for.
#[test]
#[ignore = "requires PDFium (PDFIUM_LIBRARY_PATH) and the fetched recognition payload"]
fn d22_a_page_with_a_partial_text_layer_reports_what_it_did() {
    use document_reader_lib::db::search;
    use document_reader_lib::index::app::index_document_with_ocr;
    use document_reader_lib::index::IndexService;
    use document_reader_lib::render::RenderService;

    let Some(engine) = runnable_engine() else {
        return;
    };

    let db = document_reader_lib::db::Db::open_in_memory().expect("in-memory database");
    let render = std::sync::Arc::new(RenderService::new());
    let service = IndexService::new();

    let path = src_tauri().join("tests/fixtures/ocr-scan-passport-layered.pdf");
    let entry = db
        .with(|connection| document_reader_lib::library::open_and_import(connection, &path, 1))
        .expect("import the layered fixture");
    let doc_id = entry.meta.id.clone();

    // The fixture's own property, asserted rather than assumed: a non-empty layer that does NOT
    // carry the searched word. Without this the row could pass by measuring the text layer.
    let layer = render
        .extract_text(Path::new(&entry.path), None, 0)
        .expect("extract the text layer");
    assert!(
        !layer.trim().is_empty(),
        "the layered fixture has an empty text layer, so it cannot exercise the branch this \
         diagnostic exists to observe -- regenerate it with scripts/make-ocr-fixtures.py"
    );
    assert!(
        !layer.to_uppercase().contains("PASSPORT"),
        "the fixture's own text layer contains the searched word, so a hit would prove nothing \
         about recognition: {layer:?}"
    );

    let summary = index_document_with_ocr(None, &db, &render, Some(&engine), &service, &doc_id)
        .expect("index the layered fixture");

    // The report the user cannot currently get. Printed unconditionally so the diagnosis is in the
    // log rather than inferred from an assertion message.
    eprintln!("D22 layer chars: {}", layer.trim().chars().count());
    eprintln!("D22 summary: {summary:?}");
    for outcome in &summary.page_outcomes {
        eprintln!("D22 page outcome: {outcome:?}");
    }

    let hits = db
        .with(|connection| search::query(connection, "PASSPORT", 50))
        .expect("search");
    eprintln!(
        "D22 hits for PASSPORT: {}",
        hits.iter().filter(|hit| hit.document_id == doc_id).count()
    );

    // ---- The diagnosis, stated as facts rather than as a wish ----

    // 1. The text branch was taken: nothing was recognised, precisely because the layer was not
    //    empty. This is the whole of D22. If this assertion ever fails, the product rule changed
    //    and the rest of this test must be re-derived.
    assert_eq!(
        summary.pages_recognized, 0,
        "recognition ran on a page whose text layer was non-empty; that is a different product \
         rule than the one D22 describes, so re-derive this diagnostic. Summary {summary:?}"
    );

    // 2. The page is still counted as read *from its text layer*, which is why the pane has nothing
    //    to say: `describeIndexOutcome` returns null when every recognition counter is zero and
    //    `pagesText` is non-zero (it is deliberate silence, for born-digital documents).
    assert_eq!(
        summary.pages_text, 1,
        "the page was not recorded as read from its text layer, so the silence has a different \
         cause than D22 describes. Summary {summary:?}"
    );

    // 3. And the observable consequence: the word visible on the page is not findable, because
    //    nothing ever read the image.
    let found = hits.iter().filter(|hit| hit.document_id == doc_id).count();
    assert_eq!(
        found, 0,
        "the word was found, so either recognition ran or the fixture's layer contains it; \
         D22's hypothesis does not hold for this fixture"
    );
}
