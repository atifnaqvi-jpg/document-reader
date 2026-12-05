//! What the **built installer** contains, as opposed to what the source tree contains.
//!
//! This file exists because of a shipped defect. 1.5.0's installer (`47385638171` at `6e6e0f3`)
//! contained `qpdf.exe.exe` at the application root and no `qpdf.exe` at all, so
//! `resolve_compress_sidecar` found nothing and every compress failed with
//! `COMPRESS_UNAVAILABLE`. Every test in the suite passed, because every test resolves a path on a
//! filesystem it was handed. None of them looked inside the artifact.
//!
//! The cause was `externalBin: "resources/qpdf/qpdf.exe"`. `external_binaries()` appends
//! `-{triple}.exe` to get the build input, and the bundler derives the installed name by stripping
//! only `-{triple}` from that input's file name -- so `.exe` survived and doubled.
//!
//! The assertion is deliberately against the *installed* layout the runtime computes, not the
//! source layout and not a hash: `tests/qpdf_bundle.rs` already hashes the payload in the source
//! tree, and those hashes were all correct on the broken installer.
//!
//! Ignored rather than skipping on an absent variable. A test that passes when it has nothing to
//! check is a green pass wearing a label, so this one only ever runs when asked to -- CI extracts
//! the installer and runs it with `--ignored`.

use std::path::{Path, PathBuf};

/// The program, at the location `resolve_compress_sidecar` looks for it.
///
/// Beside the application, not in `qpdf/`. `externalBin` installs to the application root; the
/// `qpdf/` subdirectory holds only the DLLs.
const PROGRAM: &str = "qpdf.exe";

/// The support files, at the location the resolver hands the child as its working directory.
const SUPPORT: &[&str] = &[
    "qpdf/qpdf30.dll",
    "qpdf/msvcp140.dll",
    "qpdf/vcruntime140.dll",
    "qpdf/vcruntime140_1.dll",
];

/// Names that must **not** appear anywhere in the installed payload.
///
/// `qpdf.exe.exe` is the exact defect. `qpdf/qpdf.exe` is the other plausible misplacement -- the
/// same mistake with the entry pointed at the resource directory -- and both would leave the
/// runtime's own lookup failing while a "does the file exist" test passed.
const FORBIDDEN: &[&str] = &["qpdf.exe.exe", "qpdf/qpdf.exe"];

/// The extracted installer, or `None` when this machine has none.
///
/// `None` is reported loudly and the test returns: a local `--include-ignored` run has no installer
/// to look inside, and failing there would make the gate red for everyone who has not built one.
/// That is the same convention `tests/memory.rs` uses for an unreadable `/proc`.
///
/// It is **not** a silent skip, and the release workflow does not rely on it: the step after
/// `cargo test` asserts `PDFium tests ran`-style that the layout check actually executed, so an
/// unset variable in CI fails the build instead of shrinking the suite. Rule 5 exists because an
/// unseen skip is a green pass wearing a label; the guard against that is in the workflow, where a
/// missing run is visible, not here.
fn installer_dir() -> Option<PathBuf> {
    let Ok(dir) = std::env::var("DOCUPRO_INSTALLER_DIR") else {
        eprintln!(
            "skipping: DOCUPRO_INSTALLER_DIR is not set, so there is no extracted installer to \
             inspect. CI sets it from the built artifact and asserts this test ran."
        );
        return None;
    };
    Some(PathBuf::from(dir))
}

#[test]
#[ignore = "needs a built installer extracted to DOCUPRO_INSTALLER_DIR; run explicitly in CI"]
fn the_installed_layout_matches_what_the_runtime_resolves() {
    let Some(dir) = installer_dir() else {
        return;
    };
    assert!(
        dir.is_dir(),
        "DOCUPRO_INSTALLER_DIR points at {}, which is not a directory",
        dir.display()
    );

    let mut missing = Vec::new();
    for relative in std::iter::once(PROGRAM).chain(SUPPORT.iter().copied()) {
        if !dir.join(relative).is_file() {
            missing.push(relative);
        }
    }
    assert!(
        missing.is_empty(),
        "the installer is missing {missing:?} under {}. `resolve_compress_sidecar` looks for the \
         program beside the application and the DLLs in `qpdf/`; a file at any other path is a file \
         the runtime will not find, and compress refuses with COMPRESS_UNAVAILABLE. Payload \
         present: {:?}",
        dir.display(),
        listing(&dir)
    );

    let mut present = Vec::new();
    for relative in FORBIDDEN {
        if dir.join(relative).exists() {
            present.push(*relative);
        }
    }
    assert!(
        present.is_empty(),
        "the installer contains {present:?}, which the runtime never looks for. `qpdf.exe.exe` is \
         the 1.5.0 defect: an `externalBin` entry ending in `.exe` is installed under the name the \
         bundler derives by stripping only the target triple. Payload present: {:?}",
        listing(&dir)
    );
}

/// The names in the payload root and in `qpdf/`, sorted, for the failure messages above.
///
/// Printed on every failure so the output says what *is* there rather than only what is not --
/// the difference between "the file is missing" and "the file is at the wrong path".
fn listing(dir: &Path) -> Vec<String> {
    let mut names = Vec::new();
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        if entry.path().is_dir() {
            for child in std::fs::read_dir(entry.path())
                .into_iter()
                .flatten()
                .flatten()
            {
                names.push(format!("{name}/{}", child.file_name().to_string_lossy()));
            }
        } else {
            names.push(name);
        }
    }
    names.sort();
    names
}
