//! P3.10.6 — the close-out record.
//!
//! The last row of P3.10 records four facts that nothing else reads: the memory budget
//! re-measured with facing layouts in the design note; the Reachability table filled with the
//! mounted App tests that actually exist; the phase row in `docs/P3-PLAN.md` updated; and the
//! `docs/RELEASE-NOTES.md` §1.8.0 section written. The version carriers are held by
//! `release_version.rs`, so this file does not repeat that check.
//!
//! The parsers have their own test, fed a defect sample beside the correct one, so a broken
//! reader fails here rather than returning a plausible answer for the real files.

use std::path::{Path, PathBuf};

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("src-tauri must have a parent directory")
        .to_path_buf()
}

fn read(path: &Path) -> String {
    std::fs::read_to_string(path).unwrap_or_else(|e| panic!("cannot read {}: {e}", path.display()))
}

fn collapse_ws(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The body of the markdown section whose heading line starts with `heading`, up to the next
/// `## ` heading. `None` when the section is absent, so a deleted section fails as unread rather
/// than passing over an empty body.
fn markdown_section<'a>(text: &'a str, heading: &str) -> Option<&'a str> {
    let start = text.find(heading)?;
    let rest = &text[start..];
    let body_start = rest.find('\n')? + 1;
    let body = &rest[body_start..];
    let end = body.find("\n## ").unwrap_or(body.len());
    Some(&body[..end])
}

/// The `(feature, guard)` rows of the design note's Reachability table.
fn reachability_rows(note: &str) -> Option<Vec<(String, String)>> {
    let section = markdown_section(note, "## 6. Reachability")?;
    let mut rows = Vec::new();
    for line in section.lines() {
        let line = line.trim();
        if !line.starts_with('|') {
            continue;
        }
        let cells: Vec<&str> = line.trim_matches('|').split('|').map(str::trim).collect();
        if cells.len() != 3 {
            continue;
        }
        let rule = cells
            .iter()
            .all(|cell| cell.chars().all(|c| matches!(c, '-' | ':' | ' ')));
        if cells[0] == "Feature" || rule {
            continue;
        }
        rows.push((cells[0].to_string(), cells[2].to_string()));
    }
    (!rows.is_empty()).then_some(rows)
}

/// Backticked spans in a table cell, in order.
fn backticked(cell: &str) -> Vec<String> {
    let mut spans = Vec::new();
    let mut cursor = 0;
    while let Some(open) = cell[cursor..].find('`') {
        let start = cursor + open + 1;
        let Some(close) = cell[start..].find('`') else {
            break;
        };
        spans.push(cell[start..start + close].to_string());
        cursor = start + close + 1;
    }
    spans
}

/// One row of the measured memory table in the design note.
#[derive(Debug, PartialEq)]
struct MemoryRow {
    measure: String,
    bytes: usize,
    mib: String,
}

fn parse_bytes(cell: &str) -> Option<usize> {
    cell.replace(',', "").parse().ok()
}

/// The rows of the `Memory budget re-measured` table. A row whose byte cell does not parse makes
/// the whole table `None`, so a malformed record fails loudly instead of being skipped.
fn memory_rows(note: &str) -> Option<Vec<MemoryRow>> {
    let section = markdown_section(note, "## 8. Memory budget re-measured")?;
    let mut rows = Vec::new();
    for line in section.lines() {
        let line = line.trim();
        if !line.starts_with('|') {
            continue;
        }
        let cells: Vec<&str> = line.trim_matches('|').split('|').map(str::trim).collect();
        if cells.len() != 3 {
            continue;
        }
        let rule = cells
            .iter()
            .all(|cell| cell.chars().all(|c| matches!(c, '-' | ':' | ' ')));
        if cells[0] == "Measure" || rule {
            continue;
        }
        let bytes = parse_bytes(cells[1])?;
        rows.push(MemoryRow {
            measure: cells[0].to_string(),
            bytes,
            mib: cells[2].to_string(),
        });
    }
    (!rows.is_empty()).then_some(rows)
}

fn memory_value(rows: &[MemoryRow], measure: &str) -> Option<usize> {
    rows.iter()
        .find(|row| row.measure == measure)
        .map(|row| row.bytes)
}

/// The one table row in `docs/P3-PLAN.md` §1 whose bold run starts with `id`.
fn plan_row<'a>(plan: &'a str, id: &str) -> Option<&'a str> {
    let start = plan.find("## 1. Phase rows")?;
    let rest = &plan[start..];
    let end = rest.find("\n### ").unwrap_or(rest.len());
    rest[..end].lines().find(|line| {
        let Some(open) = line.find("**") else {
            return false;
        };
        let after = &line[open + 2..];
        let Some(close) = after.find("**") else {
            return false;
        };
        after[..close].split_whitespace().next() == Some(id)
    })
}

/// The body of the `docs/RELEASE-NOTES.md` section headed `## <version>`, up to the next `## `
/// heading.
fn release_section(notes: &str, version: &str) -> Option<String> {
    let mut section: Option<String> = None;
    for line in notes.lines() {
        if let Some(body) = line.strip_prefix("## ") {
            if body.split_whitespace().next() == Some(version) {
                section = Some(String::new());
                continue;
            }
            if section.is_some() {
                break;
            }
        }
        if let Some(body) = section.as_mut() {
            body.push_str(line);
            body.push('\n');
        }
    }
    section
}

#[test]
fn p3_10_close_out_is_recorded_in_the_design_note_plan_and_release_notes() {
    let root = repo_root();
    let note = read(&root.join("docs/P3.10-view-modes-DESIGN.md"));

    // The design note's own row for this close-out must be ticked, and its future-tense claim
    // about the memory budget must have become a record.
    assert!(
        note.lines().any(|line| line.starts_with("- **[x] P3.10.6")),
        "docs/P3.10-view-modes-DESIGN.md must mark P3.10.6 `[x]`; the row is the close-out \
         contract and an unticked row still advertises the work as outstanding"
    );
    assert!(
        !note.lines().any(|line| line.starts_with("- **[ ] P3.10.6")),
        "docs/P3.10-view-modes-DESIGN.md still carries an unchecked P3.10.6 row"
    );
    let flat = collapse_ws(&note);
    assert!(
        !flat.contains("memory budget is re-measured in P3.10.6"),
        "docs/P3.10-view-modes-DESIGN.md still says the memory budget `is re-measured in \
         P3.10.6`; it was re-measured and the figure is recorded in §8 now"
    );
    assert!(
        flat.contains("memory budget was re-measured in P3.10.6"),
        "docs/P3.10-view-modes-DESIGN.md no longer states that the memory budget was re-measured \
         in P3.10.6; the record must point at the section that holds the measurement"
    );

    // §6 Reachability — every guard cell names the mounted App test file and at least one real
    // `it(...)` title in `src/App.layout.test.tsx`.
    let rows = reachability_rows(&note).expect(
        "docs/P3.10-view-modes-DESIGN.md no longer carries a `## 6. Reachability` table; the \
         phase's reachability record is gone and this guard would be blind to it",
    );
    let app_tests = read(&root.join("src/App.layout.test.tsx"));
    let features: Vec<&str> = rows.iter().map(|(feature, _)| feature.as_str()).collect();
    for expected in ["Page layout", "Zoom to fit", "The strip", "Thumbnails pane"] {
        assert!(
            features.iter().any(|feature| feature.contains(expected)),
            "docs/P3.10-view-modes-DESIGN.md §6 has no `{expected}` row; the Reachability table \
             must fill every feature the phase delivers"
        );
    }
    for (feature, guard) in &rows {
        let tokens = backticked(guard);
        assert!(
            tokens.len() >= 2,
            "docs/P3.10-view-modes-DESIGN.md §6 row `{feature}` must name the test file and the \
             mounted test titles in backticks, got: {guard:?}. A loose description is not a \
             reachability guard: nothing can check that it exists."
        );
        assert_eq!(
            tokens[0], "src/App.layout.test.tsx",
            "docs/P3.10-view-modes-DESIGN.md §6 row `{feature}` must point at the mounted App \
             test file `src/App.layout.test.tsx` (P3.10's rows are mounted-App tests)"
        );
        for title in &tokens[1..] {
            let needle = format!("it(\"{title}\"");
            assert!(
                app_tests.contains(&needle),
                "docs/P3.10-view-modes-DESIGN.md §6 row `{feature}` names `{title}`, but no such \
                 `it(...)` exists in src/App.layout.test.tsx"
            );
        }
    }

    // §8 Memory budget re-measured with facing layouts — the table is coherent, the recorded
    // window arithmetic matches the per-page measurements, and every window fits the budget.
    let memory = memory_rows(&note).expect(
        "docs/P3.10-view-modes-DESIGN.md no longer carries a `## 8. Memory budget re-measured` \
         table; P3.10.6 owes the re-measurement with facing layouts and this is where it lives",
    );
    for row in &memory {
        let expected_mib = format!("{:.2}", row.bytes as f64 / (1024.0 * 1024.0));
        assert_eq!(
            row.mib, expected_mib,
            "docs/P3.10-view-modes-DESIGN.md §8 row `{}` states {} MiB but its {} bytes are {} MiB",
            row.measure, row.mib, row.bytes, expected_mib
        );
    }
    let budget = memory_value(&memory, "Render cache budget").expect(
        "docs/P3.10-view-modes-DESIGN.md §8 has no `Render cache budget` row; the measurement \
         must say which budget it was measured against",
    );
    assert_eq!(
        budget,
        document_reader_lib::render::DEFAULT_RENDER_CACHE_BYTES,
        "docs/P3.10-view-modes-DESIGN.md §8 records a budget that disagrees with \
         DEFAULT_RENDER_CACHE_BYTES in render.rs"
    );
    let text_page = memory_value(&memory, "Text page, zoom 2.0")
        .expect("docs/P3.10-view-modes-DESIGN.md §8 needs the text page at zoom 2.0");
    let scan_page_2 = memory_value(&memory, "Scanned page, zoom 2.0")
        .expect("docs/P3.10-view-modes-DESIGN.md §8 needs the scanned page at zoom 2.0");
    let scan_page_3 = memory_value(&memory, "Scanned page, zoom 3.0")
        .expect("docs/P3.10-view-modes-DESIGN.md §8 needs the scanned page at zoom 3.0");
    let scan_page_8 = memory_value(&memory, "Scanned page, zoom 8.0")
        .expect("docs/P3.10-view-modes-DESIGN.md §8 needs the scanned page at zoom 8.0");
    for (label, page) in [
        ("Facing window, 6 pages, zoom 2.0, text", text_page),
        ("Facing window, 6 pages, zoom 2.0, scanned", scan_page_2),
        ("Facing window, 6 pages, zoom 3.0, scanned", scan_page_3),
        ("Facing window, 6 pages, zoom 8.0, scanned", scan_page_8),
    ] {
        let window = memory_value(&memory, label)
            .unwrap_or_else(|| panic!("docs/P3.10-view-modes-DESIGN.md §8 has no `{label}` row"));
        assert_eq!(
            window,
            page * 6,
            "docs/P3.10-view-modes-DESIGN.md §8 row `{label}` must be six pages: continuous-facing \
             mounts the active spread ± 1, three spreads of up to two pages"
        );
        assert!(
            window < budget,
            "the facing window `{label}` ({window} bytes) must fit inside the {budget}-byte \
             render cache budget"
        );
    }
    let walk = memory_value(&memory, "Facing walk, 900 text pages, zoom 2.0")
        .expect("docs/P3.10-view-modes-DESIGN.md §8 needs the facing-walk peak row");
    assert!(
        walk < budget,
        "the recorded 900-page facing walk peak ({walk} bytes) must stay inside the {budget}-byte \
         render cache budget"
    );
    let thumbnails = memory_value(&memory, "Thumbnails, 60 pages at 0.25")
        .expect("docs/P3.10-view-modes-DESIGN.md §8 needs the thumbnails row");
    assert!(
        thumbnails < budget,
        "the recorded thumbnail pane cost ({thumbnails} bytes) must stay inside the budget"
    );

    // docs/P3-PLAN.md — the P3.10 phase row now records the delivered rows and the pending hand
    // test, and no longer says the phase is not started.
    let plan = read(&root.join("docs/P3-PLAN.md"));
    let row = plan_row(&plan, "P3.10").expect(
        "docs/P3-PLAN.md §1 no longer carries a `P3.10` row; the phase plan is where the \
         programme's order and status live",
    );
    for needle in ["1.8.0", "P3.10.1", "P3.10.6", "CLOSED", "Q9"] {
        assert!(
            row.contains(needle),
            "docs/P3-PLAN.md's P3.10 row must state `{needle}` after the close-out; the row is \
             what a reader trusts for where P3.10 stands"
        );
    }
    assert!(
        !row.contains("**Not started**"),
        "docs/P3-PLAN.md's P3.10 row still says `Not started`; all six rows have landed"
    );

    // docs/RELEASE-NOTES.md §1.8.0 — the version's notes name what the phase delivers.
    let notes = read(&root.join("docs/RELEASE-NOTES.md"));
    let section = release_section(&notes, "1.8.0").expect(
        "docs/RELEASE-NOTES.md has no `## 1.8.0` section; the carriers are at 1.8.0 and the \
         notes for the version about to ship must exist",
    );
    let lower = section.to_lowercase();
    for (topic, needle) in [
        ("page layouts", "layout"),
        ("zoom-to-fit", "fit"),
        ("the thumbnails pane", "thumbnail"),
        ("the memory budget", "memory budget"),
    ] {
        assert!(
            lower.contains(needle),
            "docs/RELEASE-NOTES.md §1.8.0 never mentions {topic} (looked for {needle:?})"
        );
    }
    assert!(
        lower.contains("hand-tested"),
        "docs/RELEASE-NOTES.md §1.8.0 must say the build was hand-tested; the phase closes \
         on the installer hand test (Q9), not on a green gate"
    );
    assert!(
        lower.contains("825d0bfb"),
        "docs/RELEASE-NOTES.md §1.8.0 must carry the hand-tested installer's sha256; a close \
         that does not name the artifact is a claim without evidence"
    );
}

/// The parsers above, fed hand-written samples with the defect shape beside the correct one, so
/// a broken reader fails here rather than passing on the real files.
#[test]
fn the_close_out_parsers_read_the_shapes_they_are_given() {
    let sample_note = "# Note\n\n## 6. Reachability\n\n\
        | Feature | Where | Guard |\n|---|---|---|\n\
        | Page layout | View menu | `src/App.layout.test.tsx` › `switches layout` |\n\
        | Fit | View menu | `src/App.layout.test.tsx` › `fits the page` › `reads the fit` |\n\n\
        ## 7. Refusals\n\nnot a row\n\n\
        ## 8. Memory budget re-measured with facing layouts (P3.10.6)\n\n\
        | Measure | Bytes | MiB |\n|---|---|---|\n\
        | Render cache budget | 209715200 | 200.00 |\n\
        | Facing window, 6 pages, zoom 2.0, text | 748008 | 0.71 |\n\
        | broken row | not-a-number | 0.00 |\n\n\
        ## 9. End\n";
    let rows = reachability_rows(sample_note).expect("the sample has a reachability table");
    assert_eq!(rows.len(), 2, "the header and rule are not rows");
    assert_eq!(rows[0].0, "Page layout");
    assert_eq!(
        backticked(&rows[0].1),
        vec![
            "src/App.layout.test.tsx".to_string(),
            "switches layout".to_string()
        ]
    );
    assert_eq!(
        backticked(&rows[1].1).len(),
        3,
        "a cell may name several mounted tests, all backticked"
    );
    assert_eq!(
        backticked("a loose description with no ticks"),
        Vec::<String>::new(),
        "a guard cell with no backticked test names yields nothing, so the caller rejects it"
    );
    assert_eq!(
        reachability_rows("# no table here"),
        None,
        "a document without the section is `None`, not an empty table the caller could accept"
    );

    // The memory table: a malformed byte cell makes the whole parse `None`, so a damaged record
    // fails as unread instead of silently dropping the row.
    let clean = "## 8. Memory budget re-measured with facing layouts (P3.10.6)\n\n\
        | Measure | Bytes | MiB |\n|---|---|---|\n\
        | Render cache budget | 209715200 | 200.00 |\n\
        | Text page, zoom 2.0 | 124668 | 0.12 |\n";
    let parsed = memory_rows(clean).expect("the clean sample parses");
    assert_eq!(parsed.len(), 2);
    assert_eq!(memory_value(&parsed, "Text page, zoom 2.0"), Some(124668));
    assert_eq!(
        memory_rows("## 8. Memory budget re-measured\n\nnone\n"),
        None,
        "a section with no table rows is `None`, so deleting the table fails the guard"
    );
    assert_eq!(
        memory_rows(
            "## 8. Memory budget re-measured\n\n| Measure | Bytes | MiB |\n|---|---|---|\n| X | nope | 0.00 |\n"
        ),
        None,
        "a row whose byte cell is not a number makes the whole table `None`"
    );
    assert_eq!(parse_bytes("1,234"), Some(1234));

    let sample_plan = "## 1. Phase rows\n\n| Phase | Delivers |\n|---|---|\n\
        | **P3.9 — Signing** ✅ | ceremony |\n\
        | **P3.10 — View modes** | layouts |\n\n### closed\n\n| **P3.10 — not a row** |\n";
    assert!(plan_row(sample_plan, "P3.10")
        .expect("the row is found")
        .contains("layouts"));
    assert_eq!(
        plan_row(sample_plan, "P3.99"),
        None,
        "a missing row is `None`, not a neighbouring row"
    );
    assert_eq!(plan_row("no phase table", "P3.10"), None);

    let sample_notes = "## 1.9.0 — next\n\nnothing yet\n\n## 1.8.0 — view modes\n\nlayouts and fit\n\n## 1.7.0 — shell\n\n";
    assert_eq!(
        release_section(sample_notes, "1.8.0").as_deref(),
        Some("\nlayouts and fit\n\n"),
        "the release section stops at the next `## ` heading"
    );
    assert_eq!(release_section(sample_notes, "1.5.0"), None);
}
