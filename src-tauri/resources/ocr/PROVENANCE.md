# Recognition payload provenance (P3.5)

P3.5 reads scanned pages by running **tesseract 5.3.0** as a subprocess, the same way P3.4 runs
qpdf. The thirty-two entries below are **fetched, not vendored** (`scripts/fetch-tesseract.ps1`), for the same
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
| Measured | 2026-12-06 for the original ten; 2026-12-09 for the twenty-one added below |

The installer is an NSIS package whose payload cannot be extracted without running it, so
`scripts/fetch-tesseract.ps1` verifies and copies from an existing installation (`-SourceDir`) rather
than downloading and silently executing a 53 MB third-party installer.

## The thirty-two entries

Sizes are the bytes that were measured, not copied from a manifest upstream. The total is
196,215,086 B.

| File | Bytes | Licence |
|---|---:|---|
| `iconv.dll` | 33,792 | LGPL-2.1-or-later |
| `icudt64.dll` | 27,547,648 | Unicode |
| `icuin64.dll` | 2,583,059 | Unicode |
| `icuuc64.dll` | 1,631,763 | Unicode |
| `libarchive-13.dll` | 776,211 | BSD-2-Clause |
| `libbz2-1.dll` | 71,168 | BSD-2-Clause-like (bzip2) |
| `libcurl-4.dll` | 570,880 | curl (MIT-like) |
| `libgcc_s_seh-1.dll` | 609,852 | GPL-3.0 WITH GCC runtime exception |
| `libgif-7.dll` | 39,955 | MIT-like |
| `libidn2-0.dll` | 148,992 | GPL-3.0-or-later |
| `libintl-8.dll` | 132,608 | LGPL-2.1-or-later |
| `libjbig-2.dll` | 57,344 | GPL-2.0-or-later |
| `libjpeg-8.dll` | 414,720 | IJG |
| `liblept-5.dll` | 12,166,848 | BSD-2-Clause |
| `liblz4-1.dll` | 124,416 | BSD-2-Clause |
| `liblzma-5.dll` | 148,480 | Public domain |
| `liblzo2-2.dll` | 139,795 | GPL-2.0-or-later |
| `libnghttp2-14.dll` | 140,800 | MIT |
| `libopenjp2.dll` | 384,000 | BSD-2-Clause |
| `libpng16-16.dll` | 219,648 | libpng |
| `libstdc++-6.dll` | 26,283,190 | GPL-3.0 WITH GCC runtime exception |
| `libtesseract-5.dll` | 111,242,096 | Apache-2.0 |
| `libtiff-5.dll` | 451,072 | libtiff |
| `libunistring-2.dll` | 1,829,888 | LGPL-3.0-or-later |
| `libwebp-7.dll` | 426,496 | BSD-3-Clause |
| `libwinpthread-1.dll` | 376,596 | GPL-3.0 WITH GCC runtime exception |
| `libxml2-2.dll` | 1,255,424 | MIT |
| `libzstd-1.dll` | 802,323 | BSD-3-Clause (dual) |
| `tesseract.exe` | 1,401,776 | Apache-2.0 |
| `zlib1.dll` | 91,136 | zlib |
| `tessdata/eng.traineddata` | 4,113,088 | Apache-2.0 |
| `tessdata/configs/tsv` | 22 | Apache-2.0 |

## Hashes

Every file's SHA-256, over the exact bytes the build ships. `tests/ocr_gates.rs` parses this table
per row and compares each value against a fresh hash of the file on disk, so a hash edited here
without a matching file — or a file replaced without editing its hash — both fail.

| File | SHA-256 |
|---|---|
| `iconv.dll` | `806b29c2da610a1f8145dc7934f779dd7a569e4a95beac6433d72a833b01feac` |
| `icudt64.dll` | `6f7113d864de9ae351401cd451ff50bcdc0229a02aa5940d40886dd8b1efc326` |
| `icuin64.dll` | `497271d8a61d8860e1e6015cb3b61a68e28362710358e68cd9893a261fb353fc` |
| `icuuc64.dll` | `8e4b6c0b87de0cd4db74a23ed85b83119f09942ec158a4131a8846afbc6264dc` |
| `libarchive-13.dll` | `00f394542b7036210f159bf583550bcf4e3f6fbc3d603d97ac7116d52b2fe5ec` |
| `libbz2-1.dll` | `ba76e2126aa0e0362fb5ca3ba405ff6a7e9e1cb8db40918048e35b6984630a50` |
| `libcurl-4.dll` | `b710a70a1745cebd7d8fecd344cc4a4d24f154df05e3822da873bd6742ab8bb7` |
| `libgcc_s_seh-1.dll` | `42f95669c6d32a8376758d9f392575e01937daeacc2181489ce74eac12a02a80` |
| `libgif-7.dll` | `6a57339650903245d86ee3351694e9732c7eca53bb5040027e29fe0f714f8abb` |
| `libidn2-0.dll` | `b165fafa21ae9059a15462879efa41f29e84640be31976d555965b0694bd6ca2` |
| `libintl-8.dll` | `d4af85fbd8b6c3d789e0cc814fccbcb793bcfb0f34289093c1dcaeafe664c8f2` |
| `libjbig-2.dll` | `b05159c2f94807498e577b617dde7e84ecd45a1e719690356c70180b5d9221b5` |
| `libjpeg-8.dll` | `4e07e2bd20b32ebf7bcfe308a31af86c097c1e3ecab29f71365dfc55039d87be` |
| `liblept-5.dll` | `0cd601363884c4fefb921feae9b8d5e5476df59958a2ee489e6c17018705dcf1` |
| `liblz4-1.dll` | `0d72a02dbdf68dec140e79d981e51492495cd4d0c11eba404dc90b3071103ed1` |
| `liblzma-5.dll` | `fc690e6ead8686563d7ae9a32fd16844b66d1edf24ac8cfea993a33f9a8e0fb0` |
| `liblzo2-2.dll` | `3c9a99d48e1d4aaa34e5d408e79c50cdb83fd6b9ab8b3a196efd6c97af8a7527` |
| `libnghttp2-14.dll` | `62d63cd9e02538b67bc89f59453155190b10f54db2bf9cc7a148a944994350a5` |
| `libopenjp2.dll` | `720bb3256672440f56a9d1cd65beb9d3306c04948020272d666080858feace6f` |
| `libpng16-16.dll` | `a06859349fbfa1ab9da9786bc8da497d3a6df5d8ec57618f13b8b915b31731a5` |
| `libstdc++-6.dll` | `63b740e630609516945306a7e529b8530c674b1cf126870f896a09a85564e369` |
| `libtesseract-5.dll` | `7b3e1d2aa6225e0e94ffc189695223eb7f491460d12a9258e4d2f28bb264d836` |
| `libtiff-5.dll` | `529b42e0de164c5f4c9e2a80587cb82dc1fa69755fc4fcdd75f6616c810a18c3` |
| `libunistring-2.dll` | `29f2a7b9ac87e86a8bbf0f29d36afd3479b8960702a5436a107807ed317dc626` |
| `libwebp-7.dll` | `8de24b18100ead0650d3e60897ecd2a6f8a7e3db5b0631f994a62f9a9698a574` |
| `libwinpthread-1.dll` | `9795b0dceee5f890ebedf97224c875dc980a9911220cc85418c336c59459aeee` |
| `libxml2-2.dll` | `400cce5f57bd3fa8c99ae1e604765e8d80ee031486e60256b6c02dde4b4b10e2` |
| `libzstd-1.dll` | `46df8fd6fe0a2f44189d21bfa276a0dcc27d692068626b13e5f3af2bdf46f445` |
| `tesseract.exe` | `294a843e691b449b68b486d4c11629fd9a0539a0832844a096bdf7149b7bf69f` |
| `zlib1.dll` | `f562e75b9a3929f1fefd84b2a76399f7e74e6e5dbda11a7657898f41c3a673f6` |
| `tessdata/eng.traineddata` | `7d4322bd2a7749724879683fc3912cb542f19906c83bcc1a52132556427170b2` |
| `tessdata/configs/tsv` | `59d079bb75d8b3d7c839a3564580cb559e362c93a9d70f234e421c0c3e767e04` |

## Why the payload is this large

**This is the UB-Mannheim build, and it is the ICU-heaviest one available.** Three of the thirty-two entries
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

The original ten files covered four families. The import closure adds more, including copyleft — see the note under the table.

| Component | Licence |
|---|---|
| tesseract, `eng.traineddata` | Apache-2.0 |
| Leptonica (`liblept-5.dll`) | BSD-2-Clause |
| ICU (`icudt64`, `icuin64`, `icuuc64`) | Unicode licence |
| MinGW runtime (`libstdc++-6`, `libgcc_s_seh-1`, `libwinpthread-1`) | **GPL-3.0 WITH the GCC runtime exception** |
| `libcurl-4`, `libgif-7`, `libjpeg-8`, `liblz4-1`, `liblzo2-2`¹, `libxml2-2`, `libnghttp2-14`, `zlib1`, `libarchive-13`, `libopenjp2`, `libpng16-16` | permissive (MIT / BSD / curl / zlib / libpng / IJG) |
| `libidn2-0`¹, `libjbig-2`¹ | **GPL-2.0-or-later / GPL-3.0-or-later** |
| `iconv`, `libintl-8`, `libunistring-2` | LGPL-2.1-or-later / LGPL-3.0-or-later |

¹ **Not resolved by this record.** These three are copyleft and each is a *static* import of a file
that is itself required — `libidn2-0` of `libcurl-4`, `libjbig-2` of `libtiff-5`, `liblzo2-2` of
`libarchive-13` — so none can be omitted without the engine failing to start, which is the very
defect this payload previously shipped. Shipping GPL binaries beside a proprietary product is a
distribution decision for the product, not a packaging decision for this record. It is written down
here so that the choice is visible rather than made silently by a file list. `libjbig-2` states
"Licence: GPL" in its own version banner; `libidn2-0` states "GPLv3+"; `liblzo2-2` carries the
standard LZO GPL notice.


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
