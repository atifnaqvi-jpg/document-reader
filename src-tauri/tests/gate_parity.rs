//! `scripts/ralph/gate.sh` and `.github/workflows/ci.yml` are two hand-kept lists of the same
//! checks, and they have drifted twice. `cargo fmt --check` was in CI and absent from the gate
//! until `144f65c`, so `714f2a9` passed the gate and failed CI on formatting alone. Clippy ran
//! without `-D warnings` in the gate until `dfb8549` — the same failure in a smaller size, where
//! a warning passes locally and fails CI. Neither drift was detected; both were found by
//! looking. That is what this guard is for.
//!
//! Literal equality between the two lists is not available, and pretending otherwise would be a
//! guard that tests the shape of its own reading:
//!
//! * the jobs run on different platforms, and CI installs Tauri's system libraries before
//!   anything compiles — setup, not a check, and this machine already has them;
//! * `cargo check --target x86_64-pc-windows-msvc`, `scripts/fetch-pdfium.ps1` and the
//!   PDFium-on-Windows steps cannot run on this aarch64 box, and `--include-ignored` here uses
//!   a different library that CI is explicitly told never to fetch on Linux;
//! * CI's `Tests` step is a shell script with count floors embedded in it, not a command the
//!   gate could contain. The gate expresses that check as two pinned shapes instead.
//!
//! So the correspondence is *declared*: every `run:` command in `ci.yml` is either executed by
//! `gate.sh` or named in gate.sh's `ci-exemptions` block with a reason and the command that
//! covers it. A new CI step fails this test until someone decides which it is, which is the
//! property that matters — the drift becomes a decision instead of an omission.
//!
//! The exemption's `covers:` field is asserted too, so an excuse cannot outlive the gate command
//! it claims: delete `npx tsc --noEmit` and the `npm run build` entry fails instead of quietly
//! excusing the loss.

use std::path::PathBuf;

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("src-tauri must have a parent directory")
        .to_path_buf()
}

fn read(relative: &str) -> String {
    let path = repo_root().join(relative);
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("cannot read {}: {e}", path.display()))
}

fn normalize(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn unquote(value: &str) -> String {
    value.trim().trim_matches(['"', '\'']).to_string()
}

#[derive(Debug)]
struct Step {
    job: String,
    name: String,
    command: String,
}

/// The `run:` command of every step in every job, whitespace-collapsed. Steps with no `run:`
/// (`uses:` actions) are not checks and are dropped.
fn ci_steps(text: &str) -> Vec<Step> {
    let mut steps: Vec<Step> = Vec::new();
    let mut job = String::new();
    let mut in_jobs = false;
    let mut current: Option<(String, String)> = None;

    fn finish(steps: &mut Vec<Step>, job: &str, current: Option<(String, String)>) {
        if let Some((name, command)) = current {
            if !command.is_empty() {
                steps.push(Step {
                    job: job.to_string(),
                    name,
                    command,
                });
            }
        }
    }

    let mut lines = text.lines().peekable();
    while let Some(raw) = lines.next() {
        let trimmed = raw.trim_start();
        if trimmed.trim().is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let indent = raw.len() - trimmed.len();
        let item = trimmed.trim_end();

        if indent == 0 {
            in_jobs = item == "jobs:";
            continue;
        }
        if !in_jobs {
            continue;
        }
        if indent == 2 && item.ends_with(':') {
            finish(&mut steps, &job, current.take());
            job = item.trim_end_matches(':').to_string();
            continue;
        }
        if indent == 6 && item.starts_with("- ") {
            finish(&mut steps, &job, current.take());
            let rest = item[2..].trim_start();
            current = Some(if let Some(value) = rest.strip_prefix("run:") {
                (String::new(), command_body(value, &mut lines))
            } else if let Some(value) = rest.strip_prefix("name:") {
                (unquote(value), String::new())
            } else {
                (String::new(), String::new())
            });
            continue;
        }
        let Some((name, command)) = current.as_mut() else {
            continue;
        };
        if indent == 8 {
            if let Some(value) = item.strip_prefix("name:") {
                *name = unquote(value);
            } else if let Some(value) = item.strip_prefix("run:") {
                *command = command_body(value, &mut lines);
            }
        }
    }
    finish(&mut steps, &job, current);
    steps
}

/// A `run:` value, either inline or a YAML block scalar. The block's own lines sit deeper than
/// the `run:` key (indent 8), so anything at or above that indent ends it.
fn command_body<'a, I: Iterator<Item = &'a str>>(
    value: &str,
    lines: &mut std::iter::Peekable<I>,
) -> String {
    let value = value.trim();
    if !matches!(value, "|" | "|-" | ">" | ">-") {
        return normalize(value);
    }
    let mut body: Vec<&str> = Vec::new();
    while let Some(next) = lines.peek() {
        let trimmed = next.trim();
        if trimmed.is_empty() {
            body.push("");
            lines.next();
            continue;
        }
        if next.len() - next.trim_start().len() <= 8 {
            break;
        }
        body.push(trimmed);
        lines.next();
    }
    normalize(&body.join("\n"))
}

#[derive(Debug)]
struct Exemption {
    command: String,
    covers: String,
    reason: String,
}

const EXEMPTIONS_OPEN: &str = ">>> ci-exemptions";
const EXEMPTIONS_CLOSE: &str = "<<< ci-exemptions";

/// The block in `gate.sh` naming the CI checks this gate does not run. One entry per line:
///
/// ```text
/// # ci-exempt: <ci.yml command> ;; covers: <command this file runs, or none> ;; <reason>
/// ```
fn gate_exemptions(text: &str) -> Vec<Exemption> {
    let mut out = Vec::new();
    let mut inside = false;
    for raw in text.lines() {
        let line = raw.trim();
        let comment = line.strip_prefix('#').map(str::trim);
        if comment.is_some_and(|c| c.starts_with(EXEMPTIONS_CLOSE)) {
            inside = false;
            continue;
        }
        if comment.is_some_and(|c| c.starts_with(EXEMPTIONS_OPEN)) {
            inside = true;
            continue;
        }
        if !inside {
            continue;
        }
        let body = comment
            .unwrap_or_else(|| panic!("the ci-exemptions block may hold only comments: {line:?}"))
            .trim();
        if body.is_empty() {
            continue;
        }
        let body = body
            .strip_prefix("ci-exempt:")
            .map(str::trim)
            .unwrap_or_else(|| {
                panic!("every line in the ci-exemptions block must start `ci-exempt:`: {line:?}")
            });
        let mut fields = body.splitn(3, ";;").map(str::trim);
        let command = fields.next().unwrap_or_default();
        let covers = fields.next().unwrap_or_default();
        let reason = fields.next().unwrap_or_default();
        assert!(
            !command.is_empty(),
            "an exemption names no ci.yml command: {line:?}"
        );
        assert!(
            !reason.is_empty(),
            "an exemption without a reason is an omission wearing a decision's clothes: {line:?}"
        );
        let covers = covers
            .strip_prefix("covers:")
            .unwrap_or_else(|| {
                panic!("the middle field of an exemption must be `covers: <command>`: {line:?}")
            })
            .trim();
        out.push(Exemption {
            command: normalize(command),
            covers: normalize(covers),
            reason: reason.to_string(),
        });
    }
    out
}

/// The commands `gate.sh` actually executes. Comment lines are dropped, because the exemption
/// block is made of them and an excuse must not be able to satisfy its own claim. Message lines
/// (`log`, `fail`, `printf`, `echo`) are dropped too: `log "gate: cargo fmt --check"` names the
/// check it is about to run, and if that string counted as the check, deleting the run and
/// leaving the message would pass — the "a value that is still satisfied by the defect" shape.
fn gate_commands(text: &str) -> String {
    text.lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .filter(|line| {
            let first = line.split_whitespace().next().unwrap_or("");
            !matches!(first, "log" | "fail" | "printf" | "echo" | "set")
        })
        .map(normalize)
        .collect::<Vec<_>>()
        .join("\n")
}

/// The first fenced code block after a Markdown heading, as its non-comment lines, each
/// whitespace-collapsed. The fenced block is the documented gate; the surrounding prose is not,
/// and that distinction is load-bearing. A prose mention of `cargo fmt --check` (the loop README
/// once said it was *absent* from the gate) must not be able to satisfy an assertion that the
/// gate lists it -- otherwise "the file mentions the command" passes against a document that
/// says the opposite.
fn documented_block(text: &str, heading: &str) -> Vec<String> {
    let start = text
        .find(heading)
        .unwrap_or_else(|| panic!("no heading {heading:?} in this document"));
    let after = &text[start..];
    let open = after
        .find("```")
        .unwrap_or_else(|| panic!("no fenced block after {heading:?}"));
    let body_start = after[open + 3..]
        .find('\n')
        .map(|i| open + 3 + i + 1)
        .unwrap_or(open + 3);
    let close = after[body_start..]
        .find("```")
        .unwrap_or_else(|| panic!("unclosed fence after {heading:?}"));
    after[body_start..body_start + close]
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .map(normalize)
        .collect()
}

/// Everything wrong with the declared correspondence. Kept separate from the files it reads so
/// that a crafted sample can show it reporting each defect, rather than a broken parser
/// returning `[]` and being indistinguishable from a clean tree.
fn problems(steps: &[Step], gate: &str, exemptions: &[Exemption]) -> Vec<String> {
    let mut problems = Vec::new();

    for (index, first) in exemptions.iter().enumerate() {
        for second in exemptions.iter().skip(index + 1) {
            let (short, long) = if first.command.len() <= second.command.len() {
                (&first.command, &second.command)
            } else {
                (&second.command, &first.command)
            };
            if short != long && long.starts_with(short.as_str()) {
                problems.push(format!(
                    "exemption {short:?} is a prefix of {long:?}; the allow-list must name \
                     checks, not wildcards"
                ));
            }
        }
        if !steps
            .iter()
            .any(|step| step.command.starts_with(&first.command))
        {
            problems.push(format!(
                "exemption {:?} names no `run:` command in ci.yml; it has outlived the step it \
                 excused (its recorded reason was {:?})",
                first.command, first.reason
            ));
        }
        if first.covers != "none" && !gate.contains(&first.covers) {
            problems.push(format!(
                "exemption {:?} says {:?} covers it, but gate.sh does not run that command",
                first.command, first.covers
            ));
        }
    }

    for step in steps {
        if gate.contains(&step.command) {
            continue;
        }
        if exemptions
            .iter()
            .any(|exemption| step.command.starts_with(&exemption.command))
        {
            continue;
        }
        problems.push(format!(
            "ci.yml job `{}` step {:?} runs a command gate.sh does not run and no exemption \
             names: {:?}",
            step.job, step.name, step.command
        ));
    }

    problems
}

#[test]
/// **The two Windows workflows must run the tests under the same environment.**
///
/// `ci.yml` and `release-windows.yml` both run `cargo test` on the same target, and a test that
/// depends on an environment variable passes in one and fails in the other. That is not
/// hypothetical: `QPDF_EXE` and `QPDF_DLL_DIR` were added to `ci.yml` and not to the release
/// workflow, so CI went green at `4e98ae5` and release run `47376671742` failed the same three
/// row_9 tests with "the bundled sidecar is missing from target\\debug\\deps\\qpdf.exe".
///
/// It is the same shape as the drift the rest of this file guards: two hand-kept lists that must
/// agree, disagreeing silently. The asymmetry is specific and worth naming -- CI is where a new
/// test is debugged, so it gets the fix first, and the release path is exercised rarely enough
/// that its absence is not noticed until an installer is needed. The installer is the artifact
/// the user hand-tests, so that is precisely the path that must not rot.
///
/// Asserted as set equality of the `env:` keys on every test-running step in both files. A
/// variable that only one needs would have to be declared, which is the same "make it a decision"
/// property the exemption list has.
fn both_windows_workflows_run_the_tests_with_the_same_environment() {
    /// Splits a workflow into step blocks and returns the `env:` key names of every step that
    /// also has a `run:`. Steps that only `uses:` an action are not checks and are dropped, which
    /// is the same rule `ci_steps` applies.
    ///
    /// Written as blocks rather than as a line scan because a step's `env:` precedes its `run:`,
    /// so a single pass that only starts recording once it has seen `run:` sees no environment at
    /// all -- which is how the first version of this guard passed by parsing nothing.
    fn test_env_keys(text: &str) -> Vec<String> {
        let mut keys: Vec<String> = Vec::new();
        let mut block: Vec<String> = Vec::new();

        let flush = |block: &[String], keys: &mut Vec<String>| {
            if !block
                .iter()
                .any(|line| line.trim_start().starts_with("run:"))
            {
                return;
            }
            let mut in_env = false;
            let mut env_indent = 0usize;
            for line in block {
                let trimmed = line.trim_start();
                let indent = line.len() - trimmed.len();
                if trimmed.starts_with("env:") {
                    in_env = true;
                    env_indent = indent;
                    continue;
                }
                if in_env {
                    if trimmed.is_empty() {
                        continue;
                    }
                    if indent <= env_indent {
                        in_env = false;
                        continue;
                    }
                    if let Some((key, _)) = trimmed.split_once(':') {
                        let key = key.trim();
                        if !key.is_empty()
                            && key.chars().all(|c| c.is_ascii_uppercase() || c == '_')
                        {
                            keys.push(key.to_string());
                        }
                    }
                }
            }
        };

        for line in text.lines() {
            // A step begins at `- ` indented to the steps list (six spaces in these files).
            let is_step_start = line.trim_start().starts_with("- ")
                && (line.len() - line.trim_start().len()) <= 8
                && !line.trim_start().starts_with("- name:");
            if is_step_start && !block.is_empty() {
                flush(&block, &mut keys);
                block.clear();
            }
            if !block.is_empty() || line.trim_start().starts_with("- ") {
                block.push(line.to_string());
            }
        }
        if !block.is_empty() {
            flush(&block, &mut keys);
        }

        keys.sort();
        keys.dedup();
        keys
    }

    let ci = test_env_keys(&read(".github/workflows/ci.yml"));
    let release = test_env_keys(&read(".github/workflows/release-windows.yml"));

    // A parse that finds nothing would compare two empty lists and report agreement on anything.
    assert!(
        ci.len() >= 2,
        "parsed {ci:?} out of ci.yml's test steps; a parse that finds almost nothing cannot \
         detect drift and would pass on any tree"
    );

    for key in &ci {
        assert!(
            release.contains(key),
            "ci.yml sets {key} for its test steps and release-windows.yml does not. A test that \
             needs it will pass in CI and fail while building the installer -- the artifact the \
             user hand-tests. CI={ci:?} release={release:?}"
        );
    }
    for key in &release {
        assert!(
            ci.contains(key),
            "release-windows.yml sets {key} and ci.yml does not. CI={ci:?} release={release:?}"
        );
    }
}

#[test]
fn the_gate_runs_the_checks_ci_requires() {
    let steps = ci_steps(&read(".github/workflows/ci.yml"));
    let gate_text = read("scripts/ralph/gate.sh");
    let gate = gate_commands(&gate_text);
    let exemptions = gate_exemptions(&gate_text);

    assert!(
        steps.len() >= 10,
        "parsed only {} `run:` steps out of ci.yml. A parse that finds nothing, or almost \
         nothing, reports no drift and is indistinguishable from a clean tree: {steps:#?}",
        steps.len()
    );
    assert!(
        exemptions.len() >= 5,
        "parsed {} exemptions out of gate.sh's `ci-exemptions` block. An unparsed block excuses \
         nothing, so every CI-only step would have to be reported instead: {exemptions:#?}",
        exemptions.len()
    );

    // The two checks that have actually drifted out of this gate, pinned by name. An exemption
    // is a decision and this comparison allows it; for these two the decision is already made,
    // and it was made by a red CI run.
    for required in [
        "cargo fmt --check",
        "cargo clippy --all-targets -- -D warnings",
    ] {
        assert!(
            gate.contains(required),
            "gate.sh no longer runs `{required}`, which CI requires. Both of the drifts this \
             file exists to catch were exactly this shape: the check stayed in CI and left the \
             gate, and the gate kept reporting green"
        );
        assert!(
            !exemptions.iter().any(|e| required.starts_with(&e.command)),
            "`{required}` is exempted from the gate. It runs on this machine, so an exemption \
             for it records the drift instead of preventing it"
        );
    }

    let found = problems(&steps, &gate, &exemptions);
    assert!(
        found.is_empty(),
        "gate.sh and ci.yml disagree about which checks exist:\n  {}\n\n\
         Either add the check to gate.sh, or name it in the `ci-exemptions` block with the \
         reason it cannot run here and the command that covers it.",
        found.join("\n  ")
    );

    // Measured at 2: `cargo fmt --check` and `cargo clippy` are the CI commands this gate runs
    // literally. Lowering this floor means a check moved from the executed side to the excused
    // side, which is the drift, not a clean tree -- so the floor is the measured value.
    let executed = steps
        .iter()
        .filter(|step| gate.contains(&step.command))
        .count();
    assert!(
        executed >= 2,
        "only {executed} ci.yml commands are actually run by gate.sh (measured: 2). Every step \
         matching nothing means the comparison cannot detect drift at all"
    );

    // `scripts/ralph/README.md` documents the gate a human reads before running it, and nothing
    // read that document, so it drifted the same way `PROMPT.md`, `AGENTS.md` and the root
    // `README.md` did. It listed a **four-command** gate -- missing `cargo fmt --check` and the
    // `--include-ignored` shape -- and, in prose, asserted fmt was **not** in the gate, a claim
    // that stopped being true at `144f65c`. A stale *instruction* file is worse than stale code:
    // it tells a correct iteration to run an incomplete gate and then call that green.
    //
    // The fenced block is compared, not the prose: a document can *mention* a command while
    // saying it is absent, so `contains` over the whole file would pass against the very defect.
    // Each of the six commands gate.sh runs must appear as its own line, matched exactly after
    // stripping a trailing `#` comment -- `starts_with("cargo test")` would let the
    // `--include-ignored` line satisfy the plain-shape assertion, the "a value still satisfied by
    // the defect" shape.
    let documented: Vec<String> = documented_block(&read("scripts/ralph/README.md"), "## Gate")
        .into_iter()
        .map(|line| match line.find(" #") {
            Some(at) => line[..at].trim_end().to_string(),
            None => line,
        })
        .collect();
    for required in [
        "cd src-tauri && cargo fmt --check",
        "cd src-tauri && PDFIUM_LIBRARY_PATH=$PWD/resources/libpdfium.so cargo test",
        "cd src-tauri && PDFIUM_LIBRARY_PATH=$PWD/resources/libpdfium.so cargo test -- \
         --include-ignored",
        "cd src-tauri && PDFIUM_LIBRARY_PATH=$PWD/resources/libpdfium.so cargo clippy \
         --all-targets -- -D warnings",
        "npx tsc --noEmit",
        "npx vitest run",
    ] {
        let required = normalize(required);
        assert!(
            documented.contains(&required),
            "scripts/ralph/README.md's `## Gate` block does not list `{required}`. That file is \
             the gate a human reads; it documented four commands while gate.sh runs six, and the \
             two it left out (`cargo fmt --check` and `--include-ignored`) are exactly the ones \
             whose omission has shipped a red-to-CI commit before. Documented block was: \
             {documented:#?}"
        );
    }
    let readme = read("scripts/ralph/README.md");
    assert!(
        !readme.contains("`cargo fmt --check` is **not** in the gate"),
        "scripts/ralph/README.md still asserts `cargo fmt --check` is **not** in the gate. That \
         was false from `144f65c` onward, when fmt became the gate's first step after `714f2a9` \
         passed the gate and failed CI on formatting alone. The prose must agree with the \
         documented block above, not contradict it."
    );
}

/// The guard above is only evidence if its parser can see a defect. Fed a clean sample it must
/// report nothing; fed each defect shape -- an unexcused step, an excuse whose claimed coverage
/// was removed, and a prefix that would act as a wildcard -- it must report that shape.
#[test]
fn the_parity_check_reports_what_it_is_given() {
    let sample_ci = "\
jobs:
  sample:
    name: Sample
    steps:
      - uses: actions/checkout@v4
      - name: Runs here
        run: cargo fmt --check
      - name: Excused
        run: |
          cargo test 2>&1 | tee /tmp/out.txt
      - name: Orphan
        run: npm run lint
";
    let sample_gate = "\
#!/usr/bin/env bash
# >>> ci-exemptions — parsed by tests/gate_parity.rs
# ci-exempt: cargo test 2>&1 | tee /tmp/out.txt ;; covers: cargo test ;; platform
# <<< ci-exemptions
( cd src-tauri && cargo fmt --check )
( cargo test \"$@\" )
";

    let steps = ci_steps(sample_ci);
    let names: Vec<&str> = steps.iter().map(|step| step.name.as_str()).collect();
    assert_eq!(
        names,
        ["Runs here", "Excused", "Orphan"],
        "the sample parser must see exactly the three `run:` steps, with the `uses:` action and \
         the block scalar read correctly"
    );
    assert!(
        steps.iter().all(|step| step.job == "sample"),
        "the job is part of the report; a step must not be attributed to the wrong job: {steps:#?}"
    );
    assert_eq!(
        steps[1].command, "cargo test 2>&1 | tee /tmp/out.txt",
        "a block scalar must be read as its commands, not as the marker that introduces them"
    );

    // The `## Gate` parser must read the fenced block, not the prose around it. Fed a sample that
    // *mentions* `cargo fmt --check` in prose while asserting it is absent, and omits it from the
    // block, the parser must return exactly the block's lines -- otherwise "the file mentions the
    // command" would pass against the very defect the README guard exists to catch.
    let sample_readme = "\
## Gate

`cargo fmt --check` is **not** in the gate.

```
cargo test
npx tsc --noEmit   # typecheck only
```
";
    assert_eq!(
        documented_block(sample_readme, "## Gate"),
        ["cargo test", "npx tsc --noEmit # typecheck only"],
        "the gate parser must return the fenced block as its lines, not the prose that mentions a \
         command while saying it is absent -- and must not strip an inline `#` the block owns"
    );

    let gate = gate_commands(sample_gate);
    let exemptions = gate_exemptions(sample_gate);
    assert_eq!(
        exemptions.len(),
        1,
        "the block has one entry: {exemptions:#?}"
    );
    assert_eq!(exemptions[0].covers, "cargo test");

    // The clean sample: two checks, one run here and one declared. Nothing to report.
    let clean_gate = format!("{gate}\n( npm run lint )");
    assert_eq!(
        problems(&steps, &clean_gate, &exemptions),
        Vec::<String>::new(),
        "the clean sample must report nothing, or every finding below could be noise"
    );

    // Defect 1: a step the gate does not run and no exemption names.
    let unexcused = problems(&steps, &gate, &exemptions);
    assert_eq!(unexcused.len(), 1, "{unexcused:#?}");
    assert!(
        unexcused[0].contains("Orphan") && unexcused[0].contains("sample"),
        "the report must name the step and its job: {unexcused:#?}"
    );

    // Defect 2: the covering command was removed from the gate, so the excuse is stale.
    let without_test = gate.replace("( cargo test \"$@\" )", "");
    let stale: Vec<String> = problems(&steps, &without_test, &exemptions)
        .into_iter()
        .filter(|problem| problem.contains("covers it"))
        .collect();
    assert_eq!(stale.len(), 1, "{stale:#?}");
    assert!(
        stale[0].contains("cargo test"),
        "the report must name the claimed command: {stale:#?}"
    );

    // Defect 3: a prefix used as a wildcard.
    let mut wildcard = gate_exemptions(sample_gate);
    wildcard.push(Exemption {
        command: "cargo test".to_string(),
        covers: "none".to_string(),
        reason: "wildcard".to_string(),
    });
    let prefixes: Vec<String> = problems(&steps, &gate, &wildcard)
        .into_iter()
        .filter(|problem| problem.contains("prefix"))
        .collect();
    assert_eq!(prefixes.len(), 1, "{prefixes:#?}");

    // Defect 4: an exemption that names no step at all.
    let mut orphaned = gate_exemptions(sample_gate);
    orphaned.push(Exemption {
        command: "cargo miri test".to_string(),
        covers: "none".to_string(),
        reason: "no longer run anywhere".to_string(),
    });
    let outlived: Vec<String> = problems(&steps, &gate, &orphaned)
        .into_iter()
        .filter(|problem| problem.contains("outlived"))
        .collect();
    assert_eq!(outlived.len(), 1, "{outlived:#?}");
}
