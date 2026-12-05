//! P3.4 §3.4 / D-O6 / D-O12: the bundled qpdf payload and its record.
//!
//! Built on **parsed rows and real hashes**, in the style of `tests/font_bundle.rs`, rather than on
//! `contains` checks. The record is a markdown table, so a substring test would be satisfied by a
//! stray mention; each hash is therefore extracted per row and compared against a fresh SHA-256 of
//! the committed file.
//!
//! **What these guards can and cannot see.** The payload is fetched rather than vendored
//! (`scripts/fetch-qpdf.ps1`), so a fresh checkout has no files here. There are therefore three
//! distinct states, and the guards keep them distinct instead of collapsing two of them into "pass":
//!
//! * **absent** — no files: the record must still be present and complete, and the guards say the
//!   payload was not verified. Reporting this as a pass would be the silent skip the charter bans.
//! * **present and recorded** — every file hashes to its recorded value: verified.
//! * **present but unrecorded**, or recorded but disagreeing — **failure**. This is the state that
//!   matters: it means the bytes changed and the record did not, which is exactly the drift the file
//!   exists to prevent.
//!
//! The bundle *configuration* is guarded separately and unconditionally, because `tauri.conf.json`
//! is committed and a wrong declaration ships a broken installer even when no payload is present
//! here.

use serde_json::Value;
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::path::PathBuf;

fn src_tauri() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn qpdf_dir() -> PathBuf {
    src_tauri().join("resources/qpdf")
}

fn record() -> String {
    let path = qpdf_dir().join("PROVENANCE.md");
    std::fs::read_to_string(&path)
        .unwrap_or_else(|error| panic!("cannot read {}: {error}", path.display()))
}

fn sha256_hex(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    format!("{:x}", hasher.finalize())
}

/// The five files the closure consists of, with the bytes §1.5 measured.
///
/// Named here as well as in the record because this is the list the *code* depends on: a sixth file
/// added to the record without being added here would not be checked, and a file silently dropped
/// from the record would still be required by the bundle. The two lists failing to agree is the
/// failure this constant exists to make loud.
const CLOSURE: &[(&str, u64)] = &[
    ("qpdf.exe", 19_456),
    ("qpdf30.dll", 7_448_064),
    ("msvcp140.dll", 643_512),
    ("vcruntime140.dll", 178_616),
    ("vcruntime140_1.dll", 50_112),
];

/// Every `| \`file\` | bytes | licence | ... |` row in the record's payload table.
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
        // The file name cell is `` `qpdf.exe` ``; strip the backticks rather than searching.
        let Some(name) = cells[0].strip_prefix('`').and_then(|c| c.strip_suffix('`')) else {
            continue;
        };
        // Only rows whose second cell is a plain number: the header, the separator and the total
        // row all fail this and fall out.
        let Ok(bytes) = cells[1].replace(',', "").parse::<u64>() else {
            continue;
        };
        rows.insert(name.to_string(), bytes);
    }
    rows
}

/// Every `| \`file\` | \`hash\` |` row in the record's hash table.
///
/// The hash table is identified by the *heading above it* rather than by position, so a row cannot
/// migrate between tables unnoticed.
fn recorded_hashes(record: &str) -> BTreeMap<String, String> {
    let mut hashes = BTreeMap::new();
    let mut in_hash_table = false;
    for line in record.lines() {
        if line.trim_start().starts_with("## Hashes") {
            in_hash_table = true;
            continue;
        }
        if in_hash_table && line.trim_start().starts_with("## ") {
            // A new section ends the table.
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
        hashes.insert(name.to_string(), value.to_string());
    }
    hashes
}

#[test]
fn the_record_names_exactly_the_files_the_bundle_ships() {
    let recorded = recorded_payload(&record());
    let expected: BTreeMap<String, u64> = CLOSURE
        .iter()
        .map(|(name, bytes)| ((*name).to_string(), *bytes))
        .collect();

    assert_eq!(
        recorded, expected,
        "the record's payload table and the bundle's file list must name the same files at the same \
         sizes; a file in one and not the other is a file nothing checks"
    );
}

/// The sizes in the record are the measured ones, and the total is their sum.
///
/// A total that drifted from its rows is how a table stops being evidence: it reads as a measurement
/// while being arithmetic nobody re-did.
#[test]
fn the_recorded_total_is_the_sum_of_its_rows() {
    let recorded = recorded_payload(&record());
    let sum: u64 = recorded.values().sum();
    assert_eq!(
        sum, 8_339_760,
        "the five files must total the measured 8,339,760 B"
    );

    let text = record();
    assert!(
        text.contains("8,339,760"),
        "the record must state the total it is derived from"
    );
    assert!(
        text.contains("2,297,060"),
        "the record must state the compressed cost, which is the number the installer actually pays"
    );
}

/// D-O6: the record must name **both** licence families.
///
/// This is the attribution obligation in its checkable form. qpdf is Apache-2.0; the three MSVC DLLs
/// are Microsoft redistributables and are not covered by qpdf's grant. A record naming only the first
/// would be accurate about the program and silent about a third of the payload.
#[test]
fn the_record_names_both_licence_families() {
    let text = record();
    assert!(
        text.contains("Apache"),
        "the record must name qpdf's Apache-2.0 licence"
    );
    assert!(
        text.contains("Microsoft redistributable"),
        "the record must name the MSVC DLLs as Microsoft redistributables, not as Apache-2.0"
    );
    // And the count, because "some of the files are Microsoft's" is weaker than "three of five".
    assert!(
        text.contains("three MSVC files"),
        "the record must say how many files are in the second licence family"
    );
}

/// The Windows overlay, which is where the sidecar is legitimately declared.
///
/// Not `tauri.conf.json`: `externalBin` makes `tauri-build` fail on *any* target when the file is
/// absent, and the payload is a Windows-only fetched binary. Declaring it in the base config would
/// make a Linux `cargo check` and a fresh checkout both fail -- the same reason `pdfium.dll` is
/// declared in this overlay rather than in the base. The guard therefore reads the file that
/// actually carries the declaration, and a second guard below asserts the base config does *not*.
fn windows_overlay() -> Value {
    let text = std::fs::read_to_string(src_tauri().join("tauri.windows.conf.json"))
        .expect("read tauri.windows.conf.json");
    serde_json::from_str(&text).expect("tauri.windows.conf.json is valid JSON")
}

/// **`externalBin` is not a path, it is a path *prefix*.**
///
/// `tauri-build` calls `external_binaries()`, which appends `-{target_triple}.exe` to every entry
/// before looking for the file. So `resources/qpdf/qpdf.exe` is resolved as
/// `resources/qpdf/qpdf.exe-x86_64-pc-windows-msvc.exe`, and declaring the plain name without that
/// second file fails the build with "resource path ... doesn't exist".
///
/// This guard exists because that happened: the fetch script wrote only the plain name, the Windows
/// compile job failed on it (run 47347629988), and nothing on Linux could have noticed. The check is
/// written against the *rule* rather than the literal filename, so it keeps holding if the triple or
/// the entry changes.
#[test]
fn the_fetch_script_produces_the_name_external_bin_actually_resolves() {
    let script = std::fs::read_to_string(
        src_tauri()
            .parent()
            .expect("src-tauri has a parent")
            .join("scripts/fetch-qpdf.ps1"),
    )
    .expect("read scripts/fetch-qpdf.ps1");
    let overlay = windows_overlay();

    for entry in overlay["bundle"]["externalBin"]
        .as_array()
        .expect("bundle.externalBin is declared")
    {
        let entry = entry.as_str().expect("each externalBin entry is a string");
        // The installed name is what the *runtime* looks for, and it is not the entry. Reproduce the
        // bundler's own derivation here so the two cannot drift: `external_binaries()` appends
        // `-{triple}.exe` to get the build input, then `generate_binaries_data()` strips
        // `-{triple}` from that file name to get what lands in the installer.
        const TRIPLE: &str = "x86_64-pc-windows-msvc";
        let build_input = format!("{entry}-{TRIPLE}.exe");
        // `generate_binaries_data()` strips the triple from `src.file_name()`, so the directory is
        // not part of the installed name.
        let build_input_name = build_input
            .rsplit('/')
            .next()
            .expect("the build input has a file name");
        let installed = build_input_name.replace(&format!("-{TRIPLE}"), "");
        assert_eq!(
            installed, "qpdf.exe",
            "externalBin entry {entry:?} installs as {installed:?}, but `resolve_compress_sidecar` \
             looks for `qpdf.exe` beside the application. Anything else means compress refuses with \
             COMPRESS_UNAVAILABLE in the shipped installer while every path-shaped test passes"
        );

        assert!(
            script.contains(&format!("qpdf-{TRIPLE}.exe")),
            "the fetch script never writes qpdf-{TRIPLE}.exe, the build input {entry:?} resolves \
             to. The Windows build would fail after a successful fetch"
        );
        assert!(
            script.contains("$Triple = \"x86_64-pc-windows-msvc\""),
            "the fetch script no longer states the target triple it suffixes with; without it the \
             suffixed copy it writes cannot be checked against the entry above"
        );
    }
}

/// §3.4: the split between `externalBin` and `resources` must be the declared one.
///
/// Guarded unconditionally -- this reads committed configuration, not fetched bytes -- because a
/// wrong declaration produces a broken installer whether or not the payload happens to be here.
#[test]
fn the_bundle_declares_the_program_as_a_sidecar_and_the_dlls_as_resources() {
    let conf = windows_overlay();
    let bundle = &conf["bundle"];

    let external: Vec<&str> = bundle["externalBin"]
        .as_array()
        .expect("bundle.externalBin is declared")
        .iter()
        .filter_map(Value::as_str)
        .collect();
    assert_eq!(
        external,
        vec!["resources/qpdf/qpdf"],
        "D-O12 puts exactly the program in externalBin; a DLL here would be treated as a sidecar. \
         The entry is a *prefix*, not a path: `external_binaries()` appends `-{{triple}}.exe`, and \
         the bundler strips only `-{{triple}}` from the file name to get the installed name -- so an \
         entry ending in `.exe` installs as `qpdf.exe.exe` and the runtime cannot find its engine"
    );

    let resources = bundle["resources"]
        .as_object()
        .expect("bundle.resources is declared");
    for dll in [
        "qpdf30.dll",
        "msvcp140.dll",
        "vcruntime140.dll",
        "vcruntime140_1.dll",
    ] {
        let source = format!("resources/qpdf/{dll}");
        assert!(
            resources.contains_key(&source),
            "{dll} must be declared as a resource, because it is data rather than a program"
        );
    }

    // And none of them may *also* be in externalBin: Tauri copies one executable per entry and
    // would try to launch a DLL.
    for dll in ["qpdf30.dll", "msvcp140.dll"] {
        assert!(
            !external.iter().any(|entry| entry.ends_with(dll)),
            "{dll} must not appear in externalBin"
        );
    }
}

/// The base config must **not** declare the sidecar, or every non-Windows build fails.
///
/// `tauri-build` resolves each `externalBin` entry against the target triple and errors when the file
/// is missing. The payload is a fetched Windows binary, so a base-config declaration breaks a Linux
/// `cargo check` and a fresh checkout. Found by doing it: the first version of this change put it in
/// `tauri.conf.json` and `cargo test` stopped at "resource path
/// `resources/qpdf/qpdf.exe-aarch64-unknown-linux-gnu` doesn't exist".
#[test]
fn the_base_config_does_not_declare_the_windows_only_sidecar() {
    let text =
        std::fs::read_to_string(src_tauri().join("tauri.conf.json")).expect("read tauri.conf.json");
    let conf: Value = serde_json::from_str(&text).expect("valid JSON");

    assert!(
        conf["bundle"].get("externalBin").is_none(),
        "externalBin in the base config makes every build require the Windows-only payload, which \
         a Linux check and a fresh checkout do not have; declare it in tauri.windows.conf.json"
    );
    let resources = conf["bundle"]["resources"]
        .as_object()
        .expect("bundle.resources is declared");
    assert!(
        !resources.keys().any(|key| key.contains("qpdf")),
        "the qpdf payload is fetched and Windows-only; it belongs in the Windows overlay, not the \
         base config"
    );
}

/// The packaged DLL directory must be the one the launcher computes.
///
/// `resolve_compress_sidecar` looks in `<resource_dir>/qpdf`, and the declared mapping must put the
/// files there. A mismatch is the defect §3.4 warns about: the program starts and cannot load its
/// implementation. This asserts the *agreement* rather than either half.
#[test]
fn the_resource_mapping_puts_the_dlls_where_the_launcher_looks() {
    let conf = windows_overlay();
    let resources = conf["bundle"]["resources"]
        .as_object()
        .expect("bundle.resources is declared");

    for dll in [
        "qpdf30.dll",
        "msvcp140.dll",
        "vcruntime140.dll",
        "vcruntime140_1.dll",
    ] {
        let target = resources
            .get(&format!("resources/qpdf/{dll}"))
            .and_then(Value::as_str)
            .unwrap_or_else(|| panic!("{dll} has no declared target"));
        assert_eq!(
            target,
            &format!("qpdf/{dll}"),
            "the launcher runs the child from `<resource_dir>/qpdf`; {dll} must land there"
        );
    }
}

/// The record's **shape** must cover the closure whether or not the payload is here.
///
/// Separate from `the_payload_is_either_absent_or_verified` because that one returns early when the
/// files are absent -- correctly, since there is nothing to hash -- and a guard that returns early
/// cannot also be the one that notices a missing row. Mutation-testing found this: deleting a hash
/// row survived, because the only check on the hash table's size sat behind the `.is_file()`
/// early-return.
#[test]
fn the_record_has_a_hash_row_for_every_file_it_ships() {
    let hashes = recorded_hashes(&record());
    let names: Vec<&str> = CLOSURE.iter().map(|(name, _)| *name).collect();

    for name in &names {
        assert!(
            hashes.contains_key(*name),
            "the record has no hash row for {name}: the hash table must cover the whole closure, \
             so that \"no hash recorded\" and \"hash verified\" stay distinguishable states"
        );
    }
    assert_eq!(
        hashes.len(),
        names.len(),
        "the hash table must have one row per file and no extras; it holds {:?}",
        hashes.keys().collect::<Vec<_>>()
    );
}

/// **The payload state machine.** Absent is reported as absent; present-and-matching verifies;
/// present-and-unrecorded fails.
#[test]
fn the_payload_is_either_absent_or_verified() {
    let directory = qpdf_dir();
    let present: Vec<&str> = CLOSURE
        .iter()
        .map(|(name, _)| *name)
        .filter(|name| directory.join(name).is_file())
        .collect();

    if present.is_empty() {
        // A fresh checkout. Named, not silent: this is the state a reviewer must know about, because
        // it means `row_9_*` and the bundle itself are unexercised on this machine.
        eprintln!(
            "qpdf payload ABSENT from {}: the bundle guards above still hold, but no file was \
             hashed and no compress can run here. Run scripts/fetch-qpdf.ps1 to populate it.",
            directory.display()
        );
        return;
    }

    assert_eq!(
        present.len(),
        CLOSURE.len(),
        "the payload is partial: {} of {} files are present. A partial closure launches and then \
         fails to load, which a user sees as `compress does nothing`",
        present.len(),
        CLOSURE.len()
    );

    let hashes = recorded_hashes(&record());

    for (name, expected_bytes) in CLOSURE {
        let path = directory.join(name);
        let bytes = std::fs::read(&path)
            .unwrap_or_else(|error| panic!("cannot read {}: {error}", path.display()));
        assert_eq!(
            bytes.len() as u64,
            *expected_bytes,
            "{name} is not the measured size; the payload is not the pinned release"
        );

        let recorded = hashes
            .get(*name)
            .unwrap_or_else(|| panic!("{name} has no hash row in the record"));
        assert_ne!(
            recorded, "UNRECORDED",
            "{name} is present, so its hash must be recorded rather than left as a placeholder"
        );
        assert_eq!(
            sha256_hex(&bytes),
            recorded.to_lowercase(),
            "{name} does not hash to its recorded value; the bytes changed and the record did not"
        );
    }
}

/// The fetch script must refuse rather than fetch unverified.
///
/// A placeholder table that fell back to "trust the download" would be worse than no fetch script,
/// because it would look like a verification. This reads the script and asserts the guard is there.
#[test]
fn the_fetch_script_refuses_to_run_with_an_unfilled_hash_table() {
    let path = src_tauri()
        .parent()
        .expect("src-tauri has a parent")
        .join("scripts/fetch-qpdf.ps1");
    let text = std::fs::read_to_string(&path)
        .unwrap_or_else(|error| panic!("cannot read {}: {error}", path.display()));

    assert!(
        text.contains("Get-FileHash"),
        "the fetch script must actually hash what it downloaded"
    );
    assert!(
        text.contains("REPLACE-WITH-PUBLISHED-SHA256"),
        "the script must declare its placeholder so an unfilled table is detectable"
    );
    assert!(
        text.contains("throw"),
        "the script must throw rather than warn when verification fails"
    );
    // And the five names, so the table cannot quietly shrink.
    for (name, _) in CLOSURE {
        assert!(
            text.contains(name),
            "the fetch script's table must cover {name}"
        );
    }
}
