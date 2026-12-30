//! P3.15.4 — the close-out record.
//!
//! The last row of P3.15 records facts that nothing else reads: the design note's Reachability
//! table names real tests in the tree; the phase row in `docs/P3-PLAN.md` states the built
//! status and the pending hand test (Q9); and `docs/RELEASE-NOTES.md` §1.13.0 says what the
//! phase delivers without claiming it was hand-tested. The version carriers are held by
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
/// `## ` heading. `None` when the section is absent, so a deleted section fails as unread.
fn markdown_section<'a>(text: &'a str, heading: &str) -> Option<&'a str> {
    let start = text.find(heading)?;
    let rest = &text[start..];
    let body_start = rest.find('\n')? + 1;
    let body = &rest[body_start..];
    let end = body.find("\n## ").unwrap_or(body.len());
    Some(&body[..end])
}

fn backticked_tokens(cell: &str) -> Vec<String> {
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

/// Parses one Reachability guard cell as `(file, title)` pairs separated by `;`, each pair
/// written `` `file` › `title` ``. A part without both backticked tokens makes the whole cell
/// `None`, so a loose description cannot be accepted as a guard.
fn reachability_pairs(cell: &str) -> Option<Vec<(String, String)>> {
    let mut pairs = Vec::new();
    for part in cell.split(';') {
        let (file_part, title_part) = part.split_once('›')?;
        let file = backticked_tokens(file_part);
        let title = backticked_tokens(title_part);
        if file.len() != 1 || title.len() != 1 {
            return None;
        }
        pairs.push((file[0].clone(), title[0].clone()));
    }
    (!pairs.is_empty()).then_some(pairs)
}

/// The `(feature, where, guard)` rows of the design note's Reachability table.
fn reachability_rows(note: &str) -> Option<Vec<(String, String, String)>> {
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
        rows.push((
            cells[0].to_string(),
            cells[1].to_string(),
            cells[2].to_string(),
        ));
    }
    (!rows.is_empty()).then_some(rows)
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

/// Whether `title` names a real test in `file`, read from the tree.
fn test_exists(root: &Path, file: &str, title: &str) -> bool {
    let path = root.join(file);
    let Ok(text) = std::fs::read_to_string(&path) else {
        return false;
    };
    if file.ends_with(".rs") {
        text.contains(&format!("fn {title}("))
    } else {
        text.contains(&format!("it(\"{title}\""))
    }
}

#[test]
fn p3_15_close_out_is_recorded_in_the_design_note_plan_and_release_notes() {
    let root = repo_root();
    let note = read(&root.join("docs/P3.15-accessibility-suite-DESIGN.md"));

    // The design note's own status and rows: all four rows landed and the phase awaits the
    // installer hand test (Q9); no row is left unchecked.
    let flat = collapse_ws(&note);
    assert!(
        flat.contains("all four rows landed"),
        "docs/P3.15-accessibility-suite-DESIGN.md must state that all four rows landed; the \
         status line is what a reader trusts for where the phase stands"
    );
    assert!(
        flat.contains("awaiting the installer hand test"),
        "docs/P3.15-accessibility-suite-DESIGN.md must say the phase awaits the installer hand \
         test (Q9); a green gate does not close a phase"
    );
    assert!(
        !flat.contains("designed, not started"),
        "docs/P3.15-accessibility-suite-DESIGN.md still says `designed, not started`"
    );
    for row in ["P3.15.1", "P3.15.2", "P3.15.3", "P3.15.4"] {
        assert!(
            note.lines()
                .any(|line| line.starts_with(&format!("- **[x] {row}"))),
            "docs/P3.15-accessibility-suite-DESIGN.md must mark {row} `[x]`"
        );
    }
    assert!(
        !note.lines().any(|line| line.starts_with("- **[ ] P3.15")),
        "docs/P3.15-accessibility-suite-DESIGN.md still carries an unchecked P3.15 row"
    );

    // §6 Reachability — every row names at least one real test in the tree.
    let rows = reachability_rows(&note).expect(
        "docs/P3.15-accessibility-suite-DESIGN.md no longer carries a `## 6. Reachability` \
         table",
    );
    for expected in [
        "Tags tree",
        "Reading order",
        "Autotag",
        "Accessibility checker",
        "Language, title and alt edits",
    ] {
        assert!(
            rows.iter()
                .any(|(feature, _, _)| feature.contains(expected)),
            "docs/P3.15-accessibility-suite-DESIGN.md §6 has no `{expected}` row"
        );
    }
    for (feature, _, guard) in &rows {
        let pairs = reachability_pairs(guard).unwrap_or_else(|| {
            panic!(
                "docs/P3.15-accessibility-suite-DESIGN.md §6 row `{feature}` guard must be \
                 written as `` `file` › `test title` `` pairs separated by `;`, got: {guard:?}"
            )
        });
        for (file, title) in &pairs {
            assert!(
                root.join(file).exists(),
                "docs/P3.15-accessibility-suite-DESIGN.md §6 row `{feature}` names a file that \
                 does not exist: {file}"
            );
            assert!(
                test_exists(&root, file, title),
                "docs/P3.15-accessibility-suite-DESIGN.md §6 row `{feature}` names `{title}`, \
                 but no such test exists in {file}"
            );
        }
    }
    let checker_row = rows
        .iter()
        .find(|(feature, _, _)| feature.contains("Accessibility checker"))
        .expect("the checker row was asserted above");
    let checker_pairs = reachability_pairs(&checker_row.2).expect("the row was parsed above");
    assert!(
        checker_pairs.iter().any(|(file, title)| {
            file == "src/App.accessibility.test.tsx"
                && title == "the checker lists its findings and the report is written"
        }),
        "the accessibility checker feature must name its mounted-App test in \
         src/App.accessibility.test.tsx; the row says {:?}",
        checker_row.2
    );
    let edits_row = rows
        .iter()
        .find(|(feature, _, _)| feature.contains("Language, title and alt edits"))
        .expect("the edits row was asserted above");
    let edits_pairs = reachability_pairs(&edits_row.2).expect("the row was parsed above");
    assert!(
        edits_pairs.iter().any(|(file, title)| {
            file == "src/App.accessibility.test.tsx"
                && title == "saves the pending language, title and alt edits in one new copy"
        }),
        "the language/title/alt edits feature must name its mounted-App test in \
         src/App.accessibility.test.tsx; the row says {:?}",
        edits_row.2
    );

    // docs/P3-PLAN.md — the P3.15 row records the delivered rows and the pending hand test.
    let plan = read(&root.join("docs/P3-PLAN.md"));
    let row = plan_row(&plan, "P3.15").expect("docs/P3-PLAN.md §1 carries a P3.15 row");
    for needle in ["1.13.0", "P3.15.4", "awaiting", "Q9"] {
        assert!(
            row.contains(needle),
            "docs/P3-PLAN.md's P3.15 row must state `{needle}` after the close-out"
        );
    }
    assert!(
        !row.contains("**Not started**")
            && !row.contains("are `[ ]`")
            && !row.contains("P3.15.3–P3.15.4 are"),
        "docs/P3-PLAN.md's P3.15 row still says rows are unchecked; all four have landed"
    );

    // docs/RELEASE-NOTES.md §1.13.0 — names every delivered feature and does not claim the
    // installer hand test has happened yet.
    let notes = read(&root.join("docs/RELEASE-NOTES.md"));
    let section = release_section(&notes, "1.13.0").expect(
        "docs/RELEASE-NOTES.md has no `## 1.13.0` section; the notes for the version about to \
         ship must exist",
    );
    let lower = section.to_lowercase();
    for (topic, needle) in [
        ("the tags tree", "tag tree"),
        ("reading order + reorder", "reading order"),
        ("autotag", "autotag"),
        ("the checker", "checker"),
        ("the HTML report", "html"),
        ("the /Lang and /Title edits", "language"),
        ("the alternate text edit", "alternate text"),
        ("the not-checked list", "not checked"),
    ] {
        assert!(
            lower.contains(needle),
            "docs/RELEASE-NOTES.md §1.13.0 never mentions {topic} (looked for {needle:?})"
        );
    }
    assert!(
        lower.contains("awaiting the installer hand test"),
        "docs/RELEASE-NOTES.md §1.13.0 must say the phase awaits the installer hand test (Q9)"
    );
    assert!(
        !lower.contains("hand-tested and closed"),
        "docs/RELEASE-NOTES.md §1.13.0 must not claim the installer was hand-tested (Q9)"
    );
    assert!(
        !lower.contains("remaining rows land"),
        "docs/RELEASE-NOTES.md §1.13.0 still says the remaining rows land; all four have landed"
    );
}

/// The parsers above, fed a written sample with the defect shape beside the correct one.
#[test]
fn the_close_out_parsers_read_the_shapes_they_are_given() {
    let sample_note = "# Note\n\n## 6. Reachability\n\n\
        | Feature | Where | Guard |\n|---|---|---|\n\
        | Tags tree | All tools → Accessibility check and tags | `src/App.accessibility.test.tsx` › `the accessibility panel shows` |\n\
        | Autotag | Autotag in the panel | `src/App.accessibility.test.tsx` › `autotag writes`; \
        `src-tauri/tests/accessibility.rs` › `autotag_tags` |\n\n\
        ## 7. Refusals\n\nnot a row\n";
    let rows = reachability_rows(sample_note).expect("the sample has a reachability table");
    assert_eq!(rows.len(), 2);
    assert_eq!(
        reachability_pairs(&rows[0].2),
        Some(vec![(
            "src/App.accessibility.test.tsx".to_string(),
            "the accessibility panel shows".to_string()
        )])
    );
    assert_eq!(
        reachability_pairs(&rows[1].2).map(|pairs| pairs.len()),
        Some(2),
        "a cell may name several `file › title` pairs separated by `;`"
    );
    assert_eq!(
        reachability_pairs("a loose description with no backticks"),
        None,
        "a guard cell without both backticked tokens must be refused"
    );
    assert_eq!(
        reachability_pairs("`src/App.tsx` no arrow here"),
        None,
        "a pair without `›` must be refused"
    );
    assert_eq!(reachability_rows("# no table here"), None);

    let sample_plan = "## 1. Phase rows\n\n| Phase | Delivers |\n|---|---|\n\
        | **P3.15 — Accessibility suite** | rows |\n\n### closed\n\n\
        | **P3.15 — not a row** |\n";
    assert!(plan_row(sample_plan, "P3.15")
        .expect("the row is found")
        .contains("rows"));
    assert_eq!(plan_row(sample_plan, "P3.14"), None);

    let sample_notes = "## 1.13.0 — next\n\nnothing yet\n\n## 1.12.0 — on-page\n\ninline\n\n\
        ## 1.11.0 — polish\n\nalternatives\n\n";
    assert_eq!(
        release_section(sample_notes, "1.12.0").as_deref(),
        Some("\ninline\n\n"),
        "the release section stops at the next `## ` heading"
    );
    assert_eq!(release_section(sample_notes, "1.10.0"), None);

    // A sample file check: the title must be an actual `it(...)` / `fn ...()` in the named file.
    let root = repo_root();
    assert!(!test_exists(
        &root,
        "src/App.accessibility.test.tsx",
        "a title that is not in the file"
    ));
    assert!(test_exists(
        &root,
        "src/App.accessibility.test.tsx",
        "the checker lists its findings and the report is written"
    ));
}
