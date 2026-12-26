//! P3.12.3 — barcode fields.
//!
//! A barcode field is a real AcroForm widget whose `/AP /N` is a Form XObject drawing the
//! barcode modules, written through the same edited-copy discipline as P3.12.2. The two
//! symbologies are QR and PDF417; encoding only, no decoding in this phase (design D4/D10).

use std::path::Path;

use document_reader_lib::editor::barcode::{encode, Symbology};
use document_reader_lib::editor::forms::{
    create_field_to, fill_to, open_bytes, FillValue, NewField,
};
use lopdf::content::Content;
use lopdf::{dictionary, Document, Object, Stream};

fn one_page_pdf() -> Vec<u8> {
    let mut document = Document::with_version("1.7");
    let pages_id = document.new_object_id();
    let content_id = document.add_object(Stream::new(
        dictionary! {},
        b"BT /F1 12 Tf 72 720 Td (a page) Tj ET".to_vec(),
    ));
    let page_id = document.add_object(dictionary! {
        "Type" => "Page",
        "Parent" => pages_id,
        "Contents" => content_id,
        "MediaBox" => vec![0.into(), 0.into(), 612.into(), 792.into()],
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
    let mut bytes = Vec::new();
    document.save_to(&mut bytes).expect("fixture writes");
    bytes
}

fn write_source(dir: &Path, name: &str, bytes: &[u8]) -> std::path::PathBuf {
    let path = dir.join(name);
    std::fs::write(&path, bytes).expect("fixture writes");
    path
}

fn barcode_field(name: &str, field_type: &str, data: &str) -> NewField {
    NewField {
        name: name.to_string(),
        field_type: field_type.to_string(),
        page: 0,
        rect: [72.0, 600.0, 272.0, 672.0],
        required: true,
        options: Vec::new(),
        data: data.to_string(),
    }
}

fn create(source: &Path, target: &Path, field: &NewField) {
    create_field_to(source, target, field, |path| path.exists()).expect("field creation succeeds");
}

fn resolved<'a>(document: &'a Document, object: &'a Object) -> &'a Object {
    match object {
        Object::Reference(id) => document.get_object(*id).expect("reference resolves"),
        other => other,
    }
}

/// The widget dictionary for the field named `name`, reached through `/AcroForm /Fields`.
fn field_dictionary_id(document: &Document, name: &str) -> lopdf::ObjectId {
    let catalog = document.catalog().expect("catalog");
    let form = resolved(document, catalog.get(b"AcroForm").expect("AcroForm"));
    let fields = form
        .as_dict()
        .expect("/AcroForm is a dictionary")
        .get(b"Fields")
        .expect("/Fields");
    let fields = resolved(document, fields)
        .as_array()
        .expect("/Fields array");
    for entry in fields {
        let id = entry.as_reference().expect("field reference");
        let dictionary = document
            .get_object(id)
            .expect("field object")
            .as_dict()
            .expect("field dictionary");
        if dictionary
            .get(b"T")
            .ok()
            .and_then(|title| title.as_str().ok())
            == Some(name.as_bytes())
        {
            return id;
        }
    }
    panic!("no field named {name}");
}

struct Appearance {
    width: f32,
    height: f32,
    /// Every rectangle drawn by a fill operation after the white background.
    dark_rects: Vec<[f32; 4]>,
}

/// Reads `/AP /N` for a field and checks it is a Form XObject with a decoded content stream.
fn appearance_of(document: &Document, name: &str) -> Appearance {
    let id = field_dictionary_id(document, name);
    let field = document
        .get_object(id)
        .expect("field object")
        .as_dict()
        .expect("field dictionary");
    let ap = resolved(document, field.get(b"AP").expect("/AP"));
    let normal = resolved(
        document,
        ap.as_dict()
            .expect("/AP is a dictionary")
            .get(b"N")
            .expect("/AP /N"),
    );
    let Object::Stream(stream) = normal else {
        panic!("/AP /N must be a stream for a single-appearance field");
    };
    assert_eq!(
        stream
            .dict
            .get(b"Subtype")
            .ok()
            .and_then(|object| object.as_name().ok())
            .expect("/Subtype"),
        b"Form",
        "the barcode appearance must be a Form XObject"
    );
    let bbox = stream
        .dict
        .get(b"BBox")
        .ok()
        .and_then(|object| object.as_array().ok())
        .expect("/BBox");
    let bbox: Vec<f32> = bbox
        .iter()
        .map(|value| value.as_float().expect("BBox number"))
        .collect();
    assert_eq!(bbox[0], 0.0);
    assert_eq!(bbox[1], 0.0);
    let width = bbox[2];
    let height = bbox[3];

    let content = Content::decode(&stream.content).expect("appearance content decodes");
    let mut dark_rects = Vec::new();
    let mut rectangles: Vec<[f32; 4]> = Vec::new();
    let mut fills = 0;
    for operation in &content.operations {
        match operation.operator.as_str() {
            "re" => {
                let values: Vec<f32> = operation
                    .operands
                    .iter()
                    .map(|value| value.as_float().expect("rect number"))
                    .collect();
                assert_eq!(values.len(), 4);
                rectangles.push([values[0], values[1], values[2], values[3]]);
            }
            "f" => {
                // The first fill is the white background over the whole box; every later fill
                // draws dark barcode modules.
                fills += 1;
                if fills > 1 {
                    dark_rects.append(&mut rectangles);
                } else {
                    rectangles.clear();
                }
            }
            _ => {}
        }
    }
    Appearance {
        width,
        height,
        dark_rects,
    }
}

fn assert_modules_sit_inside_with_a_quiet_zone(appearance: &Appearance) {
    assert!(
        appearance.dark_rects.len() >= 20,
        "the appearance must draw barcode modules, found {} dark rectangles",
        appearance.dark_rects.len()
    );
    let mut min_x = f32::INFINITY;
    let mut min_y = f32::INFINITY;
    let mut max_x = f32::NEG_INFINITY;
    let mut max_y = f32::NEG_INFINITY;
    for rect in &appearance.dark_rects {
        assert!(rect[2] > 0.0 && rect[3] > 0.0, "module rect has no area");
        min_x = min_x.min(rect[0]);
        min_y = min_y.min(rect[1]);
        max_x = max_x.max(rect[0] + rect[2]);
        max_y = max_y.max(rect[1] + rect[3]);
    }
    assert!(
        min_x > 0.0 && min_y > 0.0 && max_x < appearance.width && max_y < appearance.height,
        "the modules must leave a quiet zone inside the appearance box: \
         x {min_x}..{max_x} of {}, y {min_y}..{max_y} of {}",
        appearance.width,
        appearance.height
    );
}

#[test]
fn the_qr_encoder_matches_a_reference_matrix_validated_independently() {
    // The 21x21 version-1 QR for "HELLO" at EC medium (boosted), decoded to the same text by
    // zxing-cpp during development. A regression here means the module grid changed.
    let expected = [
        "#######..#..#.#######",
        "#.....#...#...#.....#",
        "#.###.#.....#.#.###.#",
        "#.###.#..##.#.#.###.#",
        "#.###.#.##.##.#.###.#",
        "#.....#..###..#.....#",
        "#######.#.#.#.#######",
        "........##..#........",
        "..##..###.#####.#....",
        ".##.##..##.###.#.####",
        "..###.#...###..##.#..",
        "###.##...#..#.#...##.",
        "#..########.##..#.#..",
        "........###....#..##.",
        "#######.#...#...#..##",
        "#.....#..#.###...#..#",
        "#.###.#..#..###..#..#",
        "#.###.#.#...###.#..#.",
        "#.###.#.#.#.##..#.#..",
        "#.....#..##..#..##...",
        "#######......#.#...#.",
    ];
    let matrix = encode(Symbology::Qr, "HELLO").expect("QR encodes");
    assert_eq!(matrix.width, 21);
    assert_eq!(matrix.height, 21);
    for (row, line) in expected.iter().enumerate() {
        let actual: String = (0..21)
            .map(|col| {
                if matrix.modules[row * 21 + col] {
                    '#'
                } else {
                    '.'
                }
            })
            .collect();
        assert_eq!(&actual, line, "QR row {row} changed");
    }
}

#[test]
fn the_pdf417_encoder_produces_a_symbol_with_start_stop_patterns_and_three_module_rows() {
    let matrix = encode(Symbology::Pdf417, "PDF417").expect("PDF417 encodes");
    assert_eq!((matrix.width, matrix.height), (120, 15));
    let row = |index: usize, from: usize, len: usize| -> String {
        (from..from + len)
            .map(|col| {
                if matrix.modules[index * matrix.width + col] {
                    '1'
                } else {
                    '0'
                }
            })
            .collect()
    };
    assert_eq!(row(0, 0, 17), "11111111010101000", "start pattern");
    assert_eq!(row(0, 120 - 18, 18), "111111101000101001", "stop pattern");
    assert_eq!(
        row(2, 0, 17),
        "11111111010101000",
        "start pattern repeats per row"
    );
}

#[test]
fn a_qr_barcode_field_is_written_as_a_real_widget_with_an_ap_appearance_and_listed() {
    let dir = tempfile::tempdir().expect("temp dir");
    let source_bytes = one_page_pdf();
    let source = write_source(dir.path(), "source.pdf", &source_bytes);
    let target = dir.path().join("qr.pdf");
    let data = "https://example.test/form";

    create(&source, &target, &barcode_field("url", "barcode-qr", data));

    assert_eq!(
        std::fs::read(&source).expect("source readable"),
        source_bytes
    );
    let saved = std::fs::read(&target).expect("copy readable");
    assert!(
        saved.starts_with(&source_bytes),
        "the source bytes stay verbatim as the first revision"
    );

    let form = open_bytes(saved.clone()).expect("the saved copy lists its fields");
    let field = form
        .field("url")
        .expect("the barcode field is listed")
        .clone();
    assert_eq!(field.field_type, "Btn");
    assert_ne!(field.flags & 65_536, 0, "a barcode is a push button");
    assert_eq!(field.barcode.as_deref(), Some("qr"));
    assert_eq!(field.value.as_deref(), Some(data));
    assert!(field.read_only, "a barcode field cannot be filled");
    assert!(!field.is_fillable());
    assert_ne!(field.flags & 2, 0, "required maps to /Ff bit 2");
    assert_eq!(field.rects, vec![[72.0, 600.0, 272.0, 672.0]]);
    assert_eq!(field.rect_pages, vec![Some(0)]);

    let document = Document::load_mem(&saved).expect("copy opens");
    let appearance = appearance_of(&document, "url");
    assert_eq!(appearance.width, 200.0);
    assert_eq!(appearance.height, 72.0);
    assert_modules_sit_inside_with_a_quiet_zone(&appearance);
    // A QR module grid is square, so the drawn area (minus the quiet zone) must be square too.
    let (mut min_x, mut min_y, mut max_x, mut max_y) = (
        f32::INFINITY,
        f32::INFINITY,
        f32::NEG_INFINITY,
        f32::NEG_INFINITY,
    );
    for rect in &appearance.dark_rects {
        min_x = min_x.min(rect[0]);
        min_y = min_y.min(rect[1]);
        max_x = max_x.max(rect[0] + rect[2]);
        max_y = max_y.max(rect[1] + rect[3]);
    }
    assert!(
        ((max_x - min_x) - (max_y - min_y)).abs() < 2.0,
        "a QR symbol must be drawn square: {}x{}",
        max_x - min_x,
        max_y - min_y
    );
}

#[test]
fn a_pdf417_barcode_field_is_written_as_a_real_widget_with_an_ap_appearance_and_listed() {
    let dir = tempfile::tempdir().expect("temp dir");
    let source = write_source(dir.path(), "source.pdf", &one_page_pdf());
    let target = dir.path().join("pdf417.pdf");
    let data = "DOCUPRO-2026-001";

    create(
        &source,
        &target,
        &barcode_field("shipment", "barcode-pdf417", data),
    );

    let saved = std::fs::read(&target).expect("copy readable");
    let form = open_bytes(saved.clone()).expect("the saved copy lists its fields");
    let field = form
        .field("shipment")
        .expect("the barcode field is listed")
        .clone();
    assert_eq!(field.field_type, "Btn");
    assert_ne!(field.flags & 65_536, 0, "a barcode is a push button");
    assert_eq!(field.barcode.as_deref(), Some("pdf417"));
    assert_eq!(field.value.as_deref(), Some(data));
    assert!(field.read_only);
    assert!(!field.is_fillable());
    assert_ne!(field.flags & 2, 0);

    let document = Document::load_mem(&saved).expect("copy opens");
    let appearance = appearance_of(&document, "shipment");
    assert_eq!(appearance.width, 200.0);
    assert_eq!(appearance.height, 72.0);
    assert_modules_sit_inside_with_a_quiet_zone(&appearance);
}

#[test]
fn a_barcode_field_needs_data_that_fits_and_is_refused_before_any_copy() {
    let dir = tempfile::tempdir().expect("temp dir");
    let source = write_source(dir.path(), "source.pdf", &one_page_pdf());
    let long = "x".repeat(5000);

    let cases: Vec<(NewField, &str, &str)> = vec![
        (
            barcode_field("qr", "barcode-qr", ""),
            "QR without data",
            "needs data",
        ),
        (
            barcode_field("qr", "barcode-qr", "   "),
            "QR with blank data",
            "needs data",
        ),
        (
            barcode_field("pdf", "barcode-pdf417", ""),
            "PDF417 without data",
            "needs data",
        ),
        (
            barcode_field("qr", "barcode-qr", &long),
            "QR data beyond capacity",
            "too long",
        ),
        (
            barcode_field("pdf", "barcode-pdf417", &long),
            "PDF417 data beyond capacity",
            "too long",
        ),
    ];

    for (index, (field, reason, expected)) in cases.into_iter().enumerate() {
        let target = dir.path().join(format!("refused-{index}.pdf"));
        let error = create_field_to(&source, &target, &field, |path| path.exists())
            .expect_err(&format!("must refuse: {reason}"));
        assert!(!target.exists(), "{reason}: no copy may be written");
        assert!(
            error.to_string().contains(expected),
            "{reason}: the refusal must say {expected:?}, got {:?}",
            error.to_string()
        );
    }
}

#[test]
fn a_barcode_field_is_not_fillable_and_the_write_is_refused() {
    let dir = tempfile::tempdir().expect("temp dir");
    let source = write_source(dir.path(), "source.pdf", &one_page_pdf());
    let barcode = dir.path().join("barcode.pdf");
    create(
        &source,
        &barcode,
        &barcode_field("url", "barcode-qr", "https://example.test/form"),
    );

    let filled = dir.path().join("filled.pdf");
    fill_to(
        &barcode,
        &filled,
        &[FillValue {
            name: "url".to_string(),
            value: "other".to_string(),
        }],
        |path| path.exists(),
    )
    .expect_err("a barcode field is read-only and must refuse a fill");
    assert!(!filled.exists(), "no copy may be written on a refused fill");
}

#[test]
fn creating_a_barcode_preserves_an_existing_forms_fields_and_source_bytes() {
    let dir = tempfile::tempdir().expect("temp dir");
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/form-radio-group.pdf");
    let source_bytes = std::fs::read(&fixture).expect("fixture readable");
    let source = dir.path().join("source.pdf");
    std::fs::write(&source, &source_bytes).unwrap();
    let target = dir.path().join("created.pdf");

    create(
        &source,
        &target,
        &barcode_field("ticket", "barcode-pdf417", "TICKET-42"),
    );

    let saved = std::fs::read(&target).unwrap();
    assert!(
        saved.starts_with(&source_bytes),
        "the source bytes stay verbatim as the first revision"
    );
    let fields = open_bytes(saved).unwrap();
    assert!(
        fields.field("color").is_some(),
        "the document's existing radio group survives"
    );
    let added = fields.field("ticket").expect("barcode field listed");
    assert_eq!(added.barcode.as_deref(), Some("pdf417"));
    assert_eq!(added.value.as_deref(), Some("TICKET-42"));
}
