# P3 — Acrobat-parity programme (PLAN)

Status: **APPROVED in principle** by the user on 2026-11-01 (rulings recorded in
`docs/DECISIONS.md` §9; inventory in `docs/P3-GAP-ANALYSIS.md`). Phases below are
**named, not designed**: every phase gets its own design doc, frozen decisions
before code, user sign-off, then implementation — the stage gate that has governed
every phase since P2.4.

> **Design docs written 2026-11-03, signed off, and both phases shipped.** The rename
> housekeeping (`docs/P3-rename-housekeeping-DESIGN.md`) shipped at **`v1.0.1`** and P3.1
> annotations (`docs/P3.1-annotations-DESIGN.md`) at **`v1.1.0`**, both hand-tested on their
> installers before the tag (Q9). This paragraph described them as unstarted for two versions
> after that stopped being true; the phase rows below are the record that replaced it.

> **Entry condition: SATISFIED 2026-11-02.** P2.8 closed with tag `v1.0.0` at `1e6bfd8` —
> the user hand-confirmed the installer (build-only dispatch `41461007177`), the tag run
> published a full release carrying `Document Reader_1.0.0_x64-setup.exe`, R-7 is ticked,
> and A10 sits in the Have column (`c16c388`). **P3 is armed.** The rename housekeeping was the
> first phase (tree reserved **1.0.1** for it) and shipped on 2026-11-03; P3.1 followed.

> **Where the programme stands (2026-12-25, P3.11 built at 1.9.0).** P3.1–P3.5 are shipped and
> hand-tested through `v1.6.1`. **P3.6 (the P3.6a UX shell), P3.7 (every tool owns its panel),
> P3.7d (the shell defects the 1.6.2 hand test found), P3.8 (the selectable-text layer), C-9/U-3
> (page-operation undo) and P3.9 (the digital signing framework) closed at `v1.7.0`** on the
> user’s confirmation of the installer `DocuPro_1.6.2_x64-setup.exe` (53,010,811 bytes,
> sha-256 `127c3511f3b41b9097540819134611871ee03fc870de5c3137b3437bbcf801e7`, build-only run
> `50852504114` at `8d490a0`), re-versioned to 1.7.0 and tagged. See `docs/RELEASE-NOTES.md`
> §1.7.0. **P3.6 as named in §1 of the table below (view modes: continuous/facing, fit
> page/width, thumbnails) did not ship in 1.7.0; it was promoted to P3.10, and P3.10 closed at
> v1.8.0** (2026-12-24) on the hand test of `DocuPro_1.8.0_x64-setup.exe` (run `51473774098` at
> `1f3c1e8`); see `docs/RELEASE-NOTES.md` §1.8.0. **P3.11 (reading comfort) has all six rows
> `[x]` at 1.9.0 and is awaiting the installer hand test (Q9)**; see `docs/RELEASE-NOTES.md`
> §1.9.0. `docs/P3-GAP-ANALYSIS.md` §1 is the long-form statement.

Requirements source: `docs/reference/document-reader-capabilities.md`.
Charter: local-first (DECISIONS §9.1). Version cadence: one minor bump per phase
(Q7 rule), continuing after 1.0.0.

## 1. Phase rows

| Phase | Delivers | Ruling | Notes and invariants | Version |
|---|---|---|---|---|
| **Rename housekeeping** ✅ | Product name + bundle identifier → **DocuPro** | R5 | Accepted consequence (DECISIONS §9.5): the identifier is the Windows upgrade identity, so existing hand-test installs update by reinstall and both entries appear in Add/Remove — deliberate now, costly later. **Delivered and hand-tested 2026-11-03** on the installer from dispatch `41651299040` at `330a4ad`; tagged `v1.0.1` there | 1.0.1 |
| **P3.1 — Annotations breadth** ✅ | Palette to ~15 types (highlight family: highlight/underline/strikeout/squiggly; note family: sticky/textbox/callout/typewriter; ink; line/arrow; rect/oval/polygon-family shapes), comment-manager pane (list/sort/filter/statuses), reply chains, XFDF import/export | — | Annotations stay **real PDF annotations** written by the lopdf path (P2-D3), DB remains the source of truth (P2-D4), FTS5 push and jump-to-page keep (P2-D5/D5c), undo keeps its coalescing rules (P2-D7). Sharing stays Out (charter). **CLOSED at v1.1.0** — see below | 1.1.0 |
| **P3.2 — Protect & redact + offline signatures** ✅ | Password + permissions **on save**; true redaction (mark/apply) incl. search-and-redact text patterns; sanitize / remove-hidden-info; PKCS#7 sign + verify, certify (DocMDP), certificate selection from the Windows store | R3 | Redaction and signatures carry **correctness obligations**: named invariants up front in the phase design (per the B-1 note). R3: offline only — no TSA call, the document hash never leaves the machine; timestamping/trust-services stay Out until separately ruled. Redaction ≠ delete-pages+flatten; the design must prove content removal, not visual hiding  **Delivered and hand-tested 2026-11-13** on the installer from dispatch `43164026953` at `b2d0b3b` (`DocuPro_1.2.0_x64-setup.exe`, 11,091,275 bytes, sha-256 `989e2dfb…c2597c30`). The one case that did not complete is vector drawing under a mark, which is the **decided** behaviour (§8) and now has its own future row in §2 — not a defect. | 1.2.0 |
| **P3.3 — Forms** ✅ | AcroForm fill (text/checkbox/radio/list/dropdown) + save through the edited-copy discipline (P2-D2); **XFDF** form-data import/export (FDF refused by name, §10 R7) | R6, R7 | **Delivered and hand-tested 2026-11-22** on the installer from build-only dispatch `43779925996` at `eb1c1dd` (`DocuPro_1.3.0_x64-setup.exe`, 11,132,829 bytes, sha-256 `3678e92de2636ee7f5c1a30a9f3a54306b0979d19f9bad8f39a478ee2952c8d2`); tagged `v1.3.0` on a later docs-and-scripts-only commit, the delta stated in `docs/RELEASE-NOTES.md` §1.3.0. The user's verdict covered the full acceptance list: install and About 1.3.0; a checkbox tick on click with no write, exactly one sibling copy on save, and the tick visible after reopening in this app and in a separate viewer; a text field rendered once and persisting; the flat LEA form refused by name; the protect prompt and a protected reopen; redaction text removal with the vector warning; signature permitted at `P=2` and refused at `P=1`; the valid-with-anchor, modified and unsigned badge states; and the XFDF round trip. Design: `docs/P3.3-forms-DESIGN.md` (frozen 2026-11-14). The row's old "pdfium-render form FFI spike first (`pub(crate)` per P2-DESIGN F1/F7)" premise was **measured wrong** on 2026-11-13: text fields fill through the public API, and F1/F7 are annotation-creation and true redaction, not forms. What *is* measured: `set_checked` in **pdfium-render 0.8.37** returns `Ok` and writes `/V(Yes)` as a **string** with no `/AS`, so buttons cannot ship through the crate — **ruled 2026-11-14: we write `/AS` and a name-typed `/V` with `lopdf`, proved by a pixel test that the box ticks in a real viewer** (`63832a2`: 0 dark pixels before the fill, 212 after, at 4x; two mutated writers caught). Combo/list have no mutable accessor at all. A real-producer fixture is permitted without personal data (README must say what it is and why). **Two further rulings the same day:** form fill is permitted on a certified document at `P=2` and `P=3` and refused only at `P=1` (R6, ISO 32000-1 Table 254 — the gate landed as `0d09809`), and **XFDF only, FDF refused by name** (R7, returnable as a designed row; refused by *content*, so a renamed `.fdf` does not get past it). What the pixel test does **not** prove, and the notes say so: Acrobat/Preview agreement, and the `/NeedAppearances true` path where a viewer ignores our `/AP`. Authoring (create fields, tab/calc order) and barcode fields remain optional rows needing their own design. Fill & Sign is **not** here — see P3.3a | 1.3.0 |
| **P3.3a — Fill & Sign (visual signatures)** ✅ | Drawn / typed / image signature placed as a page overlay, with a visible permanent "visual signature, no cryptographic weight" label | — | **Ruled 2026-11-14: its own phase, the phase after forms.** Shares no machinery with AcroForm (a content overlay, not a field-dictionary edit) and would double P3.3's hand-test surface. Inherits D-F8 and I-F6 from `docs/P3.3-forms-DESIGN.md`: never presented beside P3.2's `valid`/`modified` badges, and no code path returns a cryptographic verdict for one. **Design frozen and signed off 2026-11-22** — `docs/P3.3a-fill-and-sign-DESIGN.md`. **Implemented at 1.4.0**, all ten §6 acceptance rows in the tree and the gates green in both cargo shapes with PDFium. **Closed and `[x]` on the user's hand-test verdict of 2026-12-04**, which passed on `DocuPro_1.4.0_x64-setup.exe`, 11,105,188 bytes, sha-256 `fe6ecca0368c86212a9051c715b9cea15ad7066a6cedeb1accaff7c5d93bbedd`, built by **build-only dispatch `46097010978`** from **`c23f47d`** — the installer was downloaded from the run's artifact and hashed here rather than taken on trust. The verdict covered the full acceptance list in one sitting: install and About 1.4.0; the flat LEA form refused by name; the fillable reportlab form taking a checkbox tick and text, saved, reopened, and visible in a separate viewer; Fill & Sign drawing and typing on the LEA page with the permanent label reading *"Visual signature - no cryptographic weight. This is not a digital signature."*; the protect prompt and a protected reopen; redaction removing text with the vector warning; and the badge states, where a Fill and Sign overlay produced **no** badge and no cryptographic verdict. It also covered the D11–D16 defect set and the D8/D9 zero-write regression, which is what makes this a verdict on the whole 1.4.0 tree rather than on Fill & Sign alone. **The carriers were already 1.4.0 at `c23f47d`** — the bump landed as `ae3dd37` on 2026-11-24, an ancestor of the hand-tested commit — so no version-string delta had to be invented, which the v1.0.x and 1.3.0 rounds both had to disclose. `v1.4.0` tags two commits later, because `c23f47d`'s own `scripts/ralph/gate.sh` still carried the pre-D14 pins and would have gone red at the tag; the delta is two workflows, three test files, one script and two documents, and `git diff c23f47d..v1.4.0 -- src/ src-tauri/src/` is empty, so nothing the installer is compiled from moved. **Scope corrected at sign-off (Q1): 1.4.0 ships drawn and typed only; image signature is deferred to its own later unit** with its own design and hand test, because its correctness surface (colour space, `/SMask`, decode filters, bomb guard) must not hold the drawn/typed verdict hostage. The label is artifact-resident (Q2) and reads *"Visual signature — no cryptographic weight. This is not a digital signature."* (Q3); drawn pen is the engine's fixed 2pt (Q4). The LEA no-`/AcroForm` fixture is verified on this machine (Q5) | 1.4.0 |
| **P3.4 — Organize completion + compress** ✅ | Page **insert** and combine files, crop, page numbering/Bates-light; compress/optimize (linearization + object-stream cleanup + optional lossy image recompression) | R4 | Page insert landed as `insert_pages`, and `combine_documents` is built on it, which clears the **insert** half of B1b. The phase row used to say it retired `pages::merge`; it did not — `pub fn merge` is still in `editor/pages.rs` with no production caller, and `docs/P3-GAP-ANALYSIS.md` §1 records that as the one open B1b half. Compress runs in a **bundled qpdf sidecar process** (Apache-2.0): bundling, invocation and crash containment frozen in the phase design before code; the editor's own writer never shells out silently. **Built and awaiting hand-test (2026-12-04)**: `DocuPro_1.5.0_x64-setup.exe`, 13,415,910 bytes, sha-256 `b8399ec84dc6efac4a328428d1d8a1d998179d711190d87b61343d47ff25aaaa`, from build-only dispatch `47385638171` at `6e6e0f3`; the artifact was downloaded from the run and hashed here rather than taken on trust. CI is green on the same commit (`47385595915`). **Not `[x]` — the installer is unhand-tested**, and per `AGENTS.md` that is the only thing that closes a phase. Compress is the half that needs hands on it: it shells out to a bundled binary, and the three defects that reached CI (§`docs/P3.4-ORGANIZE-COMPRESS-DESIGN.md` 6.1 — the `externalBin` suffix, an open output handle that made the feature fail on Windows entirely, and a defective test fixture) were all invisible to a suite that had never executed row 9. The two things a hand test must settle that no row covers: that the **UI copy** of §5.1 is what a user reads, and that compress on a real document of theirs produces a file that opens in an independent viewer. Design: `docs/P3.4-ORGANIZE-COMPRESS-DESIGN.md`, §6 row 9 CLOSED on qpdf 12.4.2 / Windows x64. **D17 (2026-12-05): that installer cannot run compress, and the artifact says so where no test did.** Extraction of `47385638171`'s payload found **`qpdf.exe.exe`** at the application root and no `qpdf.exe`, so `resolve_compress_sidecar` resolves nothing and compress refuses with `COMPRESS_UNAVAILABLE`. Cause: `externalBin` was declared as `resources/qpdf/qpdf.exe`; the mechanism treats an entry as a *prefix*, appending `-{triple}.exe` to find the build input and stripping only `-{triple}` to derive the installed name, so `.exe` survived and doubled. Every source-tree test passed, because every one of them resolves a path it was handed. Fixed by declaring `resources/qpdf/qpdf` (build input now `qpdf-x86_64-pc-windows-msvc.exe`), with the derivation reproduced in `tests/qpdf_bundle.rs` and the **extracted artifact** asserted by `tests/installer_layout.rs`, which the release workflow now runs against the built installer and separately checks did not skip. Mutation-verified: M14b (entry ends in `.exe`) and M14c (entry points at a nonexistent directory) are both CAUGHT, and the layout guard fails on the real `47385638171` payload while passing on the corrected layout. **The hand test must be re-run on a new installer**; the previously recorded artifact is not hand-testable. **Rebuilt and layout-verified (2026-12-05)**: `DocuPro_1.5.0_x64-setup.exe`, **13,420,429 bytes**, sha-256 `1ae02d688c71ee1961e75a0495d240cc48e9b6c1ddf968b795c61423f9c35c5f`, from build-only dispatch `47464390401` at `3d6cb49` (CI green on the same commit, `47464386599`). The payload was extracted here and checked: `qpdf.exe` (19,456 B, sha-256 `1bdaf878…e36c0ff` — the pinned value) at the application root, the four DLLs under `qpdf/`, and no `qpdf.exe.exe` anywhere. The release workflow now performs that same extraction on every build, so a defect of this class fails the build rather than reaching a hand test. **Rebuilt again (2026-12-05, D18/D19)**: `DocuPro_1.5.0_x64-setup.exe`, **13,423,492 bytes**, sha-256 `62a437df5ec328220415fe9ea9ecb4cfe6ef0c6149bc94fdff738276857489ff`, from dispatch `47546665894` at `0e21b16` (CI green on the same commit, `47546645327`; the release job's own "Assert the installer contains the files the runtime resolves" step passed, which is the extraction guard, and "Attach installer to release" skipped as designed because there is no tag). **This installer is the first that can actually run compress and organize**: the two installers before it shipped those surfaces unreachable — `CompressDialog` and `OrganizePanel` were each imported by nothing, so five features (compress, insert, combine, crop, numbering) had no control anywhere in the app. Fixed in `0e21b16`'s history and guarded by `App.test.tsx` mounting the real application with a document open; mutation-verified by cutting each mount (M19-M21) and by making the compress control vanish instead of explain. The hand test must be run **on this artifact**, not on either earlier one. **DELIVERED AND HAND-TESTED 2026-12-06.** The user's verdict, verbatim: *"All tests are passed. Close the phase and release."* Tested artifact: `DocuPro_1.5.0_x64-setup.exe`, **13,423,492 bytes**, sha-256 `62a437df5ec328220415fe9ea9ecb4cfe6ef0c6149bc94fdff738276857489ff`, from build-only dispatch `47546665894` at commit `0e21b16`. Tag `v1.5.0` names `fe3f108`, which differs from that commit by **one line of this file and nothing else** — `git diff --numstat 0e21b16..fe3f108` reports `1 1 docs/P3-PLAN.md`, and no path under `src/`, `src-tauri/src/`, `src-tauri/tests/`, `.github/` or `scripts/` appears in the diff — so the tag names the code that was tested rather than a rebuild of it. **The first attempt did not work and the row says so on purpose:** in installers `47463333208` and `47464390401` (both at `3d6cb49`) compress and organize were *unreachable* — `CompressDialog` and `OrganizePanel` were each imported by nothing, so five features (compress, insert, combine, crop, numbering) had no control anywhere in the app, while every guard stayed green because `command_callers.rs` stops at `src/api/invoke.ts` and a source-text row passes on an unmounted component forever. This build is the first hand-testable one; the verdict above is about it, not about them | 1.5.0 |
| **P3.5 — OCR** ✅ | Recognize text on-device (tesseract + bundled language packs), make scanned documents searchable **inside DocuPro** behind the extraction path — writing a cross-viewer visible/invisible text layer into the user file is **ruled out of 1.6.0** (sign-off Q2, `docs/P3.5-OCR-DESIGN.md` §7) and is its own later phase with its own encoding obligation, suspects-correction UX deferred | R2 | Entirely behind the `TextExtractor` trait seam (DECISIONS Q3 seam); no network calls, ever (charter). The detect-and-surface behaviour for image-only PDFs is superseded by recognition but the surface-not-fail rule keeps **Built and awaiting hand-test (2026-12-09)**: `DocuPro_1.6.0_x64-setup.exe`, **52,906,595 bytes**, sha-256 `d3cd9d0360189426d3a63a9edf25c4f08e0e440a5750a495b7e1e1a47623fff4`, from build-only dispatch `48421397535` at `2d30d53` (CI green on the same commit, `48419768030`). The artifact was downloaded from the run's artifact and hashed here rather than taken on trust, and its payload was extracted and checked against the record: all **thirty-two** entries under `ocr/` with `tesseract.exe` at `ocr/tesseract.exe` — the path `engine_for_app` resolves — `tessdata/eng.traineddata` **and `tessdata/configs/tsv`** beneath it, **all thirty-two hashes equal to the record**, every non-system import of all thirty shipped binaries resolved inside the payload, and no `qpdf.exe.exe` regression. **DELIVERED AND HAND-TESTED 2026-12-13.** The user's verdict, verbatim: *"It works."*
Tested artifact: `DocuPro_1.6.1_x64-setup.exe`, **52,934,182 bytes**, sha-256
`f8715f380042f38407ad4186da90b2b3bd9f6fb710d9479a0d59c8b93ecf71e9`, from build-only dispatch
`49052426968` at `a06f244`. Tag `v1.6.1` names that commit; the released asset is
**52,930,820 bytes**, 133 bytes smaller, because the tag triggered its own rebuild of the same
commit — the same non-reproducible-output delta recorded for v1.5.0, and no path under `src/`,
`src-tauri/src/`, `src-tauri/tests/`, `.github/` or `scripts/` differs between the two.

**Why it took seven installers, recorded because it is the useful part.** The engine could not
open `eng.traineddata` and the app could not see why, for four separate reasons stacked on top
of one another:

1. `lib.rs` managed the engine as a bare `OcrEngine` while the worker looked up
   `Arc<OcrEngine>`. Tauri resolves managed state by exact type, so the worker panicked before
   writing anything — no trace, no index, no message.
2. The first trace could not report its own failure: it wrote nothing and said nothing about
   why. A diagnostic that fails silently recreates the defect it exists to find.
3. A stderr classifier called any message mentioning `tessdata` a missing language pack, so an
   ordinary engine failure was reported to the user as *"this build recognises English only"* —
   a false claim about the installation. It was fixed once by replacing one substring with
   another substring about the same file, and shipped.
4. **The actual cause:** `resource_dir()` returns a `\?\-prefixed path on Windows. Rust's
   `Path::is_file` resolves it, Tesseract's own file handling does not, so `has_language("eng")`
   truthfully answered *present* while the engine truthfully answered *cannot open it*. Both
   statements were correct about the same file. Fixed by stripping the prefix at the boundary
   where a path is handed to a foreign program — the executable, the working directory and
   `TESSDATA_PREFIX`.

**The instrument that ended it was a change of policy, not a change of code:** the failure
report now quotes the engine's own stderr instead of paraphrasing it. The `\?\` was in
Tesseract's message from the first failing build; six rounds of reading our own code did not
produce it and one line of the child's output did. Permanent consequences kept in the tree:
`index-trace.log` beside `library.db` (every indexing decision, including the early returns,
plus the paths the engine resolved to), the in-app trace pane, and `for_child()` with its
UNC-and-borrow traps covered by tests that failed against the first version of the fix.

**The installer this replaces did not work, and that is why the row is being rewritten.** The previous artifact — `16a91c19…`, 50,256,640 bytes, from `47920567390` at `21459a5` — shipped a recognition engine that could not run. **On a mixed English and German document, the English pages were not searchable and nothing was reported**: no message, no error, no counter. Its green CI was not evidence to the contrary: the payload check compared the file list against itself and never asked what the binaries import. Two independent causes, both silent fallbacks that reported success: (1) thirteen of the engine's imports were absent from the payload — `libarchive-13.dll` and `libcurl-4.dll` for `tesseract.exe`/`libtesseract-5.dll`, seven image codecs for `liblept-5.dll` — so Windows refused the process before `main` (`0xC0000135`) and the empty stderr was swallowed; (2) `tessdata/configs/tsv` was absent, and because `tsv` names a *config file* rather than a format, the engine wrote plain text and the TSV parser found zero rows. The first build of the fix (`48414411237` at `a12aeab`) then failed on a trailing comma — a PowerShell `ParserError` in the payload-verify step, which only runs on `workflow_dispatch` and had therefore never executed. All three are closed with guards that derive the requirement (import closure from the binaries, payload against `bundle.resources`, PowerShell array syntax) and each is mutation-verified. **The two CI runs before this one measured nothing at all.** `47911035828` (covering `c95b73f` and `75ca6c9`) failed in the build script on both platforms — `glob pattern resources/ocr/*.dll path not found` — because the recognition payload was never fetched by either workflow and its globs were declared in the platform-shared config. No fmt, no clippy, no test executed, so **no test result from those commits exists**, and the counts recorded below are from `21459a5` onward. Two guards now hold that closed (`the_windows_only_payload_is_not_declared_in_the_base_config`, `every_fetched_resource_glob_has_a_fetch_step_in_both_workflows`), mutation-verified by removing each fetch line and by moving a glob back into the base config. The Windows floor of **1249** moved from derived to **measured** on `47918935886` | 1.6.0 |
| **P3.6a — UX architecture (DESIGN-FIRST)** | **A frozen UX architecture design and no product code.** It is the gate that P3.6 implements inside: it freezes the shell decisions — tool rail, tabbed inspector versus stacked panels, thumbnail strip, document tabs, the visual system of tokens and type scale, and per-surface states | — | **Design-first: this phase ships a document, not a feature.** Its deliverable carries the same obligations as every other phase design: evidence discipline (what is evidenced versus what is assumed, named per claim, never an assumption presented as a measurement), measured claims rather than estimates, and numbered sign-off questions for anything product-meaning. **Why this row exists, and it is not speculative:** P3.6's thumbnails pane and tabbed multi-document *are* the layout architecture, so building them before the layout is designed means doing the layout twice. P3.4 is the recorded cost of an ungoverned phase — three defects reached CI and two reached an installer, one of them (`CompressDialog` and `OrganizePanel` imported by nothing) making five features invisible to the user while every guard stayed green. **Available evidence is thin at drafting time and the design must say so:** the UX study that would have informed this exists only as an unfilled capture kit (`~/workspace/project/4d10079cd83b43c9bc37bd1013c7c7b5/ux-study`; verified 2026-12-06, `screens/` and `samples/` empty, both CSVs containing only `Example:` rows), and the user has stated the capture sessions will not be possible soon. The design is therefore drafted **only after P3.5's hand-test artifact is out**, so the two do not collide. | 1.8.0 |
| **P3.6 — View modes** | Continuous / facing / continuous-facing layouts, fit-page/fit-width/actual, thumbnails pane, tabbed multi-document | — | Render-cache keys must respect mode changes (P2-D6 lesson: keys carry path+page, mode enters the key space by design, not by hash); memory budget re-measured with facing layouts. **NOT DELIVERED at 1.7.0** — what shipped is the P3.6a UX shell (Home, tab strip, icon rail, All-tools catalogue), not view modes; 1.7.0 is that shell’s version. **Promoted to P3.10** (the P3.10 row below) | 1.7.0 |
| **P3.7 — Every tool owns its panel** ✅ | Delete the always-on settings column; each tool's settings open in the left panel beside the page, summoned from its catalogue card; Undo / Redo / Save and the page indicator stay as the only persistent controls | — | **Ruled 2026-12-14** after the 1.6.2 hand test: `EditorPane` still rendered eight always-mounted fieldsets (1,342 lines across four components) above the viewer, so the page began ~470 px down at 200% zoom. The eight sections were already catalogue cards, so S4.2's reachability guard passed while nothing was *summoned* — **a card that scrolls is not a launcher**, the P3.4 defect class in another coat. Rows P3.7.1–P3.7.7 are all `[x]`. **CLOSED at v1.7.0** on the user’s confirmation of the installer `DocuPro_1.6.2_x64-setup.exe` (53,010,811 bytes, sha-256 `127c3511…`) from build-only run `50852504114` at `8d490a0` (re-versioned to 1.7.0). Specification and mutations: `scripts/ralph/IMPLEMENTATION_PLAN.md` § P3.7 | 1.7.0 |
| **P3.8 — The selectable-text layer** ✅ | Recognised text becomes selectable on the page: pixel→PDF mapping, a text layer over the raster (or a DOM overlay derived from it), recognised words written at recognition time with the FTS index still built from the same words, per-page image-only state, and S5.1's "Recognize text" in a selection menu that now exists | — | **Scheduled by the 2026-12-14 ruling.** Reverses P3.5's Q2 (FTS-only storage) and Q6 (no pixel→PDF mapping), so it is a programme, not a row, and each row needs its own design note before code. Changes what the released statement *"you cannot select, copy, or highlight recognised text on the page in this release"* may say, which is row P3.8.1. Rows: `scripts/ralph/IMPLEMENTATION_PLAN.md` § P3.8. **CLOSED at v1.7.0** on the user’s confirmation of the installer `DocuPro_1.6.2_x64-setup.exe` (53,010,811 bytes, sha-256 `127c3511…`) from run `50852504114` at `8d490a0` | 1.7.0 |
| **P3.9 — The digital signing framework** ✅ | A signing ceremony (persisted state, panel beside the page, confirm-seal dialog), an append-only local audit trail, a printable verification report that states the badge’s limits, owned signature fields, partial/rejected signing persisted as a state; the PKCS#12 and Windows store signers unified behind one `Signer` trait | — | **Ruled 2026-12-16** (backlog gate cleared once P3.8 and C-9/U-3 were `[x]`); plan `docs/P3.9-SIGNING-FRAMEWORK-PLAN.md`. **CLOSED at v1.7.0** on the user’s confirmation of the installer `DocuPro_1.6.2_x64-setup.exe` (53,010,811 bytes, sha-256 `127c3511…`) from run `50852504114` at `8d490a0`. Timestamping, trust services, LTV, PKCS#11/HSM and server-side key transport stay out (local-first charter) | 1.7.0 |
| **P3.10 — View modes, zoom-to-fit and the thumbnails pane** ✅ | Page layouts (single / continuous / facing / continuous facing), zoom-to-fit (fit page / fit width / fit height / actual size), and a thumbnails navigation pane — the P3.6 row’s undelivered half | — | **Scheduled 2026-12-23** after the view-modes grilling (26 decisions frozen in `docs/P3.10-view-modes-DESIGN.md`). Six rows P3.10.1–P3.10.6 in `scripts/ralph/IMPLEMENTATION_PLAN.md` § P3.10. **Rows P3.10.1–P3.10.6 are `[x]` at 1.8.0** — the layout model, the virtualised strip, zoom-to-fit, facing spreads, the thumbnails pane and the close-out — **CLOSED at v1.8.0** on the user’s hand test of the installer `DocuPro_1.8.0_x64-setup.exe` (53,014,860 bytes, sha-256 `825d0bfb…`, run `51473774098` at `1f3c1e8`) — ruling Q9 met, verdict 2026-12-24 *"I tested and everything works"*. Not in scope: autoscroll, the zoom floating menu, and the rest of §2 | 1.8.0 |
| **P3.11 — Reading comfort: autoscroll, zoom floating menu, reading reflow, read-aloud, OS shell** ✅ | Autoscroll; the zoom floating menu; a reading-reflow text view; read aloud through the OS speech engine; Windows shell preview/thumbnail handlers; a default-PDF manager | — | **Scheduled 2026-12-25** (design `docs/P3.11-reading-comfort-DESIGN.md`, decisions frozen). Six rows P3.11.1–P3.11.6 in `scripts/ralph/IMPLEMENTATION_PLAN.md` § P3.11. **Rows P3.11.1–P3.11.6 are `[x]` at 1.9.0** — autoscroll, the zoom floating menu, reading reflow, read aloud, the Windows shell preview/thumbnail handlers, and the default-PDF manager + close-out — **CLOSED at v1.9.0** on the user"s hand test of the installer `DocuPro_1.9.0_x64-setup.exe` (53,339,056 bytes, sha-256 `ab00749f…`, run `51833190516` at `1be016d`) — ruling Q9 met, verdict 2026-12-25 *"it works now"*. Not in scope: the rest of §2 | 1.9.0 |
| **P3.12 — Forms & signing leftovers** | Image Fill & Sign; form field authoring; barcode fields (PDF417/QR); auto-detect form fields; FDF form-data import/export | — | **Scheduled 2026-12-25** (design `docs/P3.12-forms-leftovers-DESIGN.md`, decisions frozen). Five rows P3.12.1–P3.12.5 in `scripts/ralph/IMPLEMENTATION_PLAN.md` § P3.12. **Rows P3.12.1–P3.12.5 are `[x]` at 1.10.0** — image Fill & Sign, form field authoring, barcode fields, auto-detect form fields, and FDF form-data import/export + close-out. **awaiting the installer hand test (Q9)** — the phase closes only when the user confirms the installer | 1.10.0 |
| **P3.13 — Text editing polish: overflow-edit UX** | In-refusal alternatives (shrink, font size, extend to the next line); multi-line growth across the end-of-line boundary; a copy-to-clipboard affordance in the refusal message | — | **Scheduled 2026-12-25** (design `docs/P3.13-text-editing-polish-DESIGN.md`, decisions frozen). Rows P3.13.1–P3.13.4 in `scripts/ralph/IMPLEMENTATION_PLAN.md` § P3.13. **Rows P3.13.1–P3.13.4 are `[x]` at 1.11.0** — in-refusal alternatives, multi-line growth, the P3.13.3 copy affordance + close-out, and the P3.13.4 merged-run fit fix. **CLOSED at v1.11.0** on the user's hand test of the installer `DocuPro_1.11.0_x64-setup.exe` (run 52423126430 at 1eb5902) — ruling Q9 met, verdict 2026-12-29 *"it works"* | 1.11.0 |
| **P3.14 — On-page text editing** | An inline edit box on the page over the clicked text, a rail mode (Edit text), a live preview in the run's font, commit on Enter/✓, refusals with the P3.13 alternatives at the box, the panel list as the fallback | — | **Scheduled 2026-12-29** (design `docs/P3.14-on-page-text-editing-DESIGN.md`, decisions frozen). Rows P3.14.1–P3.14.3 in `scripts/ralph/IMPLEMENTATION_PLAN.md` § P3.14. **Rows P3.14.1–P3.14.3 are `[x]` at 1.12.0** — rail mode + inline box + preview + commit, the refusal at the box + the list fallback, and the close-out. **CLOSED at v1.12.0** on the user's hand test of the installer `DocuPro_1.12.0_x64-setup.exe` (run 52625715429 at 0fb44a5) — ruling Q9 met, verdict 2026-12-29 *"it works now"* | 1.12.0 |
| **P3.15 — Accessibility suite** | The tags tree of a PDF's structure, a reading-order overlay with reorder, autotag (write a structure tree to a new copy), and an accessibility checker with an HTML report | — | **Scheduled 2026-12-29** (design `docs/P3.15-accessibility-suite-DESIGN.md`, decisions frozen). Rows P3.15.1–P3.15.4 in `scripts/ralph/IMPLEMENTATION_PLAN.md` § P3.15. **Rows P3.15.1–P3.15.4 are `[x]` at 1.13.0** — the tags tree, reading order + reorder, autotag, and the checker + HTML report + `/Lang`/`/Title`/`/Alt` edits + close-out. **CLOSED at v1.13.0** on the user's hand test of the installer `DocuPro_1.13.0_x64-setup.exe` (run 52775194156 at 776eaab) — ruling Q9 met, verdict 2026-12-30 *"it works"* | 1.13.0 |
| **P3.16 — Document production** | PDF/A-2b save with DocuPro's own standards check and an HTML report; print comment summaries via a sibling copy and the OS print verb; Compare files (page-level text + annotation diff between any two documents) | — | **Scheduled 2026-12-30** (design `docs/P3.16-document-production-DESIGN.md`, decisions frozen). Rows P3.16.1–P3.16.4 in `scripts/ralph/IMPLEMENTATION_PLAN.md` § P3.16. **Rows P3.16.1–P3.16.4 are `[x]` at 1.14.0** — the PDF/A save + standards check + report, comment summaries + the OS print verb, Compare files, and the close-out. **CLOSED at v1.14.0** on the user's hand test of the installer `DocuPro_1.14.0_x64-setup.exe` (run 52852407882 at a583fe0) — ruling Q9 met, verdict 2026-12-31 *"it works"* | 1.14.0 |
| **P3.17 — Branding** | The brand tile as the app/ installer / taskbar icon and the .pdf file-type icon; installer wizard art; the toolbar mark, brand-blue accent and Settings → About with the lockup; docs brand assets | — | **Scheduled 2027-01-01** (design `docs/P3.17-branding-DESIGN.md`, decisions frozen). Rows P3.17.1–P3.17.4 in `scripts/ralph/IMPLEMENTATION_PLAN.md` § P3.17. **Rows P3.17.1–P3.17.4 are `[x]` at 1.15.0** — the icon set, the installer wizard art, the in-app brand (toolbar mark, brand-blue accent, Settings → About), and the docs + close-out. **CLOSED at v1.15.0** on the user's hand test of the installer `DocuPro_1.15.0_x64-setup.exe` (run 53224431237 at 5886a7b) — ruling Q9 met, verdict 2027-01-02 *"it works"* | 1.15.0 |
| **P3.18 — Interface review fixes** | Panes and launchers (Search closed by default with Ctrl+F and View → Find text; Comments opens only on annotated documents; Library collapsible; wrapping action row); Save/Overwrite action hierarchy; one inline SVG icon family; focus-visible and contrast tokens; Details disclosure, merged pager and single zoom; Comments empty state; Home Open PDF; two restrained motion touches with reduced-motion | — | **Scheduled 2027-01-02** (design `docs/P3.18-UX-REVIEW-FIXES-DESIGN.md`, decisions frozen by the operator's grilling answers). Rows P3.18.1–P3.18.9 in `scripts/ralph/IMPLEMENTATION_PLAN.md` § P3.18. **Rows P3.18.1–P3.18.9 are `[x]` at 1.16.0** on branch `ui/ux-review-fixes` — the eight interface fixes and the close-out bookkeeping. **awaiting the installer hand test (Q9)** — the phase closes only when the user confirms the installer; merge to `p2-windows-test` only after that, no tag. | 1.16.0 |

### P3.11 — CLOSED at v1.9.0

Closed 2026-12-25 on the two conditions the phase protocol requires, both recorded rather than
asserted:

| Condition | Evidence |
|---|---|
| Gate green, both shapes | plain 1323 passed / 131 ignored, `--include-ignored` 1454 passed / 0 ignored at 1f3c1e8-era tree (post 3 speech fixes 1be016d); vitest 487 tests / 54 files; clippy clean; tsc clean; CI green (51833185958) on 1be016d |
| User hand-tested the installer | build-only run `51833190516` at `1be016d` → `DocuPro_1.9.0_x64-setup.exe` (53,339,056 bytes, sha-256 `ab00749fdd266727ea1e797081df9f947fec8ebe86c6400f7610a16ccc9a0a99`). User verdict 2026-12-25: *"it works now" |
| Tag | `v1.9.0` at the 1.9.0 close commit (carriers changed, no code changed since `1be016d`) |
| Published release | see the tag run; full release (`prerelease: false`) with the DocuPro-named installer attached |

**What closing does not mean:** P3.11 is a reading-comfort phase — autoscroll, the zoom floating
menu, reading reflow, read-aloud, Windows shell preview/thumbnail handlers and a default-PDF
manager only. Everything else in §2 stays unscheduled; no closed decision was reopened.

**What the hand tests found and fixed (three rounds, all in one day):** read-aloud silence.
First the speech child's stderr was swallowed (`4a55664`), then the 700 ms settle was shorter
than PowerShell startup (`7653173`), and the diagnostic message then named the real cause: the
utterance text lived in a `NamedTempFile` whose handle stayed open, so the child could not read
it (Windows "being used by another process"). Fixed `1be016d`: the temp file is closed before
the child (into_temp_path() + keep), removed when the utterance ends. The build the user
confirmed is the fixed one.

### P3.10 — CLOSED at v1.8.0

Closed 2026-12-24 on the two conditions the phase protocol requires, both recorded rather than
asserted:

| Condition | Evidence |
|---|---|
| Gate green, both shapes | plain `1304 passed / 131 ignored`, `--include-ignored` `1435 passed / 0 ignored` at `1f3c1e8`; vitest 485 tests / 53 files; clippy clean with `-D warnings`; tsc clean; CI green (51473769038) on `1f3c1e8` |
| User hand-tested the installer | build-only run `51473774098` at `1f3c1e8` → `DocuPro_1.8.0_x64-setup.exe` (53,014,860 bytes, sha-256 `825d0bfbccd8703369a00dd89381ec90cf55f464af3ffc3fe4d0098728d2846f`) after the render-cache fix `1f3c1e8`. User verdict 2026-12-24: *"I tested and everything works"* |
| Tag | `v1.8.0` at the 1.8.0 close commit (carriers changed, no code changed since `1f3c1e8`) |
| Published release | see the tag run; full release (`prerelease: false`) with the DocuPro-named installer attached |

**The first 1.8.0 installer was broken and the row says so on purpose.** Run `51464399068` at
`5b57c7b` built `DocuPro_1.8.0_x64-setup.exe` (53,023,600 bytes) and the user’s hand test on
`Pasban-Scheme-faq.pdf` found page sizes wrong in Fit page / Actual size / 100% and mixed sizes
across a facing spread. Root cause: the render cache quantised the scale to a 1/4-step key with a
**1.0x floor** while rendering at the exact requested scale, so every sub-1.0 request (the old
0.5/0.75 zoom steps too) was served the cached 1.0x raster. Fixed in `1f3c1e8` (floor 0.25x;
render at the quantised step; mirrored in the frontend), gate re-run, the installer rebuilt as
run `51473774098`, and that build is the one hand-tested.

**What closing does not mean:** P3.10 is a viewer phase — layouts, zoom-to-fit and the
thumbnails pane only. Autoscroll, the zoom floating menu, vector redaction, overflow-edit UX, the
signed auto-update channel and the rest of `docs/P3-PLAN.md` §2 stay unscheduled. No closed
decision was reopened.

### P3.6 (UX shell) / P3.7 / P3.7d / P3.8 / C-9 U-3 / P3.9 — CLOSED at v1.7.0

Closed 2026-12-21 on the two conditions the phase protocol requires, both recorded rather than
asserted:

| Condition | Evidence |
|---|---|
| Gate green, both shapes | plain `1301 passed / 131 ignored`, `--include-ignored` `1432 passed / 0 ignored` at `8d490a0`; vitest 468 tests / 52 files; clippy clean with `-D warnings`; tsc clean; CI green (Rust, Frontend, Windows compile check) on `8d490a0` |
| User hand-tested the installer | build-only run `50852504114` at `8d490a0` → `DocuPro_1.6.2_x64-setup.exe` (53,010,811 bytes, sha-256 `127c3511f3b41b9097540819134611871ee03fc870de5c3137b3437bbcf801e7`). User verdict 2026-12-23: *"Confirm the installer → close P3.6–P3.9, bump to 1.7.0"*; the hand test covered the signing ceremony, the signed copy, and the shell defects found earlier on 1.6.2 |
| Tag | `v1.7.0` at the 1.7.0 bump commit (carriers changed, no code changed since `8d490a0`) |
| Published release | see the tag run; full release (`prerelease: false`) with the DocuPro-named installer attached |

The 1.7.0 version is the **same tree** as the confirmed `1.6.2` installer, re-versioned: the six
carriers, the release notes and the workflow body changed; `git diff 8d490a0..v1.7.0 -- src/
src-tauri/src/` is empty. The delta is stated in `docs/RELEASE-NOTES.md` §1.7.0 rather than
smoothed over.

**What closing does not mean:** P3.6 as named in §1 (view modes — continuous/facing layouts, fit
page/fit width, thumbnails) did **not** ship and remains unscheduled; what closed is the P3.6a
UX shell (Home, tab strip, icon rail, All-tools catalogue). P3.9 is a local-only signing
framework: timestamping, trust services, LTV, PKCS#11/HSM and server-side key transport remain
out per the local-first charter. The optional-later ledger in §2 and the Out-forever lists are
unchanged.

### P3.1 — CLOSED at v1.1.0

Closed 2026-11-07 on the two conditions the phase protocol requires, both recorded rather than
asserted:

| Condition | Evidence |
|---|---|
| Gate green, both shapes | plain `623 passed / 96 ignored`, `--include-ignored` `719 passed / 0 ignored` at the tagged tree; vitest 9 files / 117 tests; clippy clean with `-D warnings` |
| User hand-tested the installer | build-only dispatch `42331384386` at `be00673` → artifact `13557413255`, `DocuPro_1.1.0_x64-setup.exe` (10,448,919 bytes, sha-256 `5bbd6c00…`). Verdict: *"Note works fine — the reported note-box text defect is fixed on the new build."* |
| Tag | `v1.1.0` at `8950403` |
| Published release | https://github.com/atifnaqvi-jpg/document-reader/releases/tag/v1.1.0 — full release (`prerelease: false`), Windows installer attached |

The tag is **three commits past** the hand-tested `be00673`: two fix the release body and the
notes, one records this. That gap is disclosed in `docs/RELEASE-NOTES.md` §1.1.0 rather than
smoothed over — the hand-test ran on a build whose source differs from the tag, and the diff is
named there.

Two defects were found and fixed inside the phase's own close-out rather than deferred: the
release-body headline still describing 1.0.0, and the release-notes link pointing at `main`
(a branch 67 commits behind). Both now have guards; both were mutation-verified by restoring the
defective text.

**What closing does not mean:** P3.1 delivered annotation breadth, not annotation parity. The
parity matrix in `docs/P2.7-TEXT-EDITING-PARITY-PLAN.md` remains the ledger for that, and rows
still marked `Missing` stay `Missing`.

### P3.2 — CLOSED at v1.2.0

Closed 2026-11-13 on the two conditions the phase protocol requires, both recorded rather than
asserted:

| Condition | Evidence |
|---|---|
| Gate green, both shapes | plain `959 passed / 107 ignored`, `--include-ignored` `1066 passed / 0 ignored`; vitest 196 tests / 15 files; clippy clean with `-D warnings`; tsc and vite build clean |
| User hand-tested the installer | build-only dispatch `43164026953` at `b2d0b3b` → artifact `13920020055`, `DocuPro_1.2.0_x64-setup.exe` (**11,091,275 bytes**, sha-256 `989e2dfb…c2597c30`). Verdict: install and About version pass; protected-document prompt and open pass; highlight palette names and drag preview pass; signing with a `.pfx` and its password, anchor import, and the valid/unsigned badges pass; certification `P=1` refusal and `P=3` annotation permission pass; edit-in-place and search smoke pass |
| Tag | `v1.2.0` — see the tag record below |
| Published release | verified after the tag run; full release (`prerelease: false`) with the DocuPro-named installer attached |

**The one case that did not complete is the decided behaviour.** A mark covering only vector
drawing refused, wrote nothing, named the path count, kept the marks, and claimed no removal. The
user ruled it is correct as shipped (option A, 2026-11-13). It is logged above as its own future
capability with the clipping question open.

**What closing does not mean:** P3.2 delivered protect, redaction and offline signatures — not
full Acrobat security parity. Timestamping, trust services, LTV, PKCS#11/HSM and Windows-store-key
signing remain out or unbuilt, as the design's §8 states.

## 2. Optional-later (named, not scheduled)

**Promoted to P3.10 (2026-12-23): page layouts, zoom-to-fit, thumbnails pane — see the P3.10 row in §1.**
**Promoted to P3.11 (2026-12-25): autoscroll, zoom floating menu, reading reflow, read-aloud, OS shell preview/thumbnail handlers, default-PDF manager — see §1.**
**Promoted to P3.12 (2026-12-25): image Fill & Sign, form field authoring, barcode fields, auto-detect form fields, FDF form-data import/export — see §1.**
**Promoted to P3.13 (2026-12-25): overflow-edit UX — see §1.**
**Promoted to P3.15 (2026-12-29): accessibility suite (autotag, checker + HTML report, tags tree, reading order) — see §1.**
**Promoted to P3.16 (2026-12-30): PDF/A save + standards check, print comment summaries, compare files — see §1.**
**Promoted to P3.17 (2027-01-01): branding — app icon, installer art, in-app mark and brand colour — see §1.**
**Scheduled as P3.18 (2027-01-02): interface review fixes — panes, hierarchy, icons, focus, header, motion — see §1.**

Compare files; print pipeline + print comment summaries; PDF/A save + veraPDF
standards check; accessibility suite (autotag, checker + HTML report, reading
reflow, TTS); OS shell preview/thumbnail handlers + default-PDF manager; i18n +
Hunspell; measurement (2D) tools; attachments pane; signed auto-update channel
(**needs a separate explicit ruling** — charter carve-out).

**FDF form-data import/export — refused in 1.3.0, returnable as a designed row**
(ruled 2026-11-14, `docs/DECISIONS.md` §10 R7). P3.3 ships XFDF only; a `.fdf` input is refused by
name with XFDF named as the supported format. FDF is excluded on cost, not on principle — a second
binary parser would double the format surface for one import path — so it comes back as its own
designed capability with its own stage gate if a real need appears (a counterparty that emits only
FDF). Recorded here so the refusal is a ledger entry rather than an absence a later reader has to
rediscover.

**Overflow-edit UX (field-motivated 2026-11-02, user hand-test of 1.0.0-rc).**
The `fits-width` hard refusal is correct and stays (divergence D-2): the user
edited `that are discussed` to `that are discussed and considered` and got the
honest refusal — replacement needs 295.2 pt, available 180.0 pt, with both
widths quoted and annotation-tools suggested. The refusal behaved as designed
(`ends_a_word` correctly routed a same-word continuation away from reflow
rather than duplicating the tail). What 1.x should add on top, as designed UX:
(a) offer the alternatives in-refusal — shrink the replacement, reduce font
size for the new run, or extend onto the following line if one follows;
(b) allow the growth to span across the end-of-line boundary as a multi-line
reflow (P2.8 is line-level by frozen scope C-2, so this is a later, separately
designed capability); (c) copy-to-clipboard affordance in the refusal message
so the typed replacement can be pasted straight into an annotation note.


### Vector redaction — designed capability, not scheduled (ruled 2026-11-13, option A)

**What 1.2.0 does, and why that is the decision rather than a gap.** Applying a mark that covers
only vector drawing **refuses, writes nothing, keeps the marks, names the number of paths that
would remain, and claims no removal** (`redact.rs::count_vector_paths_under_marks`, surfaced in
`RedactPanel.tsx:197`). That is P3.2 design §8 stated as behaviour. The user hand-tested the
1.2.0 installer on 2026-11-13, hit exactly this case, and **ruled option A: 1.2.0 ships with the
honest refusal; vector redaction becomes a later phase with its own design.**

**Why it cannot be done by extending the current walk.** The text path deletes a *text-showing
operator*; an image is removed *whole* (D-RD3/D-RD7). A filled path is neither. Removing ink that
lies under a rectangle means splitting the path's geometry — and the honest question there is not
"how do I delete the operator" but **"what replaces the part of the path I remove"**. That is the
**clipping question, and it is left open here on purpose**: a clip to the complement of the mark
rectangle changes what the path paints and can change stroke joins, line caps and dash phase at
the new boundary; whether the correct answer is a clip, a geometric re-intersection, or a
rasterise-the-region fallback has not been measured, and guessing it in a plan row is exactly the
failure this programme keeps catching.

**What this row is not.** It is not a 1.2.0 defect and it is not a silent omission: the refusal is
visible, it states the count, and the release notes say so in the 1.2.0 section. It becomes a
phase when its design answers the clipping question with measurements, per the standing
stage gate.

## 3. Out of scope (standing)

Report §2.9 cloud in full; embedded document-JS engine (D-9); plugin ABI and
`.aapp`-style manifests (D-11); brokered sandbox as a parity item (D-7); rich
media/3D/Flash; XFA forms; IRM/MSRMS; Action-Wizard custom tooling (tied to the
JS story).

## 4. Per-phase protocol (binds every P3 phase)

1. Write `docs/P3.x-<slug>-DESIGN.md`; freeze its decisions table; user sign-off.
2. Implement; add fixture-level tests; mutation-verify every new guard.
3. `cargo fmt --check` + clippy deny-warnings + `cargo test -- --include-ignored`
   (PDFium available) + vitest; gate counts recorded in the commit message.
4. Version bump across all six carriers; `docs/RELEASE-NOTES.md` section written
   **before** the bump lands.
5. Installer: build-only dispatch → user hand-confirms → tag (order recorded in
   RELEASE-NOTES §0.9.0; Q9).
6. Requirements-source citations (`§` references into the report) go in the phase
   design, so the parity target stays traceable.
7. **Reachability row, per user-visible feature.** Every feature the phase adds gets one
   line naming *where in the running app a user reaches it* — the component, the group it
   sits in, the gesture — and one test that mounts the real `App` with a document open and
   drives that gesture. A feature with passing tests and no mount point is not delivered;
   its coverage is evidence about code the product cannot run. This row exists because the
   programme has now shipped that defect four times: `protect_document` (P3.2 SCOPE-A),
   `list_trust_anchors` and its siblings (D-SG4), the Fill and Sign surface, and **compress
   in 1.5.0 (D18)**, where the dialog was complete and nothing imported it. Each time the
   suite was green. The narrow question each existing guard asks is why: `command_callers.rs`
   stops at `src/api/invoke.ts`, and an exported function no component imports answers it
   correctly. Reachability is a separate claim and needs its own assertion.

   | Phase | Feature | Where a user reaches it | Guard |
   |---|---|---|---|
   | P3.2 | Protect | `ProtectAction` in the file-actions group, beside Sign (`App.tsx:298`) | none at `App` level; `ProtectDialog` tests cover the dialog only — **row incomplete** |
   | P3.2 | Trust anchors | Trust panel | `TrustPanel.test.tsx` covers the panel, not its reachability — **row incomplete** |
   | P3.3a | Fill and Sign | `FillSignPanel` beside Redact (`App.tsx:286`) | none at `App` level — **row incomplete** |
   | P3.4 | Organize (insert/combine/crop/number) | `OrganizePanel` in the page-tools region, below "Pages and export" | `App.test.tsx` › `D19`, asserting all four headings separately so deleting any one fails; mutation-verified by unwiring the mount (M21) |
   | P3.4 | **Compress** | **`CompressAction` in "Pages and export", beside the derived-file buttons** | **`App.test.tsx` › `D18`, mutation-verified by unwiring the mount (M19) and by making the control vanish instead of explain (M20)** |

   The table is filled honestly, and it is already doing its job: writing it turned up **D19**,
   Organize, which is the same defect as D18 and which no report had named. D19 is fixed in the same
   landing as D18, because leaving it would have closed P3.4 with four of its features invisible. The "row incomplete"
   entries are real gaps, not tidy placeholders -- those three features *are* mounted, so a user can
   reach them today, but nothing would fail if a refactor unmounted them. Filling them is follow-up
   work and is listed as such rather than claimed green.
