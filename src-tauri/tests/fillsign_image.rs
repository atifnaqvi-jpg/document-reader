//! P3.12.1 — image Fill & Sign.
//!
//! The row's acceptance is an image placed on a page that **renders** and **carries the label**,
//! with no cryptographic verdict. The label half is the backend's `signature_label` path, and the
//! render half is an Image XObject in the annotation's `/AP`. Both are asserted against the bytes
//! `apply_annotations` writes, so a save that silently drops the image or the disclosure fails
//! here rather than in a hand test.

use std::io::Cursor;

use base64::Engine as _;
use document_reader_lib::editor::annotate::apply_annotations;
use document_reader_lib::model::{Annotation, AnnotationKind};
use image::{ImageFormat, Rgba, RgbaImage};
use lopdf::{dictionary, Dictionary, Document, Object, Stream};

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

fn png_bytes(width: u32, height: u32, pixel: Rgba<u8>) -> Vec<u8> {
    let image = RgbaImage::from_pixel(width, height, pixel);
    let mut bytes = Vec::new();
    image::DynamicImage::ImageRgba8(image)
        .write_to(&mut Cursor::new(&mut bytes), ImageFormat::Png)
        .expect("the fixture PNG encodes");
    bytes
}

fn jpeg_bytes(width: u32, height: u32) -> Vec<u8> {
    let image = image::RgbImage::from_pixel(width, height, image::Rgb([200, 30, 40]));
    let mut bytes = Vec::new();
    image::DynamicImage::ImageRgb8(image)
        .write_to(&mut Cursor::new(&mut bytes), ImageFormat::Jpeg)
        .expect("the fixture JPEG encodes");
    bytes
}

fn encoded(bytes: &[u8]) -> String {
    base64::engine::general_purpose::STANDARD.encode(bytes)
}

fn image_blob(rect: [f32; 4], mime: &str, data: &str, visual: bool) -> String {
    format!(
        r#"{{"v":1,"visualSignature":{visual},"rect":[{},{},{},{}],"image":{{"mime":"{}","data":"{}"}}}}"#,
        rect[0], rect[1], rect[2], rect[3], mime, data
    )
}

fn image_row(data: String) -> Annotation {
    Annotation {
        id: "img-1".to_string(),
        document_id: "doc-1".to_string(),
        page: 0,
        kind: AnnotationKind::Image,
        data,
        text: None,
        created_at: 0,
        modified_at: 0,
    }
}

fn annotation_ids(document: &Document) -> Vec<lopdf::ObjectId> {
    let page = document
        .get_object(*document.get_pages().get(&1).expect("page 1 exists"))
        .and_then(Object::as_dict)
        .expect("page is a dictionary");
    page.get(b"Annots")
        .expect("page has annotations")
        .as_array()
        .expect("Annots is an array")
        .iter()
        .map(|item| item.as_reference().expect("annotation is a reference"))
        .collect()
}

fn only_annotation(document: &Document) -> &Dictionary {
    let ids = annotation_ids(document);
    assert_eq!(ids.len(), 1, "exactly one annotation expected");
    document
        .get_object(ids[0])
        .and_then(Object::as_dict)
        .expect("annotation is a dictionary")
}

fn stream_of<'a>(document: &'a Document, object: &Object) -> &'a Stream {
    let id = object.as_reference().expect("object is a reference");
    document
        .get_object(id)
        .and_then(Object::as_stream)
        .expect("object is a stream")
}

fn image_xobject_of<'a>(document: &'a Document, annotation: &Dictionary) -> &'a Stream {
    let appearance = annotation
        .get(b"AP")
        .and_then(Object::as_dict)
        .and_then(|ap| ap.get(b"N"))
        .expect("annotation has /AP /N");
    let appearance_stream = stream_of(document, appearance);
    let image_ref = appearance_stream
        .dict
        .get(b"Resources")
        .and_then(Object::as_dict)
        .and_then(|resources| resources.get(b"XObject"))
        .and_then(Object::as_dict)
        .and_then(|xobjects| xobjects.get(b"Im0"))
        .expect("the appearance references the image XObject");
    stream_of(document, image_ref)
}

fn page_content(document: &Document) -> Vec<u8> {
    let page = document
        .get_object(*document.get_pages().get(&1).expect("page 1 exists"))
        .and_then(Object::as_dict)
        .expect("page is a dictionary");
    let mut all = Vec::new();
    let contents = page.get(b"Contents").expect("page has contents");
    let ids: Vec<lopdf::ObjectId> = match contents {
        Object::Reference(id) => vec![*id],
        Object::Array(items) => items
            .iter()
            .filter_map(|item| item.as_reference().ok())
            .collect(),
        other => panic!("unexpected /Contents: {other:?}"),
    };
    for id in ids {
        let stream = document.get_object(id).and_then(Object::as_stream).unwrap();
        all.extend_from_slice(&stream.get_plain_content().unwrap());
        all.push(b'\n');
    }
    all
}

fn contains_bytes(haystack: &[u8], needle: &str) -> bool {
    haystack
        .windows(needle.len())
        .any(|window| window == needle.as_bytes())
}

#[test]
fn an_image_signature_writes_a_stamp_with_an_image_appearance_and_the_label() {
    let data = encoded(&png_bytes(2, 2, Rgba([255, 0, 0, 255])));
    let saved = apply_annotations(
        &one_page_pdf(),
        &[image_row(image_blob(
            [72.0, 600.0, 272.0, 650.0],
            "image/png",
            &data,
            true,
        ))],
    )
    .expect("the image signature saves");
    let document = Document::load_mem(&saved).expect("the saved PDF loads");
    let annotation = only_annotation(&document);

    assert_eq!(
        annotation
            .get(b"Subtype")
            .and_then(Object::as_name)
            .unwrap(),
        b"Stamp"
    );
    let image = image_xobject_of(&document, annotation);
    assert_eq!(
        image
            .dict
            .get(b"Subtype")
            .and_then(Object::as_name)
            .unwrap(),
        b"Image"
    );
    assert_eq!(
        image
            .dict
            .get(b"ColorSpace")
            .and_then(Object::as_name)
            .unwrap(),
        b"DeviceRGB"
    );
    assert_eq!(
        image
            .dict
            .get(b"BitsPerComponent")
            .and_then(Object::as_i64)
            .unwrap(),
        8
    );
    let pixels = image.get_plain_content().expect("image content decodes");
    assert_eq!(pixels, vec![255, 0, 0, 255, 0, 0, 255, 0, 0, 255, 0, 0]);

    let content = page_content(&document);
    assert!(
        contains_bytes(&content, "Visual signature"),
        "the image signature must carry its label"
    );
    assert!(content.contains(&0x97), "the em dash must be WinAnsi 0x97");
}

#[test]
fn an_alpha_png_gets_a_soft_mask_and_an_opaque_jpeg_does_not() {
    let png = encoded(&png_bytes(1, 1, Rgba([10, 20, 30, 128])));
    let saved = apply_annotations(
        &one_page_pdf(),
        &[image_row(image_blob(
            [72.0, 600.0, 172.0, 650.0],
            "image/png",
            &png,
            true,
        ))],
    )
    .expect("the alpha PNG saves");
    let document = Document::load_mem(&saved).unwrap();
    let annotation = only_annotation(&document);
    let image = image_xobject_of(&document, annotation);
    let mask = image
        .dict
        .get(b"SMask")
        .expect("an alpha PNG must carry an /SMask");
    let mask_stream = stream_of(&document, mask);
    assert_eq!(
        mask_stream
            .dict
            .get(b"ColorSpace")
            .and_then(Object::as_name)
            .unwrap(),
        b"DeviceGray"
    );
    assert_eq!(mask_stream.get_plain_content().unwrap(), vec![128]);

    let jpeg = encoded(&jpeg_bytes(2, 2));
    let saved = apply_annotations(
        &one_page_pdf(),
        &[image_row(image_blob(
            [72.0, 600.0, 172.0, 650.0],
            "image/jpeg",
            &jpeg,
            true,
        ))],
    )
    .expect("the JPEG saves");
    let document = Document::load_mem(&saved).unwrap();
    let image = image_xobject_of(&document, only_annotation(&document));
    assert!(
        image.dict.get(b"SMask").is_err(),
        "an opaque JPEG must not carry a soft mask"
    );
    assert_eq!(image.get_plain_content().unwrap().len(), 2 * 2 * 3);
}

#[test]
fn only_png_and_jpeg_payloads_are_accepted() {
    let gif = encoded(b"GIF89a-not-a-signature");
    let error = apply_annotations(
        &one_page_pdf(),
        &[image_row(image_blob(
            [72.0, 600.0, 172.0, 650.0],
            "image/gif",
            &gif,
            true,
        ))],
    )
    .expect_err("a GIF is not a PNG or JPEG and must be refused");
    assert!(
        error.to_string().to_lowercase().contains("png or jpeg"),
        "the refusal should name the accepted formats: {error}"
    );

    let garbage = encoded(b"not a png at all");
    let error = apply_annotations(
        &one_page_pdf(),
        &[image_row(image_blob(
            [72.0, 600.0, 172.0, 650.0],
            "image/png",
            &garbage,
            true,
        ))],
    )
    .expect_err("bytes that are not a PNG must be refused");
    assert!(
        error.to_string().to_lowercase().contains("png")
            || error.to_string().to_lowercase().contains("decode")
    );
}

fn crc32(bytes: &[u8]) -> u32 {
    let mut crc = 0xffff_ffffu32;
    for byte in bytes {
        crc ^= *byte as u32;
        for _ in 0..8 {
            crc = if crc & 1 == 1 {
                (crc >> 1) ^ 0xedb8_8320
            } else {
                crc >> 1
            };
        }
    }
    !crc
}

/// Replaces the IHDR dimensions of a valid PNG, recomputing its CRC, so the decoder sees a
/// header claiming a huge image without the test having to allocate one.
fn png_with_declared_size(width: u32, height: u32) -> Vec<u8> {
    let mut bytes = png_bytes(1, 1, Rgba([0, 0, 0, 255]));
    bytes[16..20].copy_from_slice(&width.to_be_bytes());
    bytes[20..24].copy_from_slice(&height.to_be_bytes());
    let crc = crc32(&bytes[12..29]);
    bytes[29..33].copy_from_slice(&crc.to_be_bytes());
    bytes
}

#[test]
fn an_image_that_exceeds_the_pixel_or_dimension_budget_is_refused_before_decoding() {
    let wide = encoded(&png_with_declared_size(20_001, 1));
    let error = apply_annotations(
        &one_page_pdf(),
        &[image_row(image_blob(
            [72.0, 600.0, 172.0, 650.0],
            "image/png",
            &wide,
            true,
        ))],
    )
    .expect_err("a 20,001px-wide image must be refused");
    assert!(
        error.to_string().to_lowercase().contains("large")
            || error.to_string().to_lowercase().contains("dimension"),
        "{error}"
    );

    let many = encoded(&png_with_declared_size(5000, 5000));
    let error = apply_annotations(
        &one_page_pdf(),
        &[image_row(image_blob(
            [72.0, 600.0, 172.0, 650.0],
            "image/png",
            &many,
            true,
        ))],
    )
    .expect_err("a 25-megapixel image must be refused");
    assert!(
        error.to_string().to_lowercase().contains("pixel"),
        "{error}"
    );
}

#[test]
fn a_flagged_image_without_an_image_is_refused_rather_than_saved_unlabelled() {
    let data = r#"{"v":1,"visualSignature":true,"rect":[72,600,172,650]}"#.to_string();
    let error = apply_annotations(&one_page_pdf(), &[image_row(data)])
        .expect_err("a flagged image with no image payload must fail the save");
    let message = error.to_string().to_lowercase();
    assert!(
        message.contains("draws nothing") || message.contains("label"),
        "the refusal must explain that no labelled mark can be written: {error}"
    );
}

#[test]
fn an_unflagged_image_is_written_without_the_signature_label() {
    let data = encoded(&png_bytes(1, 1, Rgba([0, 0, 255, 255])));
    let saved = apply_annotations(
        &one_page_pdf(),
        &[image_row(image_blob(
            [72.0, 600.0, 172.0, 650.0],
            "image/png",
            &data,
            false,
        ))],
    )
    .expect("an ordinary image annotation saves");
    let document = Document::load_mem(&saved).unwrap();
    assert!(
        !contains_bytes(&page_content(&document), "Visual signature"),
        "the signature disclosure belongs to a flagged fill-and-sign image, not every image"
    );
}
