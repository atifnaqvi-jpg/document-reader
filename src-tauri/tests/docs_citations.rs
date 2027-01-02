//! The programme's documents must not cite things that are not there, and must not still be
//! claiming a defect that was fixed.
//!
//! A design doc is the contract for a phase, and its §8 table is how the phase is judged. When
//! that table names a test that was renamed, or a helper that never existed, the doc stops
//! describing the code and starts describing an intention. That is the same class of defect as
//! a stale `ActualText`: plausible on the page, wrong when checked.
//!
//! It has already happened twice in this programme: the loop log records a citation to a test
//! that does not exist, and `shared_actualtext_is_reported_not_rewritten` was renamed to
//! `shared_actualtext_is_copied_before_it_is_rewritten` under ruling B-7 while §8 kept the old
//! name. Both survived review because nothing read the doc against the tree. Hence a test.
//!
//! `P2.7-REVIEW-OPEN-QUESTIONS.md` is an audit: §A quotes superseded identifiers *deliberately*,
//! as the record of what was wrong. Checking those against the tree would flag the record of the
//! bug as the bug, so retracted text is written `~~struck~~` and this guard skips struck spans.
//! Everything outside them is a live claim and is checked.

use std::collections::BTreeSet;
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

/// Every `.rs` file under the crate, so a citation can be looked up without git or a build map.
///
/// The guard excludes itself. Otherwise a token it merely *mentions* — such as the superseded
/// `t27_char_spacing_is_in_the_pen_walk` quoted in this header — would count as "present in the
/// tree" and the guard would pass on the strength of its own prose.
fn rust_sources() -> Vec<(PathBuf, String)> {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    // The frontend tree is scanned too. The design's acceptance table names "frontend" rows as well
    // as backend ones, and a name is not less real for living in `.ts`: while this list stopped at
    // Rust, a frontend acceptance test could neither satisfy nor violate the guard, so the table's
    // frontend half was unchecked -- a green pass over a claim nobody was testing.
    let mut files = Vec::new();
    let mut stack = vec![
        root.join("src"),
        root.join("tests"),
        root.parent().expect("src-tauri has a parent").join("src"),
    ];
    while let Some(path) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&path) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                stack.push(path);
            } else if path
                .extension()
                .is_some_and(|ext| ext == "rs" || ext == "ts" || ext == "tsx")
                && path
                    .file_name()
                    .is_some_and(|name| name != "docs_citations.rs")
            {
                let text = read(&path);
                files.push((path, text));
            }
        }
    }
    files
}

/// Every `.rs` stem in the crate, including `examples/`. A bare `x.rs` citation names a file
/// rather than a path, and the fixtures generator lives in `examples/`, so a stem set built from
/// `src/` and `tests/` alone would reject a correct citation.
fn crate_stems() -> BTreeSet<String> {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let mut stems = BTreeSet::new();
    let mut stack = vec![root.join("src"), root.join("tests"), root.join("examples")];
    while let Some(path) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&path) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                stack.push(path);
            } else if path.extension().is_some_and(|ext| ext == "rs") {
                if let Some(name) = path.file_name() {
                    stems.insert(name.to_string_lossy().into_owned());
                }
            }
        }
    }
    stems
}

/// The dependency crates a governed document is allowed to cite.
///
/// A design may legitimately describe a dependency's API — `pdfium-render`'s field accessors and
/// `lopdf`'s writer are the subject of P3.3, not incidental mentions — so a citation that resolves
/// against the crate source is as honest as one that resolves against this tree. Indexing every
/// dependency would mean reading hundreds of crates to check a handful of tokens; naming the cited
/// ones keeps the scan bounded (13.8 MB here) and makes widening it a deliberate act.
const CITED_CRATES: [&str; 2] = ["pdfium-render", "lopdf"];

/// Symbols a governed design names as tests or APIs **it intends to create**, with the document
/// that names them.
///
/// This is an exception list that invalidates itself: an entry is only allowed while the symbol is
/// absent. The moment the named test lands, the guard fails and demands the entry's removal, so the
/// list cannot rot into a permanent hole. It exists because a design is governed from the moment it
/// is written (§ `GOVERNED_DOCS`) and necessarily names acceptance tests that do not exist yet.
///
/// Empty since 2026-11-15 for the forms phase; repopulated 2026-11-20 by
/// `docs/P3.3a-fill-and-sign-DESIGN.md`, which is governed from the moment it is written and names
/// the acceptance tests its phase owes. Each entry is removed by this guard the moment its test
/// lands, so the list cannot rot into a permanent hole.
///
/// **Empty again since 2026-11-23.** The last entry was
/// `an_overlay_leaves_a_signed_documents_badge_unchanged`, which never landed *and never could*:
/// the row it named was amended by ruling (D-N6, "I will go with option a") to
/// `an_overlay_never_improves_a_signed_documents_badge`, and that test now exists. The old name was
/// removed rather than carried, because an entry whose test was renamed out from under it is not a
/// plan, it is a stale token that would have sat here forever. The design document no longer names
/// the old symbol either, so this is not an exemption running with nothing to exempt.
const PLANNED_SYMBOLS: [(&str, &str); 0] = [];

/// Symbols a governed document cites **in order to assert that they are absent**, with the reason
/// the absence is load-bearing.
///
/// A design that says "there is no `as_combo_box_field_mut`" is making an exact, checkable claim —
/// the claim that a field type is unreachable — and it is the opposite of a bad citation. Checking
/// it as if it were a citation of an existing symbol would demand the doc stop recording the gap
/// that shapes the phase. So the guard verifies the assertion rather than exempting it: the token
/// must still be absent, and the day a dependency supplies it the guard fails and says the
/// document's claim of unreachability is now wrong. That is a real check, not a hole in one.
const ASSERTED_ABSENT: [(&str, &str, &str); 1] = [(
    "as_combo_box_field_mut",
    "docs/P3.3-forms-DESIGN.md",
    "combo box and list box fields are unreachable for filling in pdfium-render 0.8.37",
)];

/// The version `Cargo.lock` pins for `name`, so a dependency citation is checked against the source
/// that actually builds rather than whichever version happens to sit in the registry cache.
fn locked_version(lock: &str, name: &str) -> Option<String> {
    let mut lines = lock.lines().peekable();
    while let Some(line) = lines.next() {
        if line.trim() != format!("name = \"{name}\"") {
            continue;
        }
        if let Some(version) = lines
            .peek()
            .and_then(|next| next.trim().strip_prefix("version = "))
        {
            return Some(version.trim_matches('"').to_string());
        }
    }
    None
}

/// Every `.rs` file of the cited dependencies, read from unpacked crate sources.
///
/// There is no `vendor/` directory in this repository and no cargo source replacement: the ground
/// truth is the registry cache that `cargo` itself unpacked, located through `CARGO_HOME`. The
/// default is overridden by `DOCS_CITATIONS_DEP_ROOTS` (colon-separated) purely so the mutation
/// tests can point the guard at a deliberately damaged copy instead of the shared cache.
fn dependency_sources() -> Vec<(PathBuf, String)> {
    let roots: Vec<PathBuf> = match std::env::var_os("DOCS_CITATIONS_DEP_ROOTS") {
        Some(paths) => std::env::split_paths(&paths).collect(),
        None => {
            let cargo_home = std::env::var_os("CARGO_HOME")
                .map(PathBuf::from)
                .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".cargo")))
                .unwrap_or_else(|| {
                    panic!(
                        "neither CARGO_HOME nor HOME is set, so crate sources cannot be located; \
                         a guard that cannot see the dependencies must not report success"
                    )
                });
            let lock = read(&PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("Cargo.lock"));
            let registry = cargo_home.join("registry/src");
            let mut found = Vec::new();
            for name in CITED_CRATES {
                let version = locked_version(&lock, name).unwrap_or_else(|| {
                    panic!("Cargo.lock does not pin `{name}`, which a governed doc cites")
                });
                let wanted = format!("{name}-{version}");
                let mut this_crate = None;
                if let Ok(shards) = std::fs::read_dir(&registry) {
                    for shard in shards.flatten() {
                        let candidate = shard.path().join(&wanted);
                        if candidate.is_dir() {
                            this_crate = Some(candidate);
                            break;
                        }
                    }
                }
                found.push(this_crate.unwrap_or_else(|| {
                    panic!(
                        "crate source for `{wanted}` is not unpacked under {}, so a citation to it \
                         cannot be checked; run `cargo fetch`",
                        registry.display()
                    )
                }));
            }
            found
        }
    };

    let mut files = Vec::new();
    let mut stack: Vec<PathBuf> = roots;
    while let Some(path) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&path) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                stack.push(path);
            } else if path.extension().is_some_and(|ext| ext == "rs") {
                let text = read(&path);
                files.push((path, text));
            }
        }
    }
    files
}

/// Whether `token` is an identifier the tree or a cited dependency actually contains.
///
/// A dependency match requires the token to appear as a whole word, so `set_value` is not satisfied
/// by `set_value_impl` and a citation cannot be rescued by a longer name that merely contains it.
fn token_is_present(token: &str, tree: &[(PathBuf, String)], deps: &[(PathBuf, String)]) -> bool {
    let holds = |(_, source): &(PathBuf, String)| {
        source.match_indices(token).any(|(at, _)| {
            let before = source[..at].chars().next_back();
            let after = source[at + token.len()..].chars().next();
            let wordish = |c: Option<char>| c.is_some_and(|c| c.is_alphanumeric() || c == '_');
            !wordish(before) && !wordish(after)
        })
    };
    tree.iter().any(holds) || deps.iter().any(holds)
}

/// Whether `cited` names a file inside a cited dependency, compared as a path suffix.
///
/// A design writes `checkbox.rs` or `pdf/document/page/field/private.rs` rather than the absolute
/// registry path, so the citation is honest when some dependency file ends with those components.
/// Matching on components rather than on a string keeps `field.rs` from being satisfied by
/// `a_field.rs`.
fn dependency_holds_path(cited: &str, deps: &[(PathBuf, String)]) -> bool {
    let components: Vec<&str> = cited.split('/').filter(|s| !s.is_empty()).collect();
    // `.../field/checkbox.rs` abbreviates an elided prefix, so the claim it makes is exactly that
    // some dependency file *ends* with the components after the ellipsis. Anything before it is
    // dropped rather than treated as a directory literally named `...`.
    let wanted: Vec<&str> = match components.iter().rposition(|c| *c == "...") {
        Some(at) => components[at + 1..].to_vec(),
        None => components,
    };
    if wanted.is_empty() {
        return false;
    }
    deps.iter().any(|(path, _)| {
        let actual: Vec<&str> = path
            .components()
            .filter_map(|c| c.as_os_str().to_str())
            .collect();
        actual.len() >= wanted.len() && actual[actual.len() - wanted.len()..] == wanted[..]
    })
}

/// Byte spans covered by `~~…~~`, paired outermost-first. An unclosed `~~` yields no span, so a
/// typo cannot silently exempt the rest of a document.
fn strikethrough_spans(text: &str) -> Vec<(usize, usize)> {
    let mut spans = Vec::new();
    let mut open = None;
    let mut cursor = 0;
    while let Some(found) = text[cursor..].find("~~") {
        let at = cursor + found;
        match open.take() {
            None => open = Some(at),
            Some(start) => spans.push((start, at + 2)),
        }
        cursor = at + 2;
    }
    spans
}

/// What a document says, split by whether it still says it.
#[derive(Default)]
struct Citations {
    /// Tokens in ordinary prose: claims about the tree, and they must resolve.
    live: BTreeSet<String>,
    /// Tokens inside `~~…~~`: retracted, kept only as the audit record.
    retracted: BTreeSet<String>,
}

/// Every backticked token the document contains, split into live and retracted.
fn cited_tokens(text: &str) -> Citations {
    let spans = strikethrough_spans(text);
    let mut found = Citations::default();
    let mut cursor = 0;
    while let Some(open) = text[cursor..].find('`') {
        let at = cursor + open;
        let after = &text[at + 1..];
        let Some(close) = after.find('`') else { break };
        let token = &after[..close];
        cursor = at + 1 + close + 1;
        let struck = spans.iter().any(|(start, end)| at >= *start && at < *end);
        if struck {
            found.retracted.insert(token.to_string());
        } else {
            found.live.insert(token.to_string());
        }
    }
    found
}

/// Backticked tokens that look like a Rust identifier or a test name: snake_case with at least
/// `min_segments` underscore-separated segments. Two segments are enough for the resolution
/// check because they are as often real functions (`split_at`, `save_edits`) as file stems; the
/// §8 check needs three, because its first cells also name test files (`textedit_gates`).
fn cited_identifiers(text: &str, min_segments: usize) -> Citations {
    let all = cited_tokens(text);
    let keep = |token: &str| {
        let mut segments = token.split('_');
        if segments.clone().count() < min_segments {
            return false;
        }
        if !token
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
        {
            return false;
        }
        segments.next().is_some_and(|s| !s.is_empty()) && !token.ends_with('_')
    };
    Citations {
        live: all.live.into_iter().filter(|t| keep(t)).collect(),
        retracted: all.retracted.into_iter().filter(|t| keep(t)).collect(),
    }
}

/// Backticked repository paths: a promise that a file sits at that path. A bare `x.rs` is a
/// stem rather than a path, so it only has to name a file somewhere in the crate.
fn cited_paths(text: &str) -> Citations {
    let all = cited_tokens(text);
    let keep = |token: &str| {
        token.starts_with("docs/") || token.starts_with("src-tauri/") || token.ends_with(".rs")
    };
    Citations {
        live: all.live.into_iter().filter(|t| keep(t)).collect(),
        retracted: all.retracted.into_iter().filter(|t| keep(t)).collect(),
    }
}

/// The documents that make claims about the shipped body and the programme: the phase contract,
/// the audit that supersedes the plan, the plan itself, the review whose §A is the record, and
/// every P3 phase design.
///
/// A P3 design is governed **from the moment it is written, not from the moment it is
/// implemented**. Its decisions table is the contract a later phase is judged against, and its
/// §1 facts are claims about this tree; a design that cites a module it intends to create, or a
/// crate API that moved, is wrong before a line of code exists. `docs/P3.1-annotations-DESIGN.md`
/// is the case in point: writing it turned up that `docs/P2-DESIGN.md` F1 had overstated the
/// `pub(crate)` boundary, which is exactly the drift this list is here to catch.
const GOVERNED_DOCS: [&str; 30] = [
    "docs/P3.18-UX-REVIEW-FIXES-DESIGN.md",
    "docs/P3.17-branding-DESIGN.md",
    "docs/P3.16-document-production-DESIGN.md",
    "docs/P3.15-accessibility-suite-DESIGN.md",
    "docs/P3.14-on-page-text-editing-DESIGN.md",
    "docs/P3.13-text-editing-polish-DESIGN.md",
    "docs/P3.12-forms-leftovers-DESIGN.md",
    "docs/P3.11-reading-comfort-DESIGN.md",
    "docs/P3.10-view-modes-DESIGN.md",
    "docs/P2.7-U-3-page-op-undo-DESIGN.md",
    "docs/P3.8.6-selection-menu-DESIGN.md",
    "docs/P3.8.5-per-page-image-only-DESIGN.md",
    "docs/P3.8.4-recognition-layer-DESIGN.md",
    "docs/P3.8.3-invisible-text-layer-DESIGN.md",
    "docs/P3.8.2-coordinate-mapping-DESIGN.md",
    "docs/P3.8.1-statement-DESIGN.md",
    "docs/P3.4-ORGANIZE-COMPRESS-DESIGN.md",
    "docs/P3.3a-fill-and-sign-DESIGN.md",
    "docs/P3.3-forms-DESIGN.md",
    "docs/P3.2-protect-redact-signatures-DESIGN.md",
    "docs/P3.2-FACTS-cms-signing.md",
    "docs/P3-rename-housekeeping-DESIGN.md",
    "docs/P3.1-annotations-DESIGN.md",
    "docs/P2.7.1-mcid-DESIGN.md",
    "docs/P2.7.4-transform-DESIGN.md",
    "docs/P2.7.3-xobject-DESIGN.md",
    "docs/P2.7-STOCK-TAKE.md",
    "docs/P2.7-REVIEW-OPEN-QUESTIONS.md",
    "docs/P2.7-TEXT-EDITING-PARITY-PLAN.md",
    "docs/P2.8-reflow-DESIGN.md",
];

#[test]
fn docs_cite_only_identifiers_that_exist() {
    let root = repo_root();
    let sources = rust_sources();
    let deps = dependency_sources();
    let mut unresolved = Vec::new();

    for doc in GOVERNED_DOCS {
        let text = read(&root.join(doc));
        for token in cited_identifiers(&text, 2).live {
            if PLANNED_SYMBOLS
                .iter()
                .any(|(symbol, owner)| *symbol == token && *owner == doc)
            {
                // Allowed only while genuinely absent — see `PLANNED_SYMBOLS`. If the design's name
                // for a future test has since appeared, the exemption is dead and must be removed,
                // otherwise it silently covers a symbol that no longer needs covering.
                assert!(
                    !token_is_present(&token, &sources, &deps),
                    "{doc} names `{token}` as a planned symbol, but it now exists; remove its \
                     `PLANNED_SYMBOLS` entry so the guard checks it like any other citation"
                );
                continue;
            }
            if let Some((_, _, because)) = ASSERTED_ABSENT
                .iter()
                .find(|(symbol, owner, _)| *symbol == token && *owner == doc)
            {
                // The document claims this symbol does not exist. Verify the claim instead of
                // exempting it: if a dependency now supplies the symbol, the doc's reasoning is
                // obsolete and the guard must say so rather than let the claim stand.
                assert!(
                    !token_is_present(&token, &sources, &deps),
                    "{doc} asserts `{token}` is absent because {because}, but it now exists; the \
                     document's claim is obsolete and its `ASSERTED_ABSENT` entry must go"
                );
                continue;
            }
            let present = token_is_present(&token, &sources, &deps)
                || root
                    .join("src-tauri/tests")
                    .join(format!("{token}.rs"))
                    .exists()
                || root
                    .join("src-tauri/examples")
                    .join(format!("{token}.rs"))
                    .exists()
                || dependency_holds_path(&format!("{token}.rs"), &deps);
            if !present {
                unresolved.push(format!("{doc}: `{token}`"));
            }
        }
    }

    assert!(
        unresolved.is_empty(),
        "these documents cite identifiers the tree does not contain, so they describe an \
         intention rather than the code (a deliberately quoted defect belongs inside ~~…~~):\n  {}",
        unresolved.join("\n  ")
    );
}

/// The source extensions a line-number pointer may name. A pointer like `file.rs:901` cannot be
/// checked and goes stale the moment a line is added above it, and the guard used to test only
/// `.rs:` and `.md:` — so a `.ts:` and a `.lock:` pointer both drifted while it stayed green:
/// `src/api/invoke.ts:374` was `getPageTextRuns` and is now `extractPages` (the real one is at
/// 500), and `Cargo.lock:5230` was the `windows` package and is now a blank line (it is at 5937).
const LINE_POINTER_EXTENSIONS: [&str; 15] = [
    ".rs:", ".md:", ".ts:", ".tsx:", ".js:", ".jsx:", ".lock:", ".toml:", ".json:", ".yml:",
    ".yaml:", ".css:", ".sh:", ".py:", ".csv:",
];

/// The first `<file><ext>:<digits>` pointer on `line`, cut from the start of the file name to the
/// last digit so a report names the whole pointer rather than the bare suffix.
///
/// Matched on the extension list rather than on any `:digits`, because a document legitimately
/// contains `1:1` (a scale), `2026-09-27T00:01:39` (a timestamp) and `P2.7.5`/`0.8.0` (versions):
/// a guard that flagged those would fail on correct prose and invite its own widening.
fn line_number_pointer(line: &str) -> Option<&str> {
    for suffix in LINE_POINTER_EXTENSIONS {
        let mut from = 0;
        while let Some(found) = line[from..].find(suffix) {
            let at = from + found;
            let after = at + suffix.len();
            if line[after..].starts_with(|c: char| c.is_ascii_digit()) {
                let start = line[..at]
                    .rfind(|c: char| {
                        !(c.is_alphanumeric() || c == '_' || c == '/' || c == '.' || c == '-')
                    })
                    .map(|i| i + 1)
                    .unwrap_or(0);
                let digits = line[after..]
                    .chars()
                    .take_while(|c| c.is_ascii_digit())
                    .count();
                return Some(&line[start..after + digits]);
            }
            from = after;
        }
    }
    None
}

/// A `file.rs:901` pointer is a citation that cannot be checked and is wrong after the next
/// edit that adds or removes a line above it. Both such pointers in these documents had already
/// drifted (one landed on `.first()`, the other on a struct field), which is exactly what makes
/// them worse than no pointer at all: they look verifiable.
///
/// The same is true of `.md:95`, and of every other extension that can carry one. This guard once
/// tested `.rs:` and `.md:` alone, and that narrowness is how a `.ts:` and a `.lock:` pointer both
/// went stale unnoticed — the same defect the guard exists to prevent, hiding in the one place it
/// did not look.
#[test]
fn governed_docs_point_at_symbols_not_line_numbers() {
    let root = repo_root();
    let mut offenders = Vec::new();
    for doc in GOVERNED_DOCS {
        let text = read(&root.join(doc));
        for (index, line) in text.lines().enumerate() {
            if let Some(pointer) = line_number_pointer(line) {
                offenders.push(format!("{doc}:{} — `{pointer}`", index + 1));
            }
        }
    }
    assert!(
        offenders.is_empty(),
        "cite a symbol instead of a line number; a line number is stale by construction:\n  {}",
        offenders.join("\n  ")
    );
}

/// The pointer parser, fed both shapes deliberately: the pointers the guard must catch and the
/// prose it must leave alone. Without the second half a parser that flagged every `:digits` would
/// pass on a clean tree while failing correct documents, and the temptation would be to exempt the
/// false positives rather than fix the parser.
#[test]
fn the_line_number_pointer_parser_reads_the_shapes_it_is_given() {
    // Caught — the two that drifted, plus the shapes already covered.
    assert_eq!(
        line_number_pointer("is already an invoke (`src/api/invoke.ts:374`) returning"),
        Some("src/api/invoke.ts:374"),
        "a `.ts:` pointer must be caught; this one went stale while the guard tested `.rs:`/`.md:`"
    );
    assert_eq!(
        line_number_pointer("at the versions listed in `Cargo.lock:5230+`."),
        Some("Cargo.lock:5230"),
        "a `.lock:` pointer must be caught; this one went stale while the guard tested `.rs:`/`.md:`"
    );
    assert_eq!(
        line_number_pointer("calls `revert` (`textedit.rs:2515`) before mutating"),
        Some("textedit.rs:2515")
    );
    assert_eq!(
        line_number_pointer("see `README.md:211`"),
        Some("README.md:211")
    );

    // Left alone — legitimate prose the guard must not flag.
    assert_eq!(line_number_pointer("drawn at 1:1 scale"), None);
    assert_eq!(
        line_number_pointer("the timestamp 2026-09-27T00:01:39"),
        None
    );
    assert_eq!(line_number_pointer("phase P2.7.5 shipped at 0.8.0"), None);
    assert_eq!(line_number_pointer("e.g. `x` and `y`"), None);
}

/// A backticked `docs/….md` is a promise that the file is at that path. Two of these documents
/// are the record of a rename (ruling B-1 turned `P2.7-ADOBE-PARITY-PLAN.md` into
/// `P2.7-TEXT-EDITING-PARITY-PLAN.md`), so the old name survives only where it is struck.
#[test]
fn governed_docs_cite_only_paths_that_exist() {
    let root = repo_root();
    let stem_names = crate_stems();
    let deps = dependency_sources();
    let mut missing = Vec::new();
    let crate_root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    for doc in GOVERNED_DOCS {
        let text = read(&root.join(doc));
        for path in cited_paths(&text).live {
            let present = if path.contains('/') {
                // Paths in a crate-level design doc are written against the crate root
                // (`examples/x.rs`) as often as against the repository root (`docs/y.md`), and a
                // citation into the crate's own modules (`editor/save.rs`) is written against
                // neither — it is src-root relative.
                root.join(&path).exists()
                    || crate_root.join(&path).exists()
                    || crate_root.join("src").join(&path).exists()
                    || dependency_holds_path(&path, &deps)
            } else {
                stem_names.contains(&path) || dependency_holds_path(&path, &deps)
            };
            if !present {
                missing.push(format!("{doc}: `{path}`"));
            }
        }
    }
    assert!(
        missing.is_empty(),
        "these documents promise a file at a path that does not hold one:\n  {}",
        missing.join("\n  ")
    );
}

/// A bare `x.rs` citation is resolved against the stem set, and the design docs cite the
/// fixture generator without a directory. If the scan skipped `examples/`, that citation would
/// be reported as promising a file that does not exist — a false positive that invites widening
/// the exemption instead of the scan.
#[test]
fn a_bare_stem_from_the_examples_directory_resolves() {
    let stems = crate_stems();
    assert!(
        stems.contains("make_p24_fixtures.rs"),
        "the stem set must cover `examples/`, or a correct citation is reported missing; it holds \
         {} stems",
        stems.len()
    );
}

/// §A of the review is a table of defects. Each row must say what became of its defect: fixed,
/// closed, superseded, open, or retracted. A row left in the present tense ("Claims `Ts` is
/// tracked") reads as a live defect long after the fix shipped, which is how the stock take kept
/// reporting shipped work as outstanding.
#[test]
fn every_recorded_defect_states_its_disposition() {
    const MARKERS: [&str; 5] = [
        "**Fixed",
        "**Closed",
        "**Open",
        "**Superseded",
        "**Retracted",
    ];

    let text = read(&repo_root().join("docs/P2.7-REVIEW-OPEN-QUESTIONS.md"));
    let section = text
        .split("## A.")
        .nth(1)
        .and_then(|rest| rest.split("\n## ").next())
        .expect("the review must still have an §A defect table");

    let mut rows = 0;
    let mut silent = Vec::new();
    for line in section.lines() {
        let Some(rest) = line.strip_prefix("| A-") else {
            continue;
        };
        rows += 1;
        let id = format!("A-{}", rest.split('|').next().unwrap_or("?").trim());
        let problem = line.split('|').nth(3).unwrap_or("");
        if !MARKERS.iter().any(|marker| problem.contains(marker)) && !line.contains("~~") {
            silent.push(format!("{id}: {}", problem.trim()));
        }
    }

    assert!(
        rows > 0,
        "§A parsing found no defect rows; the table's shape changed and this guard is now blind"
    );
    assert!(
        silent.is_empty(),
        "these §A rows do not say whether their defect is fixed, so they read as live \
         defects:\n  {}",
        silent.join("\n  ")
    );
}

/// The strikethrough exemption is the whole basis for checking the audit's live claims, so it is
/// tested directly rather than inferred from the documents. A matcher that exempted everything
/// would make the citation test pass while checking nothing; one that exempted nothing would
/// flag the record of the bug as the bug.
#[test]
fn a_struck_citation_is_retracted_but_an_unstruck_one_is_live() {
    let retracted = cited_identifiers("~~`t27_char_spacing_is_in_the_pen_walk`~~", 3);
    assert!(
        retracted.live.is_empty(),
        "struck text is retracted, not claimed: {:?}",
        retracted.live
    );
    assert_eq!(retracted.retracted.len(), 1);

    let both = cited_identifiers(
        "~~`t27_char_spacing_is_in_the_pen_walk`~~ replaced by \
         `char_spacing_advances_the_tj_pen`",
        3,
    );
    assert!(both.live.contains("char_spacing_advances_the_tj_pen"));
    assert!(!both.live.contains("t27_char_spacing_is_in_the_pen_walk"));

    let unclosed = cited_identifiers("~~`t27_char_spacing_is_in_the_pen_walk`", 3);
    assert!(unclosed
        .live
        .contains("t27_char_spacing_is_in_the_pen_walk"));
}

/// §8 of the design doc is the phase's acceptance table. Every test it names has to be a test
/// that runs, otherwise the phase can "pass" a table nobody executes.
///
/// Each phase doc has its own acceptance table, and both tables are the contract for their
/// phase, so both are checked.
#[test]
fn the_design_doc_acceptance_table_names_tests_that_exist() {
    let root = repo_root();
    let sources = rust_sources();
    let mut named: Vec<String> = Vec::new();
    let mut missing: Vec<String> = Vec::new();

    for (doc, section_head, section_end) in [
        (
            "docs/P2.7.1-mcid-DESIGN.md",
            "## 8. Acceptance tests",
            "## 9.",
        ),
        ("docs/P2.7.3-xobject-DESIGN.md", "## 8. Tests", "\n## "),
    ] {
        let text = read(&root.join(doc));
        let section = text
            .split(section_head)
            .nth(1)
            .and_then(|rest| rest.split(section_end).next())
            .unwrap_or_else(|| panic!("{doc} must still have an §8 acceptance table"));

        let mut found_here = 0;
        for line in section.lines() {
            let Some(first_cell) = line.strip_prefix('|') else {
                continue;
            };
            let first_cell = first_cell.split('|').next().unwrap_or("");
            for token in cited_identifiers(first_cell, 3).live {
                let is_test = sources
                    .iter()
                    .any(|(_, source)| source.contains(&format!("fn {token}")));
                if !is_test {
                    missing.push(format!("{doc}: `{token}`"));
                }
                named.push(token);
                found_here += 1;
            }
        }
        assert!(
            found_here > 0,
            "{doc} §8 parsing found no test names; the table's shape changed and the guard is blind"
        );
    }

    assert!(
        missing.is_empty(),
        "§8 names tests that do not exist: {missing:?} (it names {named:?})"
    );
}

/// The stock take says it supersedes the parity plan, so its status rows are the authority on
/// what shipped. `Ts` is the row that went stale: it was written before T-1 landed and still
/// says the rise is absent, while `TextMatrixWalk` handles it.
#[test]
fn the_stock_take_agrees_with_the_code_on_text_rise() {
    let sources = rust_sources();
    let handles_rise = sources
        .iter()
        .any(|(path, source)| path.ends_with("textlocate.rs") && source.contains("\"Ts\" =>"));

    let stock_take = read(&repo_root().join("docs/P2.7-STOCK-TAKE.md"));
    let claims_absent = stock_take.lines().any(|line| {
        let mentions_rise = line.contains("`Ts`");
        let claims_missing = [("**Not done**"), ("**Missing**"), ("→ absent")]
            .iter()
            .any(|marker| line.contains(marker));
        mentions_rise && claims_missing
    });

    assert!(
        !(handles_rise && claims_absent),
        "the stock take claims `Ts` is absent while `TextMatrixWalk` handles it; an audit that \
         is older than the code it audits is how a shipped gap stays on the list"
    );
}
