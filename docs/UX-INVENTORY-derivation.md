# DocuPro — UX Inventory (desk-side, hybrid pass 1)

**Status: DERIVED / NOT OBSERVATION-VERIFIED.**
Produced 2026-12-06 by Talos from repository evidence only. **No Acrobat session has been run.**
Every row marked `[D]` is derived from `docs/UX-DESIGN.md` (the UX contract, itself reverse-documented
at 0.4.0), `docs/P3-PLAN.md`, the phase designs, or the source tree. Rows marked `[?]` are
**assumptions awaiting observation** and must be confirmed or deleted by the capture sessions
(`~/workspace/project/4d10079cd83b43c9bc37bd1013c7c7b5/ux-study`).

Purpose: give the hybrid capture a skeleton, so a screenshot session **upgrades** rows rather than
starting from blank. Where this file and a screenshot disagree, **the screenshot wins.**

Companions: `docs/UX-DESIGN.md` (what ships, UX-### ids), `docs/P3-PLAN.md` (phase plan),
`tmp/acrobat-report-full.md` (binary-derived capability evidence).

---

## 1. What this pass can and cannot do

| Can, from evidence | Cannot, needs a human at a Windows machine |
|---|---|
| Enumerate DocuPro surfaces and where each lives `[D]` | Acrobat's actual spacing, density, icon style |
| Tag each DocuPro feature's **discoverability** `[D]` | Acrobat's empty states and first-run nagging |
| Map capability → PDF-spec mechanism `[D]` | What "feels clunky" in a real workflow trace |
| State the IA model DocuPro has vs the one Acrobat uses `[D]` | Dark-mode behaviour, animation, focus rings |
| Identify gaps where DocuPro has no surface at all `[D]` | Whether a feature is gated behind paid tier / sign-in |

**The one metric this pass is built around is discoverability**, because it is the only one that
caught a real defect in this programme: in 1.5.0, `CompressDialog` and `OrganizePanel` existed,
passed every test, and were imported by nothing — five features with no control anywhere. A
discoverability ledger is the row type that would have caught it before a user did.

Discoverability scale used on every row below:

| Tag | Meaning |
|---|---|
| **obvious** | A visible control on the surface where the user already is |
| **buried** | Reachable, but only via a menu or a mode the user must first choose |
| **hidden** | Present in code, unreachable in the shipped UI — **a defect, not a design choice** |
| **absent** | Not implemented at all |

---

## 2. DocuPro's current information architecture `[D]`

Derived from `docs/UX-DESIGN.md` §2 and the component tree.

```
┌─ Title bar ──────────────────────────────────────────────┐
│ [DocuPro]        [≡ Menu]  [Open…]      [◐ Dark] [⛶ Full]│
├──────────────┬──────────────────────────┬────────────────┤
│ LIBRARY      │  Search text…            │  PAGES AND     │
│ (left rail)  │                          │  EXPORT        │
│  • doc 1     │      page canvas         │  ─ Page [1] …  │
│  • doc 2     │      (centre)            │  ─ Rotate 90°  │
│  • doc 3     │                          │  ─ Delete page │
│              │                          │  ─ Extract …   │
│  [icons]     │  ‹ 1 / 4 ›   Zoom 150%   │  ─ Split here  │
│  + open      │                          │  ─ Export flat │
│              │                          │  ─ Watermark   │
│              │                          │ ── Edit text ─ │
│              │                          │ ── Comments ─  │
│              │                          │ ── Redact ─    │
│              │                          │ ── Fill & Sign │
└──────────────┴──────────────────────────┴────────────────┘
```

**The structural difference from Acrobat `[?]`:** DocuPro uses **one scrolling right column** in
which every tool panel is stacked vertically (Pages and export → edit text → Comments → Redact →
Fill & Sign → badges). Acrobat uses a **tool rail + a single inspector surface** where one tool's
properties occupy the panel at a time, with tools switched by the rail. The practical consequence is
**scroll cost**: the further down a panel sits, the less discoverable it is, and Fill & Sign in
DocuPro sits below Redact at the bottom of that column.

This is the question P3.6a exists to answer, and **it must be answered from screenshots, not from
this paragraph.**

---

## 3. Surface inventory `[D]`

| # | Surface | Where it is in DocuPro | Discoverability | Capture target |
|---|---|---|---|---|
| S1 | Library list | Left rail, always visible | obvious | `01-home.png` vs Acrobat Home |
| S2 | Library empty state | Left rail, "Your library is empty." | obvious | `02-home-empty.png` |
| S3 | Toolbar (annotation palette) | Top, ~20 tools in one row | obvious | `04-edit-toolbar.png` |
| S4 | Page & export group | Right column, top | obvious | `05-properties.png` |
| S5 | In-place text editing | Right column, below export | buried | `04-edit-toolbar.png` |
| S6 | Comments pane | Right column, middle | buried | `11-panels.png` |
| S7 | Redact panel | Right column, below comments | buried | `05-properties.png` |
| S8 | Fill & Sign | Right column, **bottom** | buried | `12-fillsign-01.png` |
| S9 | Signature badges | Bottom of right column | buried | — |
| S10 | Protect dialog | Menu → Protect | buried | `03-all-tools.png` |
| S11 | Sign dialog (certificate) | Right column, near badges | buried | — |
| S12 | Compress + Organize | Pages and export group (1.5.0) | obvious | — |
| S13 | Document view | Centre canvas | obvious | `04-*` |
| S14 | Zoom control | Bottom bar of canvas | buried | `04-*` |
| S15 | Theme toggle | Top right, "Dark" | obvious | `07-*` |
| S16 | Fullscreen | Top right | obvious | — |
| S17 | Search | Canvas header, "Search text…" | obvious | `06-*` |
| S18 | Error banner | Inline, when it fires | obvious | `09-*` |
| S19 | Document tabs | **absent** — one document at a time | absent | `10-tabs.png` |
| S20 | Thumbnails pane | **absent** | absent | `11-panels.png` |
| S21 | Bookmarks pane | **absent** | absent | `11-panels.png` |
| S22 | All Tools / tool hub | **absent** — tools are an inline row | absent | `03-all-tools.png` |
| S23 | Tool search | **absent** | absent | — |

---

## 4. Feature discoverability ledger `[D]`

Every shipped DocuPro capability, with where a user finds it. **The `hidden` rows are the ones that
have actually bitten this product.**

| Area | Feature | Where a user finds it | Discoverability | Evidence |
|---|---|---|---|---|
| Open | Open a file | Toolbar "Open…" | obvious | UX-201 |
| Library | Remove a document | Row control (1.4.0) | obvious | D14 |
| Read | Page navigation, zoom | Canvas footer | obvious | UX-204/206 |
| Read | Fullscreen / focus | Top right | obvious | UX-2xx |
| Read | Theme | Top right "Dark" | obvious | UX-3xx |
| Search | Full-text search | Canvas header | obvious | UX-3xx |
| Annotate | Highlight / underline / strike | Toolbar | obvious | P3.1 |
| Annotate | Text box / callout / typewriter | Toolbar | obvious | P3.1 |
| Annotate | Ink, line, arrow, box, oval | Toolbar | obvious | P3.1 |
| Annotate | Comment list, statuses, replies | Right column | buried | P3.1 |
| Annotate | XFDF import/export | Comments pane | buried | P3.1 |
| Pages | Rotate, delete, extract, split | Right column top | obvious | P3.4 |
| Pages | Compress | Pages and export group | obvious **(was `hidden`)** | D18 |
| Pages | Insert / combine / crop / number | Pages and export group | obvious **(was `hidden`)** | D19 |
| Pages | Watermark / flattened export | Right column top | obvious | P2.x |
| Text | In-place text editing | Right column, "Edit text on this page" | buried | UX-6xx |
| Forms | AcroForm fill | Direct on the field | obvious | P3.3 |
| Forms | XFDF form round-trip | Comments/forms area | buried | P3.3 |
| Sign | Fill & Sign (visual) | Right column bottom | buried | P3.3a |
| Sign | Certificate signing | Right column, "Sign…" | buried | P3.2 |
| Sign | Signature badges | Right column bottom | buried | P3.2 |
| Protect | Password / permissions | Menu | buried | UX-6.3 |
| Protect | Redaction | Right column | buried | P3.2 |
| Protect | Sanitize / remove hidden info | Redaction area | buried | P3.2 |
| Export | Flattened copy, watermark copy | Right column | obvious | P2.x |
| OCR | Recognise text | **absent** — P3.5 in progress | absent | P3.5 |
| View | Continuous / facing / fit modes | **absent** — P3.6 | absent | P3.6 |
| View | Thumbnails, tabs, bookmarks | **absent** — P3.6 | absent | P3.6 |

**Pattern worth naming:** DocuPro's *capabilities* are mostly at parity; its **discoverability
profile is inverted**. Things Acrobat puts behind a tool rail (comments, redaction, signatures) are
in DocuPro reachable only by scrolling one long column, and the bottom of that column is where the
signature features live. That is a structural finding, and it is what P3.6a should fix.

---

## 5. Gap map — DocuPro against the Acrobat feature catalog

Source for Acrobat's catalog: `tmp/acrobat-report-full.md` §2 (binary-derived, `[O]`-tagged).
"Spec mechanism" is what the PDF standard actually requires; "Effort" is a *rough* shape, not an
estimate, and nothing here is measured.

| Acrobat capability | DocuPro | PDF mechanism | Effort shape |
|---|---|---|---|
| Page display modes (continuous/facing/fit) | absent → P3.6 | viewer-side only | medium |
| Thumbnails pane | absent → P3.6 | render cache + pane | medium |
| Tabbed multi-document | absent → P3.6 | window/state architecture | medium-high |
| Bookmarks / outline pane | absent | `/Outlines` | low-medium |
| Layers (OCG) panel | absent | `/OCProperties` | medium |
| Full annotation palette | ~15 kinds at parity | `/Annots` + `/AP` | done |
| Comment summary, statuses, replies | at parity | `/Annots` `/IRT` | done |
| Measurement tools | absent | `/Measure` + `/Line` | medium |
| Stamps | absent | `/Annots` stamp `/AP` | low |
| Form field authoring | absent (fill only) | `/AcroForm` writing | high |
| Barcode fields | absent | no spec type; drawn image | medium |
| JavaScript in documents | absent | needs a JS host | very high, likely out |
| OCR / searchable scan | **in progress (1.6.0)** | image + text layer | high |
| Compare documents | absent | text diff + overlay | medium |
| Preflight / PDF-A | absent | veraPDF-class rules | high |
| Accessibility checks, reflow | partial (reflow design exists) | tagged PDF `/StructTree` | high |
| Read Out Loud (TTS) | absent | OS speech | low-medium |
| Redaction | at parity, vector refused by name | content-stream rewrite | done |
| Sanitize / remove hidden info | at parity | metadata + stream strip | done |
| PKCS#7 sign, certify | at parity | `/ByteRange` `/Sig` | done |
| Timestamps / LTV / PAdES | out by ruling (R3, offline-only) | RFC 3161 etc | out of scope |
| Cloud / sharing / review sync | out by charter (local-first) | — | out of scope |
| Action Wizard / batch | absent | scripting layer | high |
| Convert to Word/Excel | absent | needs a converter | high, out of scope |

**Reading the map:** DocuPro has **parity on the hard correctness work** (annotations, forms,
redaction, signatures, compress) and **absence on the structural/viewer work** (modes, panes, tabs)
and on **authoring/orchestration** (field authoring, batch, convert). P3.6 and P3.6a address the
structural block, which is both the cheapest parity per unit of user-visible change and the
precondition for the rest.

---

## 6. What the capture sessions must settle

Rows marked `[?]` above, and specifically:

1. **IA model:** does Acrobat really use a tool rail + single inspector, or is the right panel
   multi-pane? *(Screenshots S1, S4, S11, S22)*
2. **Discoverability of signature features:** how many clicks from document open to a
   signature placement, in Acrobat versus DocuPro's bottom-of-column? *(S8, S12)*
3. **Empty states:** what does Home show with nothing recent, and what does Adobe *nag* about?
   *(S2)*
4. **Density and type scale:** row heights, padding, icon size, font sizes — needed to write the
   visual tokens P3.6a must freeze. *(all screens at one resolution)*
5. **Properties bar behaviour:** what appears on selection, and does it displace the toolbar?
   *(S4)*
6. **Error handling:** corrupt file, locked file, non-PDF. What is said, and is it actionable?
   *(S18)*
7. **Keyboard affordances:** shortcut surface, and anything power-users get that casual users don't.

Until those seven are answered, **P3.6a must not freeze a visual system** — it can freeze the shell
*structure* (which the source tree evidences) but the tokens would be invented.

---

## 7. Recommended sequencing (for the P3.6a design document)

If the capture sessions stay unscheduled, the defensible split is:

- **Evidence-backed and safe to freeze now:** the shell structure — tool rail versus stacked column,
  inspector single-tool-at-a-time, where each existing panel maps, document tabs, thumbnail strip
  position. All of it is decidable from DocuPro's own tree plus the structural argument in §2.
- **Must wait for observation:** visual tokens, density, icon style, empty-state copy, error copy,
  onboarding behaviour, animation.
- **A middle tier that can be decided by principle rather than observation:** discoverability rules
  (every feature reachable in ≤2 clicks from the surface it belongs to; nothing that mutates a
  document more than one scroll below the fold), and the rule that a `hidden` control is a defect.

A P3.6a design can therefore be written in two parts — **Part A frozen now, Part B gated on
capture** — rather than blocking the whole phase on a Windows session.
