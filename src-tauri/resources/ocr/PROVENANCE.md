# Recognition payload provenance (P3.5)

P3.5 reads scanned pages by running **tesseract 5.3.0** as a subprocess, the same way P3.4 runs
qpdf. The ten files below are **fetched, not vendored** (`scripts/fetch-tesseract.ps1`), for the same
reason: 188 MB of third-party binary would bloat the repository and go stale.

This record *is* vendored, because a record that did not travel with the tree could not be reviewed
or checked. `tests/ocr_gates.rs` holds this table to the bytes on disk when the payload is present,
and to the script when it is not — so a hash edited here without a matching file, or a file replaced
without editing the hash, both fail.

## Source

| | |
|---|---|
| Installer | `tesseract-ocr-w64-setup-v5.3.0.20221214.exe` |
| Origin | UB-Mannheim (digi.bib.uni-mannheim.de/tesseract) |
| Installer size | 53,398,368 B |
| Version | tesseract 5.3.0, 64-bit Windows |
| Measured | 2026-12-06, by extracting exactly the ten files below and running them |

The installer is an NSIS package whose payload cannot be extracted without running it, so
`scripts/fetch-tesseract.ps1` verifies and copies from an existing installation (`-SourceDir`) rather
than downloading and silently executing a 53 MB third-party installer.

## The ten files

Sizes are the bytes that were measured, not copied from a manifest upstream. The total is
187,955,916 B.

| File | Bytes | Licence |
|---|---:|---|
| `tesseract.exe` | 1,401,776 | Apache-2.0 |
| `libtesseract-5.dll` | 111,242,096 | Apache-2.0 |
| `liblept-5.dll` | 12,166,848 | BSD-2-Clause |
| `libstdc++-6.dll` | 26,283,190 | GPL-3.0 WITH GCC runtime exception |
| `libgcc_s_seh-1.dll` | 609,852 | GPL-3.0 WITH GCC runtime exception |
| `libwinpthread-1.dll` | 376,596 | GPL-3.0 WITH GCC runtime exception |
| `icudt64.dll` | 27,547,648 | Unicode |
| `icuin64.dll` | 2,583,059 | Unicode |
| `icuuc64.dll` | 1,631,763 | Unicode |
| `tessdata/eng.traineddata` | 4,113,088 | Apache-2.0 |

## Hashes

Every file's SHA-256, over the exact bytes the build ships. `tests/ocr_gates.rs` parses this table
per row and compares each value against a fresh hash of the file on disk, so a hash edited here
without a matching file — or a file replaced without editing its hash — both fail.

| File | SHA-256 |
|---|---|
| `tesseract.exe` | `294a843e691b449b68b486d4c11629fd9a0539a0832844a096bdf7149b7bf69f` |
| `libtesseract-5.dll` | `7b3e1d2aa6225e0e94ffc189695223eb7f491460d12a9258e4d2f28bb264d836` |
| `liblept-5.dll` | `0cd601363884c4fefb921feae9b8d5e5476df59958a2ee489e6c17018705dcf1` |
| `libstdc++-6.dll` | `63b740e630609516945306a7e529b8530c674b1cf126870f896a09a85564e369` |
| `libgcc_s_seh-1.dll` | `42f95669c6d32a8376758d9f392575e01937daeacc2181489ce74eac12a02a80` |
| `libwinpthread-1.dll` | `9795b0dceee5f890ebedf97224c875dc980a9911220cc85418c336c59459aeee` |
| `icudt64.dll` | `6f7113d864de9ae351401cd451ff50bcdc0229a02aa5940d40886dd8b1efc326` |
| `icuin64.dll` | `497271d8a61d8860e1e6015cb3b61a68e28362710358e68cd9893a261fb353fc` |
| `icuuc64.dll` | `8e4b6c0b87de0cd4db74a23ed85b83119f09942ec158a4131a8846afbc6264dc` |
| `tessdata/eng.traineddata` | `7d4322bd2a7749724879683fc3912cb542f19906c83bcc1a52132556427170b2` |

## Why the payload is this large

**This is the UB-Mannheim build, and it is the ICU-heaviest one available.** Three of the ten files
account for 143 MB of the 188 MB raw, and none of them is tesseract's own recognition code:

- `libtesseract-5.dll` at 111 MB is a **MinGW, statically-linked ICU** build.
- `icudt64.dll` at 27 MB is ICU's data table.
- `libstdc++-6.dll` at 26 MB is the MinGW C++ runtime.

A leaner MSVC build or one linked against a smaller ICU would be **far smaller**. That has not been
built or measured, so no smaller number is claimed anywhere in these notes. The design's ruled
acceptance is the measured +36.5 MB, not a hoped-for saving.

The three ICU DLLs are imported by the shipped `libtesseract-5.dll`; removing them makes it fail to
load. That was checked rather than assumed.

## Licences

Four families, and the distinction matters — see the release notes.

| Component | Licence |
|---|---|
| tesseract, `eng.traineddata` | Apache-2.0 |
| Leptonica (`liblept-5.dll`) | BSD-2-Clause |
| ICU (`icudt64`, `icuin64`, `icuuc64`) | Unicode licence |
| MinGW runtime (`libstdc++-6`, `libgcc_s_seh-1`, `libwinpthread-1`) | **GPL-3.0 WITH the GCC runtime exception** |

The MinGW runtime's licence must be stated **with the exception**. "GPL" alone would be misleading:
the GCC runtime exception exists precisely so that binaries built with the MinGW GCC toolchain do not
impose the GPL on the program that links them. Shipping an MSVC build would remove this licence and
the 26 MB file together, which is the strongest argument for doing it — and the reason the
alternative is worth measuring before 1.7.0 makes the payload decision again.

## Determinism

The CLI is deterministic: three runs over the same page produced identical output. That is what makes
the recognition tests possible without a golden-file treadmill, and it is why the driver invokes
`tesseract <png> stdout tsv` rather than the C API.

## What is not here

- **No language data beyond English.** Ruled: a document whose language is not bundled is refused
  with a message naming the problem, not recognised badly.
- **No networking.** The binaries are invoked with `env_clear()`, so nothing they might do with a
  proxy or a credential can reach them. Nothing in the recognition path opens a socket.
- **No invisible text layer.** Recognised text goes to the search index only; it is not written back
  into the PDF. Ruled out of 1.6.0.
