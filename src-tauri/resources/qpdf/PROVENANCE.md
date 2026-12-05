# QPDF — bundled payload record

This directory holds the compress engine P3.4 runs as a subprocess, and the record of what it is.
`tests/qpdf_bundle.rs` reads this file and holds it to the bytes on disk: a row that disagrees with
its file fails the build.

**The payload is fetched, not vendored** — 8.3 MB of third-party binary in the repository would
bloat it and go stale. `scripts/fetch-qpdf.ps1` populates this directory and verifies every SHA-256
before writing. Run it before `cargo`: `tauri-build` copies declared bundle payload during the build
script, so a missing file fails the build rather than the run.

---

## What this is

| | |
|---|---|
| Component | **qpdf** (command-line PDF transformation library) |
| Version | **12.4.2** |
| Upstream | <https://github.com/qpdf/qpdf> |
| Build | official `msvc64` release build |
| Licence | **Apache License 2.0** |
| Our use | a subprocess that linearises and recompresses the file (`--linearize --object-streams=generate --compress-streams=y --recompress-flate --compression-level=9 [--optimize-images]`) |

### Why a subprocess rather than a Rust implementation

R4 refused a lopdf re-implementation. Linearisation and object streams are format surgery with a
long tail of reader quirks, and the failure mode of getting them subtly wrong is a file that opens
here and not in Acrobat — which is exactly the class of defect this phase exists to avoid.

### What it does **not** do

**No resampling.** `--help` contains no `resample`, `downsample` or `dpi` option. `--optimize-images`
re-encodes an image as DCT/JPEG *at unchanged dimensions*. The plan row that once implied otherwise was
corrected; the resolution-reduction vocabulary is banned from this phase's copy by
`tests/compress_acceptance.rs` row 10, because a user who believes their images were resampled has
been told something false about their file.

**No network use.** The binary imports a networking library (it is built on the same base as the rest
of the distribution) and DocuPro never asks it to connect. The child is launched with `env_clear()`, so
no proxy setting or `PATH` entry reaches it, and the arguments are fixed in
`editor::compress::Options::flags` rather than assembled from user input.

---

## The five files, and why each one

Determined by parsing the import tables of the real binaries (§1.5), not by copying whatever sat in
`bin/` beside them.

| File | Bytes | Licence | Why it is here |
|---|---|---|---|
| `qpdf.exe` | 19,456 | Apache-2.0 | the stub. It is **not** the program; it loads `qpdf30.dll`. |
| `qpdf30.dll` | 7,448,064 | Apache-2.0 | the implementation. |
| `msvcp140.dll` | 643,512 | **Microsoft redistributable** | imported by `qpdf.exe` and `qpdf30.dll`. |
| `vcruntime140.dll` | 178,616 | **Microsoft redistributable** | imported by both, and by `msvcp140.dll`. |
| `vcruntime140_1.dll` | 50,112 | **Microsoft redistributable** | imported by both, and by `msvcp140.dll`. |
| **total** | **8,339,760** | | **2,297,060 B after LZMA** |

`msvcp140_1`, `msvcp140_2`, `msvcp140_atomic_wait`, `msvcp140_codecvt_ids` and `concrt140` are
deliberately **absent**: including all eight MSVC DLLs costs 2,512,624 B compressed for no benefit,
because nothing in this closure imports them. The mingw64 build was measured too and rejected — its
`qpdf30.dll` is 9,658,368 B with no LTO, so its "no MSVC runtime" saving is negative.

### The three Microsoft DLLs are new payload, not a duplicate

The shipped 1.4.0 `document-reader.exe` imports 26 DLLs and **none of them is `msvcp140.dll` or
`vcruntime140.dll`** — it is UCRT-only (`api-ms-win-crt-*`). The 1.4.0 installer therefore contains no
VC++ runtime at all. These three files are new bytes in the installer.

They are shipped rather than assumed because a machine without them fails to load `qpdf30.dll` at
sidecar launch, and the user experiences that as "compress does nothing".

### Attribution obligation

DocuPro's licence is MIT OR Apache-2.0. qpdf is Apache-2.0, which is compatible and requires
attribution and a copy of the licence. The three MSVC files are governed by Microsoft's Visual Studio
redistributable terms, which are **not** Apache-2.0 and are not covered by qpdf's grant.

**This file is the record, not legal advice.** D-O6 asks the user to approve the shipped attribution
text; it does not assert that this paragraph is sufficient. What this file does fix is the *facts* a
review needs: five files, two licence families, three files in the second.

---

## Where the files go at run time — the split that matters

| payload | Tauri mechanism | installed location |
|---|---|---|
| `qpdf.exe` | `externalBin` entry `resources/qpdf/qpdf` | the **application root**, beside `document-reader.exe` |
| `qpdf30.dll` and the three MSVC DLLs | `resources` | `qpdf/` under the resource directory |

The `externalBin` entry is `resources/qpdf/qpdf`, **without an extension**, and the installed name
is derived from it rather than copied. `external_binaries()` appends `-{triple}.exe` to get the build
input `qpdf-x86_64-pc-windows-msvc.exe`; the bundler then strips only `-{triple}` from that file name
to get what it installs. So the entry yields `qpdf.exe`, which is what
`commands::resolve_compress_sidecar` looks for. Declaring it as `resources/qpdf/qpdf.exe` — as this
tree did until 1.5.0 shipped — looks for `qpdf.exe-x86_64-pc-windows-msvc.exe` and installs
**`qpdf.exe.exe`**, leaving the runtime's lookup failing. That defect reached the hand-test artifact
(`47385638171`); `tests/qpdf_bundle.rs` now reproduces the derivation, and
`tests/installer_layout.rs` asserts the extracted payload.

They are **different directories**, and that is load-bearing. Windows resolves a DLL for `qpdf.exe`
by searching the executable's directory, then the system directories, then the **current** directory.
So `editor::compress::run_qpdf` sets the child's working directory to the directory holding the DLLs —
`Sidecar::dll_directory`, which is passed separately from `Sidecar::executable` so the two cannot be
confused for one another. Without that, a packaged build would launch `qpdf.exe` and then fail to load
`qpdf30.dll`: a defect that appears only after packaging, which is why
`editor::compress`'s `the_child_runs_from_the_dll_directory_not_the_executables` asserts it directly.

## Hashes

`scripts/fetch-qpdf.ps1` holds the authoritative SHA-256 table and refuses to run while any entry is a
placeholder. The table below is the same set in record form.

| File | SHA-256 |
|---|---|
| `qpdf.exe` | `1bdaf878f37eaffea1ea3c30591214c77636a0f2fc7432427516b6e22e36c0ff` |
| `qpdf30.dll` | `8812952678de93e0750308a113aa650e9161af466f9770679ea9673adeb61041` |
| `msvcp140.dll` | `7c26614e1d733892c2deac7e245ce115504b1d80592dd0a01b08e3e5a55f89ca` |
| `vcruntime140.dll` | `d1f4225df2cd877dbf130d5668a021dce3f94118455ff5ec952061c30afc9ce7` |
| `vcruntime140_1.dll` | `a7146c08f89fe5b04541ab507cdb59ff7b44534d4ba3c668a426c6450a03434e` |

`UNRECORDED` is a real state, not a silent skip. The payload is not in this checkout (it is fetched),
so there is nothing to hash yet; when `scripts/fetch-qpdf.ps1` runs it fills both this table and its
own. `tests/qpdf_bundle.rs` fails if a row says `UNRECORDED` while the file is present, so the record
cannot lag behind the bytes — and it reports the payload as **absent** rather than verified when the
files are not there. "No hash recorded" and "hash recorded and verified" stay distinguishable, which
is the whole point of a record file.
