//! Auto-detect form fields (P3.12.4, design D5).
//!
//! The detect pass is **read-only**: it reads the page's text runs through the same lopdf walk
//! the text editor uses and returns a list of [`FieldProposal`]s. Nothing is created or written
//! here — a proposal becomes a real field only when the caller accepts it and hands the
//! resulting [`NewField`] to [`crate::editor::forms::create_field_to`].

use crate::editor::forms::NewField;
use crate::editor::textlocate::{self, RawRun};
use crate::model::AppError;

/// A likely fillable area the detect pass found on a page.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FieldProposal {
    /// A unique, slug-shaped field name derived from the label (`customer_name`).
    pub name: String,
    /// `text` or `signature` — the Prepare Form author types.
    pub field_type: String,
    /// Zero-based page the proposal sits on.
    pub page: u32,
    /// Proposed widget rectangle `[x0, y0, x1, y1]` in PDF points.
    pub rect: [f32; 4],
    /// The label text that produced the proposal.
    pub label: String,
}

impl FieldProposal {
    /// The [`NewField`] a caller creates when the user accepts this proposal.
    pub fn to_new_field(&self) -> NewField {
        NewField {
            name: self.name.clone(),
            field_type: self.field_type.clone(),
            page: self.page,
            rect: self.rect,
            required: false,
            options: Vec::new(),
            data: String::new(),
        }
    }
}

/// Horizontal gap between a label's end and the proposed field, in points.
const LABEL_GAP: f32 = 8.0;
/// Narrowest field the pass proposes, in points.
const MIN_FIELD_WIDTH: f32 = 60.0;
/// Widest field the pass proposes, in points.
const MAX_FIELD_WIDTH: f32 = 200.0;
/// Margin kept inside the page's right edge, in points.
const PAGE_MARGIN: f32 = 36.0;
/// Below this available width the label is not treated as a fillable prompt.
const MIN_AVAILABLE_WIDTH: f32 = 40.0;

/// Proposes form fields from the text runs of `page` in `source_bytes`.
///
/// A run whose trimmed text ends with `:` (and carries something before the colon) is treated as
/// a label; the proposal is a field to the right of that label, on the same baseline. A label
/// that mentions "signature" proposes a signature field, anything else a text field. Ordinary
/// prose is not proposed, and a page with no labels returns an empty list rather than an error.
pub fn detect_fields(source_bytes: &[u8], page: u32) -> Result<Vec<FieldProposal>, AppError> {
    let document = lopdf::Document::load_mem(source_bytes)
        .map_err(|error| AppError::Other(format!("could not open PDF: {error}")))?;
    let page_id = textlocate::page_id(&document, page)?;
    let runs = textlocate::locate_runs(&document, page_id)?;
    let right_edge = page_right_edge(&document, page_id);

    let mut proposals: Vec<FieldProposal> = Vec::new();
    let mut taken: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
    for run in &runs {
        let Some(proposal) = proposal_for(run, page, &right_edge) else {
            continue;
        };
        let name = unique_name(&proposal.name, &mut taken);
        proposals.push(FieldProposal { name, ..proposal });
    }
    Ok(proposals)
}

fn proposal_for(run: &RawRun, page: u32, right_edge: &f32) -> Option<FieldProposal> {
    let trimmed = run.text.trim();
    if trimmed.len() < 2 || !trimmed.ends_with(':') {
        return None;
    }
    if trimmed.chars().all(|c| c == ':' || c.is_whitespace()) {
        return None;
    }
    let label = trimmed.to_string();
    let slug = slug_of(trimmed);
    if slug.is_empty() {
        return None;
    }

    // The label's end in page space, along its own advance axis. `page_scale` converts the
    // text-space advance to page points; `None` means the axis collapsed (no width to append to).
    let scale = run.page_scale.unwrap_or(0.0).abs();
    let label_end = run.page_origin.0 + run.advance.abs() * scale;
    let x0 = label_end + LABEL_GAP;
    let x1 = (x0 + MAX_FIELD_WIDTH).min(right_edge - PAGE_MARGIN);
    if x1 - x0 < MIN_AVAILABLE_WIDTH.min(MIN_FIELD_WIDTH) {
        return None;
    }
    let x1 = x1.max(x0 + MIN_AVAILABLE_WIDTH);

    let baseline = run.page_origin.1;
    let size = run.font_size.abs().max(8.0);
    let y0 = baseline - size * 0.2;
    let y1 = baseline + size * 0.8;

    let field_type = if label.to_lowercase().contains("signature") {
        "signature"
    } else {
        "text"
    };
    Some(FieldProposal {
        name: slug,
        field_type: field_type.to_string(),
        page,
        rect: [x0, y0, x1, y1],
        label,
    })
}

/// The page's right edge from its effective `/MediaBox`, US Letter when absent.
fn page_right_edge(document: &lopdf::Document, page_id: lopdf::ObjectId) -> f32 {
    let mut current = Some(page_id);
    let mut depth = 0;
    while let Some(id) = current {
        depth += 1;
        if depth > 64 {
            break;
        }
        let Ok(dict) = document.get_object(id).and_then(|o| o.as_dict()) else {
            break;
        };
        if let Ok(array) = dict.get(b"MediaBox").and_then(|o| o.as_array()) {
            if array.len() == 4 {
                let value = |index: usize| {
                    array[index]
                        .as_float()
                        .or_else(|_| array[index].as_i64().map(|v| v as f32))
                        .ok()
                };
                if let (Some(x0), Some(x1)) = (value(0), value(2)) {
                    return x0.max(x1);
                }
            }
        }
        current = dict.get(b"Parent").ok().and_then(|o| o.as_reference().ok());
    }
    612.0
}

/// A snake_case field name from a label: `Customer name:` → `customer_name`.
fn slug_of(label: &str) -> String {
    let body = label.trim().trim_end_matches(':').trim();
    let mut out = String::new();
    let mut pending_separator = false;
    for ch in body.chars() {
        if ch.is_ascii_alphanumeric() {
            if pending_separator && !out.is_empty() {
                out.push('_');
            }
            pending_separator = false;
            out.push(ch.to_ascii_lowercase());
        } else {
            pending_separator = true;
        }
    }
    if out.chars().next().is_some_and(|c| c.is_ascii_digit()) {
        out.insert_str(0, "field_");
    }
    out
}

/// Makes `name` unique among the names already used on the page (`name_2`, `name_3`, …).
fn unique_name(name: &str, taken: &mut std::collections::BTreeSet<String>) -> String {
    if taken.insert(name.to_string()) {
        return name.to_string();
    }
    let mut suffix = 2;
    loop {
        let candidate = format!("{name}_{suffix}");
        if taken.insert(candidate.clone()) {
            return candidate;
        }
        suffix += 1;
    }
}
