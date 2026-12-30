//! Compare files: a read-only page-by-page diff of two documents (P3.16.3).
//!
//! The open document is the left (before) side and the chosen second document is the right
//! (after) side (design D8/D9). Pages are matched by their text hash, so a reordered page is
//! recognised as the same content at a new position rather than as two changed pages. A matched
//! page whose text is the same but whose annotations differ is still a difference. Compare never
//! writes: both documents are loaded from bytes and left untouched.

use std::collections::{HashMap, HashSet, VecDeque};
use std::path::Path;

use lopdf::Document;
use serde::{Deserialize, Serialize};

use crate::editor::textlocate;
use crate::model::{Annotation, AppError};

/// One run whose text differs between the two pages, with the left text as `before` and the
/// right text as `after`. An empty side means the run was added or removed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TextChange {
    pub before: String,
    pub after: String,
}

/// One annotation present on only one side of the comparison.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AnnotationDiff {
    pub id: String,
    pub kind: String,
    pub text: String,
}

/// What kind of page-level difference one row reports.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PageDiffKind {
    Added,
    Removed,
    Reordered,
    Changed,
}

/// One row in the difference list: a page that differs, and how.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PageDiff {
    /// 1-based page in the open (left) document to jump to. For an added right-hand page this
    /// is the insertion position clamped to the left document's page count.
    pub page: u32,
    /// 1-based page in the second (right) document this row compares, when one exists.
    pub other_page: Option<u32>,
    pub kind: PageDiffKind,
    #[serde(default)]
    pub text_changes: Vec<TextChange>,
    #[serde(default)]
    pub annotations_added: Vec<AnnotationDiff>,
    #[serde(default)]
    pub annotations_removed: Vec<AnnotationDiff>,
}

/// The whole comparison: the two page counts and the one row per differing page.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CompareResult {
    pub left_pages: u32,
    pub right_pages: u32,
    pub differences: Vec<PageDiff>,
}

struct PageFacts {
    number: u32,
    runs: Vec<String>,
    hash: u64,
}

fn page_text(runs: &[String]) -> String {
    runs.iter()
        .map(|run| run.trim())
        .filter(|run| !run.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

fn hash_text(text: &str) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325u64;
    for byte in text.as_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}

fn load_pages(document: &Document) -> Result<Vec<PageFacts>, AppError> {
    let mut entries: Vec<(u32, lopdf::ObjectId)> = document.get_pages().into_iter().collect();
    entries.sort_by_key(|(number, _)| *number);
    let mut pages = Vec::with_capacity(entries.len());
    for (number, page_id) in entries {
        let runs = textlocate::locate_runs(document, page_id)
            .map_err(|error| {
                AppError::Other(format!("could not read text on page {number}: {error}"))
            })?
            .into_iter()
            .map(|run| run.text)
            .collect::<Vec<_>>();
        let hash = hash_text(&page_text(&runs));
        pages.push(PageFacts { number, runs, hash });
    }
    Ok(pages)
}

fn annotation_signature(annotation: &Annotation) -> (String, String) {
    (
        annotation.kind.as_str().to_string(),
        annotation.text.as_deref().unwrap_or("").trim().to_string(),
    )
}

fn annotation_diff(annotation: &Annotation) -> AnnotationDiff {
    let (kind, text) = annotation_signature(annotation);
    AnnotationDiff {
        id: annotation.id.clone(),
        kind,
        text,
    }
}

fn annotations_on_page(annotations: &[Annotation], page_number: u32) -> Vec<&Annotation> {
    annotations
        .iter()
        .filter(|annotation| annotation.page + 1 == page_number)
        .collect()
}

/// Annotations present on the right only (`added`) and on the left only (`removed`), matched by
/// kind and text because ids are per-document and unrelated.
fn diff_annotations(
    left: &[&Annotation],
    right: &[&Annotation],
) -> (Vec<AnnotationDiff>, Vec<AnnotationDiff>) {
    let mut remaining: Vec<&Annotation> = right.to_vec();
    let mut removed = Vec::new();
    for annotation in left {
        let signature = annotation_signature(annotation);
        if let Some(position) = remaining
            .iter()
            .position(|candidate| annotation_signature(candidate) == signature)
        {
            remaining.remove(position);
        } else {
            removed.push(annotation_diff(annotation));
        }
    }
    let added = remaining.into_iter().map(annotation_diff).collect();
    (added, removed)
}

fn flush_changes(
    pending_left: &mut Vec<String>,
    pending_right: &mut Vec<String>,
    changes: &mut Vec<TextChange>,
) {
    let paired = pending_left.len().min(pending_right.len());
    for index in 0..paired {
        changes.push(TextChange {
            before: pending_left[index].clone(),
            after: pending_right[index].clone(),
        });
    }
    for removed in &pending_left[paired..] {
        changes.push(TextChange {
            before: removed.clone(),
            after: String::new(),
        });
    }
    for added in &pending_right[paired..] {
        changes.push(TextChange {
            before: String::new(),
            after: added.clone(),
        });
    }
    pending_left.clear();
    pending_right.clear();
}

/// The changed runs between two pages, via a longest-common-subsequence alignment so unchanged
/// runs around an edit are not reported as changes.
pub fn diff_runs(left: &[String], right: &[String]) -> Vec<TextChange> {
    let n = left.len();
    let m = right.len();
    let mut lcs = vec![vec![0usize; m + 1]; n + 1];
    for i in (0..n).rev() {
        for j in (0..m).rev() {
            lcs[i][j] = if left[i] == right[j] {
                lcs[i + 1][j + 1] + 1
            } else {
                lcs[i + 1][j].max(lcs[i][j + 1])
            };
        }
    }
    let mut changes = Vec::new();
    let mut pending_left = Vec::new();
    let mut pending_right = Vec::new();
    let (mut i, mut j) = (0, 0);
    while i < n && j < m {
        if left[i] == right[j] {
            flush_changes(&mut pending_left, &mut pending_right, &mut changes);
            i += 1;
            j += 1;
        } else if lcs[i + 1][j] >= lcs[i][j + 1] {
            pending_left.push(left[i].clone());
            i += 1;
        } else {
            pending_right.push(right[j].clone());
            j += 1;
        }
    }
    while i < n {
        pending_left.push(left[i].clone());
        i += 1;
    }
    while j < m {
        pending_right.push(right[j].clone());
        j += 1;
    }
    flush_changes(&mut pending_left, &mut pending_right, &mut changes);
    changes
}

/// Compares two documents from their bytes. Read-only; neither input is a write target.
pub fn compare_in_bytes(
    left_bytes: &[u8],
    left_annotations: &[Annotation],
    right_bytes: &[u8],
    right_annotations: &[Annotation],
) -> Result<CompareResult, AppError> {
    let left_document = Document::load_mem(left_bytes)
        .map_err(|error| AppError::Other(format!("could not read the first PDF: {error}")))?;
    let right_document = Document::load_mem(right_bytes)
        .map_err(|error| AppError::Other(format!("could not read the second PDF: {error}")))?;
    let left = load_pages(&left_document)?;
    let right = load_pages(&right_document)?;

    let mut right_by_hash: HashMap<u64, VecDeque<usize>> = HashMap::new();
    for (index, page) in right.iter().enumerate() {
        right_by_hash.entry(page.hash).or_default().push_back(index);
    }

    let mut matched_left: Vec<Option<usize>> = vec![None; left.len()];
    let mut matched_right: Vec<Option<usize>> = vec![None; right.len()];
    for (left_index, page) in left.iter().enumerate() {
        let candidate = right_by_hash
            .get_mut(&page.hash)
            .and_then(VecDeque::pop_front);
        if let Some(right_index) = candidate {
            matched_left[left_index] = Some(right_index);
            matched_right[right_index] = Some(left_index);
        }
    }

    // A matched page is reordered when it is inverted relative to another matched page: the
    // pair's left order and right order disagree. Additions and removals shift positions without
    // inverting any pair, so they do not falsely mark pages reordered.
    let pairs: Vec<(usize, usize)> = matched_left
        .iter()
        .enumerate()
        .filter_map(|(left_index, right_index)| right_index.map(|r| (left_index, r)))
        .collect();
    let reordered_left: HashSet<usize> = pairs
        .iter()
        .filter(|(left_a, right_a)| {
            pairs.iter().any(|(left_b, right_b)| {
                left_a != left_b && (left_a < left_b) != (right_a < right_b)
            })
        })
        .map(|(left_index, _)| *left_index)
        .collect();

    let mut differences: Vec<PageDiff> = Vec::new();

    for (left_index, page) in left.iter().enumerate() {
        let Some(right_index) = matched_left[left_index] else {
            continue;
        };
        let right_page = &right[right_index];
        let (annotations_added, annotations_removed) = diff_annotations(
            &annotations_on_page(left_annotations, page.number),
            &annotations_on_page(right_annotations, right_page.number),
        );
        if reordered_left.contains(&left_index) {
            differences.push(PageDiff {
                page: page.number,
                other_page: Some(right_page.number),
                kind: PageDiffKind::Reordered,
                text_changes: Vec::new(),
                annotations_added,
                annotations_removed,
            });
        } else if !annotations_added.is_empty() || !annotations_removed.is_empty() {
            differences.push(PageDiff {
                page: page.number,
                other_page: Some(right_page.number),
                kind: PageDiffKind::Changed,
                text_changes: Vec::new(),
                annotations_added,
                annotations_removed,
            });
        }
    }

    let unmatched_left: Vec<usize> = (0..left.len())
        .filter(|index| matched_left[*index].is_none())
        .collect();
    let unmatched_right: Vec<usize> = (0..right.len())
        .filter(|index| matched_right[*index].is_none())
        .collect();
    let paired = unmatched_left.len().min(unmatched_right.len());

    for position in 0..paired {
        let left_page = &left[unmatched_left[position]];
        let right_page = &right[unmatched_right[position]];
        let text_changes = diff_runs(&left_page.runs, &right_page.runs);
        let (annotations_added, annotations_removed) = diff_annotations(
            &annotations_on_page(left_annotations, left_page.number),
            &annotations_on_page(right_annotations, right_page.number),
        );
        differences.push(PageDiff {
            page: left_page.number,
            other_page: Some(right_page.number),
            kind: PageDiffKind::Changed,
            text_changes,
            annotations_added,
            annotations_removed,
        });
    }

    for &left_index in &unmatched_left[paired..] {
        let page = &left[left_index];
        let annotations_removed = annotations_on_page(left_annotations, page.number)
            .into_iter()
            .map(annotation_diff)
            .collect();
        differences.push(PageDiff {
            page: page.number,
            other_page: None,
            kind: PageDiffKind::Removed,
            text_changes: Vec::new(),
            annotations_added: Vec::new(),
            annotations_removed,
        });
    }

    for &right_index in &unmatched_right[paired..] {
        let page = &right[right_index];
        let annotations_added = annotations_on_page(right_annotations, page.number)
            .into_iter()
            .map(annotation_diff)
            .collect();
        let clamp = (left.len() as u32).max(1);
        differences.push(PageDiff {
            page: page.number.min(clamp),
            other_page: Some(page.number),
            kind: PageDiffKind::Added,
            text_changes: Vec::new(),
            annotations_added,
            annotations_removed: Vec::new(),
        });
    }

    differences.sort_by_key(|row| (row.page, row.other_page));

    Ok(CompareResult {
        left_pages: left.len() as u32,
        right_pages: right.len() as u32,
        differences,
    })
}

/// Compares two documents read from disk. Neither path is written.
pub fn compare_files(
    left_path: &Path,
    left_annotations: &[Annotation],
    right_path: &Path,
    right_annotations: &[Annotation],
) -> Result<CompareResult, AppError> {
    let left_bytes = std::fs::read(left_path).map_err(|error| {
        AppError::Other(format!("could not read {}: {error}", left_path.display()))
    })?;
    let right_bytes = std::fs::read(right_path).map_err(|error| {
        AppError::Other(format!("could not read {}: {error}", right_path.display()))
    })?;
    compare_in_bytes(
        &left_bytes,
        left_annotations,
        &right_bytes,
        right_annotations,
    )
}
