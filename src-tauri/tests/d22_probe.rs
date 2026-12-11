//! D22 PROBE — diagnostic only. Not a gate, not a product test.
//!
//! Produces the record that D22 asks for: for one scanned page, everything the recognition
//! pipeline resolved and everything the child did, so the branch actually taken is a measurement
//! rather than an inference. It asserts only that the probe runs; it does not assert a diagnosis.
//!
//! Run:  D22_PDF=path/to.pdf D22_OUT=/tmp/d22.json cargo test --test d22_probe -- --include-ignored --nocapture

use std::path::{Path, PathBuf};

use document_reader_lib::ocr::{OcrEngine, OcrExtractor, Sidecar};

fn src_tauri() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

/// The engine this host can run, or a stated skip. Mirrors the shipped resolution order.
fn engine() -> Option<OcrEngine> {
    let payload = src_tauri().join("resources/ocr");
    let executable = std::env::var("OCR_EXE")
        .map(PathBuf::from)
        .unwrap_or_else(|_| payload.join("tesseract.exe"));
    let tessdata = std::env::var("OCR_TESSDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|_| payload.join("tessdata"));
    let engine = OcrEngine::new(
        Sidecar::resolve(Some(executable), Some(payload), Some(tessdata)).map(OcrExtractor::new),
    );
    if !engine.is_available() {
        eprintln!("D22_UNAVAILABLE: no runnable engine; set OCR_EXE and OCR_TESSDATA");
        return None;
    }
    Some(engine)
}

fn probe_document(label: &str, pdf: &Path) -> Option<serde_json::Value> {
    let engine = engine()?;
    let extractor = engine.extractor().expect("engine resolved above");

    // The text-layer check the product performs first, through the same provider.
    let layer = document_reader_lib::provider::PdfProvider::extract_page_text(pdf, 0)
        .unwrap_or_else(|error| format!("<extract failed: {error}>"));
    let trimmed = layer.trim();

    let raster = document_reader_lib::provider::PdfProvider::render_page_at(
        pdf,
        0,
        document_reader_lib::index::app::OCR_RENDER_SCALE,
    )
    .expect("render page 0");

    let probe = extractor.probe_page(&raster.bytes);

    // Diagnostic: keep the raw TSV so the words can be inspected against the shipped parser.
    if let Ok(dir) = std::env::var("D22_DUMP_TSV") {
        let mut command = std::process::Command::new("/usr/bin/tesseract");
        command
            .args(probe.argv.iter())
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::null());
        if let Ok(mut child) = command.spawn() {
            use std::io::Write;
            let bytes = raster.bytes.clone();
            let mut stdin = child.stdin.take().expect("piped stdin");
            let writer = std::thread::spawn(move || {
                let _ = stdin.write_all(&bytes);
            });
            let out = child.wait_with_output().expect("collect");
            let _ = writer.join();
            let name = label.replace(' ', "_");
            std::fs::write(format!("{dir}/{name}.tsv"), &out.stdout).expect("write tsv");
        }
    }

    let mut record = serde_json::to_value(&probe).expect("probe serialises");
    let object = record.as_object_mut().expect("probe is an object");
    object.insert("label".into(), label.into());
    object.insert("pdf".into(), pdf.display().to_string().into());
    object.insert("text_layer_chars".into(), layer.chars().count().into());
    object.insert("text_layer_trimmed_empty".into(), trimmed.is_empty().into());
    object.insert(
        "branch".into(),
        if trimmed.is_empty() {
            "OCR (text layer empty)"
        } else {
            "TEXT_LAYER (OCR never called)"
        }
        .into(),
    );
    object.insert("raster_bytes".into(), raster.bytes.len().into());
    Some(record)
}

#[test]
fn d22_probe_reports_the_branch_and_the_child() {
    // `std::env::temp_dir()` rather than a literal `/tmp`: the probe runs on Windows too, where
    // `/tmp` is not a path any shell resolves and a write to it fails with `NotFound`. Measured
    // 2026-12-11 on the runner, after both fixtures had been recognised successfully.
    let out = std::env::var("D22_OUT").unwrap_or_else(|_| {
        std::env::temp_dir()
            .join("d22-probe.json")
            .to_string_lossy()
            .into_owned()
    });

    // The document under diagnosis when it is supplied, plus the two fixtures that must behave
    // differently. A probe that only ever sees one input cannot show which part is unusual.
    let mut targets: Vec<(String, PathBuf)> = Vec::new();
    if let Ok(supplied) = std::env::var("D22_PDF") {
        targets.push(("user document".to_string(), PathBuf::from(supplied)));
    } else {
        eprintln!("D22: D22_PDF not set — probing the fixtures only");
    }
    targets.push((
        "control: image-only scan".to_string(),
        src_tauri().join("tests/fixtures/ocr-scan-passport.pdf"),
    ));
    targets.push((
        "control: layered scan".to_string(),
        src_tauri().join("tests/fixtures/ocr-scan-passport-layered.pdf"),
    ));

    let mut records = Vec::new();
    for (label, path) in &targets {
        if !path.is_file() {
            eprintln!("D22_SKIPPED {}: {} is not present", label, path.display());
            continue;
        }
        match probe_document(label, path) {
            Some(record) => {
                println!(
                    "D22 {} | branch={} | layer_chars={}",
                    label, record["branch"], record["text_layer_chars"]
                );
                println!("D22   {}", serde_json::to_string(&record).unwrap());
                records.push(record);
            }
            None => return,
        }
    }

    // Written where the user can be asked to send it back. Never silent: if nothing was probed,
    // the file says so.
    //
    // A failed write is reported, not fatal. The measurements are already on stdout above, and
    // losing them because a directory is absent turns a working probe into a red CI job: measured
    // 2026-12-11 on the Windows runner, where the default `D22_OUT` points at a `/tmp` that this
    // shell has no path for, and a probe that had just recognised both fixtures died with
    // `Os { code: 3, kind: NotFound }` at this line.
    let report = serde_json::json!({
        "probe": "D22",
        "engine_os": std::env::consts::OS,
        "records": records,
    });
    match std::fs::write(&out, serde_json::to_string_pretty(&report).unwrap()) {
        Ok(()) => println!("D22 report written to {out}"),
        Err(error) => println!("D22 report not written to {out}: {error} (the records are above)"),
    }
}
