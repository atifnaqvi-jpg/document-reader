//! Comment summaries and the OS print verb (P3.16.2).
//!
//! **Print comment summaries** writes a new sibling copy whose existing pages are followed by
//! summary pages — author, date, page, type and text, one section per page the comment sits on —
//! and hands that copy to the OS print verb (`ShellExecute` "print" on Windows, `xdg-open` on
//! Linux, design D7). No raster print pipeline is built and no printer dependency is added. The
//! copy is named in the outcome and is not deleted behind the user's back; the source is never a
//! write target.

use std::path::Path;

use lopdf::content::{Content, Operation};
use lopdf::{dictionary, Document, Object, Stream};

use crate::model::{Annotation, AnnotationKind, AppError, FreeTextMode};

const PAGE_WIDTH: f32 = 612.0;
const PAGE_HEIGHT: f32 = 792.0;
const MARGIN: f32 = 54.0;
const BODY_SIZE: f32 = 11.0;
const TITLE_SIZE: f32 = 15.0;
const LINE_HEIGHT: f32 = 15.0;
const BODY_LINES_PER_PAGE: usize = 44;

/// One comment as the summary pages print it.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SummaryComment {
    pub author: String,
    pub date: String,
    pub page: u32,
    pub kind: String,
    pub text: String,
}

/// Every comment sitting on one page (1-based, as the document counts pages).
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SummarySection {
    pub page: u32,
    pub comments: Vec<SummaryComment>,
}

/// What a comment-summary print write did.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PrintCommentsOutcome {
    pub path: String,
    pub comments: usize,
    pub summary_pages: usize,
}

fn kind_label(kind: AnnotationKind) -> &'static str {
    match kind {
        AnnotationKind::Highlight => "Highlight",
        AnnotationKind::Underline => "Underline",
        AnnotationKind::Strikeout => "Strike out",
        AnnotationKind::Squiggly => "Squiggly",
        AnnotationKind::Note => "Note",
        AnnotationKind::FreeText(FreeTextMode::Textbox) => "Text box",
        AnnotationKind::FreeText(FreeTextMode::Callout) => "Callout",
        AnnotationKind::FreeText(FreeTextMode::Typewriter) => "Typewriter",
        AnnotationKind::Ink => "Ink",
        AnnotationKind::Line { arrow: false } => "Line",
        AnnotationKind::Line { arrow: true } => "Arrow",
        AnnotationKind::Rect => "Rectangle",
        AnnotationKind::Oval => "Oval",
        AnnotationKind::Image => "Image",
    }
}

fn author_of(annotation: &Annotation) -> String {
    serde_json::from_str::<serde_json::Value>(&annotation.data)
        .ok()
        .and_then(|blob| {
            blob.get("author")
                .and_then(serde_json::Value::as_str)
                .map(str::to_string)
        })
        .filter(|author| !author.trim().is_empty())
        .unwrap_or_else(|| "Unknown".to_string())
}

/// Groups the document's comments by page, in page and creation order. An annotation with no
/// text is a mark rather than a comment and is not listed.
pub fn summary_sections(annotations: &[Annotation]) -> Vec<SummarySection> {
    let mut rows: Vec<&Annotation> = annotations
        .iter()
        .filter(|row| {
            row.text
                .as_deref()
                .map(|text| !text.trim().is_empty())
                .unwrap_or(false)
        })
        .collect();
    rows.sort_by_key(|row| (row.page, row.created_at));

    let mut sections: Vec<SummarySection> = Vec::new();
    for row in rows {
        let page = row.page + 1;
        let comment = SummaryComment {
            author: author_of(row),
            date: crate::editor::signature::report::format_timestamp(row.created_at),
            page,
            kind: kind_label(row.kind).to_string(),
            text: row.text.as_deref().unwrap_or("").trim().to_string(),
        };
        match sections.last_mut() {
            Some(section) if section.page == page => section.comments.push(comment),
            _ => sections.push(SummarySection {
                page,
                comments: vec![comment],
            }),
        }
    }
    sections
}

struct SummaryLine {
    bold: bool,
    text: String,
}

fn wrap_text(text: &str, width: usize) -> Vec<String> {
    if text.trim().is_empty() {
        return vec![String::new()];
    }
    let mut lines = Vec::new();
    let mut current = String::new();
    for word in text.split_whitespace() {
        if word.chars().count() > width {
            if !current.is_empty() {
                lines.push(std::mem::take(&mut current));
            }
            let mut chunk = String::new();
            for character in word.chars() {
                if chunk.chars().count() == width {
                    lines.push(std::mem::take(&mut chunk));
                }
                chunk.push(character);
            }
            current = chunk;
            continue;
        }
        if current.is_empty() {
            current.push_str(word);
        } else if current.chars().count() + 1 + word.chars().count() <= width {
            current.push(' ');
            current.push_str(word);
        } else {
            lines.push(std::mem::take(&mut current));
            current.push_str(word);
        }
    }
    if !current.is_empty() {
        lines.push(current);
    }
    lines
}

fn win_ansi_lossy(text: &str) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(text.len());
    for character in text.chars() {
        let byte = match character {
            '\u{2014}' => 0x97,
            '\u{2013}' => 0x96,
            '\u{2018}' => 0x91,
            '\u{2019}' => 0x92,
            '\u{201C}' => 0x93,
            '\u{201D}' => 0x94,
            '\u{2022}' => 0x95,
            '\u{2026}' => 0x85,
            '\u{20AC}' => 0x80,
            c if (c as u32) < 0x80 => c as u8,
            c if (0xA0..=0xFF).contains(&(c as u32)) => c as u8,
            _ => b'?',
        };
        bytes.push(byte);
    }
    bytes
}

fn summary_lines(
    document_name: &str,
    generated_at: i64,
    sections: &[SummarySection],
) -> Vec<SummaryLine> {
    let mut lines: Vec<SummaryLine> = Vec::new();
    let mut push = |bold: bool, text: &str| {
        for wrapped in wrap_text(text, 88) {
            lines.push(SummaryLine {
                bold,
                text: wrapped,
            });
        }
    };

    push(true, "Comment summary");
    push(false, &format!("Document: {document_name}"));
    push(
        false,
        &format!(
            "Generated: {}",
            crate::editor::signature::report::format_timestamp(generated_at)
        ),
    );
    push(false, "");

    if sections.is_empty() {
        push(false, "No comments in this document.");
        return lines;
    }

    for section in sections {
        push(true, &format!("Page {}", section.page));
        for comment in &section.comments {
            push(
                false,
                &format!("[{}] {} — {}", comment.kind, comment.author, comment.date),
            );
            push(false, &comment.text);
            push(false, "");
        }
    }
    lines
}

fn render_summary_document(lines: &[SummaryLine]) -> Result<Document, AppError> {
    let mut document = Document::with_version("1.4");
    let body_font = document.add_object(dictionary! {
        "Type" => "Font",
        "Subtype" => "Type1",
        "BaseFont" => "Helvetica",
        "Encoding" => "WinAnsiEncoding",
    });
    let header_font = document.add_object(dictionary! {
        "Type" => "Font",
        "Subtype" => "Type1",
        "BaseFont" => "Helvetica-Bold",
        "Encoding" => "WinAnsiEncoding",
    });
    let pages_id = document.new_object_id();
    let chunks: Vec<&[SummaryLine]> = if lines.is_empty() {
        vec![&[]]
    } else {
        lines.chunks(BODY_LINES_PER_PAGE).collect()
    };
    let total_pages = chunks.len();
    let mut page_ids = Vec::with_capacity(total_pages);

    for (index, chunk) in chunks.iter().enumerate() {
        let mut operations = Vec::new();
        let mut y = PAGE_HEIGHT - MARGIN;
        for line in chunk.iter() {
            if !line.text.is_empty() {
                let font: &[u8] = if line.bold { b"F2" } else { b"F1" };
                let size = if line.bold { TITLE_SIZE } else { BODY_SIZE };
                let escaped = win_ansi_lossy(&line.text);
                operations.push(Operation::new("BT", vec![]));
                operations.push(Operation::new(
                    "Tf",
                    vec![Object::Name(font.to_vec()), size.into()],
                ));
                operations.push(Operation::new(
                    "Tm",
                    vec![
                        1.into(),
                        0.into(),
                        0.into(),
                        1.into(),
                        MARGIN.into(),
                        y.into(),
                    ],
                ));
                operations.push(Operation::new(
                    "Tj",
                    vec![Object::String(escaped, lopdf::StringFormat::Literal)],
                ));
                operations.push(Operation::new("ET", vec![]));
            }
            y -= LINE_HEIGHT;
        }

        let footer = format!("Page {} of {}", index + 1, total_pages);
        let footer_escaped = win_ansi_lossy(&footer);
        operations.push(Operation::new("BT", vec![]));
        operations.push(Operation::new(
            "Tf",
            vec![Object::Name(b"F1".to_vec()), BODY_SIZE.into()],
        ));
        operations.push(Operation::new(
            "Tm",
            vec![
                1.into(),
                0.into(),
                0.into(),
                1.into(),
                MARGIN.into(),
                (MARGIN / 2.0).into(),
            ],
        ));
        operations.push(Operation::new(
            "Tj",
            vec![Object::String(footer_escaped, lopdf::StringFormat::Literal)],
        ));
        operations.push(Operation::new("ET", vec![]));

        let encoded = Content { operations }.encode().map_err(|error| {
            AppError::Other(format!("could not encode comment summary page: {error}"))
        })?;
        let content_id = document.add_object(Stream::new(dictionary! {}, encoded));

        let mut fonts = lopdf::Dictionary::new();
        fonts.set("F1", Object::Reference(body_font));
        fonts.set("F2", Object::Reference(header_font));
        let mut resources = lopdf::Dictionary::new();
        resources.set("Font", Object::Dictionary(fonts));

        let page_id = document.add_object(dictionary! {
            "Type" => "Page",
            "Parent" => pages_id,
            "MediaBox" => vec![0.into(), 0.into(), PAGE_WIDTH.into(), PAGE_HEIGHT.into()],
            "Resources" => Object::Dictionary(resources),
            "Contents" => Object::Reference(content_id),
        });
        page_ids.push(page_id);
    }

    document.objects.insert(
        pages_id,
        Object::Dictionary(dictionary! {
            "Type" => "Pages",
            "Kids" => page_ids
                .iter()
                .map(|id| Object::Reference(*id))
                .collect::<Vec<_>>(),
            "Count" => total_pages as i64,
        }),
    );
    let catalog_id = document.add_object(dictionary! {
        "Type" => "Catalog",
        "Pages" => pages_id,
    });
    document.trailer.set("Root", Object::Reference(catalog_id));
    Ok(document)
}

/// Appends the comment-summary pages after the document's own pages. Returns the new bytes, the
/// number of comments listed, and the number of summary pages appended.
pub fn append_comment_summary(
    bytes: &[u8],
    annotations: &[Annotation],
    document_name: &str,
    generated_at: i64,
) -> Result<(Vec<u8>, usize, usize), AppError> {
    let mut document = Document::load_mem(bytes)
        .map_err(|error| AppError::Other(format!("could not read PDF: {error}")))?;
    let sections = summary_sections(annotations);
    let comments: usize = sections.iter().map(|section| section.comments.len()).sum();
    let summary = render_summary_document(&summary_lines(document_name, generated_at, &sections))?;
    let summary_pages = summary.get_pages().len();
    let existing = document.get_pages().len() as u32;
    if existing == 0 {
        return Err(AppError::Other(
            "the document has no pages to print".to_string(),
        ));
    }
    crate::editor::pages::insert_pages(&mut document, &summary, existing + 1)?;
    let mut out = Vec::new();
    document.save_to(&mut out).map_err(|error| {
        AppError::Other(format!("could not write the comment-summary copy: {error}"))
    })?;
    Ok((out, comments, summary_pages))
}

/// Writes a new sibling copy with the comment summary appended and hands that copy to the OS
/// print verb. `open` is the seam the tests replace; the shipped path is [`open_print_verb`].
pub fn print_comments_to<F, O>(
    source: &Path,
    target: &Path,
    annotations: &[Annotation],
    generated_at: i64,
    exists: F,
    open: O,
) -> Result<PrintCommentsOutcome, AppError>
where
    F: Fn(&Path) -> bool,
    O: FnOnce(&Path) -> Result<(), AppError>,
{
    let source_bytes = std::fs::read(source)
        .map_err(|error| AppError::Other(format!("could not read PDF: {error}")))?;
    let name = source
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("document")
        .to_string();
    let (written, comments, summary_pages) =
        append_comment_summary(&source_bytes, annotations, &name, generated_at)?;
    let final_path = if exists(target) {
        crate::editor::save::next_edited_path(target, exists)?
    } else {
        target.to_path_buf()
    };
    crate::editor::save::write_atomically(&final_path, &written)?;
    open(&final_path)?;
    Ok(PrintCommentsOutcome {
        path: final_path.to_string_lossy().to_string(),
        comments,
        summary_pages,
    })
}

/// Hands the copy to the OS print verb: `ShellExecute` with the `print` verb on Windows, and
/// `xdg-open` on Linux (design D7). No raster print pipeline exists here.
pub fn open_print_verb(path: &Path) -> Result<(), AppError> {
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        use windows::core::PCWSTR;
        use windows::Win32::UI::Shell::ShellExecuteW;
        use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

        let operation: Vec<u16> = "print".encode_utf16().chain(std::iter::once(0)).collect();
        let file: Vec<u16> = path
            .as_os_str()
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();
        // SAFETY: both strings are NUL-terminated UTF-16 buffers alive for the call.
        let result = unsafe {
            ShellExecuteW(
                None,
                PCWSTR(operation.as_ptr()),
                PCWSTR(file.as_ptr()),
                PCWSTR::null(),
                PCWSTR::null(),
                SW_SHOWNORMAL,
            )
        };
        // ShellExecuteW documents a return value greater than 32 as success.
        if result.0 as isize <= 32 {
            return Err(AppError::Other(format!(
                "could not open the system print dialog for {}",
                path.display()
            )));
        }
        Ok(())
    }
    #[cfg(not(windows))]
    {
        std::process::Command::new("xdg-open")
            .arg(path)
            .spawn()
            .map(|_| ())
            .map_err(|error| {
                AppError::Other(format!(
                    "could not open the system print dialog for {}: {error}",
                    path.display()
                ))
            })
    }
}
