//! The printable verification report (P3.9.4).
//!
//! A report is a local document the user saves, built from the verifier's own evidence lines and
//! the persisted ceremony audit trail. It must carry the badge's limits as well as its verdict:
//! a report that said only `valid` would read as a guarantee this offline verifier cannot make.

use lopdf::content::{Content, Operation};
use lopdf::{dictionary, Document, Object, Stream};

use crate::model::AppError;

/// What this verifier does not and cannot claim.
///
/// Written down as a fixed section so the limits travel with the report even when the verdict is
/// favourable and the detail lines are short.
pub const REPORT_LIMITS: [&str; 4] = [
    "trust is anchored to a local anchor only: the trust anchors imported on this machine, with \
     no online certificate authority consulted",
    "revocation: no revocation data was fetched; without revocation data a certificate is not \
     called revoked, so a clean answer needs a list carried by the document or imported locally",
    "this report is a local record of the verifier's evidence at the time shown, not a timestamped \
     or certified proof",
    "only the four badge states are reported; a signature whose chain or revocation state could \
     not be confirmed is `unknown`, never `valid`",
];

/// One audit-trail row as the report prints it.
pub struct ReportEntry {
    pub step: String,
    pub detail: Option<String>,
    pub at: i64,
}

/// Everything the report prints.
pub struct ReportContent {
    pub document: String,
    pub generated_at: i64,
    pub badge: String,
    pub badge_lines: Vec<String>,
    pub reason: String,
    pub certification_level: Option<u8>,
    pub ceremony: String,
    pub signed_path: Option<String>,
    pub last_failure: Option<String>,
    pub entries: Vec<ReportEntry>,
}

struct Line {
    bold: bool,
    text: String,
}

const PAGE_WIDTH: f32 = 612.0;
const PAGE_HEIGHT: f32 = 792.0;
const MARGIN: f32 = 54.0;
const BODY_SIZE: f32 = 11.0;
const TITLE_SIZE: f32 = 15.0;
const LINE_HEIGHT: f32 = 15.0;
const BODY_LINES_PER_PAGE: usize = 44;

/// Build the report as a PDF.
pub fn build(content: &ReportContent) -> Result<Vec<u8>, AppError> {
    let mut lines: Vec<Line> = Vec::new();
    let mut push = |bold: bool, text: &str| {
        for wrapped in wrap_text(text, 88) {
            lines.push(Line {
                bold,
                text: wrapped,
            });
        }
    };

    push(true, "Signature verification report");
    push(false, &format!("Document: {}", content.document));
    push(
        false,
        &format!("Generated: {}", format_timestamp(content.generated_at)),
    );
    push(false, &format!("Badge: {}", content.badge));
    if let Some(level) = content.certification_level {
        push(false, &format!("Certification level: P={level}"));
    }
    push(false, &format!("Ceremony: {}", content.ceremony));
    match content.ceremony.as_str() {
        "partially-signed" => push(
            false,
            "The ceremony stopped partway: it has not sealed, so this document carries no \
             signature from it and its unsigned signature fields remain unsigned.",
        ),
        "rejected" => push(
            false,
            "The ceremony was rejected: the document file was not changed.",
        ),
        _ => {}
    }
    if let Some(path) = content.signed_path.as_deref() {
        push(false, &format!("Sealed copy: {path}"));
    }
    if let Some(reason) = content.last_failure.as_deref() {
        if !reason.trim().is_empty() {
            push(false, &format!("Last signing attempt failed: {reason}"));
        }
    }
    if !content.reason.trim().is_empty() {
        push(false, &format!("Reason: {}", content.reason));
    }

    push(false, "");
    push(true, "Badge evidence:");
    for line in &content.badge_lines {
        push(false, &format!("- {line}"));
    }

    push(false, "");
    push(true, "Limits of this verification:");
    for limit in REPORT_LIMITS {
        push(false, &format!("- {limit}"));
    }

    push(false, "");
    push(true, "Audit trail:");
    if content.entries.is_empty() {
        push(false, "- no ceremony steps recorded");
    } else {
        for entry in &content.entries {
            let mut row = format!("- {}  {}", format_timestamp(entry.at), entry.step);
            if let Some(detail) = entry.detail.as_deref() {
                if !detail.trim().is_empty() {
                    row.push_str(": ");
                    row.push_str(detail);
                }
            }
            push(false, &row);
        }
    }

    render_pdf(&lines)
}

fn render_pdf(lines: &[Line]) -> Result<Vec<u8>, AppError> {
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
    let chunks: Vec<&[Line]> = if lines.is_empty() {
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

        let encoded = Content { operations }
            .encode()
            .map_err(|error| AppError::Other(format!("could not encode report page: {error}")))?;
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

    let mut bytes = Vec::new();
    document.save_to(&mut bytes).map_err(|error| {
        AppError::Other(format!("could not write verification report: {error}"))
    })?;
    Ok(bytes)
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

/// A UTC timestamp from Unix seconds, matching the app's other RFC 3339 strings.
pub fn format_timestamp(seconds: i64) -> String {
    if seconds < 0 {
        return "unknown (before 1970)".to_string();
    }
    let total = seconds as u64;
    let (days, second_of_day) = (total / 86_400, total % 86_400);
    let (hour, minute, second) = (
        second_of_day / 3600,
        (second_of_day % 3600) / 60,
        second_of_day % 60,
    );
    let shifted = days as i64 + 719_468;
    let era = shifted / 146_097;
    let day_of_era = shifted % 146_097;
    let year_of_era =
        (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let year = year_of_era + era * 400;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let mp = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if month <= 2 { year + 1 } else { year };
    format!("{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}Z")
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
