# Release notes

One section per shipped version, newest first. A version section is written **before** the
version bump lands, because the bump is what puts those bytes in an installer. The test
`src-tauri/tests/release_version.rs` enforces both halves: every version carrier agrees, and
the version in `Cargo.toml` has a section here.

---

### 2026-11-08 — pre-public history migration (not a version)

Before the repository was made public, the git history was rewritten to remove a
third-party brochure fixture whose embedded document metadata named a private
individual. The fixture was replaced, at the same path, by a build with an
empty document-info dictionary — every content stream is byte-identical. All
commit hashes at and after 2026-10-17 changed; the hashes quoted in the release
sections below refer to the pre-migration graph and are retained as historical
record. Release tags keep their names.

---

## 1.16.0 — Interface review fixes

**DocuPro 1.16.0 — interface review fixes.** The P3.18 phase (`docs/P3.18-UX-REVIEW-FIXES-DESIGN.md`) applies the UI/UX review of the shell: calmer default panes, a clear action hierarchy, one icon family, keyboard focus and contrast fixes, a decluttered document header, and two restrained motion touches. Still Windows-only, offline, local-first.

### What the reader gains

- **Panes and launchers** (P3.18.1): Search is closed by default and opens from **Ctrl+F** or **View → Find text**, both focusing its input and restoring hidden side panels; Comments opens on a document only when it already has annotations, and a manual close sticks; the Library is collapsible (View menu brings it back); the document action row wraps instead of overlapping.
- **Action hierarchy** (P3.18.2): Save edits is the accent-primary action; Overwrite original stays visible as a danger-outline button separated by a divider; Save form edits appears only when form fills are pending; Undo and Redo are icon buttons.
- **Icons** (P3.18.3): one in-repo SVG icon family replaces the Unicode glyphs in the toolbar, tabs, tool rail and close controls.
- **Accessibility** (P3.18.4): a global focus-visible ring; light-theme muted text darkened to `#5b6472` (at least 4.5:1 on the hover/selected background); disabled controls use a token instead of opacity.
- **Document header** (P3.18.5): Author, Format and Path move behind a Details disclosure; one merged pager `‹ [n] / N ›`; one zoom control.
- **Comments empty state** (P3.18.6): empty message and composer first; filters after the first comment; XFDF export/import in a disclosure.
- **Home** (P3.18.7): an Open PDF button in the empty state and at the top of Home; document icons on recent rows.
- **Motion** (P3.18.8): button hover/press feedback and menu entrances only, with `prefers-reduced-motion` honoured; no panel-width or page-turn animation.

### What this release does not claim

- No new document capability and no change to saved file formats.

The minimum supported version is **rust 1.90**. Verified on **rust 1.91.0**, the pinned toolchain.

**Awaiting the installer hand test (Q9).**

---

## 1.15.0 — Branding

**DocuPro 1.15.0 — branding.** The P3.17 phase (`docs/P3.17-branding-DESIGN.md`) replaces the
placeholder icon with the DocuPro brand tile rendered from one vector master. Still Windows-only,
offline, local-first.

### What the reader gains

- **The brand icon set** (P3.17.1): the app, taskbar, installer and uninstaller icon is the brand
  tile (`brand/docupro-mark.png` → `src-tauri/icons/icon.ico` at 16/24/32/48/64/128/256 px and
  `icon.png` at 512 px). The `.pdf` file-type icon is a separate plain page with a PDF label
  (`brand/docupro-pdf-file.svg` → `src-tauri/icons/pdf-file.ico`), registered per-user by the
  installer hook only when `.pdf`'s current default icon is empty or already DocuPro's own, and
  removed on uninstall the same guarded way.
- **The installer wizard art** (P3.17.2): the NSIS installer takes the brand tile as its icon and
  header icon, and the horizontal lockup as the welcome and finish brand image through the
  existing installer hook. The per-user install, languages and shell handler hooks are unchanged.
- **The in-app brand** (P3.17.3): the toolbar's text is replaced by the small brand mark with the
  accessible label DocuPro, the accent becomes brand blue `#005DFD` in light mode and `#5C9DFF`
  in dark mode with an `--accent-soft` token, and **Settings → About** shows the horizontal
  lockup, the app version and the tagline *Edit · Annotate · Manage Documents*.
- **The docs brand assets** (P3.17.4): the README carries the lockup and tagline, the UX token
  table states the brand accent, and a close-out guard holds the design record, plan row and
  release notes together.

### What this release does not claim

- No product feature, splash screen, marketing art or custom wordmark font is added by the
  branding phase.

**Hand-tested and closed (Q9).** The user hand-tested `DocuPro_1.15.0_x64-setup.exe` (run 53224431237 at 5886a7b) and confirmed it works (2027-01-02).

The minimum supported version is **rust 1.90**. Verified on **rust 1.91.0**, the pinned toolchain.

---

## 1.14.0 — Document production

**DocuPro 1.14.0 — document production.** The P3.16 phase
(`docs/P3.16-document-production-DESIGN.md`) adds the minimal PDF/A-2b save copy, DocuPro's own
PDF/A-2b standards check with a self-contained HTML report, comment-summary printing through the
OS print verb, and Compare files. Still Windows-only, offline, local-first.

**Hand-tested and closed (Q9).** The user hand-tested `DocuPro_1.14.0_x64-setup.exe` (run 52852407882 at a583fe0) and confirmed it works (2026-12-31).

### What the reader gains

- **PDF/A-2b save, standards check and report** (P3.16.1): **File → PDF/A and standards check**
  opens the dialog. **Save as PDF/A-2b copy** writes a new sibling copy through the minimal
  conformance pass (XMP `/Metadata` identifying PDF/A-2b, an sRGB `/OutputIntent` when missing, a
  trailer `/ID`, and the forbidden JavaScript, embedded-file, encryption and `/NeedAppearances`
  entries dropped and named). **Check current document** runs DocuPro's own PDF/A-2b rule list
  (`PDFA_XMP`, `PDFA_OUTPUT_INTENT`, `PDFA_NO_ENCRYPTION`, `PDFA_NO_JS`, `PDFA_NO_EMBEDDED_FILES`,
  `PDFA_NEED_APPEARANCES`) and lists font embedding as **"not checked"**. **Export report**
  writes a self-contained HTML report beside the document. The dialog says in words: *"These are
  DocuPro's own checks, not veraPDF and not a certification."*
- **Comment summaries and the OS print verb** (P3.16.2): **File → Print comment summaries**
  writes a new sibling copy whose pages are followed by comment-summary pages (author, date,
  page, type and text, one section per page the comment sits on) and hands that copy to the OS
  print verb. The copy is named in the outcome and left in place; no raster print pipeline is
  added.
- **Compare files** (P3.16.3): **All tools → Compare files** opens a left-column Compare panel.
  Pick the second document from the library list or **Browse…**; the open document is the before
  side. The panel lists page-level differences — pages added, removed or reordered (by page text
  hash), changed text runs with before/after, and annotations added or removed — and clicking a
  row jumps the viewer to that page and highlights the changed runs. Compare writes nothing.

### What this release does not claim

- It does not certify a document as PDF/A and does not use veraPDF: the standards check is
  DocuPro's own rule list and says so, and names the rules it does not evaluate.
- No raster print pipeline, no pixel comparison, no PDF/UA claim.
- The installer hand test is still pending (Q9); no build under this number has been confirmed
  by the user.

The minimum supported version is **rust 1.90**. Verified on **rust 1.91.0**, the pinned toolchain.

---

## 1.13.0 — Accessibility suite

**DocuPro 1.13.0 — the accessibility suite.** The P3.15 phase
(`docs/P3.15-accessibility-suite-DESIGN.md`) adds the accessibility layer: the tag tree of a
PDF's structure, the reading-order overlay with reorder, autotag of an untagged document to a new
copy, and the on-demand accessibility checker with its HTML report and document-language, title
and alternate-text edits. Still Windows-only, offline, local-first.

**Hand-tested and closed (Q9).** The user hand-tested `DocuPro_1.13.0_x64-setup.exe` (run 52775194156 at 776eaab) and confirmed it works (2026-12-30).

### What the reader gains

- **The tags tree** (P3.15.1): **All tools → Accessibility check and tags** opens the
  Accessibility panel, which reads the document's `/StructTreeRoot` and shows the tree (role +
  preview), a details strip (role, `/Alt`, reading position) and a click-to-highlight of the
  node's content on the page. A document with no tag tree says so.
- **Reading order and reorder** (P3.15.2): the reading-order overlay numbers the leaf
  text-bearing tag nodes on the page in the tree's `/K` order (a subtree moves as one unit);
  **Move up** / **Move down** (or Alt+↑/↓) writes the new order to a new sibling copy.
- **Autotag** (P3.15.3): a deterministic heuristics pass tags headings, paragraphs, lists and
  image figures, wraps page content in MCIDs and writes a `/StructTreeRoot` to a new copy, with
  an honest summary of what was tagged and what was left untagged (Form XObject text, figures
  without `/Alt`).
- **The accessibility checker and report** (P3.15.4): **Check** runs on demand and names each
  finding with a code — `NO_TAGS`, `NO_LANG`, `NO_TITLE`, `NO_ALT`, `NO_TABLE_HEADER`,
  `NO_FORM_LABEL`, `READING_ORDER` — with the page, the object and why it matters. Checks it
  cannot assess (colour contrast, screen-reader simulation) are listed as **"not checked"**, not
  as passes. **Export report** writes a self-contained HTML file beside the document (no
  scripts, no network).
- **Language, title and alternate-text edits** (P3.15.4): the panel's **Document language**
  (`/Lang`), **Document title** (`/Title`) and a node's **Alternate text** (`/Alt`) are
  collected as pending edits, and **Save accessibility changes** writes them in one new copy.

### What this release does not claim

- No PDF/UA or WCAG certification, no veraPDF, no screen-reader simulation: the checker is
  DocuPro's own list of checks and the report says so.
- Autotag proposes structure; it never certifies a document as accessible, and a no-tree
  document is never given a fabricated reading order.
- The installer hand test is still pending (Q9); no build under this number has been confirmed
  by the user.

The minimum supported version is **rust 1.90**. Verified on **rust 1.91.0**, the pinned toolchain.

---

## 1.12.0 — On-page text editing: the inline edit box, rail mode, and refusal at the box

**DocuPro 1.12.0 — type where you see the text.** Three on-page editing items from the P3.14
phase (`docs/P3.14-on-page-text-editing-DESIGN.md`): the **Edit text** rail icon puts the viewer
into text-edit mode, a click on page text opens an inline edit box over the run with a live
preview in the run's font and size, and a refusal shows its message and the P3.13 alternatives
at the box while the side panel keeps the run list as the fallback for overlapping text. Still
Windows-only, offline, local-first.

**Hand-tested and closed (Q9).** The user hand-tested `DocuPro_1.12.0_x64-setup.exe` (run 52625715429 at 0fb44a5) and confirmed it works (2026-12-29), including the facing-spread fix (the right-hand page is editable).

### What the reader gains

- **Rail mode and inline box** (P3.14.1): the left rail's **Edit text** icon (the panel toggle
  stays an alias) enters text-edit mode; clicking a run on any visible page opens an inline box
  over it with a mask, a live preview in the run's font and size (Helvetica fallback), and a
  visible ✓/✕ bar. Enter or ✓ commits one write; Escape or ✕ cancels; click-outside commits when
  valid; one box at a time.
- **Refusals at the box** (P3.14.2): a refused commit shows its message in a strip under the box,
  keeps the box open with the typed text, and offers the P3.13 alternatives (shrink, reduced font
  size, extend) and **Copy replacement** there; choosing an alternative re-issues the edit.
- **Panel-list fallback** (P3.14.2): the side panel keeps the run list and panel-level settings;
  picking a run there opens the same inline box on that run, navigating to its page when needed.

### What this release does not claim

- No new backend capability: the same `edit_page_text` command writes the edit.
- No change to the fits-width gate: an edit that still does not fit still refuses.
- The installer hand test is still pending (Q9); no build under this number has been confirmed
  by the user.

The minimum supported version is **rust 1.90**. Verified on **rust 1.91.0**, the pinned toolchain.

---

## 1.11.0 — Text editing polish: in-refusal alternatives, multi-line growth, and copy

**DocuPro 1.11.0 — the overflow-edit UX.** Three text-editing items from the P3.13 phase
(`docs/P3.13-text-editing-polish-DESIGN.md`): the fits-width refusal now offers ways forward —
shrink the replacement, reduce the font size, or extend onto the following line — a long
replacement can wrap onto the next line, and the refusal message can copy the typed replacement
to the clipboard. Still Windows-only, offline, local-first.

**Hand-tested and closed (Q9).** The user hand-tested `DocuPro_1.11.0_x64-setup.exe` (run 52423126430 at 1eb5902) and confirmed it works (2026-12-29), including the P3.13.4 merged-run fix.

### What the reader gains

- **In-refusal alternatives** (P3.13.1): on a `fits-width` refusal the message offers shrinking
  the replacement (`Tz`), reducing the run's font size (`Tf`), or extending onto the following
  line when one follows; each is applied to the showing operation and restored after it, and a
  choice below its readable floor still refuses honestly.
- **Multi-line growth** (P3.13.2): a replacement that overflows can wrap at a word break onto
  the following line, prepended to its text, when that line is a single same-font run and still
  fits the content box; otherwise the refusal stays honest.
- **Copy affordance** (P3.13.3): the refusal message offers **Copy replacement**, copying the
  typed replacement to the clipboard so it can be pasted into an annotation note.

### What this release does not claim

- No change to the fits-width gate itself: an edit that still does not fit still refuses.
- The installer hand test is still pending (Q9); no build under this number has been confirmed
  by the user.

The minimum supported version is **rust 1.90**. Verified on **rust 1.91.0**, the pinned toolchain.

---

## 1.10.0 — Forms & signing leftovers: image signatures, form authoring, barcodes, auto-detect, FDF

**DocuPro 1.10.0 — the forms story finished.** Five form and signing capabilities from the P3.12
phase (`docs/P3.12-forms-leftovers-DESIGN.md`): an image Fill & Sign, a Prepare Form authoring
panel, QR/PDF417 barcode fields, an auto-detect pass for likely fields, and Adobe FDF form-data
import/export beside the existing XFDF. Still Windows-only, offline, local-first.

**Awaiting the installer hand test (Q9).** The gate is green and the five rows have landed, but
no installer built from this tree has been confirmed by the user yet. The phase closes only when
the user hand-tests the installer.

### What the reader gains

- **Image Fill & Sign** (P3.12.1): a PNG or JPEG placed on the page as a visual signature, with
  the permanent label *"Visual signature — no cryptographic weight. This is not a digital
  signature."* No cryptographic badge is shown beside it.
- **Form field authoring** (P3.12.2): **All tools → Prepare Form** creates a real AcroForm field
  — text, checkbox, radio group, list box, dropdown or signature — with a name, position, size
  and required flag, written to a new sibling copy.
- **Barcode fields** (P3.12.3): QR and PDF417 barcode fields written as real widgets with an
  `/AP` appearance; no decoding is attempted.
- **Auto-detect form fields** (P3.12.4): a detect pass proposes likely fillable areas from the
  page's text runs; a proposal becomes a field only when the user accepts it.
- **FDF form-data import/export** (P3.12.5): **All tools → Export/Import FDF** carries this
  form's field values as an Adobe FDF file, beside the existing XFDF support. An import fills
  only values naming fillable fields of the document and counts the rest.

### What this release does not claim

- No field JavaScript, no tab or calculation order, no barcode decoding.
- No hosted e-signature service; the visual signature is still not a digital signature.
- The installer hand test is still pending (Q9); no build under this number has been confirmed
  by the user.

The minimum supported version is **rust 1.90**. Verified on **rust 1.91.0**, the pinned toolchain.

---

## 1.9.1 — development version, **not a release** — P3.12 forms & signing leftovers begins

**A development marker, not a shipping artefact.** P3.12 (forms & signing leftovers: image Fill &
Sign, form field authoring, barcode fields, auto-detect form fields, FDF form-data import/export —
`docs/P3.12-forms-leftovers-DESIGN.md`) builds toward **1.10.0**. The tree moved off 1.9.0 so
commits past the published `v1.9.0` stay ahead of every published tag
(`the_tree_version_is_ahead_of_every_published_tag`). Nothing shipped under this number.

The minimum supported version is still **rust 1.90**. Verified on **rust 1.91.0**, the pinned
toolchain.

---

## 1.9.0 — Reading comfort: autoscroll, zoom menu, reflow, read-aloud, shell handlers and default PDF

**DocuPro 1.9.0 — reading comfort.** Six small viewer and OS items from the P3.11 phase
(`docs/P3.11-reading-comfort-DESIGN.md`): autoscroll, a zoom floating menu, a reading reflow view,
read aloud through the OS speech engine, Windows Explorer preview/thumbnail handlers, and a
default-PDF manager. Still Windows-only, offline, and local-first.

**Hand-tested and closed (Q9).** The user tested the installer `DocuPro_1.9.0_x64-setup.exe`
(53,339,056 bytes, sha-256 `ab00749fdd266727ea1e797081df9f947fec8ebe86c6400f7610a16ccc9a0a99`, run
`51833190516` at `1be016d`) on 2026-12-25 and confirmed it: *"it works now".

**Read aloud took three fixes on the hand test.** The first 1.9.0 installer had the speech
child's stderr discarded so the failure was silent; the next added stderr capture but 0.7 s was
too short for PowerShell to start; the error then named the cause — the utterance text file
was still open by the app (a NamedTempFile keeps its handle), so the child could not read it.
The text file is now closed before the child starts. The build in this release is the fixed one.

### What the reader gains

- **Autoscroll** (P3.11.1): a View-menu toggle that continuously scrolls the page column at a
  slow fixed rate, pauses on pointer or key input and resumes on release, in every page layout.
- **The zoom floating menu** (P3.11.2): Ctrl+scroll (or wheel zoom) opens a floating zoom-step
  menu over the page without shifting the layout; choosing a step applies it.
- **Reading reflow** (P3.11.3): a View-menu Reflow toggle replaces the page view with a
  single-column, resizable text column built from the page's extracted text runs; the page remains
  the document of record and leaving reflow restores the page.
- **Read aloud** (P3.11.4): a View-menu toggle reads the current page's text through the OS speech
  engine (Windows SAPI/OneCore voices, no network, no accounts); a page turn or toggle-off stops
  it, and an OS speech refusal is shown rather than swallowed.
- **OS shell preview and thumbnail handlers** (P3.11.5): a read-only, offline Windows shell
  extension registers a PDF thumbnail and preview handler for the current user, built from the
  same registration manifest the installer hook writes. The DLL is Windows-only; the Linux gate
  checks the manifest, hook, bundle and build wiring.
- **Default-PDF manager** (P3.11.6): **Settings → Default PDF** shows whether DocuPro is
  registered as a PDF handler and asks for explicit confirmation before registering or removing
  it. Registration follows the Windows association rules — a per-user ProgID and capability entry
  under `HKCU`, then Windows Settings opens for the user to confirm the final default; DocuPro
  never writes the protected `UserChoice` key and never changes the association silently.

### What this release does not claim

- No cloud TTS and no bundled voice models; the OS speech engine is used and may have no voices
  installed (the viewer says so when it does).
- The shell handlers and the default-PDF manager are Windows-only. On other platforms the
  default-PDF row states that it is unavailable; the Linux gate covers the registration plan and
  manifest, not the OS itself.
- Reflow is a reading view, not an editing surface.
- Screen-reader support, accessibility autotagging, print, PDF/A, compare, i18n, measurement,
  attachments, auto-update, FDF and the rest of `docs/P3-PLAN.md` §2 remain unscheduled.

The minimum supported version is **rust 1.90**. Verified on **rust 1.91.0**, the pinned toolchain.

---

## 1.4.0 — Fill & Sign

**DocuPro 1.4.0 — put your signature on a page.** Draw it with the pen, or type it; either way it
becomes a mark on the page that survives a save and that other viewers draw. Windows-only, as
before, and offline as before: nothing here talks to a certificate authority, a timestamp server,
or the network at all.

### What this is, and what it is not

**A visual signature is not a digital signature.** It is a mark. It records that *someone* drew on
this page; it proves nothing about who, and it cannot, because there is no key behind it. The
saved file says so on the page, in the page content, next to the mark — not in a tooltip and not
only in this document:

> Visual signature — no cryptographic weight. This is not a digital signature.

That label is part of the page, at 6pt, and does not come off without editing the page content. It
is there because a mark that looks like a signature will be *read* as one by whoever opens the
file next, and the person who has to be protected from that misreading is usually not the person
who drew it. If you need a signature that proves who signed and that the bytes are unchanged, that
is 1.3.0's certificate signing, and this is not it.

### Drawing and typing

**Drawn.** The pen path is an `/Ink` annotation with an `/AP` appearance stream, so viewers other
than ours draw it. `/InkList` alone is an Adobe extension; the `/AP` is what makes the mark visible
everywhere, and both are written. One pen weight — 2pt — for this release.

**Typed.** A `/FreeText` annotation whose `/DA` resolves against its own `/DR`, so the text has a
font to ask for. Rendered, not merely stored.

### Where it lands

Placement snaps to a line of text you release the pointer near, and the snap is **corrected**, not
raw: a text run's box bottom sits 1.46–2.59pt *below* the pen baseline at the type sizes measured
on the LEA fixture (mean 1.57pt, and 0.063pt of spread across 1,658 characters at the dominant
6.96pt size). Snapping to the raw box edge would drop every signature a descender low — a quarter
of a line. One measured constant per size corrects it.

A line whose measurement was flagged suspicious is **not** snapped to. The panel says how many
lines it can snap to, and says so plainly when the answer is none, rather than silently placing the
mark wherever the pointer happened to be.

### What saving does

A placed mark writes nothing until you save. The save writes exactly **one** sibling copy, through
the same path as any other edit; the original is untouched. If you save over the original, that is
a separate, deliberate action.

### What is refused, and why

- **Placing on a certified document at `P=1` or `P=2`** is refused, naming the annotation as the
  edit it would be. A certification signature at those levels says the document has not been
  changed; adding a mark to it would make that claim false.
- **Image signatures are not in this release.** They were scoped out at sign-off rather than
  half-built: an image needs a writer path that emits an image XObject, with a colour space, an
  `/SMask` and a decompression-bomb guard. Drawn and typed ship; image is its own later unit.

### An overlay never improves a badge

Placing a mark on an already-signed document cannot make its signature look better than it is.
Adding one marks the earlier signature `Modified`, which is what an edit does in any PDF reader;
it never becomes or stays `Valid` on the strength of the overlay, and it never comes back as
`unsigned`.

That wording is narrower than "the badge is unchanged", and the difference is deliberate. An
overlay cannot leave a `Valid` badge alone: this writer rebuilds the whole file rather than
appending a revision, so the signed bytes change, and a re-save with no annotations at all does
the same. The state the user meets is `Modified` — the honest description of a document that had
a mark added to it. The invariant is tested as a *relation* rather than as a literal badge:
whatever the document assesses as before the overlay, it must not assess *better* afterwards and
must never assess as `unsigned`. That is checkable, where "unchanged" was not.

### The engine gap this release records rather than hides

Flattening does not flatten ink or free text: `flatten_annotations` skips both. So a saved mark is
a movable annotation in another viewer, not baked pixels. You can drag it in Acrobat. That is a
real limit of this release, and it is stated here rather than discovered by a user.

### Forms, still

Everything 1.3.0 shipped is unchanged: fill a form, and the value survives the save.

### Known issue

The Windows PDFium test suite has shown an intermittent `STATUS_ACCESS_VIOLATION` where re-running
the same commit passes. It is undiagnosed. It has not been observed in the shipped application, only
in the test suite, but it is recorded rather than ignored.

### Verifying it

- **Hand-tested artifact:** `DocuPro_1.4.0_x64-setup.exe`, **11,105,188 bytes**, sha-256
  `fe6ecca0368c86212a9051c715b9cea15ad7066a6cedeb1accaff7c5d93bbedd`. Check it with
  `Get-FileHash -Algorithm SHA256` before installing; a mismatch means the wrong file.
- **Built by** `release-windows.yml` **build-only dispatch** `46097010978`, from `c23f47d`. A
  dispatch rather than a tag run, deliberately: the standing rule is that a phase closes on a
  human verdict, and a tag run would have published before anyone had run the installer.
  **The tag `v1.4.0` is two commits later** — `fec3730` (this phase's record) and `5d25197` (the
  stale test-count floors) — so it names a commit the installer was not built from. Neither
  commit touches `src/` or `src-tauri/src/`; see the delta note below.
- **Hand-test verdict:** passed 2026-12-04, covering the full P3.3a acceptance list in one
  sitting — install and About 1.4.0; the flat LEA form refused by name; a fillable form taking a
  checkbox tick and text, saved, reopened, and visible in a separate viewer; drawn and typed
  signatures on the LEA page with the permanent label; the protect prompt and a protected reopen;
  redaction removing text with the vector warning; and the badge states, where a Fill and Sign
  overlay produced no badge and no cryptographic verdict. The same sitting covered the D11–D16
  defect set below and the D8/D9 zero-write regression.

**The tag is two commits past the hand-tested build, and neither commit can change a binary.**
The version carriers were already `1.4.0` at `c23f47d` — the bump landed as `ae3dd37` on
2026-11-24, an ancestor of the commit the user ran — so no version-string delta had to be
invented, which is a problem neither of the previous two rounds could avoid. What the tag adds
instead is the phase's own record: the plan row, these notes, and the test-count floors that D14
left stale. Checked with a file list rather than assumed — `git diff c23f47d..v1.4.0 -- src/
src-tauri/src/` is empty. The delta is two workflow files, three test files, one script and two
documents; no file the installer is built from is among them.

That correction matters because the first draft of this section claimed the asset and the tested
build differed by *no source byte at all*. They do differ, by exactly the seven files above, and
the claim would have been false. The honest statement is narrower and still strong: the delta
cannot reach the binary, because a test-count floor and a plan row are not compiled into it.

The installer is not *bit-reproducible*, and this release does not pretend otherwise: the tag run
compiled again and produced **11,110,876 bytes** against the hand-tested **11,105,188** — **5,688
bytes apart**, measured after publication rather than predicted. `v1.0.1` differed from its own
hand-tested artifact by 221 bytes and `v1.0.0` by 3,748, from identical commits, so this is the
same non-reproducibility and not a new problem. What is exact is the commit the verdict applies
to, and the hash published here identifies the file you download, not the file that was tested.

### Fixed in this release

Six defects were found by using the 1.4.0 build and fixed before it shipped:

- **D13 — the app could not open any document.** Clicking a library row blanked the window.
  The panel reported it as React error 310, which reads as "maximum update depth exceeded", a
  setState cascade. It was not: the message was *"Rendered more hooks than during the previous
  render"*, and the cause was hook order. A banner-reset effect added by D11 sat below
  `if (!entry) return null;`, so the empty state rendered ten hooks and the document state
  eleven. React refuses a component whose hook list grows, the throw reached the boundary, and
  the boundary replaced the tree. Every suite was green because they all mounted with an empty
  library and never crossed null → document.
- **D11 — a stale save banner survived a document switch.** "Saved to … (edited 1).pdf" stayed on
  screen after moving to another document, reading as though *that* document had been written.
  It had not: placement is a database row and a pure render, and the writer was never called.
  Guards now prove the zero-write on placement as well as the banner's per-document lifetime.
- **D12 — a text box drew a frame it was not asked for.** `is_bordered` was
  `!matches!(mode, Typewriter)`, so a text box stroked a rectangle into its saved appearance
  stream and the preview drew a matching border. It is now `matches!(mode, Callout)`: a callout
  keeps its frame because its leader line has to point at something. The old unit test asserted
  the defect, and every pixel test used the typewriter precisely because it was the only frameless
  mode, so the shipping bordered path had never been measured.
- **D14 — you can now remove a document from the library.** That removes the library entry and
  its search rows; it does not touch the file, which keeps its bytes and its mtime. It works when
  the file is already gone, and removing the open document lands you on an empty view rather than
  leaving a window pointed at something that no longer exists.
- **D15 — black is a first-class colour.** The palette's near-black default and the first entry
  now agree, and the label shown matches the value actually applied, so choosing the first entry
  no longer produces a colour other than the one named.
- **D16 — the opacity slider only appears where opacity is stored.** It was offered for all
  thirteen annotation tools and effective for four. The sweep tools (highlight, underline,
  strikeout, squiggly) store an opacity and write it as `/CA` in the file; every other tool builds
  a blob with no opacity at all, so the slider moved and changed nothing. The control is now
  hidden where the value would go nowhere, and real per-tool support is recorded as its own unit
  rather than half-shipped here.

The minimum supported version, from `rust-version` in `src-tauri/Cargo.toml`, is **rust 1.90**.
Verified on **rust 1.91.0**, the version pinned in `rust-toolchain.toml` and the one every gate ran
on for this tree.

---

## 1.8.1 — development version, **not a release** — P3.11 reading comfort begins

**A development marker, not a shipping artefact.** P3.11 (reading comfort: autoscroll, the zoom
floating menu, reading reflow, read-aloud, OS shell preview/thumbnail handlers, default-PDF
manager — `docs/P3.11-reading-comfort-DESIGN.md`) builds toward **1.9.0**. The tree moved off
1.8.0 so commits past the published `v1.8.0` stay ahead of every published tag
(`the_tree_version_is_ahead_of_every_published_tag`). Nothing shipped under this number.

The minimum supported version is still **rust 1.90**. Verified on **rust 1.91.0**, the pinned
toolchain.

---

## 1.8.0 — View modes, zoom-to-fit and the thumbnails pane

**DocuPro 1.8.0 — page layouts, zoom that fits, and a thumbnails pane.** The viewer learns
Acrobat's reading shapes: a page **layout** (single, continuous, facing, continuous facing) chosen
from the View menu, a **zoom-to-fit** choice (Fit page, Fit width, Fit height, Actual size), and a
**thumbnails** navigation pane beside the Library. This is the P3.10 phase's version
(`docs/P3.10-view-modes-DESIGN.md`), finishing what the P3.6 row was named for.

**Hand-tested and closed (Q9).** The user tested the installer `DocuPro_1.8.0_x64-setup.exe`
(53,014,860 bytes, sha-256 `825d0bfbccd8703369a00dd89381ec90cf55f464af3ffc3fe4d0098728d2846f`, run
`51473774098` at `1f3c1e8`) on 2026-12-24 and confirmed it: *"I tested and everything works"*.

**The first 1.8.0 installer was broken, and the fix is in this release's history.** Run
`51464399068` at `5b57c7b` shipped `DocuPro_1.8.0_x64-setup.exe` (53,023,600 bytes) whose hand
test on a 10-page A4 document found the page sizes wrong in Fit page, Actual size and 100%, and
two pages of a facing spread at different sizes. The render cache keyed a scale quantised to
1/4 steps with a **1.0x floor** while rendering at the exact requested scale, so every sub-1.0
request was served the cached 1.0x raster — the old 0.5/0.75 zoom steps had the same defect.
Fixed in `1f3c1e8`: the floor is 0.25x and the raster is rendered at the same step the key
names; the frontend mirrors the rule for page size and overlay geometry. The build in this
release is the fixed one.

### What the viewer gains

- **Page layouts** (P3.10.1): `single` / `continuous` / `facing` / `continuous-facing`, persisted
  app-wide as `reading.layout`, exposed on `ViewerHandle` (`getLayout` / `setLayout`), and chosen
  from the View menu's "Page layout" group. Switching layout keeps the same document and current
  page.
- **A virtualised strip** (P3.10.2): continuous layouts mount only the pages around the page under
  the viewport (viewport ± 1 unit), one `get_document_page_render` call per mounted page, far
  rasters released, and overlays attached per page — annotations, forms, text runs, redaction and
  Fill & Sign all travel with the page they belong to.
- **Zoom-to-fit** (P3.10.3): Fit page, Fit width, Fit height and Actual size in the View menu; the
  scale is computed against the page column and re-fits live when a pane opens or closes; Fit
  height uses the tallest page (one scale for the strip); Actual size is scale 1.0; the choice
  persists as `reading.fit`.
- **Facing spreads** (P3.10.4): the cover alone on the right, then 2-up spreads, an odd tail alone
  on the left; the spread width comes from the rotated page dimensions; the page indicator shows
  the range and `step` moves by the spread.
- **The thumbnails pane** (P3.10.5): a sidebar navigation pane toggled from the View menu; pages
  render through the existing page-render command at the thumbnail scale and a click jumps the
  viewer to that page.

### The memory budget, re-measured

P3.10.6 re-measured the render cache budget with facing layouts, and the figures are recorded in
`docs/P3.10-view-modes-DESIGN.md` §8. A facing window — continuous-facing mounts the active spread
± 1, at most six pages — costs 0.71 MiB of text pages or 1.87 MiB of scanned pages at the default
zoom 2.0, and 6.96 MiB at the provider's maximum scale. Walking a 900-page text document in facing
peaked the cache at 121.19 MiB, inside the 200 MiB budget; the 200 MiB default is no longer an
unmeasured placeholder. The Reachability table in the design note names the mounted App tests for
each feature.

**What this release does not claim:** autoscroll and the zoom floating menu remain in the ledger,
as do the rest of `docs/P3-PLAN.md` §2. The page layouts, fit and thumbnails do not add editing
capabilities and do not change the signing, OCR or form surfaces beyond placing their existing
overlays per page.

The minimum supported version is still **rust 1.90**. Verified on **rust 1.91.0**, the pinned
toolchain.

---

## 1.7.1 — development version, **not a release** — P3.10 view modes begins

**A development marker, not a shipping artefact.** P3.10 (view modes, zoom-to-fit and the
thumbnails pane from `docs/P3.10-view-modes-DESIGN.md`) builds toward **1.8.0**, the version
`docs/P3-PLAN.md` assigns to that phase. This patch has not shipped anything: it moves the tree
off `1.7.0` so `the_tree_version_is_ahead_of_every_published_tag` accepts commits past `v1.7.0`.
No build was hand-run and none was published.

**What is in it.** P3.10.1: the viewer's layout model — `ViewerPane` owns `single` /
`continuous` / `facing` / `continuous-facing` locally, persists it as `reading.layout`, exposes
`getLayout` / `setLayout` on `ViewerHandle`, and the View menu carries a "Page layout" group.
Nothing is rendered differently yet; the strip and facing layouts are the later rows.

The minimum supported version is still **rust 1.90**. Verified on **rust 1.91.0**, the pinned
toolchain.

---

## 1.7.0 — the UX shell, the selectable-text layer and the signing framework

**DocuPro 1.7.0 — the shell, selectable recognised text, and a signing ceremony.** This is the
first release that closes the phases built since 1.6.1 on the same tree: the P3.6 UX shell (the
Home surface, the tab strip, the icon rail and the All-tools catalogue), the P3.7 every-tool-owns-
its-panel work, the P3.7d shell defects the 1.6.2 hand test found, P3.8 the selectable-text layer,
C-9/U-3 page-op undo, and P3.9 the digital signing framework.

### What the shell changes

- **A minimal Home surface** (P3.6 S1.4, ruling Q1): the most recent documents and an All tools
  entry point. No promotion, no cloud.
- **A tab strip with independent lifetimes** (Q2a): the `All tools` tab is closable, and closing
  it leaves the tool panel it opened mounted.
- **The three-level tool container** (S2): an icon rail where each icon is a mode, a variant
  dropdown per icon, pinned vs one-shot tools (Q4), and a left panel that configures the active
  tool. Compress keeps its dialog (Q5).
- **The All-tools catalogue** (S4.1): a flat grid, reachable from the Menu even when the side
  panels are hidden, with a reachability guard that mounts the real app and clicks the route
  (the P3.4 defect class, §4.2).
- **Three page behaviours** (S3): a pane resizes the page, a floating menu or toast overlays it,
  a banner sits above it.
- **Every tool owns its panel** (P3.7.1–P3.7.7): the always-on settings column is gone — the
  page is not displaced while no tool is chosen (`src/App.page-displacement.test.tsx`).
- **The shell defects the 1.6.2 hand test found** (P3.7d D-1…D-8) are fixed: closing the `All
  tools` tab is no longer a one-way door, the catalogue is visible in focus mode, `Find text`
  launches the search column, Protect and Sign are summoned from their cards, and the Protect
  dialog has a background, drags, and keeps its title inside its border.

### Selectable text (P3.8)

Recognised text is selectable from a derived layer — and the layer can be wrong. The four
limits recorded in P3.8.1 are not removed: derived from recognition and may be imperfect, invisible
by construction (a wrong layer shows nothing on the page), no claim of recognition accuracy is
made, English only and Windows only are unchanged. P3.8.2 added the pixel→PDF coordinate
mapping, P3.8.3 writes an invisible text layer (PDF text rendering mode 3) over the page raster,
P3.8.4 writes recognised words onto the page at recognition time, P3.8.5 exposes per-page
image-only state, and P3.8.6 puts Recognize text in the selection menu anchored to the selection
(S5.1/S5.2).

### Page-operation undo (C-9 / U-3)

Rotate and delete now enter the undo stack: rotate returns its prior `RotationSnapshot`, delete
returns the removed-page descriptors, and `restore_rotation` / `restore_page` rewrite the page
state. Ruled option (c), `docs/P2.7-U-3-page-op-undo-DESIGN.md`.

### The digital signing framework (P3.9)

P3.9.1 unified the PKCS#12 and Windows certificate-store signers behind a `Signer` trait;
P3.9.2 added the signing ceremony panel (a panel beside the page, confirm-seal a dialog) with a
persisted ceremony state (`unsigned` / `partially-signed` / `sealed` / `rejected`), sealed the
signed copy’s own ceremony and copied the signature fields across (`8d490a0`); P3.9.3 an
append-only local audit trail in SQLite with UPDATE/DELETE refused by triggers; P3.9.4 a
printable verification report that states the badge’s limits; P3.9.5 owned signature fields
(`unsigned` / `signed`); P3.9.6 partial and rejected signing persisted as a state.
The release is Windows-only, offline only; timestamping, trust services, LTV, PKCS#11/HSM and
server-side key transport remain out per the local-first charter.

### What this release does not claim

**This release is the hand-tested installer from the 1.6.2 tree, re-versioned to 1.7.0.** The
user confirmed the installer `DocuPro_1.6.2_x64-setup.exe` (53,010,811 bytes, sha-256
`127c3511f3b41b9097540819134611871ee03fc870de5c3137b3437bbcf801e7`, build-only run
`50852504114` at `8d490a0`); the same tree is released here as 1.7.0. The version bump changes
carriers and documents, not code.

**P3.6 as named in `docs/P3-PLAN.md` (view modes — continuous/facing layouts, fit page/width,
thumbnails) is not in this release.** What shipped is the P3.6a UX shell (Home, tabs, rail,
catalogue); view modes remain unscheduled. The 1.6.2 section below records the development
build; P3.8.1’s replacement statement is carried here and in §1.6.2.

**Not in this release:** the optional-later ledger of `docs/P3-PLAN.md` §2 (compare files, print
pipeline, PDF/A, accessibility suite, measurement tools, attachments pane, i18n, signed
auto-update) and everything in the Out-forever lists.

The minimum supported version is still **rust 1.90**. Verified on **rust 1.91.0**, the pinned
toolchain in `rust-toolchain.toml`, which is the toolchain every gate ran on for this release.

---

## 1.6.2 — development version, **not a release** — the P3.6 shell begins

**A development marker, not a shipping artefact.** The P3.6 work (the UX shell from
`docs/P3.6a-UX-ARCHITECTURE-DESIGN.md`) builds toward **1.7.0**, the version `docs/P3-PLAN.md`
assigns to that phase. This patch does not ship anything: it moves the tree off `1.6.1`. That is
required rather than cosmetic, because `the_tree_version_is_ahead_of_every_published_tag` refuses
any untagged commit carrying a version a published tag already owns, and three documentation
commits had landed after `v1.6.1` without a bump. No build was hand-run and none was published.

That rule is the same one `1.2.1`, `1.3.1` and `1.4.1` serve: an in-flight phase carries a
development number so the tree stays ahead of the last tag without claiming a release nobody
confirmed.

**What is in it.** The first unit of the shell, S1.1: a tab strip with a fixed Home tab, a
closable `All tools` tab, and one closable tab per open document, mounted in the real application
and exercised through it. The frontend gains `TabStrip`, `AllToolsSurface` and the `App` state
that keeps the open-document tabs and the active surface. Nothing else changes.

The minimum supported version is still **rust 1.90**. Verified on **rust 1.91.0**, the pinned
toolchain.

**P3.8.1 — selectable-text statement (design note, 2026-12-16).** The selectable-text layer is
scheduled by the 2026-12-14 ruling. Once text is selectable, the product says: **Selectable text
from recognition — and it can be wrong.** Recognised text is selectable from a derived layer —
and the layer can be wrong. On a scanned page the selectable text is derived from recognition and
may be imperfect: a word can be misread, split or misplaced, and the layer is not the page's
original text because the page had none. A wrong layer is invisible by construction — nothing on
the page shows that a selected word was recognised incorrectly. No claim of recognition accuracy
is made. English only and Windows only are unchanged. The statement is recorded in
`docs/P3.8.1-statement-DESIGN.md` §2 and is the wording P3.8.2–P3.8.6 quote.

## 1.6.1 — Search finds the words on a scanned page

**DocuPro 1.6.1 — the fix for a search that returned "No matches" on a page you can
plainly read.** 1.6.0 added on-device recognition. On some real scans it ran, reported
success, and still put no words in the index, so searching for a word printed in front
of you returned nothing and offered no explanation. This release fixes two independent
causes of that, and fixes the silence that let both of them pass unremarked.

### What was wrong

**Cause 1 — one threshold for the whole page.** The engine cut ink from paper using a
single global threshold. On a page whose left edge is darker than its right, that cut
separates nothing: the page was filed as "no text" and the user was told, in effect,
that their legible document had none. Measured on a passport data page across eight
degraded rasters, the searched word was found on **6 of 8** under the old default and
**8 of 8** under a local (Sauvola) threshold. The two old failures produced **zero**
words, not a few. The cost of the local method is real and is on the low-resolution
row (8 -> 3 words at half scale), which is why the render scale was **not** lowered to
buy speed.

**Cause 2 — a config file that was reported as a format.** `tsv` is the name of a
config file, not an output format. When the engine could not read it, it printed a
warning, exited **0**, and wrote plain text. The parser then found no table rows and
recorded an empty page — a successful-looking run with nothing in it. The reply is now
checked for its table header at runtime, and a page that comes back in the wrong shape
fails loudly instead of quietly counting as empty.

### What was wrong with the testing

The 1.6.0 gate did run its end-to-end recognition test and the test did pass — it was
not skipped and it did not return early. It could not fail for this defect: its fixture
is a clean, evenly lit page of body text, which is the one input a global threshold
handles perfectly, and it still passed with the old threshold restored. A test whose
fixture is the best case can only prove the best case.

Three things changed so that a green run means what it says. A scan whose own engine
is unusable now **fails** the test rather than returning early into a pass. Both jobs
assert the end-to-end test's own result line **by name**, because a pass count does not
name which tests passed. And the per-page record now keeps an outcome for every page,
with words seen and best confidence, so "the ink was never segmented" is distinguishable
from "it was read and rejected".

### New fixtures

Four committed fixtures back the new tests: a shadowed passport data page (PNG and PDF),
and an unevenly lit page whose title only survives a local threshold. They are generated
deterministically by `scripts/make-ocr-fixtures.py`.

### What this release does not claim

**The installer has been built, not hand-tested.** A corrected installer was produced from
this tree; whether it installs and reads the user's own scans on the user's machine has
not been confirmed yet at the time these notes were written. That confirmation is the
gate for calling this release done, and it is still open.

**No measured accuracy improvement on ordinary scans.** The threshold change is measured
on deliberately hard, unevenly lit pages. On a clean page it should change nothing, and
nothing here claims it improves one.

**Still no invisible text layer, still English only, still Windows only**, unchanged from
1.6.0.

The minimum supported version is still **rust 1.90**. Verified on **rust 1.91.0**, the
pinned toolchain in `rust-toolchain.toml`, which is the toolchain every gate ran on for
this release.

---

## 1.6.0 — Text from scans (on-device OCR)

**DocuPro 1.6.0 — search the pages that have no text in them.** A scanned page is a picture. Until
this release, opening one indexed it "successfully" with zero searchable rows, and nothing anywhere
said so: the index completed, the search box returned nothing, and the only honest conclusion a user
could reach was that search was broken. This release reads those pages on your machine and puts the
words in the index.

### What it does, and the order it does it in

**A page with its own text layer is never recognised.** The text layer is read first, exactly as
before, and recognition runs only when that comes back empty. A born-digital page therefore costs
what it always cost, and — more importantly — is never *worse*: recognising rendered text introduces
errors that the text layer did not have.

**Recognition runs here, not in a cloud.** The engine is a bundled copy of **tesseract 5.3.0**, with
English language data. No page image, no recognised text, and no document ever leaves the machine.
There is nothing to configure, no account, and no network code in the path.

**A page with nothing on it is reported, not swallowed.** Three outcomes are counted separately and
said out loud, per document, once: pages read by recognition, pages with no text to recognise, and
pages that could not be read. The second is the one this release exists for — it is a *successful*
answer, and the previous behaviour of turning it into silence is what made an empty search result
look like a defect.

**Pages are rendered upright before recognition.** A page stored with a `/Rotate` entry is
rasterised the way it is displayed, so a rotated scan is read the right way up. Measured, not
assumed: a 612x792 page rasterises to 792x612 at `/Rotate 90` and stays 612x792 at `/Rotate 0`
(`a_stored_rotation_is_applied_before_recognition_rasterises_the_page`). That shows the image handed
to the engine is upright; it does not claim a measured accuracy gain on real rotated scans, which
would need a scanned fixture this build does not ship.

### What it costs, measured

The engine payload is **196,215,086 B** across thirty-two entries (the UB-Mannheim 5.3.0 Windows build),
**36,468,892 B** compressed with LZMA. Against the hand-tested `DocuPro_1.5.0_x64-setup.exe`
(**13,423,492 B**) that is **≈ +39.0 MB, ≈ +291 %**, for an installer of roughly **52 MB**. Accepted
on measurement rather than assumed: this is what an offline engine costs, and the alternative
shipped design — a leaner MSVC build — is **unmeasured**, so it is not claimed here.

Three of those thirty-two entries are large for reasons that are not tesseract's own: the ICU data
(`icudt64`), the MinGW C++ runtime, and the prebuilt `libtesseract-5.dll`. The MinGW runtime is
**GPL-3.0 with the GCC runtime exception**; the licences for tesseract and its language data
(Apache-2.0) and Leptonica (BSD-2) are recorded with the payload.

### What it does not do

**No invisible text layer in the 1.6.0 build.** Recognised text went into the search index only;
1.6.0 did not write it back into the PDF as a hidden selectable layer. That limitation was true of
1.6.0 and is superseded by P3.8's selectable-text statement in `docs/P3.8.1-statement-DESIGN.md`
§2 and §1.6.2 above.

**No language beyond English.** A document whose language is not bundled is refused with a message
saying so, not recognised badly and not silently skipped.

**Windows only**, as before. The payload is a Windows build; the resolver and the recognition driver
are portable, but there is no Linux payload in this release.

The minimum supported version is still **rust 1.90**. Verified on **rust 1.91.0**, the pinned
toolchain in `rust-toolchain.toml`, which is the toolchain every gate ran on for this release.

---

## 1.5.0 — Organize completion, and Compress

**DocuPro 1.5.0 — finish the page surface, and make files smaller.** Two halves. The first is
in-process: insert pages from another document, combine several documents, crop, and stamp page
numbers. The second is the first feature in this product that runs another program: compress, through
a bundled copy of **qpdf**. Windows-only, as before, and offline as before.

### Compress, and the three sentences that matter

**A compress destroys a digital signature, so a signed document is refused.** Measured, not assumed:
qpdf copies `/ByteRange` verbatim while the file it writes is *larger*, so the signed range stops
reaching end-of-file and the signature verifies nowhere. A file signed with a real certificate, put
through a compress, goes from `Intact` with a readable signer to `Damaged` with none. DocuPro refuses
that case and names the signer, rather than producing a file that looks signed and is not. An
**already-damaged** signature is different: it cannot be made worse, so that document compresses
normally and the result tells you the signature was already broken before the operation.

**The visible size win is a lossy image transcode, and it is off by default.** The option re-encodes
page images as JPEG at their **existing pixel dimensions** — resolution is not reduced — and it cannot
be undone. One measured example: a 600×600 image went from 443,162 B to 71,377 B. Linearization and
object-stream cleanup are the other half of the feature: lossless, usually invisible, and most of the
"opens faster".

**The original is never modified.** A compress writes a sibling copy and renames it into place only
after the output exists, is non-empty, and the engine's exit status says it succeeded. A failure
leaves your document byte-identical, and the temporary file is deleted on every exit path.

### What it costs, measured

The sidecar is five files and **8,339,760 B** on disk, which is **2,297,060 B** once compressed with
LZMA. Against the hand-tested `DocuPro_1.4.0_x64-setup.exe` (**11,105,188 B**) that is
**≈ +2.30 MB, ≈ +20.7 %**, for an installer of roughly **13.4 MB**.

Three of those five files are **Microsoft's redistributable DLLs**, not qpdf's: the shipped 1.4.0
`document-reader.exe` imports 26 DLLs and none of them is `msvcp140.dll` or `vcruntime140.dll`, because
it is UCRT-only. So they are new payload rather than a duplicate of something already installed, and
they are shipped rather than required because a machine without them would fail at sidecar launch and
present as "compress does nothing". The attribution file names both licences.

### Organize completion

**Insert** puts another document's pages before a page you choose, including "at the end" — the one
position a page number alone cannot express. **Combine** appends several documents and writes a
single new file, rather than leaving one intermediate per document. **Crop** sets `/CropBox`, which
is a *view* property exactly like `/Rotate`: it changes what is displayed and printed and it
**deletes nothing** — the content outside the box stays in the file and stays extractable. To remove
content for good, use Redact. **Page numbering** stamps a number into the margin as page content, so
it prints and survives any viewer, and it can start from a value other than 1.

All four are in-process page-tree operations. None of them goes through qpdf.

### Correction: both halves were unreachable in the earlier 1.5.0 installers

Recorded here rather than quietly fixed, because the two installers built before this one are on
disk and a reader may still have one.

Installers `47463333208` and `47464390401` (both at `3d6cb49`) shipped **no compress control and no
organize control anywhere in the app**. Not disabled, not hidden behind a panel — absent. The dialog
and the organize panel were complete, documented and covered by acceptance rows, and nothing imported
either of them: `grep -rn CompressDialog src/` returned its own file and nothing else, and the same
held for `OrganizePanel`.

So in those two installers, five features this section describes could not be used at all: compress,
insert, combine, crop, and page numbering. The Rust underneath them worked; there was no way to ask
for it.

The guards were green throughout, and each was answering a real but narrower question.
`tests/command_callers.rs` checks that `src/api/invoke.ts` names every registered command, and it
does; the break was one level up, between a component and that exported function. The acceptance
rows check what Rust does once called. Neither asks whether a user can click anything.

Fixed by mounting both surfaces and by adding a guard that mounts the real application with a
document open and drives the gesture — then mutation-verifying it by unwiring each mount. See
`docs/P3-PLAN.md` §4 step 7, which adds a reachability row per user-visible feature so the omission
has to be written down rather than discovered by a user.

### What is still not here

No image resampling: qpdf has no such option, and the plan row that once implied otherwise has been
corrected rather than left to mislead. No sidecar auto-update: qpdf is pinned and hashed. No network
behaviour of any kind is added — the sidecar is invoked with no inherited environment and no
capability we ask for, and the design says plainly that its binary imports a networking library we do
not use.

The minimum supported version is still **rust 1.90**. Verified on **rust 1.91.0**, the pinned
toolchain in `rust-toolchain.toml`; the version carriers moved and no source did, so the toolchain
verification carries over from 1.4.0 rather than being re-run against a newly compiled binary.

---

## 1.4.1 — development version, **not a release** — spent by P3.4 at 1.5.0

**There is no 1.4.1 installer and no 1.4.1 tag, and this section describes no shipped build.** It
exists because of a guard, not because of a decision to ship.

`the_tree_version_is_ahead_of_every_published_tag` refuses any untagged commit whose carriers
name a published tag. The moment `v1.4.0` was pushed, `806e49e`'s tree became that shape: it says
`1.4.0` and the highest tag is also `1.4.0`, so an installer built from the post-release tree would
claim a version whose published artifact does not contain those commits. Measured, not inferred —
run on `5e7422f` it fails with "HEAD is untagged but the carriers say 1.4.0, which is not ahead of
the highest published tag v1.4.0". **The tree was red from the tag push until this commit.**

The six carriers move here so P3.4 can land its design freeze and implementation. **The number is
spent when P3.4 ships its own 1.5.0 section** (P3-PLAN row: one minor bump per phase, 1.4.0 P3.3a
→ 1.5.0 P3.4). Do not tag it, and do not build an installer that reports it.

The minimum supported version, from `rust-version` in `src-tauri/Cargo.toml`, is still **rust 1.90**.
Verified on **rust 1.91.0**, the pinned toolchain in `rust-toolchain.toml`; the version carriers moved
and no source did, so the toolchain verification carries over from 1.4.0 rather than being re-run
against a newly compiled binary.

This is the third instance of the same reservation (`1.2.1` at `dfd5f57`, `1.3.1` at `0776f92`) and
it is worth naming the pattern rather than rediscovering it each phase: **publishing a tag makes
the next commit on that branch red until the carriers move.** The tag push and the carrier bump
want to be one motion.

---

## 1.3.1 — development version, **not a release** — **superseded by 1.4.0**

**There is no 1.3.1 installer, no 1.3.1 tag, and this section describes no shipped build.** The
reservation this section describes was spent when 1.4.0 shipped, which is what it was for; the
section is kept so that a reader who sees the number somewhere can find out what it was. It
exists because of a guard, not because of a decision to ship — the same situation 1.2.1 was created
to solve, and this is the same answer.

`the_tree_version_is_ahead_of_every_published_tag` refuses any commit whose version carriers still
name a published tag. Once `v1.3.0` existed, the first post-tag commit — the P3.3a Fill & Sign
design freeze — could not land while the tree still said `1.3.0`: an untagged commit claiming
`1.3.0` is indistinguishable from the release itself.

So **1.3.1 is a development reservation.** The six carriers move here so post-1.3.0 work can land,
and **the number is spent when P3.3a ships its own 1.4.0 section.** Do not tag it.

**What moved with the bump, and why it had to.** `the_release_body_names_the_version_being_published`
holds the publish body to `Cargo.toml`, so the body headline moves too — a body still headed
"DocuPro 1.3.0" under a 1.3.1 tree is precisely the stale-headline defect v1.0.1 shipped. The body
now says 1.3.1 **is a development version and not a release**, and points a reader at the 1.3.0
section for what actually shipped.

**What is in this tree that 1.3.0 does not have:** `docs/P3.3a-fill-and-sign-DESIGN.md` frozen and
signed off, the P3.3a plan row corrected to two signature kinds, and a corrected comment in
`editor/export.rs` that had claimed ink is flattened by a pass that does not exist. **No
`src-tauri/src/` behaviour changed** — the export.rs change is a comment only, and every test count
is unmoved at 1010/108 and 1118/0.

The minimum supported version, from `rust-version` in `src-tauri/Cargo.toml`, is **rust 1.90**.
Verified on **rust 1.91.0**, the version pinned in `rust-toolchain.toml` and the one every gate ran
on for this tree — the same pair 1.2.0 and 1.2.1 recorded, unchanged by a version-string bump.

---

## 1.3.0

**DocuPro 1.3.0 — fill in forms.** The file goes in blank and comes back filled. Text fields,
checkboxes, radio groups, combo boxes and list boxes all take a value, and the value survives in
the saved file rather than only on screen.

Windows-only, as before, and offline as before.

### Fill a form

Open a form and type. Each field is validated against the document *before* anything is written: an
unknown field name, a read-only field, or a value outside a checkbox's or a combo box's legal set
refuses the whole fill and produces no file. A half-applied fill would leave you with a document
changed in ways you did not ask for, which is worse than a refusal you can read.

The saved copy is verified before you are told it worked. After writing, the file is reopened and
every field read back; if a value did not stick, you are told which field and what it still says,
and the original is untouched. This is not defensive habit — the PDF library underneath returns
success from `set_checked` while changing nothing in at least one measured case, so "the write
returned Ok" is not evidence the document changed.

### Forms in protected documents

Filling a document that carries a **certification signature** is now gated on what that signature
permits. A document certified as "no changes allowed" refuses the fill with a message naming the
level; certifications that permit form filling allow it. Reading a certified document always works —
only filling is gated.

### The checkbox tick

A checkbox filled by this build shows its tick in a real viewer, not just in the file's dictionary.
That distinction is the whole story of this feature:

Most form files are exported with a flag telling the viewer to *regenerate* every field's appearance
itself. Fill one of those and the tick appears whether or not the writer put anything in the
appearance stream — which means a writer that only updates the field's value looks perfect in every
test that reads values back, and looks perfect in that particular viewer, and is still wrong.

So the tick is verified by rendering. A test fills a checkbox and compares the pixels inside the
widget rectangle before and after: **0 dark pixels before, 212 after**. Two deliberately broken
versions of the writer were built to confirm the test fails on them — one that never selects an
appearance at all, and one that selects the wrong one, where the value reads back correctly and no
tick is drawn. The second is the failure this test exists for.

**What that test does not claim**, and what this note therefore does not either: it proves our
writer selects the right appearance and that the renderer draws it. It does not prove Acrobat or
Preview agree, and it does not cover the exported-flag case above, where a viewer ignores the
file's appearance entirely and draws its own from the value.

### Import and export form data

Form values can be written to XFDF, the XML form-data format every viewer that writes FDF can also
write, and imported back into another copy of the same form. A value that leaves one document and
arrives in a fresh one is the only way to show that the writer and the interchange format agree
about field names, so that is what the test does rather than asserting the parser in isolation.

**FDF is refused by name.** It is the older binary container for the same data, and a second
binary parser doubles the format surface for one import path. The refusal names XFDF as what is
supported, and it is decided by the file's content rather than its extension — renaming a `.fdf` to
`.xfdf` does not change the bytes and does not get it past the refusal.

### What is not here

Field *authoring* — creating fields, editing tab order or calculation order — is not in this
release, and neither are XFA forms, barcode fields, form flattening, or send-for-signature. XFA and
barcode fields are refused by name rather than attempted, because a partial write to an XFA form
produces a file that opens, shows the old values, and looks like a save that silently failed.

Fill & Sign (drawing a signature image onto a page) is its own phase after this one. It shares no
machinery with form filling and would have doubled this release's testing surface. The design is
written and frozen; no code for it exists in this build.

### The 1.2.0 redaction limit is unchanged

One limit carried over and still true, stated here because this release's notes are the page a
reader lands on:

- **Redact.** Marked content is deleted, not covered — a black rectangle over live text is a
  redaction a copy-paste defeats. **Vector drawing is not removed.** A chart, a logo or a line
  drawing under a mark is not deleted: such a redaction refuses, writes nothing, and reports how
  many paths would have remained, rather than claiming a removal it did not make.

That is the decided behaviour, not a defect found late. It is unchanged by this release, and form
filling does not touch it.

### Verifying it

The gate runs 1010 tests without the renderer and 1118 with it — the difference is the
renderer-gated set, which includes the pixel test above. Both are exact pins rather than floors, so
a test that stops being collected fails the gate instead of quietly passing it.

That distinction is not academic here. The pins sat **13 tests behind the tree** for three commits
— the D5, D6 and D9 work — and CI stayed green the whole time, because the workflow asserts a floor
(`-lt 959`) while the gate asserts an exact count. A floor cannot detect a suite that lost a test;
it only detects one that lost hundreds. The closeout measured both shapes afresh on a clean tree and
moved the pins to what ran, and this note states those numbers as measured rather than as derived.

The minimum supported version, from `rust-version` in `src-tauri/Cargo.toml`, is **rust 1.90**;
verified on **rust 1.91.0**, the version pinned in `rust-toolchain.toml`, which is the pair 1.2.0
and 1.2.1 recorded and no change in this release touches it — the bump is a version string, not a
toolchain move.

### Status: hand-tested and tagged; the tag is past the build, and the delta is only docs and scripts

The installer below was run by a human on **2026-11-22**. This section is the record of that build,
not of a tree:

- **Installer:** `DocuPro_1.3.0_x64-setup.exe`, **11,132,829 bytes**, SHA-256
  `3678e92de2636ee7f5c1a30a9f3a54306b0979d19f9bad8f39a478ee2952c8d2`.
- **Built by** `release-windows.yml` **build-only dispatch** `43779925996`, from `eb1c1dd`. A
  dispatch rather than a tag run, deliberately: the phase gate requires a hand-test before a tag
  exists, and a tag run would have published before anyone had run it.
- **Hand-test verdict:** the full P3.3 acceptance list passed on that installer — install and the
  About version; a checkbox tick that appears on click with no write, one sibling copy on save, and
  the tick visible after reopening in both this app and a separate viewer; a single-rendered text
  field that persists; the flat LEA form refused by name; the protect prompt and a protected
  reopen; redaction text removal with the vector warning; signature permitted at `P=2` and refused
  at `P=1`; the badge states valid-with-anchor, modified and unsigned; and an XFDF round trip.
- **Tag:** `v1.3.0` on the commit carrying this section. Naming that SHA in this file would change
  the commit it names, so it is given as a measured distance instead — `git describe --tags
  --exact-match` is the authority.

**The tag is not the hand-tested commit.** Tagging `eb1c1dd` itself would have published a release
page whose own notes say *"not yet released … there is no 1.3.0 installer yet"*, which is the v1.0.1
stale-headline defect in its purest form, and it would also have left the tree permanently failing
`the_tree_version_is_ahead_of_every_published_tag` — that guard returns early only when `HEAD` *is*
the tagged commit, so an untagged `HEAD` still claiming `1.3.0` is exactly what it refuses. So the
tag follows the record instead of the build, the same order `v1.1.0` and `v1.2.0` used. The delta
between the tested build and the tag is:

| Path | Why it moved | Can it change the installer? |
|---|---|---|
| `docs/RELEASE-NOTES.md` | this section | No — prose |
| `docs/P3-PLAN.md` | the P3.3 row to hand-tested, with its provenance | No — prose |
| `docs/P3.3a-fill-and-sign-DESIGN.md` | the next phase's design, written while the hand-test was out | No — prose |
| `scripts/ralph/gate.sh` | pins moved to the measured 1010/108 and 1118/0 | No — the floor only rises |
| `src-tauri/tests/docs_citations.rs` | governs the new design doc | No — a test file |

**No file under `src-tauri/src/` or `src/` differs from `eb1c1dd`**, which was checked with a file
list rather than assumed. That is what makes the hand-test verdict apply to the shipped installer
and not merely to some earlier build.

**The published asset is a fresh build, not the bytes a human ran.** A tag run executes the whole
workflow and compiles again from the tagged commit; it does not upload the dispatch's artifact. The
claim here is about the **source commit**, which is exact, and it cannot make the binary
reproducible — `v1.0.1` differs from its own hand-tested artifact by 221 bytes and `v1.0.0` by
3,748, from identical commits.

## 1.2.1 — development version, **not a release**

**There is no 1.2.1 installer, no 1.2.1 tag, and this section describes no shipped build.** It
exists because of a guard, not because of a decision to ship.

`the_tree_version_is_ahead_of_every_published_tag` refuses any commit whose version carriers
still name a published tag. Once `v1.2.0` existed, the next post-tag commit — the P3.3 forms
design — could not land while the tree still said `1.2.0`: an untagged commit claiming `1.2.0` is
indistinguishable from the release itself, and the release-notes guard would then pass against a
section describing a different tree. That is the same situation v1.1.1 was created to solve
(`033399c`), and this is the same answer.

So **1.2.1 is a development reservation**: the six carriers move here so post-1.2.0 work can
land, and the number is spent when the next real phase ships its own section. **Do not tag it.**

**What moved with the bump, and why it had to.** `the_release_body_names_the_version_being_published`
holds the publish body to `Cargo.toml`, so the body headline moves too — a body still headed
"DocuPro 1.2.0" under a 1.2.1 tree is precisely the stale-headline defect v1.0.1 shipped. The body
now says 1.2.1 **is a development version and not a release**, and points a reader at the 1.2.0
section for what actually shipped.

**What is in this tree that 1.2.0 does not have:** `docs/P3.3-forms-DESIGN.md` (a design, no
code), the P3.3a row split, corrected form facts in `docs/P3-GAP-ANALYSIS.md` §C/§D, and the
`--include-ignored` step bound that the moved `v1.2.0` tag carries. **No `src-tauri/src/` or
`src/` file differs from `v1.2.0`.**

The minimum supported version, from `rust-version` in `src-tauri/Cargo.toml`, is **rust 1.90**.
Verified on **rust 1.91.0**, the version pinned in `rust-toolchain.toml` and the one every gate ran
on for this tree — the same pair 1.2.0 recorded, unchanged by a version-string bump.

---

## 1.2.0

**DocuPro 1.2.0 — protect, redact and sign.** The three things a PDF reader is expected to do to
a file rather than with it, and the first release where the app can change a document's security
rather than only its text.

Windows-only, as before. Every feature below is offline by design: no feature in this release
opens a network connection, and that is enforced rather than promised (see *What is not here*).

### Protect a document with a password

*File > Protect…* writes a password-protected copy beside the original — never over it. You choose
an opening password and an owner password, and then, one checkbox at a time, what a reader may do:
print, print at high resolution, change the contents, copy text and images, comment, fill in forms,
and reorder pages.

Two details worth knowing, because both are places where a protection dialog can lie:

- **Both passwords are required, and they must differ.** If the owner password equals the opening
  password, anyone who can open the document can also remove its restrictions, which makes every
  checkbox advisory. The dialog refuses that rather than shipping it quietly.
- **The boxes start ticked, and every one is sent explicitly.** The library underneath treats
  "unset" as "granted", so a dialog that inherited a default and let you clear boxes could show a
  restricted document that grants everything. Starting permissive and making each restriction a
  deliberate untick means the file you get back reflects choices you made.

Protection is verified before you are told it worked: the copy is reopened with the password, and a
failure is reported in the words of the check that failed.

### Redact

Mark a region and apply. The content underneath is **deleted, not covered** — a black rectangle over
live text is a redaction that a copy-paste defeats, so this release removes the glyphs, the images
the mark touches (whole, not clipped), and the annotations on top of them. Marks that name
something with no location (a popup's parent, a link destination) are resolved and removed rather
than left as a dangling reference.

Applying is one undo entry and one new file. Applying twice to the same marks is a reported no-op
rather than a second pass over a document that no longer contains the text.

**What redaction removes, and what it does not.** Text runs, images (whole — a mark touching one
pixel takes the entire image), and annotations. **It does not remove vector graphics.** A chart, a
logo, or a filled shape drawn under a mark is still in the file afterwards, because removing paths
means arbitrary path surgery rather than deleting a text-showing operator, and a half-version of it
would silently leave ink behind. Applying a mark that covers only vector drawing therefore
**warns and writes nothing**, naming the drawing that would remain and keeping your marks so the
choice stays yours. A mark that removes some text *and* also covers drawing is applied, and the
report then names the drawing that is still there. If the region matters, flatten or rasterise it
before it reaches you: this build cannot take it out.

### Signatures

Sign with a `.pfx`/`.p12` file, or pick a certificate from the Windows certificate store. The
signature is a detached CMS over a reserved `/Contents` gap, appended as a second revision: **the
bytes already in the file are not rewritten**, which is what makes an earlier signature survive a
later one.

A signature badge sits in the viewer and reports one of four states — `valid`, `modified`,
`unknown`, `unsigned` — with a detail view listing what was and was not checked. The badge is
deliberately conservative, and the reasons are the point:

- **`unknown` is the normal answer offline.** `valid` requires the signer's chain to anchor in a
  trust store you built yourself by importing a certificate. Nothing is fetched, so nothing is
  vouched for by a third party. A reader who expects every signature to go green will see `unknown`
  and should read that as "this build cannot confirm who signed this", not as "the signature is bad".
- **Revocation is checked against CRLs you imported**, and the badge always says which of the three
  answers it got — revoked, not revoked, or *not checked*, with the reason. A badge that went silent
  when it had no revocation data would read as a quiet pass.
- **A certification level is stated in words.** If a signer certified the document at `P=1`, the
  badge says annotations are not permitted; at `P=2`, form filling and further signatures are; at
  `P=3`, annotations are too. Those sentences are what explains a refused edit, so they are pinned
  by test rather than by eye — levels 2 and 3 shared one branch until this release and nothing
  proved they differed.
- **A refused edit is refused for a reason.** A certification signature governs further changes: at
  every level a redaction is refused, and a change the level does not permit is refused with the
  level named.

You can manage what you trust: anchors and CRLs can be listed and forgotten, and forgetting is
reported as what the backend did rather than assumed.

### Everything has a caller

Two features in this phase were finished in the library and unreachable in the app: the trust store
could be read and nothing displayed it, and `protect_document` could write a protected copy and no
menu item asked it to. Both had passing tests, which is precisely why neither looked broken — a
green suite over code the product cannot run reads exactly like a green suite over a feature.

The protect dialog and the trust panel close both gaps, and a new guard closes the class: every
command registered with the app must be called from the frontend, or the build fails and names it.
It is mutation-verified, and it has positive controls so that a scanner which silently stopped
matching fails instead of passing.

### Also in this release

- **CI fails a stalled dependency install instead of hanging.** An unbounded `apt-get` could hold a
  runner for the whole timeout; it is now bounded, retried three times, and red in about twenty
  minutes rather than never. (A DNS failure on the runner fleet still turns these jobs red — that is
  the guard doing its job, not a build failure.)
- **Dual-licensed MIT OR Apache-2.0.**
- **Text-scan guards normalise line endings**, so they hold on Windows checkouts.

### Status: hand-tested and tagged; the tag is three commits past the build

The installer below was run by a human on **2026-11-13**. This section is the record of that
build, not of a tree:

- **Installer:** `DocuPro_1.2.0_x64-setup.exe`, **11,091,275 bytes**, SHA-256
  `989e2dfb0c3db683649dbc85c54150ba06d180038c929e64643b6058c2597c30`.
- **Built by** `release-windows.yml` dispatch `43164026953`, attempt 1, from `b2d0b3b`.
- **Tag:** `v1.2.0` on the commit carrying this section. Naming that SHA in this file would
  change the commit it names, so it is given as a measured distance instead:
  `git rev-list --count b2d0b3b..HEAD` returned 3 when this was written, and
  `git describe --tags --exact-match` is the authority.

**The tag is not the hand-tested commit, and the delta is stated rather than glossed.** The
hand-test verdict, the promotion of B7 and B9, and this section were all written *after* the
build, because a human runs the installer before anyone can record that they did. Tagging
`b2d0b3b` would publish notes that deny they describe a release and cite the previous build's
checksum. So the tag follows the record instead of the build, exactly as `v1.1.0`'s did:

| Path | Why it moved | Can it change the installer? |
|---|---|---|
| `docs/RELEASE-NOTES.md` | this section | No — prose |
| `docs/P2.7-TEXT-EDITING-PARITY-PLAN.md`, `docs/P2.7-STOCK-TAKE.md` | B7 and B9 to `Have`, with their provenance | No — prose |
| `docs/P3-PLAN.md` | vector redaction logged as decided behaviour | No — prose |
| `scripts/ralph/gate.sh` | pins raised for the guards below | No — the floor only rises |
| `src-tauri/tests/release_version.rs` | the B7/B9 provenance guard | No — a test file |
| `src-tauri/tests/release_workflow.rs` | the guards holding the published body to the redaction limit, and the `--include-ignored` step to a bound | No — a test file |
| `.github/workflows/release-windows.yml` | the published body's redaction paragraph; later, the bound on the `--include-ignored` step | No installer change, but **it does change what the release page says and whether the run can publish at all** |

No file under `src-tauri/src/` or `src/` is touched, which is what makes the hand-test verdict
apply to the shipped installer rather than to some earlier build.

**The tag was moved once, and the reason is a workflow defect rather than a code change.** The
first `v1.2.0` tag published **no release at all**: `GET /releases/tags/v1.2.0` returned 404 and
all three triggered runs ended `cancelled`. The `Assert the PDFium tests actually ran` step runs
the whole `--include-ignored` suite, carried no bound of its own, and sits *before*
`Build installer` — so when the documented Windows hang hit it, the job's 45 min budget was
spent inside that one step: run `43512136886` was cancelled at 40.7 min having built nothing, and
the two `ci.yml` counterparts were cancelled at 30.1 min the same way. The step now carries
`timeout-minutes: 20` and `continue-on-error: true`, with the tradeoff written where the bound is
declared. The moved tag is what carries that fix, and this section is the record of it: prose, a
test and the workflow only — still nothing under `src-tauri/src/` or `src/`.

**The published asset is a fresh build, not the bytes a human ran.** A tag run executes the whole
workflow — it does not upload the dispatch's artifact — so the `.exe` on the Releases page is
compiled again from the tagged commit. The claim this section makes is about the **source
commit**, which is exact, and it cannot make the binary reproducible: `v1.0.1` differs from its
own hand-tested artifact by 221 bytes and `v1.0.0` by 3,748, from identical commits.

**What the hand-test covered, in the user's words and verdicts:** install and the About version,
a protected document prompting for its password and opening, the highlight palette names and the
drag preview, signing with a `.pfx` and its password with anchor import and both the `valid` and
`unsigned` badges, certification levels `P=1` (refusal) and `P=3` (annotation permitted), and
edit-in-place plus search as a smoke pass. **All passed.**

**The one case that did not complete is the decided behaviour, not a defect.** A redaction mark
covering only vector drawing refused, wrote nothing, named the number of paths that would remain,
kept the marks, and claimed no removal — which is exactly what *Redact* above says it will do.
The user ruled that 1.2.0 ships with the honest refusal and that vector redaction becomes a later
phase with its own design. It is logged in `docs/P3-PLAN.md` §2 with the clipping question left
open rather than guessed.

### Fixed after hand-testing

Four defects, only one of which a hand-test reported. The others were found while fixing it and by
reading the source. Each has a guard now, and each guard was mutation-checked: the defect was put
back and the guard failed. Where a report existed it is quoted as recorded; where none exists, the
entry describes the mechanism rather than inventing a symptom.

- **A protected document could not be re-opened.** *Protect…* writes a non-empty opening password, and
  every read path then loaded the file **without** one, so a document the app had just written failed
  to open with `PdfiumLibraryInternalError(PasswordError, )` in a banner and no prompt anywhere. The
  password is now remembered for the session and used by every load — import, render, text
  extraction, page count and save — so the file opens; a wrong password is reported as a wrong
  password, and a missing one asks for it instead of leaking a library internal. Nothing about the
  written file changed: it was always readable, and nothing in the app ever asked for the password.

- **The colour picker showed hex codes.** The palette was six colour codes with no names, so there
  was nothing in the control to choose between except the codes themselves. The options are named
  now (Yellow, Green, …); the value stored in the document is still the hex.
- **The drag preview ignored the colour you picked.** While dragging a highlight, the box was
  painted with `currentColor`, which is the colour of the **text** around it rather than the
  annotation colour, so the preview did not match the mark that appeared on release. The saved
  annotation was always painted correctly, which is why this only ever showed during a drag. The
  preview now fills with the colour you chose.
- **The About box did not name its version.** It reads the running build's version rather than a
  typed-in number, so it cannot disagree with what you installed.

### Toolchain

- The minimum supported version, from `rust-version` in `src-tauri/Cargo.toml`, is **rust 1.90**.
- Verified on **rust 1.91.0**, the version pinned in `rust-toolchain.toml`, `.github/workflows/ci.yml`
  and `release-windows.yml`.

### What is not here

- **Signing with a certificate whose private key is in the Windows store.** The store can be
  *listed* — you can see and choose such a certificate — but signing with it is not implemented, and
  the dialog says so at the point of choice rather than failing later.
- **Revocation data is never fetched** (R3), so a fresh install has none. Import a CRL if you need
  revocation checked.
- **Anything above `P=3`**, and any DocMDP semantics beyond level-based refusal.
- **Linux.** The rendering, protection and signing paths are platform-neutral and their tests run on
  Linux CI, but only the Windows installer ships and only the certificate-store read is
  Windows-specific. A Linux build is a later phase.

---

## 1.1.1

**Development version. Not a release: no tag, no installer, no hand-test.** It exists to give
the tree a version number ahead of the highest published tag, which is what lets the next
commit land at all.

### What it carries

One fix, written during the v1.1.0 tag and then refused by the tree's own guard.

- **The release-page notes link now points at the tag, not at a branch.** v1.1.0 published a
  link to `blob/main/docs/RELEASE-NOTES.md`. `main` is 67 commits behind `p2-windows-test` and
  its newest section is `0.9.0`, so the link under v1.1.0 — and under v1.0.0 and v1.0.1 before
  it — landed on a page that never mentioned the release the reader came from. The link now
  interpolates `github.ref_name`: the notes committed at the tag are the notes for that tag, and
  a tag cannot drift away from itself the way a branch does. Guarded by
  `the_notes_link_points_at_the_tag_not_a_branch`, mutation-verified by restoring `blob/main`.

The fix is **forward-only by design**. v1.1.0's published body still carries the old link.
Rewriting a published release body would edit the record of what actually shipped, which is the
one thing a release page is for; the defect is fixed where the next publish reads it.

Why it could not land on 1.1.0: `the_tree_version_is_ahead_of_every_published_tag` refuses any
untagged commit whose carriers still name a published tag. Once `v1.1.0` existed, a commit
carrying `1.1.0` was indistinguishable from the released one. The guard was right and the work
was parked on a branch rather than forced past it. This section and the bump are that branch
riding in.

Not in this version: nothing else. `1.1.1` is a number reserved for the tree's own bookkeeping.
P3.2 keeps `1.2.0` per the plan.

Gate counts at this version: plain `624 passed / 96 ignored`, `--include-ignored`
`720 passed / 0 ignored` — the pins in `scripts/ralph/gate.sh`, each moved +1 for the notes-link
guard. Vitest unchanged at 9 files / 117 tests.

- The minimum supported version, from `rust-version` in `src-tauri/Cargo.toml`, is **rust 1.90**.
- Verified on **rust 1.91.0**, the version pinned in `rust-toolchain.toml`, `.github/workflows/ci.yml`
  and `release-windows.yml`.

---

## 1.1.0

**P3.1 — annotations breadth. Released.** Tagged `v1.1.0` after the hand-test passed: the user
ran the build-only dispatch artifact and reported the note box fixed. Provenance, including the
dispatch the human actually ran and the fact that the tag is one docs-only commit past it, is in
"Hand-test provenance" below.

This is the first release a user can feel as an annotation product. Before it, the palette was
five markup types and a note; the comment surface did not exist.

### What it ships

**Thirteen annotation types, in three families** (D-A1). Markup: highlight, underline,
strikeout, squiggly. Text: note, textbox, callout, typewriter. Drawing: ink, line, arrow, rect,
oval. All thirteen are **real PDF annotations** written by the lopdf path (P2-D3) — the same
bytes a third-party viewer reads — with the database still the source of truth and the file a
projection of it (D-A2). `polygon` and `cloud` are **named and not scheduled**: they need the
same lopdf geometry path as line and arrow, and committing to them here would have meant a
vertex-handle editor that nothing else in the palette requires.

Two details worth stating because they are the difference between "looks right in our window"
and "correct in someone else's":

- **Appearance streams are written where there is nothing to synthesise** (D-A8): ink, free
  text, callout and line/arrow carry an `/AP`. Markup does not — it keeps relying on
  `/QuadPoints`, which viewers already synthesise, and writing `/AP` for it would add a second
  description of the same geometry that can disagree with the first.
- **Line, arrow and oval are lopdf-only** (D-A3). PDFium cannot author them, so it is used to
  *measure and validate* geometry in every case and to write bytes in none.

**A comment pane with the report's four statuses** (D-A7, D-A11). One table over every
annotation in the document — replies nested under their parent rather than scattered through
the sort order — with sort by page, author, date, type or status; filter by kind, by status
(including "unmarked"), and by text; and status editing inline. It is a **stateless view**: it
holds sort and filter and never a cached copy of the rows, which is what stops the pane and the
page disagreeing. The four statuses are accepted, rejected, completed and cancelled, plus
"none/marked". They live in the blob and the `/State` key is written when one is set, with
`/StateModel /Review`, so a triage decision made here is visible in a viewer that has never
heard of this application. A status change is **one undo entry** (D-A6), like any other
annotation update: making it silent would let a user lose a triage decision with no way back.

**Reply chains, in the file format's own mechanism** (D-A5). A reply is an annotation with a
`parent`, not a row in a second table, and on write it carries **`/IRT`** — the standard
"in reply to" reference — pointing at the parent's *object*. Replies are drawn in the pane, not
as icons on the page. Making replies annotations is why they inherit search indexing, undo and
deletion cascade rather than each needing its own copy of that machinery.

**XFDF import and export** (D-A9, D-A10). Export covers the annotation list, page, geometry,
colour, contents, author, dates and status. Import **never overwrites**: an incoming annotation
whose `/NM` matches an existing row is skipped **and counted**, and the count is reported.
Three skip classes are counted apart — already-present, unsupported, malformed — because one
number would hide which of them happened. Import also **decides first and writes second**: the
whole file is evaluated, then one transaction inserts all of it, so a file that fails on row
forty cannot leave thirty-nine rows behind with a report describing a document the user does not
have. Export writes through the **real save dialog** and the path the user chose; a cancelled
save writes nothing and claims nothing.

**Search now resolves an annotation, not just its page** (D-A12). A query matching a note,
textbox, callout, typewriter or reply body returns a hit carrying the annotation's page *and*
its id; clicking it selects the annotation and jumps to it. This was the row that looked like a
formality — the DB layer was already kind-agnostic and every kind already delivered text — and
was not: the snippet was reading the wrong column, so **every annotation hit was displaying its
page number as its snippet**, and the pane was dropping the id, so a hit inside a note jumped to
the right page and selected nothing. The page being right is what made both invisible.

**The migration machinery, from 1.0.1, still runs on upgrade.** 1.1.0 inherits the 1.0.1 rename
(`com.documentreader.app` → `com.docupro.app`): `editor/migrate.rs` copies the database into the
new directory at startup, before the database is opened, as a copy and never a move. A 1.0.x
install upgrading to this build keeps its library, and the About/notices surface says where it
came from. That is a one-time notice, not a 1.1.0 feature — it is repeated here because the
first upgrade *across* 1.0.1 is the one where a user finds out whether it worked.

**Blob version 2, forward-safe in both directions** (D-A13). A v1 blob is read by this build;
a v2 blob is **skipped** by an older reader rather than misread. That is the property that lets
a 1.0.x install and a 1.1.0 install share a database during the transition without corrupting
each other's rows.

### Two defects found after these notes were first written, and fixed before the tag

Both were reported by the user hand-testing a build of this version. Neither is in the feature
list above, and both would have shipped: the notes were written, the installer was built, and
only then did a human open the product and find them. They are recorded here rather than being
folded into "what it ships", because the sequence is the point — the notes claimed a version
that a person had not yet used.

**A-11 — the free-text note box hid its own text** (`d05b7db`, `e49dc8b`). Typed text in a note
did not appear where it was typed, and at small zoom a box could look like it fitted text the
saved file would overflow. Four independent causes, each measured against real Chromium and a
PDFium raster of the saved file rather than reasoned about:

1. The preview drew at a fixed `12px` while the writer draws `12pt × zoom`, so preview and file
   agreed only at 100%. The mismatch was measured across zoom 0.5–3 as 6/12/24/36px in the file
   against a constant 12px on screen. Preview metrics now come from the writer's own constants.
2. Typed newlines collapsed: the wrapper split on whitespace, so three typed lines were written
   as two re-flowed ones. `/Contents` kept the newlines and the page did not.
3. A box shorter than one line drew **nothing** — a legal PDF with an empty appearance stream,
   which no stream-level assertion can catch.
4. Free text had no `/Rect`-versus-`/BBox` guard, though ink already had one.

The guards are the part worth knowing about: three of them had passed throughout, because
reading the appearance stream cannot tell you a box renders its text off the page. The one that
catches it rasterises the saved file through PDFium and counts ink
(`tests/free_text_appearance.rs`), and borderless typewriter mode is used for ink-only claims
because a bordered box's own frame satisfies "something was drawn" from the wrong cause. Rendered
before/after: `docs/evidence/free-text-before-after.png`.

**A-11b — the note-prompt textarea sat flush against its top border** (`be00673`). Found on a
build that already contained A-11: typed text overlapped the top border and the first line was
half-clipped. The saved file was correct — A-11's pixel tests proved that — so this was editor
chrome, a different surface from the free-text mark, sharing no rule with it.

The cause, measured on the live element: `.page-stage` sets `line-height: 0` so it can shrink-wrap
the page raster, and the textareas said `font: inherit`. That is a *shorthand*, so it re-applied
the inherited zero along with the family and size — computed `lineHeight` was `"0px"` against a
14px font. Every line box was zero pixels tall, lines drew at the same y overprinting each other,
and the first hung above the content box where the border clipped it. A named `line-height` is
what overrides a shorthand; `padding` supplied the inset the control had never had. Guarded by
four tests in `tests/app_css_chrome.rs`, each mutation-verified. Rendered before/after:
`docs/evidence/note-prompt-before-after.png`.

Both fixes are in the installer this release publishes. Version stays `1.1.0`: these are defects
in a version no user had received, fixed inside its own hand-test cycle, not a new feature set.

### Gates

Facts about the tree this section describes. Numbers were measured at `72c7ed2`, re-measured
after the version bump at `5b6b026`, and re-measured again after the A-11 and A-11b fixes at
`be00673` — a bump or a test that moved a suite would be a different tree than the one
described. The numbers below were measured locally and in CI run `42337063396` (all three jobs
green) on the tag's parent, which differs from the tag only in this file; the hand-tested bytes
come from `be00673`,
which carries two fewer tests (621/96 and 717) because the two release-body guards were written
after that build.

| Shape | Result |
|---|---|
| `cargo test` (Linux, PDFium present) | **623 passed, 96 ignored** |
| `cargo test -- --include-ignored` (Linux, PDFium present) | **719 passed, 0 ignored** |
| Windows CI, `-- --include-ignored` | **718 passed, 0 ignored** |
| Frontend | vitest **117**, `tsc` and `vite build` clean |

The Windows figure is one lower **by construction, not by a skip**: one test is gated
`#[cfg(unix)]` because it drives poppler's CLI tools, which are a Unix install here, and Windows
runs the PDFium equivalent instead. Both shapes are pinned in `scripts/ralph/gate.sh`, including
the unchanged ignored count — a suite that started skipping would move that pin and fail.

These counts moved three times after the notes were first written: A-11 added six non-PDFium
tests and three PDFium pixel tests (`611/93 → 617/96`, include-ignored `704 → 713`), A-11b added
four stylesheet guards (`→ 621/96`, `→ 717`), and preparing the tag added two release-body
guards (`→ 623/96`, `→ 719`). The frontend count moved `113 → 117` when A-11 added
`FreeTextPreview.test.tsx`.

The Windows figure is one lower **by construction, not by a skip**: one test is gated
`#[cfg(unix)]` because it drives poppler's CLI tools, which are a Unix install here, and Windows
runs the PDFium equivalent instead. Both shapes are pinned in `scripts/ralph/gate.sh`, including
the unchanged ignored count — a suite that started skipping would move that pin and fail.

### Carried, not fixed

Recorded because a release note that lists only wins is a sales document, and each of these has
bitten this programme already.

- **`STATUS_ACCESS_VIOLATION` in the Windows PDFium suite.** Intermittent, and **undiagnosed**.
  Same-SHA re-runs pass; a documentation-only commit once tripped it. It is a watch item, not a
  known defect with a workaround, and nothing in this branch is known to cause it. The Windows
  job is therefore occasionally red for a reason that will not reproduce — do not read a single
  Windows failure as evidence about this release without a re-run.
- **One gate run reported red with no failing step in its log, and it remains unexplained.**
  Six subsequent full gate runs and five direct suite runs were green. My first read of it was
  wrong in a way worth keeping: `... | tail -3; echo $?` reports *tail's* exit status, so the
  `0` said nothing about the gate. Recorded as unexplained rather than called a flake.
- **The release body was hardcoded, so v1.0.1 shipped a false headline.** Its Releases page
  says *"Document Reader 1.0.0 — line-level reflow; text editing is complete"* over a tag three
  phases past that. The asset, the tag and `RELEASE-NOTES.md` were all correct; only the one
  sentence a visitor reads first was not, because nothing read it. Fixed here and guarded by
  `the_release_body_names_the_version_being_published` and
  `the_release_body_does_not_advertise_a_previous_phases_subject`. **v1.0.1 itself is not
  republished** — its tag and asset are what they were, and rewriting a published release's
  body would edit the record of what shipped rather than record it.
- **The rebuild delta.** An installer rebuilt from the identical commit is not byte-identical:
  1.0.1's published asset differs from its hand-tested artifact by 221 bytes, 1.0.0's by 3,748.
  The provenance claim is about the **source commit**, which is exact; it cannot make the binary
  reproducible. Expect the same shape between this release's dispatch artifact and any later
  tag-built one, and compare commits rather than checksums.

### Not in this release

It is annotation breadth, not parity. Digital signatures, forms data (FDF proper), redaction,
and OCR are P3.4–P3.6 and untouched here. `polygon` and `cloud` are named in D-A1 and not
scheduled. Nothing in this release changes the fact that the application is Windows-only.

- The minimum supported version, from `rust-version` in `src-tauri/Cargo.toml`, is **rust 1.90**.
- Verified on **rust 1.91.0**, the version pinned in `rust-toolchain.toml`, `.github/workflows/ci.yml`
  and `release-windows.yml`.

### Hand-test provenance

**Status: hand-tested and accepted. The tag follows the confirmation, not the build.**

Built by a **build-only** `workflow_dispatch` run on `p2-windows-test`; a dispatch keeps its
artifact and publishes no release, which is why the tag could wait for the hand-test.

| Field | Value |
|---|---|
| Dispatch run | `42331384386` at `be00673`, build-only (`workflow_dispatch`), 2026-11-07 |
| Artifact | `document-reader-windows-installer`, id `13557413255`, 10,432,931 bytes |
| File | `DocuPro_1.1.0_x64-setup.exe`, 10,448,919 bytes |
| SHA-256 | `5bbd6c00e9f08a6e6de29465b7b997a73badc9b2e29174ed8e04e65f92db4f05` |
| CI on that commit | `42331300847`, all three jobs, Windows green on the first attempt |
| Hand-test verdict | *"Note works fine — the reported note-box text defect is fixed on the new build."* |
| Tagged commit | the commit carrying this section, three commits past `be00673`; see below |

Three independent readings agree on the version before anyone runs it: the **filename**, the PE
**`FileVersion`** resource and the PE **`ProductVersion`** resource all say `1.1.0`, and
`ProductName` says `DocuPro`. That check exists because the carriers in the tree and the string
the installer embeds are produced in different places; 1.0.0 records the same three readings.

The dispatch reached step 10, *Assert the PDFium tests actually ran*, successfully — the same
gate that caught the Windows crash at 0.9.1 — so the Windows suite ran at this version rather
than skipping.

**The tag sits three commits past the hand-tested build, and those commits are not all docs.**
This is a deliberate departure from the 0.9.0/1.0.1 order, and it needs stating precisely
because the honest answer is weaker than the one I first wrote here.

Those releases cut the tag at exactly the dispatch's commit. Here the hand-test verdict, the
corrected counts and this section were written *after* the build, and tagging `be00673` would
publish notes that still said "not yet released" and carried `611/93` from a tree two
defect-fixes old. Amending first was the lesser evil, but it means the tag is not the
hand-tested commit, and the delta is:

| Path | Why it moved | Can it change the installer? |
|---|---|---|
| `docs/RELEASE-NOTES.md`, `scripts/ralph/LOOP_LOG.md` | this section | No — prose |
| `scripts/ralph/gate.sh`, `.github/workflows/ci.yml`, `src-tauri/tests/ci_workflow.rs` | pins `621/717 → 623/719` for the two new guards | No — the floor only rises |
| `src-tauri/tests/release_workflow.rs` | the two new guards, plus `publish_body` | No — a test file |
| `.github/workflows/release-windows.yml` | **the publish body's headline** | No installer change, but **it does change what the release page says** |

That last row is the one my first draft of this paragraph got wrong by calling the whole delta
"docs-only". It is not: the workflow file is what writes the sentence on the Releases page, and
correcting it is the entire point of the tag-side work. What the delta cannot change is the
`.exe` a human ran: no file under `src-tauri/src/` or `src/` is touched — only a test file, the
two workflows, the gate script and prose — which is why the hand-test verdict still applies to
the shipped installer and not merely to some earlier build.

Naming the tagged SHA in this file would be self-defeating — writing the name changes the commit
it names — so it is given as a measured distance instead: `git rev-list --count be00673..HEAD`
returned 3 when this was written, and `git describe --tags --exact-match` is the authority.

The stronger claim that would be nice to make — "the tag is exactly the build a human ran" — is
false, and the alternative that would make it true is worse: a tag on `be00673` publishing notes
that misdescribe the release. If a future release needs that identity to be exact, the order has
to change instead: write the notes, build, hand-test, *then* tag the tested commit with no
further edit. That is what 0.9.0 and 1.0.1 did and what this release should have done.

A **second build-only dispatch** is run from the tagged commit so the equivalence is checkable
rather than asserted — there is then a dispatch record of the tag's own commit, not only of the
commit the hand-test ran. It publishes nothing, per the tag-gated attach step; its run id is
recorded in `scripts/ralph/LOOP_LOG.md` rather than here, because this section is committed
before that run exists and a number written now could only be guessed.

**Do not compare this release's asset against the hand-tested zip byte-for-byte.** An installer
rebuilt from the identical commit is not byte-identical — 1.0.1 differs from its own hand-tested
artifact by 221 bytes and 1.0.0 by 3,748. The claim this table makes is about the **source
commit**, which is exact, and it cannot make the binary reproducible.

---

## 1.0.0

**Reserved for P2.8. Not shipped.** There is no `v1.0.0` tag, no published release, and no
installer a human has run. This section is written first because the bump is what puts these
bytes in an installer, and the order is the point: notes, then bump, then a build-only
dispatch, then a human confirmation, then a tag (Q9; the sequence recorded in §0.9.0).

### What this version ships

Line-level reflow: **P2.8**, the last phase of the agreed text-editing programme.

- **A replacement wider than its run's own advance moves the rest of the line.** Nothing else
  on the page moves. The write replaces one `TJ` operation with three — `TJ`, `Td`, `TJ` — so
  the operator count changes, which is why the undo record is a vector replacement rather
  than a byte swap (see *One undo* below).
- **Positioning is line origin + measured prefix, never pen + Δ.** `Td` sets the line matrix,
  discarding the pen's accumulated advance, so a pen-delta formulation would silently drop the
  width of every run before the insertion point — correct on a one-character prefix, wrong on
  a long one. Measured on the kerned fixture: a pen-delta `Td` moved the tail 1.984 pt when
  40 pt was asked for; the line-origin form moved it 40.000 pt.
- **The measured prefix includes the `TJ` kern**, and both the prefix and the kern term are
  scaled by `Tz`, so a horizontally-scaled run is measured as it is drawn.
- **A replacement the content box has no room for is refused**, reporting both widths. The
  line's available width is measured to the content box — `/CropBox`, falling back to
  `/MediaBox` — not to the page's nominal width.
- **A narrower replacement changes no operator.** The gap widens and trailing text keeps its
  position. Acrobat behaves the same way. Closing a gap would mean moving runs *backward*,
  which is a layout change the user did not ask for, so the asymmetry is deliberate.
- **Reflow will not run into the middle of a word.** A selection that does not end at a word
  boundary is refused rather than reflowed, because the fragment after it would be the rest of
  the same word and moving it would duplicate or orphan glyphs. That case is what merging is
  for.

### One undo, whatever the operator count

A reflow's inverse is a **single** undo entry that puts the pre-edit operation vector back in
one splice. It is not one entry per operator: a per-operator undo would leave the stream
half-restored between steps.

The record is a persisted one — the same `ContentOperation` the editor stores and reads back —
with the two vectors encoded by the same encoder that writes the page, so the record and the
stream are the same bytes by construction. Because `lopdf`'s `Operation` carries no `serde`
impl, the operands travel as their encoded token list. A byte-level edit remains the
degenerate one-element case of the same record, so nothing about ordinary edits changed.

### What is still refused

Every refusal names itself and its remedy. A run refused before reflow is still refused after
it: reflow moves runs, it does not re-admit them.

| Rule | Refused when |
|---|---|
| `R1-no-move` | the replacement is not wider than what it replaces — nothing needs to move |
| `R4-wrap` | the replacement does not fit its line; reflow does not wrap onto the next line |
| `R5-straddles-levels` | the line mixes page text with text inside a form, so its runs cannot move as one line |
| `R6-non-uniform-transform` | the drawing matrix is non-uniform, so "the rest of the line" is not horizontal |
| `R8b-scope-left-of-line` | another tagged unit has a run on this baseline, left of this line's own start |
| `R10b-unattributed-kern` | the text before this run is positioned by an operator outside its `TJ` array |
| `not-one-array` | the run is not a fragment of a multi-fragment `TJ` array with something after it |

**Wrapping and paragraph reflow are out of scope** and stay out: a changed line count moves
every subsequent baseline on the page, which is paragraph-level reflow under another name.

### What 1.0.0 does not include

- **P2.7.7 — Type0/CID subset embedding.** Text in a Type0/CID face still refuses rather than
  embedding a new subset. P2.7.6 covered simple fonts; this is the remaining font gap.
- **Paragraph-level reflow and text wrapping.**
- **The full-parity inventory (B-1).** Produced after P2.8, not inside it.

1.0.0 completes **text editing** against the parity table. It is not Acrobat parity as a whole,
and the P3 programme is where the remaining domains are addressed.

### Toolchain: what the build is verified against

The minimum supported version, from `rust-version` in the manifest, is **rust 1.90**.

Verified on **rust 1.91.0**, the channel pinned in `rust-toolchain.toml`, in
`.github/workflows/ci.yml` and in `release-windows.yml`. All three must agree, or a local
`cargo fmt --check` stops meaning anything about CI.

### Measured on this tree

Counts are from the gate at the commit the bump lands on; they are restated here so a later
reader can tell a real change from a pin that moved with the code.

| Shape | Result |
|---|---|
| `cargo test` (Linux, PDFium present) | **524 passed, 93 ignored** |
| `cargo test -- --include-ignored` (Linux, PDFium present) | **617 passed, 0 ignored** |
| Windows CI, `-- --include-ignored` | **616 passed, 0 ignored** |
| Frontend | vitest **69**, `tsc` and `vite build` clean |

The Windows figure is one lower **by construction, not by a skip**: one test is gated
`#[cfg(unix)]` because it uses poppler's CLI tools, which are a Unix install here, and Windows
runs the PDFium equivalent instead. A platform gate removes the test from the binary; it is
not a runtime skip that could hide a green pass.

### Pre-release flag

`release-windows.yml` sets `prerelease: true`, which made every tag up to 0.9.0 a pre-release.
That flag is flipped here, together with `tests/release_workflow.rs`, which pins it: a missing
`prerelease` key reads as `false`, so the guard requires the key to be present and explicit at
the publish step's own depth. A 1.0.0 tag must publish as a full release, and the flag and its
guard have to move in the same commit or the tree contradicts itself.

### Hand-test provenance

**Status: awaiting a human run. This section names the exact bytes to run; it does not claim
anyone has run them.**

The installer comes from a **build-only** `workflow_dispatch` run, because the attach step is
tag-gated and a tag is the thing this gate exists to withhold. Run `41461007177` on
`p2-windows-test` at `1e6bfd8`, artifact `13149701933`:

| Field | Value |
|---|---|
| Artifact | `document-reader-windows-installer` |
| Artifact size | 10,359,389 bytes |
| File | `Document Reader_1.0.0_x64-setup.exe` |
| File size | 10,375,381 bytes |
| SHA-256 | `af18fca8274027dd7416c8d500e49a4a68554be72ea90cfedeae8ab5d9cc57b9` |
| Expires | 2027-01-31 |

Three independent readings agree on the version before anyone runs it: the **filename**, the
PE **`FileVersion`** resource, and the PE **`ProductVersion`** resource all say `1.0.0`. That
check exists because the carriers in the tree and the string the installer embeds are produced
by different steps, and a mismatch would produce a download that is not the build described
here.

**The artifact is not stale, and that is a measurement rather than an assumption.** It was
built at `1e6bfd8`; the tree has moved since. Every commit after it touches only
`docs/RELEASE-NOTES.md` and `docs/P2.7-TEXT-EDITING-PARITY-PLAN.md`, and no document is
compiled into the binary — the only `include_bytes!` in the crate is the font payload. So the
installer is the same program as a build of the current tree; it differs from it only in not
containing the notes that describe it. If a future commit changes code, this artifact stops
being the hand-test target and a fresh dispatch is required.

**What a human needs to confirm**, at minimum — the reflow path end to end, since that is the
whole of P2.8:

1. Open a PDF and edit text to something **wider**. The rest of the line moves; nothing else on
   the page does.
2. Undo **once**. The line returns exactly as it was, in one step rather than an operator at a
   time.
3. Redo. The reflowed state returns.
4. Edit to something **narrower**. Nothing moves — the gap widens (this is deliberate; see the
   asymmetry note above).
5. Edit a selection that ends **mid-word**. It refuses, and the refusal is legible.
6. Save, reopen the saved file. The line is where the edit put it.

The counts and the flag above are facts about a tree. This list is what turns that tree into a
release, and nothing in CI can satisfy it: rule 1 asks for a human on the installer.

### Confirmed, tagged, and published

- **Hand-confirmed 2026-11-02.** All six steps above were run on the artifact from dispatch
  `41461007177` and passed, including the A10 move case observed live: a wider replacement
  moved the tail, and where the box had no room it refused honestly and quoted both widths.
- **Tagged `v1.0.0` at `1e6bfd8`**, the commit that dispatch was built from — not at the later
  `e64c805`, which is documentation only. The staleness delta is recorded in the tag message
  rather than smoothed over, because "tag the confirmed tree" and "tag HEAD" are different
  claims and the difference is the whole point of the provenance rule.
- **Published as a full release.** The publish step's `prerelease` flag is `false` and
  `a_tag_publishes_a_full_release_since_1_0_0` asserts it, so the flag and its guard moved
  together with the phase rather than one asserting what the other denies.

The earlier 0.6.0–0.9.0 tags were pre-releases because each was an intermediate step and a
"latest release" badge would have claimed more than the build delivered. This one is not.

**Both installers, so a size difference is not later read as a different tree.** The published
asset was built by the tag-triggered run, not by the dispatch whose build was hand-tested. Two
NSIS builds of one commit do not produce identical bytes.

| Fact | Value |
|---|---|
| Tag | `v1.0.0` → `1e6bfd85bd38a21dec1873655effbbf558ee04a9` |
| Dispatch run (hand-tested) | `41461007177`, artifact `13149701933`, 10,375,381 bytes |
| Tag run (published) | `41508308763`, triggered by the tag push at the same commit |
| Release asset | `Document.Reader_1.0.0_x64-setup.exe`, 10,371,633 bytes, asset `702965834` |

The published asset differs from the hand-tested artifact by **3,748 bytes** and by no commit:
both runs are at `1e6bfd8`. 0.9.0 recorded the same phenomenon at 19,260 bytes on one tree, so the
cause is the NSIS build environment rather than the source — the embedded build timestamp alone
moves it. The delta is recorded, not explained away: what a human ran is the dispatch artifact,
and the release carries a rebuild of the identical tree.

The tag run reached step 10, *Assert the PDFium tests actually ran*, successfully.

---

## 1.0.1

**Released 2026-11-03. This section describes the R5 rename to DocuPro.** Tag `v1.0.1` points at
`330a4ad`, the commit the hand-tested installer was built from (dispatch `41651299040`, artifact
`13237103980`); the installer is `DocuPro_1.0.1_x64-setup.exe`, 10,359,989 bytes, sha256
`b7cbe7eb…decab03d`. **Hand-confirmed by the user on 2026-11-03: name checks, Add/Remove double
entry, migration notice, library survival — all pass.** The eight P3.1 commits that landed on top
of `330a4ad` before the tag was cut are the recorded staleness delta; none of them is in this
artifact, and the tag message says so rather than eliding it.

**The published asset is a rebuild, not the hand-tested bytes.** The tag-triggered run
`41685774608` rebuilt the installer from `330a4ad` rather than re-attaching the dispatched
artifact, so the download is 10,360,210 bytes — 221 bytes larger — with sha256
`d940a12f…79da73`. The hand-tested file was `b7cbe7eb…decab03d` at 10,359,989 bytes. Same source
commit, same `productName`, same `1.0.1` version resource; the difference is NSIS/makensis
non-determinism, not different code, and `v1.0.0` has the identical delta (published `de78e8f3`,
recorded `af18fca8`). The provenance rule is about the **source commit**, which is exact and
verified; it does not and cannot make the binary reproducible. Recorded because a sha256 in the
tag message that does not match the download looks like tampering until someone explains it.

**What 1.0.1 contains.** R5 (`docs/DECISIONS.md` §9 item 5, scheduled as 1.0.1 in
`docs/P3-PLAN.md`): the product name and bundle identifier change together in one housekeeping
phase. The name is **DocuPro** — one word, no space, nothing appended, as the user re-ruled on
2026-11-03. The identifier becomes **`com.docupro.app`**.

**The upgrade moves the library, and this version copies it across.** `app_data_dir()` resolves
to `data_dir()/{bundle_identifier}`, so changing the identifier moves `library.db` from
`com.documentreader.app` to `com.docupro.app`. `editor/migrate.rs` copies the old database into
the new directory at startup, before the database is opened (`migrate_legacy_data_dir`). It is a
copy, never a move: the old file stays where it is, so the operation is idempotent, safe across a
crash, and reversible by hand. A destination that already holds a database is left alone, so a
second launch cannot overwrite a library the user has since edited.

**The migration is visible, once.** The About/notices surface reports where the library came
from (`MigrationNotice`, `get_migration_notice`). A migration nobody can see is indistinguishable
from one that failed.

**What 1.0.1 does not do.** It does not rename the repository, the git remote, the crate
(`document-reader`) or the npm package. Those are independent of the product name (D-R7) and a
separate ruling would be needed.

**The Add/Remove consequence is accepted, and hand-observed rather than assumed.** The
identifier is the Windows upgrade identity, so an existing hand-test install is a *different*
application to the installer: both entries appear in Add/Remove Programs until the old one is
removed. That is on record as accepted while the install base is hand-test machines only —
deliberate now, costly later.

**No P3 feature lands under 1.0.1.** Annotations breadth (P3.1) targets 1.1.0.

- The minimum supported version, from `rust-version` in `src-tauri/Cargo.toml`, is **rust 1.90**.
- Verified on **rust 1.91.0**, the version pinned in `rust-toolchain.toml`, `.github/workflows/ci.yml`
  and `release-windows.yml`.

That is the whole of it: this number shipped the rename and the migration, and nothing else.

---

## 1.0.2

**Never shipped, never dispatched, and now retired. It held nothing and no build was made under
it. The tree went from 1.0.1 to 1.1.0 directly.**

This section exists for the mechanical reason `0.9.1` and `1.0.1` did, and the guard proves it:
`v1.0.1` points at `330a4ad` while `HEAD` is untagged, and
`the_tree_version_is_ahead_of_every_published_tag` requires the carriers to name something
higher than the highest published tag. Left at `1.0.1`, that guard is unsatisfiable by
construction for every commit after the tag.

**What the reservation said, and what happened to it.** This number was held — as a *hold*, not
a claim — for "the first user-facing P3.1 release", on the reasoning that a bare patch bump is
the obvious thing for any small intervening change to take and would spend the number the first
installable P3.1 artefact should carry. The P3.1 plan schedules the phase at **1.1.0**
(`docs/P3-PLAN.md` §1), and when the phase reached release prep the plan was followed. So the
hold was never drawn on: 1.0.2 is skipped.

That is the reservation rule working as written rather than an outcome to tidy away. AGENTS.md
calls a version assigned to an unshipped phase *a reservation, not a fact* — if a later phase
publishes first, the earlier one needs a new number. Here the phase it was held for shipped
under its scheduled number instead, which is the same rule read from the other end: the hold
lapsed because the thing it was held for took 1.1.0. A reserved number that was never used is a
smaller problem than a shipped artefact carrying a number that meant "whatever landed that
week" — and it costs nothing but this paragraph.

**No build, no tag, no artifact, no installer.** Nothing was ever dispatched at 1.0.2, so there
are no bytes to reconcile and no provenance to record. Anyone reading a 1.0.2 file name in a log
is looking at a tree state, not a release.

- The minimum supported version, from `rust-version` in `src-tauri/Cargo.toml`, is **rust 1.90**.
- Verified on **rust 1.91.0**, the version pinned in `rust-toolchain.toml`, `.github/workflows/ci.yml`
  and `release-windows.yml`.

---

## 0.9.1

**Development version superseded by 1.0.0. No build was hand-run for it and none is published.**

This section exists because the tree version must stay ahead of every published tag. `v0.9.0`
points at `6caaedd`, and `the_tree_version_is_ahead_of_every_published_tag` requires the
carriers to name something higher; leaving them at `0.9.0` made that guard unsatisfiable by
construction for every commit after the tag.

- The minimum supported version, from `rust-version` in `src-tauri/Cargo.toml`, is **rust 1.90**.
- Verified on **rust 1.91.0**, the version pinned in `rust-toolchain.toml`, `.github/workflows/ci.yml`
  and `release-windows.yml`; `cargo fmt --version` on the verifying box reported
  `rustfmt 1.8.0-stable (f8297e351a 2025-10-28)`.

There is no changelog beyond those two facts, because nothing has shipped under this number.
The next section below is the last release.

### The Windows suite crash: two reproductions, neither from this branch

`94d2d34` is a **documentation-only** commit — it edits `docs/RELEASE-NOTES.md` and
`docs/P2.7.6-embed-DESIGN.md` and no source file — and CI run `41278018858` failed on it at
Windows step 10 (*Assert the PDFium tests actually ran*) with
`process didn't exit successfully ... (exit code: 0xc0000005, STATUS_ACCESS_VIOLATION)`.

`324c131` passed the same job twenty minutes earlier. There are now two timestamped
reproductions:

| Run | Commit | Outcome |
|---|---|---|
| `40908435884` attempt 1 | `3942c8c` | aborted `STATUS_ACCESS_VIOLATION` after 354 of 393 tests; a same-SHA re-run passed |
| `41278018858` | `94d2d34` | `STATUS_ACCESS_VIOLATION` on a documentation-only change |

**This is not caused by any code in this branch.** A docs-only commit cannot introduce a
memory fault, and the first reproduction already passed on a re-run of the identical SHA.
It is the known intermittent teardown fault, still undiagnosed. No fix is attempted here.

## 0.9.0

Closing **P2.7.6** — font embedding (MECH-B), plus the A7 skew fix found while freezing it.

**This section describes `6caaedd`, and that is the commit `v0.9.0` points at.** Earlier
revisions of this block called the section a draft on two grounds; both are now recorded
against the commit they were actually about.

- The red CI run named here originally (`40688437973` @ `dd8efce`) is a property of `dd8efce`,
  not of the tagged commit. At `6caaedd` all four checks are green: *Rust (fmt, clippy, test)*,
  *Frontend (typecheck, test, build)*, *Windows compile check + render smoke*, and *Build
  Windows installer* (run `41154631220`).
- Condition 2 said the installer "from that tagged run" must be hand-confirmed. That is
  unsatisfiable by construction, not merely stale: a tag run *publishes*, so the condition
  demanded confirmation of a build that does not exist until the release is already public,
  and the publish cannot be taken back if the confirmation then fails. The criterion is
  corrected here in both documents, and this is the order 1.0.0 must follow:

  1. **Build only.** `workflow_dispatch` on the release commit publishes nothing; it uploads
     the installer as a workflow artifact.
  2. **A human hand-confirms that artifact.**
  3. **Only then tag.** The tag run republishes the same tree; its asset may differ from the
     hand-tested one by the embedded NSIS build timestamp and by nothing else.

  This is what 0.9.0 did: dispatch `41154631220` (artifact `13024068656`, 10,321,346 bytes) was
  built from `6caaedd` and hand-confirmed, and `v0.9.0` was created on `6caaedd` afterwards.

**What that means in plain terms:** the installer you can download from this release is built
from exactly the source the tag points at. It is *not* the `dd8efce` installer described under
*Hand-test provenance*, which is 12 commits older and lacks the Type0/CID writer, the recursive
Form XObject walk, and the inline-`/Resources` fix.

### What this version contains

P2.7.6 is one phase: **MECH-B, embedding a bundled font for a replacement the run's own font
cannot set.** Measured on the tree at `6caaedd` (the tagged commit), which is 12 commits past
`dd8efce` and 5 past the MECH-B implementation `559e4c7`:

- A replacement containing characters outside WinAnsi (`—`, `→`, `’`, Greek) is no longer
  refused outright. It embeds a subset of a bundled face and writes `/ToUnicode` so copy and
  search return the real characters. Substitution happens only with the user's consent.
- A run whose own font covers the replacement **keeps its own font**
  (`a_subset_that_covers_the_replacement_keeps_the_original_font`).
- Three refusals stay, deliberately, and they are distinct
  (`refusal_split.rs`; `row2`, `row3`, and the subset-builder tests):
  `SUBSTITUTE_REFUSED` (needs a bundled face, substitution not allowed),
  `SUBSET_BUILD_FAILED` (the face had the glyph, the subset could not be written), and
  `GLYPHS_NOT_COVERABLE` (no shipped face has the glyph — the bundle is Latin only).
  **`GLYPHS_NOT_COVERABLE` is not tested for a specific out-of-bundle character.** `row3`
  covers an uncovered glyph; the claim that `漢` is a permanent gap rather than a retry was
  never encoded as a test. Stated here as a design intent, not a measurement.

Type0/CID fonts **are** embedded by this version. P2.7.7 landed in `dcffa91` and `da360fc`,
both ancestors of `6caaedd` (`git merge-base --is-ancestor`), and `6caaedd` routes a CID run to
the CID writer before MECH-A can claim it. See *What 0.9.0 does not include* below, where this
same question is answered; an earlier revision of this paragraph said the opposite and
contradicted that section in the same file.

### The A7 skew half, found after 0.8.1 shipped

This is a behaviour change: a page whose text is sheared (`cm` with a non-zero shear term) or
scaled anisotropically used to be offered in the picker as editable and then refused on save.
It now edits. Two defects, one commit (`6685208`):

1. The write path demanded a uniform scale. The conversion factor must be the length of the
   **advance axis**, because that is the direction a width runs along. Requiring the up axis
   to scale equally refused every sheared and every anisotropically scaled run.
2. A sheared run's quota came from PDFium's **axis-aligned** character boxes, which carry
   `|shear| × glyph height` in their width, so the quota **grew with the shear angle**. Sheared
   runs now use the font's own metric.

Rotation was not affected. `mirrored-text` still refuses. No previously-shipped fixture
changes verdict, because the fixture set had rotation in both `Tm` and `cm` form but no shear
— which is why 0.8.1 could ship this. The new guards build their own shear fixtures.

### The bundled payload

Twelve Liberation faces, from Debian `fonts-liberation 2.1.5-3`, with a per-face SHA-256 record
and a notice reachable from *About and notices* with no document open.

**Measured inside the 0.9.0 installer**, not inferred from the tree: the NSIS payload contains
`fonts/` holding 12 `.ttf` files totalling **4,360,440 bytes**, plus `FONT-RECORD.md` (7,356)
and `LICENSE-Liberation.txt` (4,516). The same 12 faces are also compiled into
`document-reader.exe` via `include_bytes!` (`src-tauri/src/editor/embed.rs:51`); that exe grew
from 20,630,528 to 25,036,800 bytes between the 0.8.1 release asset and this installer, and
0.8.1 contains no `LiberationSans` or `glyf` bytes at all while this one contains both
(`grep -c` over the extracted payload).

Faces were chosen by the distinct-class rule: a face ships only if it owns a style class no
other shipped face owns, which is why the four Narrow faces are not included.

Written font names do **not** use the Liberation name: a subset deletes glyphs, which makes it
a Modified Version under OFL 1.1, and condition 3 forbids a Modified Version from presenting
the Reserved Font Name as its primary name. The name is `/<PREFIX>+<Family>-<Style>`. The
mapping is in `src-tauri/resources/fonts/FONT-RECORD.md`, and a test fails if any written
token contains the reserved name.

### Measured on this tree

- **Linux, PDFium absent, at `dd8efce`:** `cargo test`, measured locally on 2026-10-29 →
  **484 passed / 0 failed / 76 ignored** across 21 targets. The CI job's own floor for this
  commit is `-lt 482` passed and `-ne 76` ignored (`.github/workflows/ci.yml` at `dd8efce`),
  so the local run clears it. **This number was not printed by CI:** the Linux job died before
  its summary step, which is why the run is red for an unrelated reason.
- **Windows, PDFium present, from the release run that built the hand-tested installer**
  (`40719287682`, job *Build Windows installer*, step 10 *Assert the PDFium tests actually
  ran*), verbatim:
  `PDFium tests ran: 559 passed, 0 ignored.`
- **Installer:** `Document Reader_0.9.0_x64-setup.exe`, **10,330,242 bytes**, artifact
  `12830611552` from run `40719287682` @ `dd8efce`. The artifact ZIP itself is 10,314,248
  bytes; the number above is the file inside it.

**The 0.5.0 comparison cannot be made.** No `v0.5.0` tag, no `v0.5.0` release, and no recorded
0.5.0 installer size exists in this repository or on the releases page — the tags are
`v0.1.0`, `v0.1.1`, `version-0.4.4`, `v0.6.0`, `v0.8.0`, `v0.8.1`. So "growth over 0.5.0" is
**not measurable** and is not claimed. What *is* measured is growth over **0.8.1**
(7,823,255 bytes, release asset): **+2,506,987 bytes**, of which the exe accounts for
+4,406,272 bytes, the `fonts/` directory adds 4,372,312 bytes as files, and `pdfium.dll` is
unchanged at 7,380,992 bytes. A large part of the exe growth is the same font data compiled
in, so those two numbers overlap and must not be added.

### Toolchain: what the build was verified against

The declared minimum is **rust 1.90** (`rust-version` in `src-tauri/Cargo.toml`), and the
release build was **verified** on **rust 1.91**, the pinned toolchain in `rust-toolchain.toml`
and in both workflows.

1.90 is not a preference. It is the highest floor the locked dependency graph declares, so it
is the lowest version that can build this tree at all. The previous declaration said 1.77,
which had been wrong for a while: `cargo metadata --locked` on 1.77 fails before compiling
anything (`digest 0.11.3` uses the `edition2024` cargo feature), and 123 locked packages
require a newer compiler. Nothing caught it because every gate runs on 1.91, where an
understated floor is invisible. `tests/release_version.rs` now enforces both halves.

**The guard for that floor failed in CI at `dd8efce`** — a property of that commit, not of
`6caaedd`. The fix is `10591db`, which is an ancestor of the tagged commit, so the guard is
green here.

### Hand-test provenance

`v0.9.0` points at **`6caaedd`**. The installer the tag publishes was built by the *tag* run,
`41273111581`, from that commit; the dispatch run `41154631220` from the same commit
(artifact `13024068656`) is the one hand-confirmed before tagging.

| Fact | Value |
|---|---|
| Tag | `v0.9.0` → `6caaedd5e70080d1da65f52efc4d41103c7650f9` |
| Dispatch run (hand-tested) | `41154631220`, artifact `13024068656`, 10,321,346 bytes |
| Tag run (published) | `41273111581` |
| Release asset | `Document.Reader_0.9.0_x64-setup.exe`, 10,340,606 bytes, asset `697368174` |

The published asset differs from the hand-tested artifact only by the embedded NSIS build
timestamp (10,340,606 vs 10,321,346 bytes, same tree at `6caaedd`) -- the table exists so that a
size difference is not later read as a different source.

The `--include-ignored` suite ran with PDFium on this commit in both runs, and the tag run
reached step 10 *Assert the PDFium tests actually ran* successfully.

Two earlier installers exist and neither is what this release publishes:

| Commit | Run | Why it is not this release |
|---|---|---|
| `dd8efce` | `40719287682` | 12 commits behind `6caaedd`. Lacks the recursive Form XObject walk (`44c9457`), its measurement guards (`3ea86f5`), and the inline-`/Resources` fix (`f9c75d5`). |
| `da360fc` | `41053446124` | 2 commits behind. Lacks the CID routing fix in `6caaedd`. |

An earlier revision of this section described `dd8efce` as the hand-tested commit and used it
to argue the tag should not be `6caaedd`. That argument rests on `dd8efce` being the installer a
human ran, and on this branch's record the 0.9.0 installer a human ran is the `6caaedd` one.
The `dd8efce` row is kept because it is the only installer whose *contents* have been measured
in detail (the `fonts/` payload and exe growth above were read out of that artifact).

### What 0.9.0 does not include

- **P2.7.7 — Type0/CID subset embedding.** **This is in 0.9.0**, and this line previously said
  it was not. It landed in `dcffa91` and `da360fc`, with `6caaedd` routing a CID run to the CID
  writer before MECH-A can claim it, and `v0.9.0` points at `6caaedd`. Corrected on 2026-11-01
  before tagging, from `git merge-base --is-ancestor 6caaedd v0.9.0`.
- **P2.8 — line-level reflow.** Not started. It is 1.0.0 and the last phase of the agreed
  programme.
- **The full-parity inventory (B-1).** Approved and deliberately deferred to *after* P2.8.

### Triage: claims in this section that were not backed

**Status: resolved 2026-10-29.** Each row below was either rewritten to what was measured,
deleted, or kept and marked unbacked in the text itself. The table stays so the next session
can see the reasoning rather than a clean page.

Provenance of the rows: a review on 2026-10-28 recorded nine unbacked lines. That list was
never written into the repository and is not recoverable, so the rows were re-derived on
2026-10-29 by checking every falsifiable claim against the tree and against CI.

Resolution classes used above: *reworded* (the claim now states only what was measured),
*deleted* (the claim was removed), *kept-unbacked* (retained but labelled as intent), and
*measured* (the blocker was settled by an artifact rather than by a gate).

| # | Line as originally written | Claim as written | Basis, and what it showed | Resolution |
|---|---|---|---|---|
| 1 | Draft block, condition 1 | "the PDFium row-1 check must pass in CI" | **CI run** `40908435884` @ `3942c8c`: aborted `STATUS_ACCESS_VIOLATION` after 354 of 393 tests; a re-run of the same SHA passed. Still undiagnosed. | **reworded** → the draft block now names the *actual* red gate at `dd8efce` (the MSRV guard) and the undiagnosed crash is not restated as a condition this section can satisfy. |
| 2 | Draft block, condition 2 | "the installer from that tagged run must be hand-confirmed" | **Git**: no 0.9.0 tag exists. The only installer is a dispatch artifact (`dd8efce`, run `40719287682`). | **reworded** → *Hand-test provenance* names that artifact and states the 16-commit gap. The old text implied the installer was behind by 11 commits; measured, it is 16. |
| 3 | Draft block | "the suite is green at 482 passed / 76 ignored on Linux" | **Measured locally** at `dd8efce`: 484 passed / 0 failed / 76 ignored. 482 was the old baseline; ci.yml's floor at that commit is also 482. | **reworded** → *Measured on this tree* quotes 484 / 76 and names the run and the date. |
| 4 | "What is in this release", list of four | "This section covers **four** things" | **Git**: the four named commits exist, but later commits are also unreleased. | **deleted** → the numbered list is gone; the section is organised by subject, not by commit count. |
| 5 | "MECH-B font embedding", opening | "Twelve Liberation faces now ship in the installer (4,360,440 bytes)" | **Measured in the installer**: `fonts/` holds 12 `.ttf` totalling 4,360,440 bytes. Also compiled into the exe via `include_bytes!`. | **measured** → the claim is now backed by artifact `12830611552` and says it was checked inside the payload *and* names the exe growth. |
| 6 | "MECH-B font embedding", error codes | The three refusals are distinct | **Tree**: distinct constants and paths; covered by `row2`, `row3`, `refusal_split.rs`, subset-builder tests. | **reworded** → names those tests inline. |
| 7 | "MECH-B font embedding" | "A run whose own font covers the replacement keeps its own font" | **Tree**: `a_subset_that_covers_the_replacement_keeps_the_original_font`. | **reworded** → names the test inline. |
| 8 | "MECH-B font embedding" | "`GLYPHS_NOT_COVERABLE` … `漢` is a permanent gap, not a retry" | **Tree**: no test asserts permanence for a specific out-of-bundle character. `row3` covers an uncovered glyph only. | **kept-unbacked** → the bullet now says it is a design intent, not a measurement. |
| 9 | 0.9.0 section throughout | The section describes what 0.9.0 *is* | **Git**: unreleased commits were undescribed — the Form XObject walk (`44c9457`, `3ea86f5`), the MSRV guards (`8c29534`, `10591db`), the inline-`/Resources` fix (`f9c75d5`). | **reworded** → *Hand-test provenance* lists them by SHA and says they are in no hand-tested installer. |

Row 5 is the one that moved class: it was `needs-installer` and is now measured, because the
artifact it needed existed and had only not been opened.

---

## 0.8.1

Closing **P2.7.4** — text drawn at an angle becomes editable in place. Rotated and skewed
runs used to be refused outright; they are now measured, so the width gate compares two
quantities that are actually comparable.

> **Pre-release.** P2.7.6 (font embedding) is still ahead, so text editing is not complete
> and this is not a stability guarantee.
>
> **This was drafted as 0.7.0 and is published as 0.8.1.** Q7 assigns P2.7.4 to 0.7.0, but
> 0.8.0 (P2.7.5, CID) was published *before* this phase landed. 0.7.0 is therefore below an
> already-published release, and an auto-updater comparing semver would never offer it. The
> version was raised to 0.8.1 so that published history stays monotonic and the label
> describes what the tree contains: transforms on top of CID. See "Phase and version
> sequences diverged" below.

### Text at any angle is measured along its own axis

The refusal was not there because rotated text is hard to write. It is not: a replacement
is drawn through the same text matrix, so its advance runs along the same axis as the
original's by construction. The refusal existed because the **other side** of the comparison
was wrong — `advance` was measured along the text axis and then compared against a
horizontal box width.

For a run rotated 90°, a 114.67pt word was being checked against an 18.12pt budget, which is
the height of its glyphs. Runs now carry their advance and up axes in page space, and every
measurement that used to read `x` or `y` projects through those axes instead. On horizontal
text the axes are `(1,0)`/`(0,1)`, so every previous number is unchanged — that identity is
pinned by a test, because it is what makes this safe.

Measured: the quota for the rotated fixture is **114.67pt** (its true advance), not 18.12pt.
An overlong replacement now refuses with both true numbers: *"needs 229.3pt, available
114.7pt"*. Before, the same edit refused for the wrong reason with a meaningless pair.

### Rotated edits save and round-trip

A rotated replacement is written, the file saved, re-read as `TURNED`, and the inverse edit
restores `ROTATED`. That acceptance path did not exist in the suite before; it does now, and
it is mutation-verified.

### Mirroring still refuses, and now says so

Text drawn reflected advances counter to its own glyph order, so a replacement would render
backwards. Those runs keep a refusal, under their own gate `mirrored-text` rather than being
lumped in with rotation. The picker and the write path both refuse, so a caller cannot skip
the check.

### A regression this phase introduced, and how it was caught

The refactor briefly compared a character's far edge where the original compared its near
edge. Because PDFium's box ends at the text's advance, that dropped **the last glyph of every
line** — 333pt measured against a true 342pt span on the brochure's first line.

All 428 tests that run without PDFium passed while this was broken. Only the PDFium-gated
tests caught it. That is now a standing rule rather than a lesson: `cargo test --
--include-ignored` must pass before a phase is marked complete, recorded in `AGENTS.md`. The
boundary also has a direct unit test now, so the next refactor of this code does not depend
on a whole-line assertion happening to notice.

### Known limits

- **Skew — corrected after release, fixed in 0.9.0.** The paragraph below was published with
  0.8.1 and is **not accurate for that release**. Measured 2026-09-20 and fixed on top of it:
  a *sheared* run was refused by the write path outright (every skew and every anisotropic
  scale), and where it was measured at all its quota came from PDFium's axis-aligned grid box
  rather than the fallback path described here — 124.88pt for a 114.67pt line at 20°, growing
  with the shear angle, so an overprinting replacement was *accepted*. Rotated text was
  correct in 0.8.1; skewed text was not. See §0.9.0 and the A7 fix.
  ~~PDFium's box is axis-aligned in page space, so for skewed text the box's extent
  projected onto the advance axis is larger than the true advance. That path is only reached
  when no character span can be located, and the existing slack absorbs it at realistic
  angles.~~
- **Near-parallel merging:** fragments whose angles differ by less than 1.15° merge. That is
  correct for rounding noise, but a rotated line adjacent to a horizontal one at a nearly
  identical angle is treated as one line.

### Phase and version sequences diverged

The phase sequence and the version sequence did not run in the same order, and the history
should say so rather than leave a gap someone has to reconstruct.

Q7 assigns one minor bump per phase in phase order: 0.5.0 → P2.7.1, 0.6.0 → P2.7.3,
0.7.0 → P2.7.4, 0.8.0 → P2.7.5, 0.9.0 → P2.7.6, 1.0.0 → P2.8. That ordering assumes the
`0.7.0` slot would be filled before `0.8.0`. It was not: **P2.7.5 (CID) was numbered 0.8.0
by ruling and published on 2026-10-25, while P2.7.4 (transforms) was still open.** CID
shipped ahead of transforms, so the version sequence and the phase sequence diverged at that
point — the published `v0.8.0` tree does not contain `RunFrame`, while this tree does.

Labelling this release 0.7.0 would have reproduced the divergence permanently, with a
superset numbered below a published subset. It was raised to **0.8.1** instead: it is above
every published release, and the minor component still identifies the phase it closes
(P2.7.4), so the map stays readable.

**The ruling was corrected, not just this one number.** The open question in Q7 was whether
the *next* phase would hit the same wall. It would: P2.7.6 was pencilled in at 0.9.0 while
0.8.1 exists, which leaves no room between them for the phase after it. The corrected map is:

| Phase | Version |
|---|---|
| P2.7.1 | 0.5.0 |
| P2.7.3 | 0.6.0 |
| P2.7.5 (CID) | 0.8.0 — published first |
| P2.7.4 (transforms) | **0.8.1 — this release** |
| P2.7.6 (embedding) | **0.9.0** |
| P2.8 (reflow) | 1.0.0 |

0.9.0 is the last minor before 1.0.0, so P2.7.6 is the last phase that may take a minor bump.
That is consistent with P2.8 being the final phase of the agreed programme, and it is why
1.0.0 must not be reached by accident.

The lesson recorded here is narrower than "bump earlier": a version assigned to a phase that
has not shipped is a reservation, not a fact. When a later phase ships first, the reserved
number is spent and the earlier phase needs a new one.

### Build status

**Accepted and published as a pre-release on 2026-10-26.**

- Gate: CI run `40244724597` on `cb8693e` — all three jobs green. Linux `432 passed / 71
  ignored`, Windows `502 passed / 0 ignored`.
- Installer: run `40244727545` (workflow_dispatch, so artifact only — no tag, no release).
  `Document Reader_0.8.1_x64-setup.exe`, 7,824,005 bytes, SHA-256
  `7a20148667a2eff36231c6e2bedd442866a70d5325892e2d122f21a3c2be0a17`, artifact `12618531386`.
- **Hand-confirmed 2026-10-26** by the user against that artifact and that SHA-256. This is
  the Q9 confirmation: the gate was already green, so both closing conditions are met and
  the plan row moved `[~]` → `[x]`.
- Published as tag `v0.8.1` (pre-release; `release-windows.yml` sets `prerelease: true`
  because P2.7.6 and P2.8 are still ahead).
- Payload measured, not assumed: `document-reader.exe` 20,630,528 bytes and `pdfium.dll`
  7,380,992 bytes, both `machine 0x8664`, both PE32+. The version resource reports `0.8.1`.
  (The NSIS stub itself is x86, which is normal and unrelated to the payload.)

### The published installer is not the hand-tested one, and that is measured

The tag run rebuilt from source, and a rebuild is not reproducible here: this project embeds
a PE timestamp and a PDB identity. The published asset is therefore a **different file with a
different hash**, and it was not itself the thing the user ran:

| | hand-confirmed (artifact `12618531386`, run `40244727545` on `cb8693e`) | published (`v0.8.1`, run `40353002998` on `1b88c80`) |
|---|---|---|
| installer size | 7,824,005 | 7,823,255 |
| installer SHA-256 | `7a201486…be0a17` | `59ead919…75a9e0` |

Measured, not argued: the two installers were unpacked and their payloads compared.

- `pdfium.dll` — **byte-identical** (`d42c452a…`), 7,380,992 bytes.
- `document-reader.exe` — same size (20,630,528), **28 differing bytes in 9 runs**, and
  `.text` and `.rsrc` are **byte-identical** across their full extents.
- Of those 28 bytes: 16 are the PE timestamp in the header and COFF/debug-directory
  timestamps; 3 are the PDB `RSDS` GUID; 2 are one debug-directory field; 1 is the PDB age.
  The remaining 6 are a single `u32` in the Rust debug-string table that changes value from
  `0x27` to `0x23` — and `0x27`/`0x23` are 39/35, which are the line numbers of the **same**
  `#[derive(Debug, …)]` attribute in `render.rs` before and after the four-line doc comment
  added in `c0fad4f`. The only source difference between the two builds is a comment.
- Conclusion, stated as a limit rather than a reassurance: the published binary's executable
  code is identical to the hand-tested one, but **the published installer itself has not been
  run**. Both the SHA-256 above and this paragraph are here so that fact is not discoverable
  only by comparing release assets.

The remedy, if byte-for-byte traceability is wanted for future phases, is either to make the
build reproducible (drop the timestamp, fix `SOURCE_DATE_EPOCH`) or to tag the commit the
installer was actually built from and confirm *that* build — not to describe a rebuild as if
it were the tested bytes. Not changed in this release.

Between the gated commit `cb8693e` and this tag, `src-tauri/src/` changes only by a doc
comment (the `DEFAULT_RENDER_CACHE_BYTES` "unmeasured placeholder" note) plus the rewritten
`tests/memory.rs`. No product behaviour changed after the run that was hand-tested.

---

## 0.8.0

Closing **P2.7.5** — text set in CID-keyed (Type0) fonts becomes editable in place. This is the
phase that makes the reported line editable: *"Each hour of lecture – 2-3 hours of study"* on
page 4 of the Maastricht brochure refused with `simple-font` in 0.6.0 and is editable here.

Measuring that line turned up two defects that had nothing to do with CID, and both were losing
data or lying about a refusal, so they ship in the same section.

### CID / Type0 text is edited through its own `/ToUnicode`

A Type0 font stores **codes**, not characters: a byte pair is a CID, and the CID means nothing
without the font's own map back to text. 0.6.0 refused every such run, which is why real
producers — Word, LibreOffice, anything built on a modern PDF library — produced documents with
uneditable body text.

- The `/ToUnicode` CMap is read into a character↔CID map. A replacement is written as CIDs
  through that same map, so what is drawn is what the user typed. The CMap is **read, never
  rewritten**: it is shared per font, and edits must not affect other text set in it.
- `/Identity-H` fonts are handled by glyph id when `/ToUnicode` is absent but the encoding is
  identity.
- A Type0 font with no readable `/ToUnicode` is still refused — nothing can be shown to be
  what the user typed — now with gate `font-encoding` rather than a blanket `simple-font`.
- Advance width comes from the font's `/W` array, then `/DW`. It is never estimated at half an
  em, because `fits-width` refuses on that measurement and a guess would make it wrong.

### Merging no longer crosses font faces

The picker merged a line into one run when the fragments shared a *style class*, and
`style_match` maps `ArialMT`, `ABCDEE+Monaco` and a Wingdings face **all** to `Helvetica`. A
merged write draws the whole replacement through the head fragment's font and clears the
others, so the Arial bullet and the Wingdings icon in that line were being **silently
discarded** — a data-loss bug independent of CID.

Fragments now merge only when they agree on `style_class` **and** on the face (`/BaseFont`,
ignoring the subset prefix) **and** both can draw the replacement. Comparing the font resource
name instead would be too strict: the brochure sets one Times face under two names (`F4`/`F5`),
and that legitimately-is-one-run case must still merge.

### A compressed embedded font is decompressed before it is parsed

`/FontFile2` streams are usually Flate-compressed, and the coverage check handed ttf-parser the
still-compressed bytes, so parsing failed for **every real embedded font**. Coverage then
always reported "not covered" and the editor substituted a font the original could have set.
Synthetic fixtures stored their programs uncompressed, which is why only real documents showed
it. Compressed programs are now decompressed first; a filter that cannot be decoded degrades to
a refusal, never a panic.

### Refusal copy says what is actually possible

The message offered "add a text annotation instead", but the annotation tools are ink-only, so
it promised something the app cannot do. It now reads *"select a narrower range, or use the
annotation tools to add a note"*, and the substitute-font toggle says that CID/Type0 runs keep
their own font rather than implying the toggle covers them.

### Known gaps

- Rotated and skewed text is refused, not editable (P2.7.4, shipped as 0.8.1 — this
  section said 0.7.0 when `v0.8.0` was tagged; see §0.8.1).
- Text inside nested Form XObjects beyond the depth cap is refused (P2.7.3).
- A CID/Type0 font without a readable `/ToUnicode` is refused with `font-encoding`.
- Non-WinAnsi text that needs an embedded font is refused with `GLYPHS_NOT_COVERABLE` (P2.7.6).
- Line-level reflow does not exist: a replacement wider than the run is refused, quoting both
  measured widths (P2.8, targeted at 1.0.0).

> **Phase numbering.** This work was previously drafted as "P2.8, target v0.7.0". The frozen
> plan (ruling Q7) is authoritative: CID is **P2.7.5 → 0.8.0**, P2.7.4 transforms followed it
> as **0.8.1** (not 0.7.0 — 0.8.0 was already published, see §0.8.1), and **P2.8 is
> line-level reflow at 1.0.0**. Only the label changed here; the design and scope did not.

### Upgrading

No data migration. Documents edited and saved by earlier versions re-open and edit as before.
Files saved by this version are ordinary PDFs with no new structures; the only content that
changes is text the user actually edited.

### Pre-release status, acceptance and provenance

This is a **pre-release**, not a stable release. P2.7.4 (rotated/skewed text) and P2.7.6
(embedding) are still ahead of it, so `fits-width` still refuses on the un-rotated axis only
and non-WinAnsi text that needs an embedded font is still refused. Text editing is not
complete until P2.8 at 1.0.0; do not read this version as a stability guarantee.

**Acceptance.** P2.7.5 requires both a green gate and a confirmed installer (Q9), so both are
recorded here:

- Gate green: CI run `40157718290` on `2199903` — `Rust (fmt, clippy, test)`,
  `Frontend (typecheck, test, build)` and `Windows compile check + render smoke` all passed,
  on both `p2-windows-test` and `main`.
- Installer confirmed: `Document Reader_0.8.0_x64-setup.exe`, built by run `40158689217` from
  `2199903`, SHA-256 `5c11e43f02e05883597132f98cee4dc93400295e163241f33b602b141959d1cc`,
  7,827,785 bytes, PE32 (NSIS). Hand-tested and accepted by the user on 2026-10-25; the
  reported line on page 4 of the Maastricht brochure edits in place.
- The asset attached to the `v0.8.0` release is **rebuilt** by the tag run from the same
  application source, so it is source-identical to the accepted build but not byte-identical.
  Measured, rather than assumed: the two installers differ in 24 bytes of 20,619,264 in the
  packed `document-reader.exe` — the linker's build timestamps and the `RSDS` PDB GUID — while
  `pdfium.dll` and every NSIS file are identical. Nothing in the compiled code differs.
  Published asset: 7,827,607 bytes, SHA-256
  `bfb7504af9a8e6e3d5668bf98ba2ccad95d732d7fa9a29aee844188aacde66cc`.

## 0.6.0

Closing **P2.7.3** — text inside Form XObjects becomes editable. The theme is still silent
wrongness: the whole phase is shaped so that editing one instance of a shared form cannot change
another, and so that text the walker cannot reach is *shown* as refused rather than quietly
missing from the picker.

### Text drawn by a Form XObject is reachable

A form is a content stream a page draws with `Do`, and plenty of real producers put running
headers, sidebars and cover art in one. Every run inside such a form was absent from the picker
before this release, so a large class of documents was partly untouchable with no visible reason.
The locator now descends `Do` → `/Subtype /Form` and addresses runs inside with the resource
**names** that reach them, which survive `renumber_objects` on save where an object id would not.

Nested forms are walked level by level (a form may draw another), up to a depth of 8 with a
visited-set for cycles — a form that draws itself is legal to write and hangs a naive walker. Past
either limit the `Do` reports itself as a **placeholder run** carrying the new `nested-xobject`
gate, naming the depth or the cycle and pointing at text annotations as the way out. A refusal
you can see is the point: text silently dropped from the picker reads as "there is no text here".

### The edit unit is the **draw**, not the page (Q2)

When the same form is drawn twice on a page, or on two pages, editing the instance you clicked
changes that instance and nothing else. The copy is per draw — not per page, and not per form:
the write path clones the form along the whole path (outermost first, fresh names `X1_edit1`, …),
repoints only the clicked `Do` at the clone, and writes the clone's own stream. The other draw
keeps its stream byte for byte. Duplicating a small stream is harmless; an unintended visible
change on a page you did not edit is not.

### A private `/Resources` only when the edit touches it (Q3)

The stream is always copied; a form's `/Resources` is copied only when the edit needs to change
it — a font substitution, or a named `/Properties` rewrite. Then the clone gets its own dictionary
and the original stays readable by every other form. Sharing it would recreate the named
`/Properties` problem one level down. A form that declares no `/Resources` still resolves names
through the page, exactly as ISO 32000-1 §8.10 says, so inherited fonts and child forms keep
working.

### One undo per edit

The clone chain rides the existing grouped inverse, so a single undo repoints each `Do` back to
the original name, restores the bytes, font and `ActualText`, and drops the clone objects and any
private resources dictionary. Edit-then-undo leaves no orphan in the file, and it does not touch
the draw you never edited.

### Known gaps

- Rotated and skewed text is refused, not editable (P2.7.4).
- Forms nested more than 8 deep, and forms that draw themselves, are refused with
  `nested-xobject` (P2.7.3 Q1). A text annotation is the way out.
- CID / Identity-H fonts are refused (P2.7.5).
- Non-WinAnsi text that needs an embedded font is refused with `GLYPHS_NOT_COVERABLE` (P2.7.6).
- Line-level reflow does not exist: a replacement wider than the run is refused, quoting both
  measured widths (P2.8).

### Upgrading

No data migration. Run addresses gained an optional XObject path that is omitted when empty, so
every 0.5.0 payload and every un-migrated undo record keeps its exact meaning. Files gain content
only where a form was edited, and only as the added clones described above.

---

## 0.5.0

Closing P2.7.1 — tagged-structure awareness for text editing. The theme is **silent
wrongness**: both defects below produced a successful-looking edit that wrote the wrong thing,
which outranks any refusal.

### Merges stop at the document's own structure (`MCID` boundaries)

Our merge boundary was a heuristic (same style class, same baseline, gap inside a window);
Acrobat's is the document's own structure. Two same-style fragments in different tagged units —
a table cell and the cell beside it, a caption and the figure label under it — satisfied every
geometric predicate and became one editable run, so an edit to "Revenue 2024" could land across
a cell boundary. Runs now carry their marked-content context (`BDC`/`BMC`/`EMC` with `MCID`),
and two adjacent fragments with a different innermost structure element stay two runs whatever
their geometry says.

The boundary is the resolved **block** structure element (via `/StructTreeRoot /ParentTree`),
not the raw `MCID`: the Maastricht brochure is fully tagged with five `MCIDs` inside one visible
sentence, so splitting per `MCID` would have fragmented lines that must stay single runs.
Untagged pages behave exactly as in 0.4.5.

### `ActualText` is preserved on edit

A tagged PDF may wrap text in `/Span <</ActualText <FEFF…>>> BDC`. Editing the operand bytes
left that string untouched, so the rendered text and the semantic text diverged — an
accessibility regression that also makes copy/paste in Acrobat disagree with the page. A
successful edit now rewrites the `ActualText` of the span it edited, encoded `FE FF` +
UTF-16BE, as part of the same pass, so one undo restores both.

Two cases deliberately do not rewrite:

- A `BDC` shared by more than one operand is left alone (`actual_text_preserved = false`): we
  cannot know which operand the string should describe.
- A value we cannot decode is never overwritten. The flag goes false and the property stays
  byte-identical.

### `ActualText` decoding: real PDFDocEncoding (B-6)

`decode_text_string` claimed PDFDocEncoding but mapped bytes with `byte as char`, which is
Latin-1. The two differ across `0x80`–`0x9F`, so a `•` (byte `0x80`) could be rewritten as
U+0080 — a string different from the one we read. The decoder now implements ISO 32000-1
Annex D table D.2, tested exhaustively over all 256 codes and cross-checked against qpdf,
poppler and pypdf. The three codes the standard leaves undefined (`0x7F`, `0x9F`, `0xAD`) yield
`None` rather than a guess.

### Named `/Properties` are copied before they are rewritten — copy-on-write (B-7)

`ActualText` is often declared once in a page's `/Properties` dictionary and named by several
`BDC`s. Rewriting it in place would change text on other, unedited sequences. The write path now
clones the entry under a fresh key (`/P0_edit1`, …), repoints only this `BDC` at the clone, and
rewrites the clone; the original stays byte-identical for every other sequence. The clone is
recorded on the inverse, so undo repoints the `BDC`, deletes the key and drops the object — an
edit-then-undo leaves no orphan in the file.

### `Ts` (text rise) is tracked

Text rise does not move the pen, but it moves the ink, so it changes which box a run pairs to.
It was ignored, so a superscript could pair to the baseline box. Now recorded and compared as
part of the run's baseline, without touching the advance `fits-width` measures.

### Inherited and shared page resources are resolved before writing

Found while testing the above, and fixed in the same phase:

- **Substitute font dropped from the page.** `ensure_substitute_resource` wrote into the first
  *referenced* `/Resources` object up the `/Parent` chain. On a page that shadows its inherited
  resources that is the ancestor's dictionary, which the page cannot resolve — the edited run
  named `FS1` and stopped rendering. It now resolves the slot the page actually reads and gives
  the page a private copy of what it inherits.
- **Watermark erased the page's fonts.** The watermark rebuilt `/Resources` from the page's own
  inline dictionary only, dropping every inherited font and XObject, and reused the name `/F1`,
  redrawing the page's own text in Helvetica. It now uses the same resolver and its own name,
  `WmkFont`.

### Rotation is refused, not mis-measured (hotfix, shipped separately)

Rotated text was reported editable while its advance was measured on the horizontal axis, so
`fits-width` judged the wrong dimension: editable *and* wrong. Such runs now refuse with gate
`rotated-text` and are still returned to the picker, so the UI can explain the refusal. The
rotation is read from the matrix the renderer actually uses, `Tm` composed with the current
transformation matrix, so a page that rotates with `cm` and leaves `Tm` at the identity is
caught too; `q`/`Q` restore the graphics state as the renderer does. Correct measurement lands
in P2.7.4.

### Known gaps

- Rotated and skewed text is refused, not editable (P2.7.4).
- Text inside Form XObjects is not reachable (P2.7.3).
- CID / Identity-H fonts are refused (P2.7.5).
- Non-WinAnsi text that needs an embedded font is refused with `GLYPHS_NOT_COVERABLE` (P2.7.6).
- Line-level reflow does not exist: a replacement wider than the run is refused, quoting both
  measured widths (P2.8).

### Upgrading

No data migration. Edited copies written by earlier versions re-open and edit as before; the
only files that gain content are ones saved by 0.5.0, which may carry an extra `/Properties`
clone while an edit stands.
