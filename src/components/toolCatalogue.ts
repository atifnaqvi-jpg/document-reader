/**
 * The All tools catalogue (P3.6 S4.1, design §3).
 *
 * ## What this is
 *
 * The list of every feature that ships and had no place in the old panel stack — design §9.1's
 * "built and shipped, but currently unplaced" table. The catalogue is the surface that names them
 * all in one flat grid, so a feature's absence is a missing card rather than a scroll position a
 * user never reached.
 *
 * ## Two things it must not carry
 *
 * * **No gating.** Nothing here is locked, premium or `Pro`: the reference product marks 23 of its
 *   cards because its paid tier withholds them, and DocuPro withholds nothing. A badge would
 *   invent a restriction the product does not have.
 * * **No nesting.** The grid is flat — every entry is one card at one level. Grouping headings
 *   would recreate the panel stack's hierarchy, which is the structure this shell replaces.
 *
 * ## Why it is data, not markup
 *
 * A card with no entry behind it is a button that does nothing. Keeping the list as data lets the
 * test assert coverage of §9.1 against a named id, and lets a future feature be added in one place
 * rather than in a block of JSX.
 */

export interface CatalogueEntry {
  /** Stable id, so a test names a feature rather than its current label. */
  id: string;
  /** What the user reads on the card. */
  label: string;
  /** One line of what the tool does, so the grid is scannable rather than a wall of nouns. */
  hint: string;
  /**
   * Where the tool's surface lives once chosen. Named so S4.2's reachability guard can say which
   * kind of surface a card must produce, instead of accepting "something opened".
   *
   * `column` is a surface that is mounted by default beside the page (the search column) and that
   * the card *opens*, rather than one the card creates. It exists because the ruling for `search`
   * (P3.7d D-3, option (b)) kept the column and made its card a launcher: a card declaring a
   * surface it does not own (`viewer`) is the P3.4 defect, and the guard can only follow a kind
   * that names what actually appears.
   */
  surface: "rail" | "panel" | "dialog" | "viewer" | "column";
  /**
   * Whether the tool acts on the open document. A document-scoped card is disabled with a stated
   * reason when nothing is open; a library-wide one (search) is not.
   */
  needsDocument: boolean;
}

/**
 * Design §9.1, one entry per shipped feature that had no home.
 *
 * Order is the order of §9.1 itself, not alphabetical: the table groups related tools, and a
 * reader comparing the catalogue to the design should find them in the same sequence.
 */
export const CATALOGUE: CatalogueEntry[] = [
  {
    id: "annotations",
    label: "Annotations and comments",
    hint: "Highlight, underline, note, ink and the rest, with a comment list",
    surface: "rail",
    needsDocument: true,
  },
  {
    id: "textedit",
    label: "Edit text",
    hint: "Change the words already on a page, in place",
    surface: "panel",
    needsDocument: true,
  },
  {
    id: "fillsign",
    label: "Fill & Sign",
    hint: "Place a drawn or typed visual signature on the page",
    surface: "panel",
    needsDocument: true,
  },
  {
    id: "forms",
    label: "Fill a form",
    hint: "Type into the form fields already in the document",
    surface: "viewer",
    needsDocument: true,
  },
  {
    id: "prepare-form",
    label: "Prepare Form",
    hint: "Create text, checkbox, radio, list, dropdown and signature fields",
    surface: "panel",
    needsDocument: true,
  },
  {
    id: "fdf",
    label: "Export/Import FDF",
    hint: "Carry this form's field values as an Adobe FDF file",
    surface: "panel",
    needsDocument: true,
  },
  {
    id: "protect",
    label: "Protect a PDF",
    hint: "Write a copy with a password and permissions",
    surface: "dialog",
    needsDocument: true,
  },
  {
    id: "redact",
    label: "Redact a PDF",
    hint: "Mark areas or search for text, then remove it from a copy",
    surface: "panel",
    needsDocument: true,
  },
  {
    id: "certificate",
    label: "Use a certificate",
    hint: "Sign with a certificate and check an existing signature",
    // P3.9.2: the ceremony is a panel beside the page (the 2026-12-16 ruling); the confirm-seal
    // step stays a dialog reached from the panel, not the card's surface.
    surface: "panel",
    needsDocument: true,
  },
  {
    id: "organize",
    label: "Organize pages",
    hint: "Insert, combine, crop, rotate and number pages",
    surface: "panel",
    needsDocument: true,
  },
  {
    id: "compress",
    label: "Compress a PDF",
    hint: "Write a smaller copy that opens faster",
    surface: "dialog",
    needsDocument: true,
  },
  {
    id: "ocr",
    label: "Scan and recognise text",
    hint: "Recognise text on a scanned page so search can find it",
    surface: "panel",
    needsDocument: true,
  },
  {
    id: "accessibility",
    label: "Accessibility check and tags",
    hint: "Read the tag tree, reading order and accessibility findings",
    surface: "panel",
    needsDocument: true,
  },
  {
    id: "export",
    label: "Export a PDF",
    hint: "Write a flattened copy, extract or split pages",
    surface: "panel",
    needsDocument: true,
  },
  {
    id: "search",
    label: "Find text",
    hint: "Search across the text of every document in the library",
    // P3.7d D-3: the card launches the search column, which lives beside the page. It is a
    // `column`, not a `viewer`: declaring `viewer` was the card pointing at a surface it did not
    // own, and the reachability guard now asserts the column it actually opens.
    surface: "column",
    needsDocument: false,
  },
  {
    id: "compare",
    label: "Compare files",
    hint: "Diff two documents page by page: text and annotations",
    surface: "panel",
    needsDocument: true,
  },
  {
    id: "zoom",
    label: "Zoom and navigate",
    hint: "Move through the pages and change the zoom level",
    surface: "viewer",
    needsDocument: true,
  },
];

/**
 * The entries whose label or hint matches `query`, case-insensitively.
 *
 * An empty query returns the whole catalogue. Search matches the hint as well as the label
 * because a user who types "smaller" is looking for Compress and does not know its label.
 */
export function filterCatalogue(entries: CatalogueEntry[], query: string): CatalogueEntry[] {
  const needle = query.trim().toLowerCase();
  if (needle === "") return entries;
  return entries.filter(
    (entry) =>
      entry.label.toLowerCase().includes(needle) || entry.hint.toLowerCase().includes(needle),
  );
}

/**
 * The tools that own a left-panel settings surface (P3.7).
 *
 * Deliberately a small closed list, not a registry: a tool's settings appear in the panel host
 * only by an explicit arm in `EditorPane`, so a tool cannot render itself outside the one mount
 * point. It lives here, beside `CATALOGUE`, because it names the same tools; the shell and the
 * pane both need the type without importing each other's components. `organize` was the first;
 * `pages` (rotate/delete/extract/split/flatten/watermark/compress/decrypt) joins in P3.7.3,
 * `redact` and `fillsign` join in P3.7.4, `textedit` in P3.7.6 — the always-mounted text
 * picker was the last settings block stacked above the page — and `ocr` in P3.7.7, the last
 * tool surface still mounted for every open document regardless of the tool chosen. `protect`
 * and `certificate` join in P3.7d D-4: their triggers were the last two actions rendered
 * unconditionally in the document column, and they move into the panels their catalogue cards
 * already declare (`dialog`, reached through the trigger the panel owns).
 */
export type PanelToolId =
  | "organize"
  | "pages"
  | "redact"
  | "fillsign"
  | "textedit"
  | "ocr"
  | "protect"
  | "certificate"
  | "prepare-form"
  | "fdf"
  | "accessibility"
  | "compare";
