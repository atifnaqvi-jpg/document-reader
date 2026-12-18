//! P3.8.3: the pixel↔PDF transform measured against real PDFium ink, and the invisible layer
//! written with text rendering mode 3.
//!
//! The four `/Rotate` rows are the table in `docs/P3.8.2-coordinate-mapping-DESIGN.md` §2. These
//! tests rasterise a 200×300 page with a PDF rect at 120..130 × 140..170 through the app's own
//! renderer and compare the measured ink to the map, so the table is pinned to the pixels the
//! viewer actually shows, not restated.

use lopdf::content::{Content, Operation};
use lopdf::{dictionary, Document, Object, Stream};

use document_reader_lib::editor::geometry::PdfRect;
use document_reader_lib::editor::ocrgeom;
use document_reader_lib::provider::PdfProvider;

const BOX: PdfRect = PdfRect {
    x0: 0.0,
    y0: 0.0,
    x1: 200.0,
    y1: 300.0,
};

fn page_bytes(rotation: i64, operations: Vec<Operation>) -> Vec<u8> {
    let mut document = Document::with_version("1.7");
    let pages_id = document.new_object_id();
    let content = Content { operations }.encode().unwrap();
    let content_id = document.add_object(Stream::new(dictionary! {}, content));
    let mut page = dictionary! {
        "Type" => "Page",
        "MediaBox" => vec![0.into(), 0.into(), 200.into(), 300.into()],
        "Contents" => content_id,
        "Resources" => dictionary! {},
    };
    if rotation != 0 {
        page.set("Rotate", Object::Integer(rotation));
    }
    let page_id = document.add_object(page);
    document.objects.insert(
        pages_id,
        Object::Dictionary(dictionary! {
            "Type" => "Pages",
            "Kids" => vec![Object::Reference(page_id)],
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

/// The measured ink rectangle as a half-open pixel rect, from a rendered PNG.
fn ink_rect(png: &[u8]) -> (u32, u32, u32, u32) {
    let image = image::load_from_memory(png)
        .expect("render is an image")
        .to_luma8();
    let (mut x0, mut y0, mut x1, mut y1) = (u32::MAX, u32::MAX, 0u32, 0u32);
    for (x, y, pixel) in image.enumerate_pixels() {
        if pixel.0[0] < 128 {
            x0 = x0.min(x);
            y0 = y0.min(y);
            x1 = x1.max(x + 1);
            y1 = y1.max(y + 1);
        }
    }
    assert!(x1 > x0 && y1 > y0, "the fixture must draw visible ink");
    (x0, y0, x1, y1)
}

fn temp_dir(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("docreader-p38-{}-{name}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
#[ignore = "requires a real PDFium library; `cargo test -- --include-ignored` after fetching it"]
fn the_four_rotate_rows_reproduce_the_measured_ink() {
    let dir = temp_dir("ink");
    let rect = PdfRect {
        x0: 120.0,
        y0: 140.0,
        x1: 130.0,
        y1: 170.0,
    };
    // Drawn as the PDF rect 120..130 × 140..170.
    let operations = vec![
        Operation::new("q", vec![]),
        Operation::new("rg", vec![0.into(), 0.into(), 0.into()]),
        Operation::new("re", vec![120.into(), 140.into(), 10.into(), 30.into()]),
        Operation::new("f", vec![]),
        Operation::new("Q", vec![]),
    ];

    for rotation in [0, 90, 180, 270] {
        for scale in [1.0_f32, 2.0] {
            let path = dir.join(format!("rect-{rotation}-{scale}.pdf"));
            std::fs::write(&path, page_bytes(rotation, operations.clone())).unwrap();
            let raster = PdfProvider::render_page_at(&path, 0, scale).expect("renders");
            let (x0, y0, x1, y1) = ink_rect(&raster.bytes);

            let mapped =
                ocrgeom::pdf_rect_to_pixel(BOX, rotation, (raster.width, raster.height), rect);
            let expected = (
                mapped.x0.round() as u32,
                mapped.y0.round() as u32,
                mapped.x1.round() as u32,
                mapped.y1.round() as u32,
            );
            assert_eq!(
                (x0, y0, x1, y1),
                expected,
                "rot {rotation} at scale {scale}: measured ink must match the mapping table"
            );

            // The inverse, fed the measured ink corners, recovers the drawn rect within the
            // stated ±0.5 px = ±0.5/scale pt bound.
            let bound = 0.5 / scale + 1e-3;
            let top_left = ocrgeom::pixel_to_pdf(BOX, rotation, scale, (x0 as f32, y0 as f32));
            let bottom_right = ocrgeom::pixel_to_pdf(BOX, rotation, scale, (x1 as f32, y1 as f32));
            let recovered = PdfRect {
                x0: top_left.x.min(bottom_right.x),
                y0: top_left.y.min(bottom_right.y),
                x1: top_left.x.max(bottom_right.x),
                y1: top_left.y.max(bottom_right.y),
            };
            assert!(
                (recovered.x0 - rect.x0).abs() <= bound,
                "rot {rotation} scale {scale} x0: {recovered:?}"
            );
            assert!(
                (recovered.y0 - rect.y0).abs() <= bound,
                "rot {rotation} scale {scale} y0: {recovered:?}"
            );
            assert!(
                (recovered.x1 - rect.x1).abs() <= bound,
                "rot {rotation} scale {scale} x1: {recovered:?}"
            );
            assert!(
                (recovered.y1 - rect.y1).abs() <= bound,
                "rot {rotation} scale {scale} y1: {recovered:?}"
            );
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
#[ignore = "requires a real PDFium library; `cargo test -- --include-ignored` after fetching it"]
fn an_invisible_layer_extracts_through_pdfium_and_paints_nothing() {
    use document_reader_lib::editor::ocralayer::write_invisible_layer;
    use document_reader_lib::ocr::RecognizedWord;

    let dir = temp_dir("layer");
    for rotation in [0, 90, 180, 270] {
        let bytes = page_bytes(rotation, Vec::new());
        let mut document = Document::load_mem(&bytes).unwrap();
        let page_id = *document.get_pages().get(&1).unwrap();
        let word = RecognizedWord {
            text: "HELLO".to_string(),
            left: 220,
            top: 120,
            width: 100,
            height: 40,
            confidence: 90.0,
        };
        let report = write_invisible_layer(&mut document, page_id, &[word], 2.0)
            .expect("the invisible layer writes");
        assert_eq!(report.written, 1, "rot {rotation}: one word written");
        let mut out = Vec::new();
        document.save_to(&mut out).unwrap();

        let path = dir.join(format!("layer-{rotation}.pdf"));
        std::fs::write(&path, out).unwrap();

        let raster = PdfProvider::render_page_at(&path, 0, 1.0).expect("renders");
        let image = image::load_from_memory(&raster.bytes)
            .expect("render is an image")
            .to_luma8();
        assert!(
            image.pixels().all(|pixel| pixel.0[0] > 250),
            "rot {rotation}: mode 3 text must paint nothing"
        );

        let extracted = PdfProvider::extract_page_text(&path, 0).expect("text extraction");
        assert!(
            extracted.contains("HELLO"),
            "rot {rotation}: the invisible layer must be extractable, got {extracted:?}"
        );
    }
    let _ = std::fs::remove_dir_all(&dir);
}

fn src_tauri() -> std::path::PathBuf {
    std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn runnable_engine() -> Option<document_reader_lib::ocr::OcrEngine> {
    use document_reader_lib::ocr::{OcrEngine, OcrExtractor, Sidecar};

    let payload = src_tauri().join("resources/ocr");
    let executable = std::env::var("OCR_EXE")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|_| payload.join("tesseract.exe"));
    let tessdata = std::env::var("OCR_TESSDATA")
        .map(std::path::PathBuf::from)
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
        if std::env::var("OCR_REQUIRE_ENGINE").is_ok_and(|value| value == "1") {
            panic!(
                "OCR_REQUIRE_ENGINE=1 but the recognition payload is not usable at {}",
                payload.display()
            );
        }
        eprintln!("OCR_UNAVAILABLE: not verified without the recognition payload");
        return None;
    }
    let windows_binary_on_unix = !cfg!(windows)
        && executable
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("exe"));
    if windows_binary_on_unix {
        if std::env::var("OCR_REQUIRE_ENGINE").is_ok_and(|value| value == "1") {
            panic!("OCR_REQUIRE_ENGINE=1 but the engine is a Windows executable on another OS");
        }
        eprintln!("OCR_UNAVAILABLE: set OCR_EXE to a native engine to run this row");
        return None;
    }
    Some(engine)
}

/// P3.8.4: recognition writes the same words into FTS and into a searchable copy's invisible layer.
///
/// The original stays byte-identical (D-2); the copy extracts through PDFium and paints nothing
/// new; the layer pointer recorded for the document resolves to that copy at the current hash.
#[test]
#[ignore = "requires a real PDFium library and the recognition payload; `cargo test -- --include-ignored`"]
fn a_scanned_page_is_written_into_a_searchable_copy_and_indexed_from_the_same_words() {
    use document_reader_lib::db::{search, Db};
    use document_reader_lib::index::app::index_document_with_ocr_and_layer;
    use document_reader_lib::index::{stored_layer_path, IndexService};
    use document_reader_lib::render::RenderService;

    let Some(engine) = runnable_engine() else {
        return;
    };
    let dir = temp_dir("searchable");
    let source = dir.join("ocr-scan-english.pdf");
    std::fs::copy(
        src_tauri().join("tests/fixtures/ocr-scan-english.pdf"),
        &source,
    )
    .expect("copy fixture into temp dir");
    let original_bytes = std::fs::read(&source).unwrap();

    let db = Db::open_in_memory().expect("in-memory database");
    let render = std::sync::Arc::new(RenderService::new());
    let service = IndexService::new();
    let entry = db
        .with(|connection| document_reader_lib::library::open_and_import(connection, &source, 1))
        .expect("import the copied scan");
    let doc_id = entry.meta.id.clone();

    let target =
        document_reader_lib::commands::next_derived_path(&source, "searchable").expect("target");
    let summary = index_document_with_ocr_and_layer(
        None,
        &db,
        &render,
        Some(&engine),
        &service,
        &doc_id,
        Some(&target),
    )
    .expect("index and write the layer");

    assert_eq!(
        summary.pages_recognized, 1,
        "the image-only fixture must be recognised: {summary:?}"
    );
    assert_eq!(
        std::fs::read(&source).unwrap(),
        original_bytes,
        "D-2: recognition must never write the original"
    );
    assert!(target.is_file(), "the searchable copy must exist");

    let hash = db
        .with(|connection| document_reader_lib::db::documents::content_hash(connection, &doc_id))
        .unwrap();
    let layer = stored_layer_path(&db, &doc_id, hash.as_deref())
        .expect("layer pointer")
        .expect("a layer pointer must be recorded for the indexed document");
    assert_eq!(
        std::path::Path::new(&layer),
        target.as_path(),
        "the recorded layer must point at the copy that was written"
    );

    let hits = db
        .with(|connection| search::query(connection, "Mehrarbeit", 10))
        .expect("search the index");
    assert!(!hits.is_empty(), "the recognised word must stay searchable");

    let extracted =
        PdfProvider::extract_page_text(&target, 0).expect("extract the copy's text layer");
    assert!(
        extracted.contains("Mehrarbeit"),
        "the searchable copy must carry the recognised words in its own text layer: {extracted:?}"
    );

    let before = PdfProvider::render_page_at(&source, 0, 1.0).expect("render original");
    let after = PdfProvider::render_page_at(&target, 0, 1.0).expect("render copy");
    let before = image::load_from_memory(&before.bytes).unwrap().to_luma8();
    let after = image::load_from_memory(&after.bytes).unwrap().to_luma8();
    assert_eq!(before.dimensions(), after.dimensions());
    assert_eq!(
        before.as_raw(),
        after.as_raw(),
        "the invisible layer must not change a single rendered pixel"
    );

    let _ = std::fs::remove_dir_all(&dir);
}
