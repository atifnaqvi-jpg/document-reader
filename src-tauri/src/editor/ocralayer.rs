//! The invisible text layer for recognised words (P3.8.3).
//!
//! Recognised words are written as PDF page content in text rendering mode 3 (invisible):
//! selectable and copyable in any conformant viewer, and invisible on the page. See
//! `docs/P3.8.3-invisible-text-layer-DESIGN.md`.

use lopdf::content::{Content, Operation};
use lopdf::{dictionary, Document, Object, ObjectId, Stream};

use crate::editor::{afm, ocrgeom, pages, reflow, textlocate};
use crate::model::AppError;
use crate::ocr::{RecognizedWord, MIN_CONFIDENCE};

/// The resource name the layer's Helvetica is installed under (never `F1`).
pub const OCR_LAYER_FONT: &[u8] = b"OcrTxtF";

/// Text rendering mode 3: neither fill nor stroke (ISO 32000-1 §9.3.6).
const INVISIBLE_RENDER_MODE: i64 = 3;

/// What `write_invisible_layer` did with the word list it was given.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct LayerReport {
    pub written: usize,
    pub below_floor: usize,
    pub unencodable: usize,
    pub degenerate: usize,
}

/// Writes an invisible text layer for `words` onto one page.
///
/// `words` are in page-raster pixels at `scale`; the page's content box and rotation are resolved
/// from the document. Nothing is written to disk and no existing content stream is edited.
pub fn write_invisible_layer(
    document: &mut Document,
    page_id: ObjectId,
    words: &[RecognizedWord],
    scale: f32,
) -> Result<LayerReport, AppError> {
    if !(scale.is_finite() && scale > 0.0) {
        return Err(AppError::Other(format!(
            "the OCR layer needs a positive finite render scale, got {scale}"
        )));
    }
    let page_box = reflow::content_box(document, page_id)?;
    let rotation = pages::current_rotation(document, page_id)?;

    let mut report = LayerReport::default();
    let mut operations = Vec::new();
    for word in words {
        if word.confidence < MIN_CONFIDENCE {
            report.below_floor += 1;
            continue;
        }
        if word.width == 0 || word.height == 0 || word.text.trim().is_empty() {
            report.degenerate += 1;
            continue;
        }
        let Some(encoded) = afm::winansi_encode(&word.text) else {
            report.unencodable += 1;
            continue;
        };
        let font_size = word.height as f32 / scale;
        let Some(natural) = afm::text_width("Helvetica", &word.text, font_size) else {
            report.unencodable += 1;
            continue;
        };
        if natural <= 0.0 {
            report.unencodable += 1;
            continue;
        }
        let target_width = word.width as f32 / scale;
        let horizontal_scale = 100.0 * target_width / natural;
        let origin = ocrgeom::pixel_to_pdf(
            page_box,
            rotation,
            scale,
            (word.left as f32, word.top as f32 + word.height as f32),
        );
        let (a, b, c, d) = text_matrix(rotation);
        operations.push(Operation::new(
            "Tf",
            vec![Object::Name(OCR_LAYER_FONT.to_vec()), font_size.into()],
        ));
        operations.push(Operation::new("Tz", vec![horizontal_scale.into()]));
        operations.push(Operation::new(
            "Tm",
            vec![
                a.into(),
                b.into(),
                c.into(),
                d.into(),
                origin.x.into(),
                origin.y.into(),
            ],
        ));
        operations.push(Operation::new("Tj", vec![Object::string_literal(encoded)]));
        report.written += 1;
    }
    if report.written == 0 {
        return Ok(report);
    }

    let mut all = Vec::with_capacity(operations.len() + 4);
    all.push(Operation::new("q", vec![]));
    all.push(Operation::new("BT", vec![]));
    all.push(Operation::new(
        "Tr",
        vec![Object::Integer(INVISIBLE_RENDER_MODE)],
    ));
    all.extend(operations);
    all.push(Operation::new("ET", vec![]));
    all.push(Operation::new("Q", vec![]));
    let encoded = Content { operations: all }
        .encode()
        .map_err(|error| AppError::Other(format!("could not encode the OCR layer: {error}")))?;
    let stream_id = document.add_object(Stream::new(dictionary! {}, encoded));
    append_content_stream(document, page_id, stream_id)?;

    let font_id = document.add_object(dictionary! {
        "Type" => "Font",
        "Subtype" => "Type1",
        "BaseFont" => "Helvetica",
        "Encoding" => "WinAnsiEncoding",
    });
    let resources = textlocate::writable_resources_mut(document, page_id)?;
    let mut fonts = resources
        .get(b"Font")
        .ok()
        .and_then(|object| object.as_dict().ok())
        .cloned()
        .unwrap_or_default();
    fonts.set(OCR_LAYER_FONT, Object::Reference(font_id));
    resources.set(b"Font", Object::Dictionary(fonts));

    Ok(report)
}

/// Writes invisible layers for `pages` (0-based page index + words) into a new copy at `target`.
///
/// `source` is read and never written (D-2); `target` is refused when it names the source.
pub fn write_layered_copy(
    source: &std::path::Path,
    target: &std::path::Path,
    pages: &[(u32, Vec<RecognizedWord>)],
    scale: f32,
) -> Result<LayerReport, AppError> {
    if same_path(source, target) {
        return Err(AppError::Other(
            "the layer copy must not overwrite its source document".to_string(),
        ));
    }
    if pages.is_empty() {
        return Ok(LayerReport::default());
    }

    let bytes = std::fs::read(source).map_err(|error| {
        AppError::Other(format!("could not read {}: {error}", source.display()))
    })?;
    let mut document = Document::load_mem(&bytes)
        .map_err(|error| AppError::Other(format!("could not read PDF: {error}")))?;
    let mut total = LayerReport::default();
    for (page, words) in pages {
        let page_number = page.checked_add(1).ok_or_else(|| {
            AppError::Other(format!("page index {page} is out of range for the layer"))
        })?;
        let page_id = document
            .get_pages()
            .get(&page_number)
            .copied()
            .ok_or_else(|| AppError::Other(format!("page {page_number} was not found")))?;
        let report = write_invisible_layer(&mut document, page_id, words, scale)?;
        total.written += report.written;
        total.below_floor += report.below_floor;
        total.unencodable += report.unencodable;
        total.degenerate += report.degenerate;
    }
    if total.written == 0 {
        return Ok(total);
    }

    document.renumber_objects();
    document.compress();
    let mut output = Vec::new();
    document
        .save_to(&mut output)
        .map_err(|error| AppError::Other(format!("could not serialize the layer copy: {error}")))?;
    crate::editor::save::write_atomically(target, &output)?;
    Ok(total)
}

fn same_path(a: &std::path::Path, b: &std::path::Path) -> bool {
    if a == b {
        return true;
    }
    match (std::fs::canonicalize(a), std::fs::canonicalize(b)) {
        (Ok(left), Ok(right)) => left == right,
        _ => false,
    }
}

/// The text matrix's linear part for a page rotation: the advance axis is the displayed
/// reading direction and the glyph up axis is displayed up.
fn text_matrix(rotation: i64) -> (f32, f32, f32, f32) {
    match ocrgeom::upright_rotation(rotation) {
        90 => (0.0, 1.0, -1.0, 0.0),
        180 => (-1.0, 0.0, 0.0, -1.0),
        270 => (0.0, -1.0, 1.0, 0.0),
        _ => (1.0, 0.0, 0.0, 1.0),
    }
}

/// Appends a new stream to a page's `/Contents`, keeping an existing array intact.
fn append_content_stream(
    document: &mut Document,
    page_id: ObjectId,
    stream_id: ObjectId,
) -> Result<(), AppError> {
    let contents = document
        .get_object(page_id)
        .map_err(|error| AppError::Other(format!("page unreadable: {error}")))?
        .as_dict()
        .map_err(|error| AppError::Other(format!("page is not a dictionary: {error}")))?
        .get(b"Contents")
        .ok()
        .cloned();
    let mut array = match contents {
        Some(Object::Array(items)) => items,
        Some(Object::Reference(id)) => vec![Object::Reference(id)],
        _ => Vec::new(),
    };
    array.push(Object::Reference(stream_id));
    document
        .get_object_mut(page_id)
        .map_err(|error| AppError::Other(format!("page unreadable: {error}")))?
        .as_dict_mut()
        .map_err(|error| AppError::Other(format!("page is not a dictionary: {error}")))?
        .set(b"Contents", Object::Array(array));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use lopdf::content::{Content, Operation};
    use lopdf::{dictionary, Object, Stream};

    use crate::editor::afm;
    use crate::editor::textlocate;

    fn word(text: &str, left: u32, top: u32, width: u32, height: u32) -> RecognizedWord {
        RecognizedWord {
            text: text.to_string(),
            left,
            top,
            width,
            height,
            confidence: 90.0,
        }
    }

    fn document_with_page(
        media_box: [i64; 4],
        rotate_on_page: Option<i64>,
        rotate_inherited: Option<i64>,
    ) -> (Document, ObjectId) {
        let mut document = Document::with_version("1.4");
        let pages_id = document.new_object_id();
        let font_id = document.add_object(dictionary! {
            "Type" => "Font",
            "Subtype" => "Type1",
            "BaseFont" => "Helvetica",
            "Encoding" => "WinAnsiEncoding",
        });
        let resources_id = document.add_object(dictionary! {
            "Font" => dictionary! { "F1" => font_id },
        });
        let stream_id = document.add_object(Stream::new(
            dictionary! {},
            Content {
                operations: vec![Operation::new("q", vec![]), Operation::new("Q", vec![])],
            }
            .encode()
            .unwrap(),
        ));
        let mut page = dictionary! {
            "Type" => "Page",
            "Parent" => pages_id,
            "MediaBox" => media_box.iter().map(|v| Object::Integer(*v)).collect::<Vec<_>>(),
            "Contents" => stream_id,
            "Resources" => resources_id,
        };
        if let Some(rotate) = rotate_on_page {
            page.set("Rotate", rotate);
        }
        let page_id = document.add_object(page);
        let mut pages = dictionary! {
            "Type" => "Pages",
            "Kids" => vec![Object::Reference(page_id)],
            "Count" => 1,
        };
        if let Some(rotate) = rotate_inherited {
            pages.set("Rotate", rotate);
        }
        document.objects.insert(pages_id, Object::Dictionary(pages));
        let catalog_id = document.add_object(dictionary! {
            "Type" => "Catalog",
            "Pages" => pages_id,
        });
        document.trailer.set("Root", catalog_id);
        (document, page_id)
    }

    fn operations(document: &Document, page_id: ObjectId) -> Vec<Operation> {
        textlocate::decoded_content(document, page_id)
            .expect("content decodes")
            .operations
    }

    fn last_op<'a>(ops: &'a [Operation], name: &str) -> &'a Operation {
        ops.iter()
            .rev()
            .find(|op| op.operator == name)
            .unwrap_or_else(|| panic!("no `{name}` operation in {ops:?}"))
    }

    fn number(object: &Object) -> f32 {
        object
            .as_float()
            .or_else(|_| object.as_i64().map(|value| value as f32))
            .unwrap_or_else(|_| panic!("not a number: {object:?}"))
    }

    fn tm(ops: &[Operation]) -> [f32; 6] {
        let op = last_op(ops, "Tm");
        assert_eq!(op.operands.len(), 6);
        std::array::from_fn(|index| number(&op.operands[index]))
    }

    #[test]
    fn a_word_is_written_invisible_at_its_pdf_box() {
        let (mut document, page_id) = document_with_page([0, 0, 200, 300], None, None);
        let original = document.get_page_content(page_id);
        let report = write_invisible_layer(
            &mut document,
            page_id,
            &[word("HELLO", 20, 30, 40, 10)],
            2.0,
        )
        .expect("layer writes");
        assert_eq!(report.written, 1, "one word written");

        let ops = operations(&document, page_id);
        assert_eq!(
            last_op(&ops, "Tr").operands,
            vec![Object::Integer(3)],
            "text must be drawn in rendering mode 3 (invisible)"
        );
        let matrix = tm(&ops);
        assert_eq!(
            (matrix[0], matrix[1], matrix[2], matrix[3]),
            (1.0, 0.0, 0.0, 1.0)
        );
        assert!((matrix[4] - 10.0).abs() < 1e-4, "origin x: {}", matrix[4]);
        assert!((matrix[5] - 280.0).abs() < 1e-4, "origin y: {}", matrix[5]);

        let tf = last_op(&ops, "Tf");
        assert_eq!(tf.operands[0], Object::Name(b"OcrTxtF".to_vec()));
        assert!((number(&tf.operands[1]) - 5.0).abs() < 1e-4);

        let natural = afm::text_width("Helvetica", "HELLO", 5.0).expect("Helvetica has widths");
        let expected_tz = 100.0 * (40.0 / 2.0) / natural;
        let tz = number(&last_op(&ops, "Tz").operands[0]);
        assert!((tz - expected_tz).abs() < 1e-2, "Tz {tz} vs {expected_tz}");

        let tj = last_op(&ops, "Tj");
        let Object::String(bytes, _) = &tj.operands[0] else {
            panic!("Tj operand must be a string");
        };
        assert_eq!(bytes, b"HELLO");

        // Appended, not edited: the original stream is byte-identical and /Contents now has two.
        assert!(document.get_page_content(page_id).starts_with(&original));
        let page = document.get_object(page_id).unwrap().as_dict().unwrap();
        match page.get(b"Contents").unwrap() {
            Object::Array(items) => assert_eq!(items.len(), 2, "appended as a second stream"),
            other => panic!("a page with a new stream must hold an array, got {other:?}"),
        }
    }

    #[test]
    fn the_existing_content_stream_is_not_edited() {
        let (mut document, page_id) = document_with_page([0, 0, 200, 300], None, None);
        let original_id = document
            .get_object(page_id)
            .unwrap()
            .as_dict()
            .unwrap()
            .get(b"Contents")
            .unwrap()
            .as_reference()
            .unwrap();
        let original_bytes = document
            .get_object(original_id)
            .unwrap()
            .as_stream()
            .unwrap()
            .content
            .clone();
        write_invisible_layer(
            &mut document,
            page_id,
            &[word("HELLO", 20, 30, 40, 10)],
            2.0,
        )
        .expect("layer writes");
        let after = document
            .get_object(original_id)
            .unwrap()
            .as_stream()
            .unwrap()
            .content
            .clone();
        assert_eq!(
            original_bytes, after,
            "the page's own stream must be untouched"
        );
    }

    #[test]
    fn a_rotated_page_writes_the_word_along_the_displayed_direction() {
        let cases = [
            (0, [1.0, 0.0, 0.0, 1.0], (10.0, 280.0)),
            (90, [0.0, 1.0, -1.0, 0.0], (20.0, 10.0)),
            (180, [-1.0, 0.0, 0.0, -1.0], (190.0, 20.0)),
            (270, [0.0, -1.0, 1.0, 0.0], (180.0, 290.0)),
        ];
        for (rotation, expected_matrix, expected_origin) in cases {
            let (mut document, page_id) =
                document_with_page([0, 0, 200, 300], Some(rotation), None);
            write_invisible_layer(&mut document, page_id, &[word("AB", 20, 30, 40, 10)], 2.0)
                .expect("layer writes");
            let ops = operations(&document, page_id);
            let matrix = tm(&ops);
            for (index, expected) in expected_matrix.iter().enumerate() {
                assert!(
                    (matrix[index] - expected).abs() < 1e-4,
                    "rot {rotation}: Tm[{index}] = {} expected {expected}",
                    matrix[index]
                );
            }
            assert!(
                (matrix[4] - expected_origin.0).abs() < 1e-3
                    && (matrix[5] - expected_origin.1).abs() < 1e-3,
                "rot {rotation}: origin ({}, {}) expected {expected_origin:?}",
                matrix[4],
                matrix[5]
            );
        }
    }

    #[test]
    fn an_inherited_rotation_is_used_when_writing_the_layer() {
        let (mut document, page_id) = document_with_page([0, 0, 200, 300], None, Some(90));
        write_invisible_layer(&mut document, page_id, &[word("AB", 20, 30, 40, 10)], 2.0)
            .expect("layer writes");
        let ops = operations(&document, page_id);
        let matrix = tm(&ops);
        assert_eq!(
            (matrix[0], matrix[1], matrix[2], matrix[3]),
            (0.0, 1.0, -1.0, 0.0),
            "the inherited /Rotate 90 must orient the text like a page-level one"
        );
        assert!((matrix[4] - 20.0).abs() < 1e-3 && (matrix[5] - 10.0).abs() < 1e-3);
    }

    #[test]
    fn an_unencodable_word_is_not_written_and_is_reported() {
        let (mut document, page_id) = document_with_page([0, 0, 200, 300], None, None);
        let before = document.get_page_content(page_id);
        let report = write_invisible_layer(
            &mut document,
            page_id,
            &[word("A\u{2713}B", 20, 30, 40, 10)],
            2.0,
        )
        .expect("a skipped word is not an error");
        assert_eq!(report.written, 0);
        assert_eq!(report.unencodable, 1);
        assert_eq!(
            document.get_page_content(page_id),
            before,
            "no stream may be appended when no word survives"
        );
    }

    #[test]
    fn a_word_below_the_confidence_floor_is_not_written() {
        let (mut document, page_id) = document_with_page([0, 0, 200, 300], None, None);
        let mut low = word("HI", 20, 30, 40, 10);
        low.confidence = crate::ocr::MIN_CONFIDENCE - 1.0;
        let report = write_invisible_layer(&mut document, page_id, &[low], 2.0).expect("layer");
        assert_eq!(report.written, 0);
        assert_eq!(report.below_floor, 1);
    }

    #[test]
    fn a_degenerate_box_is_not_written() {
        let (mut document, page_id) = document_with_page([0, 0, 200, 300], None, None);
        let report =
            write_invisible_layer(&mut document, page_id, &[word("HI", 20, 30, 0, 10)], 2.0)
                .expect("layer");
        assert_eq!(report.written, 0);
        assert_eq!(report.degenerate, 1);
    }

    #[test]
    fn writing_uses_a_private_copy_of_inherited_resources() {
        let mut document = Document::with_version("1.4");
        let pages_id = document.new_object_id();
        let font_id = document.add_object(dictionary! {
            "Type" => "Font", "Subtype" => "Type1", "BaseFont" => "Helvetica",
        });
        let shared_id = document.add_object(dictionary! {
            "Font" => dictionary! { "F1" => font_id },
        });
        let mut kids = Vec::new();
        for _ in 0..2 {
            let content_id = document.add_object(Stream::new(dictionary! {}, Vec::new()));
            let page_id = document.add_object(dictionary! {
                "Type" => "Page",
                "Parent" => pages_id,
                "MediaBox" => vec![0.into(), 0.into(), 200.into(), 300.into()],
                "Contents" => content_id,
            });
            kids.push(Object::Reference(page_id));
        }
        document.objects.insert(
            pages_id,
            Object::Dictionary(dictionary! {
                "Type" => "Pages",
                "Kids" => kids,
                "Count" => 2,
                "Resources" => shared_id,
            }),
        );
        let catalog_id = document.add_object(dictionary! {
            "Type" => "Catalog", "Pages" => pages_id,
        });
        document.trailer.set("Root", catalog_id);

        let first_page = *document.get_pages().get(&1).expect("page 1");
        write_invisible_layer(
            &mut document,
            first_page,
            &[word("HI", 20, 30, 40, 10)],
            2.0,
        )
        .expect("layer writes");

        let shared = document.get_dictionary(shared_id).unwrap();
        let shared_fonts = shared.get(b"Font").unwrap().as_dict().unwrap();
        assert!(
            !shared_fonts.has(OCR_LAYER_FONT),
            "the shared (inherited) resources object must not gain the layer's font"
        );
        let page = document.get_dictionary(first_page).unwrap();
        let resources = page.get(b"Resources").expect("page gets its own resources");
        let (own_id, own) = document.dereference(resources).unwrap();
        assert_ne!(own_id, Some(shared_id), "the page must own a private copy");
        let own_fonts = own
            .as_dict()
            .unwrap()
            .get(b"Font")
            .unwrap()
            .as_dict()
            .unwrap();
        assert!(
            own_fonts.has(OCR_LAYER_FONT),
            "the private copy holds the font"
        );
    }

    fn saved_document(media_box: [i64; 4]) -> Vec<u8> {
        let (mut document, _) = document_with_page(media_box, None, None);
        let mut bytes = Vec::new();
        document.save_to(&mut bytes).unwrap();
        bytes
    }

    fn temp_dir(name: &str) -> std::path::PathBuf {
        let dir =
            std::env::temp_dir().join(format!("docreader-p384-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn tj_text(ops: &[Operation]) -> Vec<String> {
        ops.iter()
            .filter(|op| op.operator == "Tj")
            .map(|op| match &op.operands[0] {
                Object::String(bytes, _) => String::from_utf8_lossy(bytes).into_owned(),
                other => panic!("Tj operand must be a string: {other:?}"),
            })
            .collect()
    }

    #[test]
    fn a_recognised_layer_is_written_to_a_new_copy_and_the_source_is_untouched() {
        let dir = temp_dir("copy");
        let source = dir.join("scan.pdf");
        let target = dir.join("scan (searchable 1).pdf");
        let source_bytes = saved_document([0, 0, 200, 300]);
        std::fs::write(&source, &source_bytes).unwrap();

        let report = write_layered_copy(
            &source,
            &target,
            &[(0, vec![word("HELLO", 20, 30, 40, 10)])],
            2.0,
        )
        .expect("layer copy writes");
        assert_eq!(report.written, 1);
        assert_eq!(
            std::fs::read(&source).unwrap(),
            source_bytes,
            "the source must be byte-identical"
        );

        let copy = Document::load_mem(&std::fs::read(&target).unwrap()).unwrap();
        let page_id = *copy.get_pages().get(&1).unwrap();
        let ops = operations(&copy, page_id);
        assert_eq!(last_op(&ops, "Tr").operands, vec![Object::Integer(3)]);
        assert_eq!(tj_text(&ops), vec!["HELLO".to_string()]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_layer_copy_refuses_to_overwrite_its_source() {
        let dir = temp_dir("same");
        let source = dir.join("scan.pdf");
        let bytes = saved_document([0, 0, 200, 300]);
        std::fs::write(&source, &bytes).unwrap();

        let error = write_layered_copy(
            &source,
            &source,
            &[(0, vec![word("HELLO", 20, 30, 40, 10)])],
            2.0,
        )
        .expect_err("the source must never be the layer target");
        assert!(
            error.to_string().contains("source"),
            "the refusal must name the source it would overwrite: {error}"
        );
        assert_eq!(std::fs::read(&source).unwrap(), bytes);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_index_text_and_the_layer_are_built_from_the_same_word_list() {
        let words = vec![word("HELLO", 20, 30, 40, 10), word("WORLD", 70, 30, 40, 10)];
        let index_text = crate::ocr::classify(&words)
            .text()
            .expect("confident words produce index text")
            .to_string();
        assert_eq!(index_text, "HELLO WORLD");

        let dir = temp_dir("same-list");
        let source = dir.join("scan.pdf");
        let target = dir.join("copy.pdf");
        std::fs::write(&source, saved_document([0, 0, 200, 300])).unwrap();
        write_layered_copy(&source, &target, &[(0, words)], 2.0).expect("layer copy writes");

        let copy = Document::load_mem(&std::fs::read(&target).unwrap()).unwrap();
        let page_id = *copy.get_pages().get(&1).unwrap();
        let ops = operations(&copy, page_id);
        assert_eq!(
            tj_text(&ops).join(" "),
            index_text,
            "both readers must consume the same recognised word list"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
