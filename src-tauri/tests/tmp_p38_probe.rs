//! P3.8.2 probe — pixel→PDF coordinate mapping inputs. **Measurement, not code.**
//!
//! The P3.8.2 iteration timed out on a probe that constructed its own
//! `Pdfium::new(Pdfium::bind_to_library(...))`. That is the documented `pdfium-render`
//! deadlock (`tests/protect_save.rs`, K20): with the `thread_safe` feature `FPDF_InitLibrary`
//! takes a process-global mutex that only `FPDF_DestroyLibrary` releases, so at most one
//! `Pdfium` may be live per process — and `crate::provider::pdf` holds one in a `OnceLock`
//! that is never dropped. The probe hung in `Pdfium::new` and the agent could not see why.
//!
//! This version does not construct a `Pdfium` at all, so the deadlock is structurally
//! impossible: it reads the two boxes and the rotation through the **existing, tested
//! lopdf readers** in `editor::reflow::content_box` and `editor::pages::current_rotation`.
//! Those are the readers the app itself uses for reflow and `pages` — using them is also the
//! better oracle, since it measures what the product will actually compute rather than a
//! second PDFium configuration users never run.
//!
//! What it prints is the input side of the mapping that P3.8.2's design note has to state:
//! for each case, the resolved CropBox-vs-MediaBox and the `/Rotate`, **including the
//! inherited and swapped-corner cases**. That is what the note needs to quote.
//!
//! **It also found a real gap in the tree** as measured on 2026-12-17: `content_box` resolves
//! `/CropBox`/`/MediaBox` up `/Parent` (via `inherited_box`), but `current_rotation` does NOT
//! walk `/Parent` — it reads `/Rotate` from the page dictionary only, so an **inherited**
//! `/Rotate` reports **0**. The `inherited_both_and_rot` case shows it: rotation=0 while
//! `/Rotate 90` is on the Pages node. ISO 32000-1 §7.7.3.4 makes `/Rotate` inheritable, so a
//! page whose ancestor rotates it is measured wrong by `current_rotation`. P3.8.2's mapping
//! must not build on `current_rotation` as-is; the design note has to state how `/Rotate`
//! inheritance is resolved (and the fix is a second inheritable-attribute reader beside
//! `inherited_box`, not a second rotation reader).
//!
//! Run: `cargo test --test tmp_p38_probe -- --ignored --nocapture`

use document_reader_lib::editor::geometry::PdfRect;
use document_reader_lib::editor::pages::current_rotation;
use document_reader_lib::editor::reflow::content_box;
use lopdf::dictionary;
use lopdf::{Document, ObjectId};

/// Build a one-page PDF with the boxes and rotation where the case asks for them.
///
/// `inherited` puts MediaBox/CropBox/Rotate on the **Pages** node (so the page must resolve
/// them up `/Parent`, which §7.7.3.4 requires a reader to do); otherwise on the page itself.
fn make(
    media: Option<[f32; 4]>,
    crop: Option<[f32; 4]>,
    rot: Option<i64>,
    inherited: bool,
) -> Vec<u8> {
    let mut document = Document::with_version("1.7");
    let pages_id = document.new_object_id();
    let content_id =
        document.add_object(lopdf::Stream::new(lopdf::Dictionary::new(), b"".to_vec()));
    let mut page = dictionary! {
        "Type" => "Page", "Parent" => pages_id,
        "Contents" => content_id, "Resources" => dictionary! {},
    };
    let mut pages = dictionary! {
        "Type" => "Pages", "Kids" => vec![lopdf::Object::Null], "Count" => 1,
    };
    let target: &mut lopdf::Dictionary = if inherited { &mut pages } else { &mut page };
    if let Some(m) = media {
        target.set(
            "MediaBox",
            m.iter().map(|v| (*v).into()).collect::<Vec<lopdf::Object>>(),
        );
    }
    if let Some(c) = crop {
        target.set(
            "CropBox",
            c.iter().map(|v| (*v).into()).collect::<Vec<lopdf::Object>>(),
        );
    }
    if let Some(r) = rot {
        target.set("Rotate", r);
    }
    let page_id = document.add_object(page);
    if let Ok(kids) = pages.get_mut(b"Kids") {
        *kids = vec![page_id.into()].into();
    }
    document.objects.insert(pages_id, lopdf::Object::Dictionary(pages));
    let catalog_id = document.add_object(dictionary! {"Type" => "Catalog", "Pages" => pages_id});
    document.trailer.set("Root", catalog_id);
    let mut bytes = Vec::new();
    document.save_to(&mut bytes).expect("write probe pdf");
    bytes
}

fn first_page_id(document: &Document) -> ObjectId {
    // lopdf keys `get_pages()` by 1-based page number; the value is the page's ObjectId.
    *document
        .get_pages()
        .get(&1)
        .expect("the probe pdf has one page")
}

fn fmt_box(r: PdfRect) -> String {
    format!("[{:.1}, {:.1}, {:.1}, {:.1}]", r.x0, r.y0, r.x1, r.y1)
}

#[test]
#[ignore]
fn probe() {
    let cases: Vec<(&str, Option<[f32; 4]>, Option<[f32; 4]>, Option<i64>, bool)> = vec![
        ("plain", Some([0., 0., 200., 300.]), None, None, false),
        ("crop_nonzero_origin", Some([0., 0., 400., 500.]), Some([20., 30., 120., 180.]), None, false),
        ("rot90", Some([0., 0., 200., 300.]), None, Some(90), false),
        ("crop_and_rot90", Some([0., 0., 400., 500.]), Some([20., 30., 120., 180.]), Some(90), false),
        ("inherited_media", Some([0., 0., 200., 300.]), None, None, true),
        ("inherited_both_and_rot", Some([0., 0., 200., 300.]), Some([20., 30., 120., 180.]), Some(90), true),
        ("swapped_crop", Some([0., 0., 200., 300.]), Some([120., 180., 20., 30.]), None, false),
        ("swapped_media", Some([200., 300., 0., 0.]), None, None, false),
        ("neg_origin_crop", Some([0., 0., 200., 300.]), Some([-50., -60., 150., 250.]), None, false),
        ("rot270", Some([0., 0., 200., 300.]), None, Some(270), false),
        ("no_media", None, None, None, false),
    ];

    for (name, media, crop, rot, inherited) in cases {
        let bytes = make(media, crop, rot, inherited);
        let document = match Document::load_mem(&bytes) {
            Ok(d) => d,
            Err(e) => {
                println!("{name}: load err {e}");
                continue;
            }
        };
        let page = first_page_id(&document);
        let content = content_box(&document, page)
            .map(fmt_box)
            .unwrap_or_else(|e| format!("ERR {e}"));
        let rotation = current_rotation(&document, page)
            .map(|r| r.to_string())
            .unwrap_or_else(|e| format!("ERR {e}"));
        println!(
            "{name:<24} content_box={content:<34} rotation={rotation}"
        );
        // When the case put /Rotate on the Pages node (inherited), record that the page
        // dictionary itself has none: `current_rotation` reads the page dict only, so an
        // inherited /Rotate reports 0. That gap is the finding this probe makes visible.
        if inherited && rot.is_some() {
            let raw = document
                .get_dictionary(page)
                .ok()
                .and_then(|d| d.get(b"Rotate").ok().and_then(|o| o.as_i64().ok()));
            println!(
                "{name:<24} (inherited /Rotate: page dict /Rotate = {raw:?}; current_rotation = {rotation})"
            );
        }
    }
}
