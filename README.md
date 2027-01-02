# DocuPro

![DocuPro — Edit · Annotate · Manage Documents](brand/docupro-lockup.png)

A local-first PDF reader and editor for Windows. Read, search, and edit your
own documents — edit text in place, annotate, protect, redact, sign, organise,
fill forms, check accessibility, and produce standards-checked copies. Nothing
ever leaves your machine.

- 📐 [Architecture design (draft)](docs/ARCHITECTURE.md) — components, modules, roadmap.
- ✅ [Frozen decisions (v1.0)](docs/DECISIONS.md) — resolves the architecture open questions. **Read this first.**
- 🎛️ [UX specification](docs/UX-DESIGN.md) — surfaces, states, and `UX-###` requirements derived from the shipped build; feeds phase designs.
- 🗺️ [P3 plan](docs/P3-PLAN.md) — the phase programme, through P3.17 (v1.15.0).

## Privacy

Documents are read from your local disk and never transmitted anywhere.
There is no server, no account, and no telemetry. Signatures are offline by
design: the file hash never leaves the machine, and revocation information is
read only from the document itself or from certificates the user imports.
The PDF/A standards check, accessibility checker and Compare files are DocuPro's
own local checks — no online validator, no upload.

## Features

- **Read:** PDF (native PDFium), TXT, Markdown; dark mode; bookmarks; a library
  with full-text search (FTS5) and a background indexer; single / continuous /
  facing / continuous-facing page layouts; zoom-to-fit (page, width, height) and
  actual size; a thumbnails pane; autoscroll; a floating zoom menu; reading
  reflow; read aloud through the OS speech engine; Windows Explorer
  preview/thumbnail handlers and a default-PDF manager.
- **Navigate the shell:** a Home surface, document tabs, an icon rail, and an
  All tools catalogue — every tool owns its panel in the left column.
- **Select text:** a selectable-text layer over the page, with a selection
  menu (copy, highlight, underline, search) and a selectable run highlight.
- **Edit text in place:** structure-aware boundaries and line-level reflow;
  merged runs; font substitution AND font embedding/subsetting for the edited
  text; rotated/transformed text; CID/Type0 editing; an on-page inline edit box
  with a live preview, commit/cancel at the box, in-refusal alternatives
  (shrink, reduce font size, extend onto the next line, copy) and a panel-list
  fallback.
- **Annotate:** 13 annotation kinds (markup: highlight, underline, strikeout,
  squiggly; notes: sticky, text box, callout, typewriter, free text; ink;
  line/arrow; rectangle, oval); a comment pane with replies and statuses;
  XFDF import/export; annotation search with jump-to-hit; annotation visibility
  toggle; page-operation undo.
- **Protect:** password and permission encryption written through the atomic
  save path (AES-128/rev 4).
- **Redact:** true removal — the content is deleted from the file, never
  painted over; metadata sanitize; reachability GC with xref integrity so
  nothing dangles. Removal covers text runs, image XObjects and annotations.
  **It does not cover vector graphics:** a filled
  path, chart or logo drawn under a mark stays in the file, and a mark that
  covers only such drawing is refused with a warning naming what remains
  rather than quietly reported as a success.
- **Sign:** offline PFX/PKCS#12 import, CMS/PKCS#7 detached signatures, DocMDP
  certification, a signing ceremony with persisted state (unsigned /
  partially-signed / sealed / rejected), an append-only local audit trail, a
  printable verification report that states the badge's limits, owned signature
  fields, and signature badges — strictly no network. Signing writes a
  new file beside the original and never rewrites it.
  The badge reports `valid` / `modified` / `unknown` / `unsigned` and is
  deliberately conservative: trust is local configuration only. A certificate
  chains to something only if you imported it, and revocation information comes
  from the document itself or from a revocation list you imported — never
  fetched. With nothing imported a sound signature reads `unknown`, never
  `valid`; importing the issuer's certificate and its revocation list is what
  lets a signature read `valid`. Signing with a certificate from the Windows
  store: choose a certificate with a private key from the store, or import a `.pfx`.
- **Forms:** AcroForm fill and save; XFDF form-data import/export; **Prepare
  Form** — draw a region and create text, checkbox, radio, list, dropdown and
  signature fields (pending fields, one Save); barcode fields (PDF417/QR);
  auto-detect form fields; FDF form-data import/export.
- **Fill & Sign:** drawn, typed, and image visual signatures — with the
  permanent no-cryptographic-weight label: *"Visual signature — no
  cryptographic weight. This is not a digital signature."*
- **Organise and compress:** insert, combine, crop, rotate, delete, extract,
  split, move and number pages; compress through the bundled qpdf sidecar
  (refuses an intact signature rather than destroying it); export/split pages;
  flatten; watermark.
- **OCR:** scanned pages with no text layer are recognised on-device (bundled
  tesseract, English) so their words are searchable; nothing leaves the machine.
- **Accessibility:** a tags tree of the document's `/StructTreeRoot`; a
  reading-order overlay with reorder (written to a new copy); autotag of an
  untagged document to a new copy (justified heuristics only, reporting what was
  left); an on-demand accessibility checker with named finding codes
  (`NO_TAGS`, `NO_LANG`, `NO_TITLE`, `NO_ALT`, `NO_TABLE_HEADER`,
  `NO_FORM_LABEL`, `READING_ORDER`), "not checked" where it cannot decide, an
  HTML report, and `/Lang` / `/Title` / `/Alt` edits.
- **Document production:** PDF/A-2b save (a minimal conformance pass writing an
  XMP identification, an sRGB `/OutputIntent` and `/ID`, dropping JavaScript,
  embedded files, encryption and `/NeedAppearances`, and naming what it dropped);
  DocuPro's own PDF/A-2b standards check with an HTML report — **not veraPDF and
  not a certification**, with font embedding listed as "not checked"; Print
  comment summaries (a sibling copy with comment-summary pages handed to the OS
  print verb); and Compare files (a page-level text + annotation diff of any two
  documents, with click-to-page highlight).
- **Not in v1:** EPUB/DOCX, any form of sync or cloud, a raster page-print
  pipeline, pixel comparison, PDF/UA or veraPDF certification, and screen-reader
  simulation.

## Platform

Windows-only for v1; macOS/Linux are possible later. The installer is per-user
(never a per-machine install), bundles PDFium, downloads the WebView2 runtime
only if it is missing.

## Shipped

- ✅ **v1.0.0** — the text-editing programme (in-place edits through reflow) complete.
- ✅ **v1.0.1** — DocuPro naming + library migration.
- ✅ **v1.1.0** — the annotation programme (13 kinds, comment pane, XFDF, annotation search).
- ✅ **v1.2.0** — protect, redact, and offline signatures.
- ✅ **v1.3.0** — forms: AcroForm fill and XFDF form-data import/export.
- ✅ **v1.4.0** — Fill & Sign: visual signatures, with the permanent no-cryptographic-weight label.
- ✅ **v1.5.0** — organize completion (insert, combine, crop, numbering) and compress.
- ✅ **v1.6.0** — on-device OCR: scanned pages become searchable.
- ✅ **v1.6.1** — search finds the words on a scanned page (OCR fixes).
- ✅ **v1.7.0** — the UX shell (Home, tabs, icon rail, All-tools catalogue), every tool owns its
  panel, the selectable-text layer, page-operation undo, and the signing framework.
- ✅ **v1.8.0** — view modes (single / continuous / facing / continuous facing), zoom-to-fit
  (fit page / fit width / fit height / actual size), and the thumbnails pane.
- ✅ **v1.9.0** — reading comfort: autoscroll, zoom floating menu, reading reflow, read aloud,
  Explorer preview/thumbnail handlers, default-PDF manager.
- ✅ **v1.10.0** — forms and signing leftovers: image Fill & Sign, form field authoring,
  barcode fields, auto-detect form fields, FDF form-data import/export.
- ✅ **v1.11.0** — text-editing polish: in-refusal alternatives, multi-line growth, copy
  affordance, merged-run fit.
- ✅ **v1.12.0** — on-page text editing: rail mode, inline box, live preview, refusal at the
  box, panel-list fallback.
- ✅ **v1.13.0** — accessibility suite: tags tree, reading-order overlay with reorder, autotag
  to a new copy, and an on-demand accessibility checker with an HTML report.
- ✅ **v1.14.0** — document production: PDF/A-2b save and standards check with an HTML
  report, comment-summary printing through the OS print verb, and Compare files.
- ✅ **v1.15.0** — branding: the brand tile as the app/installer icon, the `.pdf` file-type icon,
  the installer wizard art, the toolbar mark, the brand-blue accent, and Settings → About with
  the lockup (awaiting the installer hand test).

## Stack

Tauri 2 + Rust backend (native PDFium rendering, SQLite + FTS5) with a
React + TypeScript frontend.

## Status

**The P2 text-editing programme and the P3 parity programme have shipped.** Through
v1.15.0 a document can be read, searched (including scanned pages — the recognised text is
selectable), edited in place, annotated, protected, redacted, signed with a ceremony and
an audit trail, organised, compressed, and filled; its accessibility can be checked and
tagged, and a copy can be saved as PDF/A-2b with DocuPro's own standards check and report,
comments printed, and two documents compared. 1.7.0 delivered the UX shell (Home, tabs, icon
rail, All-tools catalogue), 1.8.0 the view modes and thumbnails, 1.9.0 reading comfort,
1.13.0 accessibility, and 1.14.0 document production. The remaining optional-later ledger
is not scheduled.

- ✅ P0 — Skeleton: app shell, provider seam, SQLite schema, full command surface.
- ✅ P1 — Read PDF: PDFium rendering, page navigation, zoom, text extraction,
  background indexing into FTS5, and a search UI.
- ✅ P2 — Text editing: structure-aware in-place edits through line-level reflow.
- ✅ P3 — Parity programme: annotations, protect/redact/signatures, forms, Fill & Sign,
  organize/compress, and OCR. See `docs/P3-PLAN.md`.

## Build

Requirements: **Rust stable**, **Node 22+**, and on Linux the Tauri system
dependencies (`libwebkit2gtk-4.1-dev libgtk-3-dev libayatana-appindicator3-dev
librsvg2-dev libsoup-3.0-dev`).

```bash
npm install
```

### Running the app

```bash
npm run tauri dev      # desktop app, hot reload on both sides
npm run tauri build    # Windows installer (NSIS) in src-tauri/target/release/bundle/
```

`tauri dev` starts the Vite server and the Rust binary together. The first run
compiles the full Tauri dependency tree (~5 min); later runs are incremental.

**UI-only iteration**: `npm run dev` serves the frontend at
http://localhost:1420 in a normal browser. The UI renders and the error banner
works, but every `invoke()` fails — there is no Rust backend, so `list_library`
surfaces `UNKNOWN`. Useful for styling; not for anything touching data.

**This app cannot run on a headless machine.** It is a native desktop GUI, and
Tauri panics at startup with `Failed to initialize GTK` when there is no display.
On a Linux box without a desktop session, prefix with `xvfb-run -a`, or work on
Windows (the v1 target). This applies to the dev sandbox used to build P0.

### Windows installer

```bash
npm run tauri build
```

The NSIS installer lands in `src-tauri/target/release/bundle/nsis/`. It installs
**per-user** (no admin rights), bundles PDFium so PDF support works with no setup,
and downloads the WebView2 runtime only if the machine lacks it.

**Build the installer on Windows.** It cannot be cross-compiled from Linux/macOS
in practice: the WebView2 and MSVC pieces are Windows-only, and Tauri's Windows
bundler is not usable on a Linux host. `npm run tauri build` therefore only
produces a Windows installer when run on Windows.

Two supported routes:

1. **Locally on Windows** — install Rust + Node, then `pwsh ./scripts/fetch-pdfium.ps1`
   followed by `npm run tauri build`.
2. **GitHub Actions** (`.github/workflows/release-windows.yml`) — tag a commit and
   the installer is built on a real Windows runner and attached to the release:

   ```bash
   git tag v0.1.0
   git push origin v0.1.0
   ```

   Or run the workflow manually from the Actions tab to get the installer as a
   downloadable artifact without publishing a release.

### PDFium

PDFium is a ~4 MB native library bound at runtime, so it is **fetched rather than
committed**. Fetch it once on Windows:

```powershell
pwsh ./scripts/fetch-pdfium.ps1
$env:PDFIUM_LIBRARY_PATH = "$PWD/src-tauri/resources/pdfium.dll"   # for `tauri dev`
```

The installed app finds it automatically — it is bundled beside the executable, and
the loader also probes a `resources/` subdirectory. If PDFium is missing entirely,
opening a PDF reports a clear `PDFIUM_UNAVAILABLE` error; text and Markdown files
work regardless.

**Resolution order** (first hit wins):

1. `PDFIUM_LIBRARY_PATH`, if set. A value that does not point at a real file is
   reported as an error rather than silently ignored — a typo here is worth
   surfacing.
2. `pdfium.dll` next to the executable — where the NSIS installer places it.
3. `resources/pdfium.dll` next to the executable or a close ancestor directory —
   covers `tauri dev`, which runs from `target/<profile>/`.

**Troubleshooting.** If a PDF reports `PDFIUM_UNAVAILABLE`:

- Confirm the DLL is actually present: `Test-Path "$env:LOCALAPPDATA\Programs\DocuPro\pdfium.dll"`.
- Check architecture: the fetch script downloads **Windows x64**. An ARM64 build
  cannot load it.
- Set `PDFIUM_LIBRARY_PATH` to an absolute path to bypass resolution entirely.
- The error message names the path that was tried and why it failed.

## Tests

```bash
cd src-tauri && cargo test          # schema, FTS5, search, library, providers,
                                    # render cache, indexer, memory assertion
cd src-tauri && cargo clippy --all-targets -- -D warnings
cd src-tauri && cargo fmt --check
npm run build                       # typecheck + frontend bundle
```

A green `cargo test` is **not** on its own evidence that rendering works. The
PDFium-backed tests (rasterization, the render cache, the memory assertion, most of
the text-edit suite) carry `#[ignore = "requires a real PDFium library"]` and skip
themselves where PDFium is absent — which is the normal case on Linux, because the
loader wants a Windows `pdfium.dll`.

**Linux dev VM: the library is a local, untracked drop.** `src-tauri/resources/
libpdfium.so` is **not in git** — `src-tauri/resources/.gitignore` ignores the whole
directory, and the file is an **aarch64** build (7,971,376 bytes) placed there by
hand. A fresh checkout therefore has **no library at all**, and on Linux a bare
`cargo test` ignores every PDFium test silently. To run them, name the file
explicitly; there is no fallback path that finds it:

```bash
cd src-tauri && PDFIUM_LIBRARY_PATH="$PWD/resources/libpdfium.so" \
  cargo test -- --include-ignored
```

With the variable set, the full suite is **1574 passed, 0 ignored** (the pinned
count the gate asserts). Without it the PDFium-backed tests fail with
`PdfiumUnavailable` rather than skipping, because this shape asks libtest to run
them. The Windows job in `ci.yml` fetches `pdfium.dll` and runs with the variable
set, which is why CI never sees the failure. This has cost three sessions — the file
being present is not the same as the loader reaching it.

**Do not** add `--include-ignored` to the Linux CI job or a PDFium fetch for Linux:
the product ships Windows-only, the runner is x64, and the only library that exists
here is the untracked aarch64 drop. See the comment at the top of that job.

The full render path is exercised in CI on `windows-latest`, which fails the
build if any of those tests skipped.

## License

Dual-licensed under either of

- Apache License, Version 2.0 ([LICENSE-APACHE](LICENSE-APACHE))
- MIT license ([LICENSE-MIT](LICENSE-MIT))

at your option.

Unless you explicitly state otherwise, any contribution intentionally submitted
for inclusion in the work by you, as defined in the Apache-2.0 license, shall be
dual licensed as above, without any additional terms or conditions.
