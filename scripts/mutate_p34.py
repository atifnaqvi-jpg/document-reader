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

TOUCHED = [C, Q, A, R, M, T, W, PLAN, RELEASE]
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

    row = PLAN.read_text(encoding="utf-8")
    at = row.lower().rfind("compress")
    if at < 0:
        raise SystemExit("the plan row no longer mentions compress, so row 10 has no target")
    PLAN.write_text(
        row[:at] + "downsampling via compress" + row[at + len("compress") :], encoding="utf-8"
    )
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

    replace_once(M, "pub const PLAIN_PASSED: usize = 1118;", "pub const PLAIN_PASSED: usize = 1052;", "M15")
    verdict("M15 PLAIN_PASSED reverts to the previous floor", ["--test", "test_count_pins"])
    restore()

    replace_once(
        M,
        "pub const CI_WINDOWS_PASSED_FLOOR: usize = 1218;",
        "pub const CI_WINDOWS_PASSED_FLOOR: usize = 1168;",
        "M16",
    )
    verdict("M16 the Windows floor keeps its pre-P3.4 value", ["--test", "test_count_pins"])
    restore()

    replace_once(
        RELEASE, "          if ($passed -lt 1218) {", "          if ($passed -lt 1168) {", "M17"
    )
    verdict("M17 the release workflow enforces the old Windows floor", ["--test", "test_count_pins"])
    restore()

    replace_once(C, "        .env_clear()\n", "", "M18")
    verdict("M18 the child inherits the environment", ["--lib", "editor::compress"])
    restore()
finally:
    restore()

print()
print(f"{sum(RESULTS)}/{len(RESULTS)} behaved as expected")
sys.exit(0 if all(RESULTS) else 1)
