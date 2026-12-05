#!/usr/bin/env python3
"""Mutation-verify P3.4's guards. Each mutant must be CAUGHT by a failing test.

A guard is mutated by changing the *data or the logic it guards*, never by deleting the assertion:
deleting an `assert!` proves only that the test file still compiles, and reads as a caught mutant
while proving nothing. Where a mutant is expected to SURVIVE, that is stated and explained.

Every touched file is restored, including on an exception.
"""
import collections
import json
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
SRC = ROOT / "src-tauri"

C = SRC / "src/editor/compress.rs"
Q = SRC / "tests/qpdf_bundle.rs"
A = SRC / "tests/compress_acceptance.rs"
R = SRC / "resources/qpdf/PROVENANCE.md"
M = SRC / "tests/test_count_pins.rs"
T = SRC / "tauri.conf.json"
W = SRC / "tauri.windows.conf.json"
PLAN = ROOT / "docs/P3-PLAN.md"
RELEASE = ROOT / ".github/workflows/release-windows.yml"
EDITOR = ROOT / "src/components/EditorPane.tsx"
DIALOG = ROOT / "src/components/CompressDialog.tsx"
APP_TEST = ROOT / "src/App.test.tsx"

TOUCHED = [C, Q, A, R, M, T, W, PLAN, RELEASE, EDITOR, DIALOG]
BACKUP = {}
RESULTS = []


def snapshot():
    for f in TOUCHED:
        BACKUP[f] = f.read_text(encoding="utf-8")


def restore():
    for f in TOUCHED:
        if f in BACKUP:
            f.write_text(BACKUP[f], encoding="utf-8")


def replace_once(path, old, new, label=""):
    text = path.read_text(encoding="utf-8")
    count = text.count(old)
    if count != 1:
        raise SystemExit(f"{label or path.name}: target appears {count}x, expected 1:\n{old!r}")
    path.write_text(text.replace(old, new, 1), encoding="utf-8")


def verdict_ui(name, expect="caught"):
    """Run the frontend suite for a wiring mutant.

    A separate runner because the wiring defects this guards against live in `.tsx`, which cargo
    never compiles. `--reporter=dot` keeps the output parseable; a compile error is distinguished
    from a caught mutant so a mutant that does not build is not mistaken for a guard that works.
    """
    proc = subprocess.run(
        ["npx", "vitest", "run", "src/App.test.tsx", "--reporter=dot"],
        cwd=ROOT,
        capture_output=True,
        text=True,
    )
    out = proc.stdout + proc.stderr
    if "error TS" in out or "Transform failed" in out:
        got = "COMPILE-ERROR"
    elif proc.returncode != 0:
        got = "CAUGHT"
    else:
        got = "SURVIVED"
    ok = got == expect.upper()
    RESULTS.append(ok)
    print(f"{'ok ' if ok else 'BAD'}  {got:14} {name}")
    if got == "SURVIVED":
        print("        the suite stayed green; this guard does not see the mutation")
    return ok


def verdict(name, args, expect="caught"):
    proc = subprocess.run(["cargo", "test", *args], cwd=SRC, capture_output=True, text=True)
    out = proc.stdout + proc.stderr
    if "error[E" in out:
        got = "COMPILE-ERROR"
    elif "FAILED" in out or "panicked" in out or proc.returncode != 0:
        got = "CAUGHT"
    else:
        got = "SURVIVED"
    ok = got == expect.upper()
    RESULTS.append(ok)
    print(f"{'ok ' if ok else 'BAD'}  {got:14} {name}")
    if got == "COMPILE-ERROR":
        for line in out.splitlines():
            if line.startswith("error"):
                print(f"        {line}")
                break
    return ok


snapshot()
try:
    replace_once(C, "        matches!(self, Verdict::Intact { .. })", "        false", "M1")
    verdict("M1 the signature gate never refuses an intact signature", ["--lib", "editor::compress"])
    restore()

    replace_once(
        C,
        "        3 => {\n            verify_output(output)?;",
        "        3 => {\n            verify_output(output)?;\n            return Err(AppError::CompressFailed(stderr.clone()));",
        "M2",
    )
    verdict("M2 exit 3 is treated as a failure", ["--lib", "editor::compress"])
    restore()

    replace_once(C, "    if metadata.len() == 0 {", "    if false {", "M3")
    verdict("M3 a zero-byte output is accepted", ["--lib", "editor::compress"])
    restore()

    replace_once(
        C, "                if started.elapsed() >= deadline {", "                if false {", "M4"
    )
    verdict("M4 the deadline never fires", ["--lib", "editor::compress"])
    restore()

    replace_once(
        C,
        "        .current_dir(&sidecar.dll_directory)",
        "        .current_dir(sidecar.executable.parent().unwrap())",
        "M5",
    )
    verdict(
        "M5 the child runs from the exe directory, not the DLL directory",
        ["--lib", "editor::compress"],
    )
    restore()

    replace_once(
        C,
        "#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]\npub struct Options {",
        "#[derive(Clone, Copy, Debug, PartialEq, Eq)]\npub struct Options {",
        "M7 derive",
    )
    replace_once(
        C,
        "impl Options {",
        "impl Default for Options {\n    fn default() -> Self {\n        Self { optimize_images: true }\n    }\n}\n\nimpl Options {",
        "M7 default",
    )
    verdict("M7 the lossy image transcode is on by default", ["--lib", "editor::compress"])
    restore()

    replace_once(
        C,
        "        if self.input_integrity != Some(Integrity::Damaged) {\n            return None;\n        }",
        "        if true {\n            return None;\n        }",
        "M8",
    )
    verdict("M8 an already-damaged input produces no notice", ["--lib", "editor::compress"])
    restore()

    replace_once(C, "        .tempfile_in(parent)", "        .tempfile()", "M9")
    verdict("M9 the temp file is not a sibling of the document", ["--lib", "editor::compress"])
    restore()

    # The mutant must edit the line `row_10` actually reads: the one containing
    # "P3.4 — Organize completion". It used to rewrite the last "compress" in the whole document,
    # which stopped landing on that row once the plan grew a reachability table mentioning compress
    # further down -- the mutation silently became a no-op on an unrelated line and M10 SURVIVED.
    # Targeting the row by its own anchor is what makes this mutant a statement about row 10.
    row = PLAN.read_text(encoding="utf-8")
    lines = row.split("\n")
    index = next(
        (i for i, line in enumerate(lines) if "P3.4 — Organize completion" in line), None
    )
    if index is None:
        raise SystemExit("the P3.4 plan row is gone, so row 10 has no target")
    target = lines[index]
    at = target.lower().find("compress")
    if at < 0:
        raise SystemExit("the P3.4 plan row no longer mentions compress, so row 10 has no target")
    lines[index] = target[:at] + "downsampling via compress" + target[at + len("compress") :]
    PLAN.write_text("\n".join(lines), encoding="utf-8")
    verdict("M10 the plan row promises downsampling again", ["--test", "compress_acceptance"])
    restore()

    replace_once(Q, '("qpdf30.dll", 7_448_064),', '("qpdf30.dll", 7_448_065),', "M11")
    verdict("M11 the record's size disagrees with the code's closure", ["--test", "qpdf_bundle"])
    restore()

    text = R.read_text(encoding="utf-8")
    if "Microsoft redistributable" not in text:
        raise SystemExit("the record no longer names the Microsoft licence family")
    R.write_text(text.replace("Microsoft redistributable", "Apache-2.0"), encoding="utf-8")
    verdict("M12 the record stops naming the Microsoft licence family", ["--test", "qpdf_bundle"])
    restore()

    text = R.read_text(encoding="utf-8")
    hash_row = "| `vcruntime140_1.dll` | `a7146c08f89fe5b04541ab507cdb59ff7b44534d4ba3c668a426c6450a03434e` |"
    if hash_row not in text:
        raise SystemExit(f"the hash table no longer contains {hash_row!r}")
    R.write_text(text.replace(hash_row, "", 1), encoding="utf-8")
    verdict("M13 a hash row is deleted from the record", ["--test", "qpdf_bundle"])
    restore()

    conf = json.loads(T.read_text(encoding="utf-8"), object_pairs_hook=collections.OrderedDict)
    conf["bundle"]["externalBin"] = ["resources/qpdf/qpdf.exe"]
    T.write_text(json.dumps(conf, indent=2, ensure_ascii=False) + "\n", encoding="utf-8")
    verdict("M14 the sidecar is declared in the base config", ["--test", "qpdf_bundle"])
    restore()

    # M14b/M14c are the D17 defect. The entry is a *prefix*: `.exe` in it survives the bundler's
    # triple strip and installs as `qpdf.exe.exe`, so compress is dead in the artifact while every
    # source-tree test passes.
    conf = json.loads(W.read_text(encoding="utf-8"), object_pairs_hook=collections.OrderedDict)
    conf["bundle"]["externalBin"] = ["resources/qpdf/qpdf.exe"]
    W.write_text(json.dumps(conf, indent=2, ensure_ascii=False) + "\n", encoding="utf-8")
    verdict("M14b the externalBin entry carries a .exe and installs as qpdf.exe.exe", ["--test", "qpdf_bundle"])
    restore()

    conf = json.loads(W.read_text(encoding="utf-8"), object_pairs_hook=collections.OrderedDict)
    conf["bundle"]["externalBin"] = ["binaries/qpdf"]
    W.write_text(json.dumps(conf, indent=2, ensure_ascii=False) + "\n", encoding="utf-8")
    verdict("M14c the externalBin entry points somewhere the payload is not", ["--test", "qpdf_bundle"])
    restore()

    replace_once(M, "pub const PLAIN_PASSED: usize = 1119;", "pub const PLAIN_PASSED: usize = 1052;", "M15")
    verdict("M15 PLAIN_PASSED reverts to the previous floor", ["--test", "test_count_pins"])
    restore()

    replace_once(
        M,
        "pub const CI_WINDOWS_PASSED_FLOOR: usize = 1219;",
        "pub const CI_WINDOWS_PASSED_FLOOR: usize = 1168;",
        "M16",
    )
    verdict("M16 the Windows floor keeps its pre-P3.4 value", ["--test", "test_count_pins"])
    restore()

    replace_once(
        RELEASE, "          if ($passed -lt 1219) {", "          if ($passed -lt 1168) {", "M17"
    )
    verdict("M17 the release workflow enforces the old Windows floor", ["--test", "test_count_pins"])
    restore()

    replace_once(C, "        .env_clear()\n", "", "M18")
    verdict("M18 the child inherits the environment", ["--lib", "editor::compress"])
    restore()

    # --- D18/D19/D22: the wiring mutants, which no earlier mutant could cover -----------------
    #
    # Every mutant above edits behaviour *inside* a called function. The defect that shipped 1.5.0
    # was that nothing called it, and no mutant here could express that. These four do: three cut a
    # mount, one removes the ETXTBSY wait, and all are frontend-or-spawn rather than Rust-logic.

    replace_once(
        DIALOG,
        "        disabled={unavailable !== null}\n        title=",
        "        hidden\n        title=",
        "M19",
    )
    verdict_ui("M19 the compress trigger is present but unreachable to a user")
    restore()

    replace_once(EDITOR, "        <CompressAction documentId={entry.id} />\n", "", "M20")
    verdict_ui("M20 the compress surface is rendered by nothing")
    restore()

    replace_once(
        EDITOR,
        """      <OrganizePanel
        documentId={entry.id}
        selectedPages={[currentPage + 1]}
        pageCount={entry.pages}
        pickFiles={(multiple) => pickPdfFiles(multiple)}
      />\n""",
        "",
        "M21",
    )
    verdict_ui("M21 the organize surface is rendered by nothing")
    restore()

    replace_once(
        C,
        "                if attempt + 1 < ATTEMPTS {\n                    std::thread::sleep(DELAY);\n                }",
        "                if attempt + 1 < ATTEMPTS {\n                    // M22: no wait\n                }",
        "M22",
    )
    verdict("M22 the ETXTBSY retry spins without waiting", ["--lib", "compress::tests"])
    restore()
finally:
    restore()

print()
print(f"{sum(RESULTS)}/{len(RESULTS)} behaved as expected")
sys.exit(0 if all(RESULTS) else 1)
