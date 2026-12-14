/**
 * P3.7.6: the page is not displaced while no tool is chosen.
 *
 * ## The defect this row stops
 *
 * The P3.7 ruling exists because `EditorPane` grew one fieldset at a time until the page began
 * roughly 470 px down at 200% zoom. Five rows moved the four big settings components into the
 * panel host. This row is the *pin*: with a document open and no tool selected, nothing that is
 * a tool's settings may sit above the viewer. Without it the same accretion returns one fieldset
 * at a time, and every earlier attempt at this pane was reverted exactly that way.
 *
 * ## Why the bound is a stack of named bands, not a pixel measurement
 *
 * The row asks for "the viewer's top edge within a stated distance of the content top (a measured
 * bound, not 'looks right')". jsdom has no layout engine — `getBoundingClientRect` returns zeros
 * (`src/test/setup.ts`) — so a test that read pixels would be measuring a stub. The honest oracle
 * is the DOM *stack* between the content top and the viewer: the viewer's top edge is the content
 * top plus the height of the chrome bands above it, so pinning the bands **by name and by count**
 * pins the distance. `CHROME_BANDS` is that bound: the tool-settings region (which says "Select"
 * and owns no settings) and the persistent document-actions row, one control line each inside a
 * `flex-wrap` pane, against the eight fieldsets that put the page 470 px down.
 *
 * ## What it catches
 *
 * A ninth fieldset re-added above the page fails by name here — including the one this row
 * removes: the always-mounted "Edit text" picker, which was the last tool surface still stacked
 * above the viewer. The capability is not deleted; it becomes the `textedit` tool's panel, opened
 * from its catalogue card like every other tool (P3.7).
 *
 * ## Why it mounts the application
 *
 * The P3.4 defect class is a surface that passes its own tests and is imported by nothing. "The
 * page is not displaced" is a statement about the mounted shell's structure, so this drives
 * `Root` and reads the accessibility tree the way a user's screen reader would.
 *
 * ## The mutations this is written against
 *
 * 1. Re-mount `TextEditPanel` unconditionally in the pane (the pre-change tree) → the band count
 *    and the "no fieldset above the page" case both die.
 * 2. Add any new always-mounted settings fieldset above the viewer → the band count dies by name.
 * 3. Put a summoned tool's settings *outside* the panel host as a new band → the band count and
 *    "no fieldset above the page" die even with a tool chosen.
 * 4. Mount an always-on settings surface as a sibling of the pane inside `.content` (D-1b) →
 *    `bands()` cannot see it (it reads only the pane's children), but the content-column case
 *    dies by the surface's name. The three cases above stay green under this mutation, which is
 *    the proof that the column assertion is load-bearing rather than a restatement.
 */

import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, describe, expect, it } from "vitest";
import { Root } from "./root";
import { installFakeBackend, type FakeBackend } from "./test/tauri";
import type { LibraryEntry } from "./api/types";

let backend: FakeBackend | null = null;

afterEach(() => {
  backend?.teardown();
  backend = null;
});

// Home lists recent document titles too, so a library click is scoped to the sidebar.
const library = () => screen.getByRole("complementary", { name: "Library" });

const pdf: LibraryEntry = {
  id: "maastricht",
  title: "Maastricht",
  author: null,
  pages: 3,
  format: "pdf",
  path: "/books/maastricht.pdf",
  missing: false,
  addedAt: 1,
  lastOpenedAt: 2,
  encrypted: false,
};

/** A mounted shell holding one document, with every read the viewer and providers make. */
function shellWithDocument(): FakeBackend {
  const fake = installFakeBackend();
  fake.on("list_library", () => [pdf]);
  fake.on("get_app_state", () => null);
  fake.on("set_app_state", () => null);
  fake.on("plugin:window|is_fullscreen", () => false);
  fake.on("list_annotations", () => []);
  fake.on("list_form_fields", () => []);
  fake.on("redact_marks", () => []);
  fake.on("get_index_status", () => null);
  fake.on("get_index_trace_path", () => "/tmp/index.log");
  fake.on("get_page_text_runs", () => []);
  fake.on("get_document_page_count", () => 3);
  fake.on("get_document_page_render", () => ({
    page: 0,
    width: 612,
    height: 792,
    pngBase64: "",
  }));
  fake.on("compress_availability", () => null);
  fake.on("get_signature_badge", () => ({
    badge: "unsigned",
    signer: null,
    signedAt: null,
    coversWholeDocument: false,
    modifiedSinceSigned: false,
    trust: "not checked",
    detail: null,
  }));
  fake.on("list_signing_certificates", () => ({ certificates: [], skipped: [] }));
  fake.on("list_trust_anchors", () => []);
  fake.on("list_trust_crls", () => []);
  return fake;
}

/** Opens the document through the row a user actually clicks. */
async function openDocument() {
  fireEvent.click(await within(library()).findByText("Maastricht"));
  await waitFor(() =>
    expect(screen.getByRole("region", { name: "Editing tools" })).toBeInTheDocument(),
  );
}

/** The editor pane section: the one chrome block that sits above the page. */
const pane = () => screen.getByRole("region", { name: "Editing tools" });

/** The tool-settings region the panel host lives in (P3.7.1). */
const settings = () => screen.getByRole("region", { name: "Tool settings" });

/**
 * The chrome bands above the page, in order.
 *
 * Bands are the pane's direct element children that take layout space. Confirm dialogs and
 * status/alert lines are not bands: they are transient and none is present with nothing to
 * confirm. Everything else is a row stacked above the viewer.
 */
function bands(): Element[] {
  const transient = new Set(["dialog", "status", "alert"]);
  return Array.from(pane().children).filter(
    (el) => !transient.has(el.getAttribute("role") ?? ""),
  );
}

/** The stated bound: two chrome bands, the tool-settings region and the actions row. */
const CHROME_BANDS = 2;

/**
 * Everything in the content column above the pane (D-1b).
 *
 * `bands()` reads only the pane's children, so a settings surface mounted one level up — a
 * sibling of the pane inside `.content`, which is exactly where `App` mounts document-level
 * chrome — displaces the page while staying invisible to every `bands()` assertion. This walks
 * the column instead: each element before the pane, minus the transient status/alert/dialog
 * lines `bands()` also skips. A surface here is the same 470 px defect by position.
 */
function abovePane(): string[] {
  const column = pane().parentElement;
  if (!column) throw new Error("the pane has no parent column");
  const transient = new Set(["dialog", "status", "alert"]);
  const named: string[] = [];
  for (const el of Array.from(column.children)) {
    if (el === pane()) break;
    if (transient.has(el.getAttribute("role") ?? "")) continue;
    named.push(el.getAttribute("aria-label") ?? el.className ?? el.tagName);
  }
  return named;
}

describe("P3.7.6: the page is not displaced while no tool is chosen", () => {
  it("stacks exactly two chrome bands above the page, and no tool's settings", async () => {
    backend = shellWithDocument();
    render(<Root />);
    await openDocument();

    const chrome = bands();
    expect(chrome).toHaveLength(CHROME_BANDS);
    // Named, in order, so a third band fails with the name of what appeared rather than a count.
    expect(chrome[0]).toHaveAccessibleName("Tool settings");
    expect(chrome[1]).toHaveAccessibleName("Document actions");

    // The tool-settings region is a statement of the rail's mode, not a settings surface, when
    // nothing is chosen: it says Select and owns no fieldset. This is the stable region S2.3
    // built, and the difference between it and the always-on column P3.7 deletes.
    expect(within(settings()).getByText("Select")).toBeInTheDocument();
    expect(within(settings()).queryByRole("group")).toBeNull();

    // The row's core assertion: no tool's settings block is a band above the page. The "Edit text"
    // picker used to be exactly this, a fieldset stacked above the viewer with no tool chosen.
    const fieldsets = Array.from(pane().children).filter((el) => el.tagName === "FIELDSET");
    expect(
      fieldsets.map((el) => el.textContent?.slice(0, 40)),
      "a tool's settings fieldset is mounted as a band above the page with no tool chosen",
    ).toEqual([]);
  });

  it("puts the viewer immediately after the pane's chrome, not below a settings stack", async () => {
    backend = shellWithDocument();
    render(<Root />);
    await openDocument();

    const view = document.querySelector(".document-view");
    expect(view, "the page area must exist as the row the pane precedes").not.toBeNull();

    // The viewer's top edge is the content top plus the chrome above it, so the page is not
    // displaced iff the viewer is the very next element after the pane. An always-mounted
    // fieldset between them is the 470 px defect, and it fails here by position.
    expect(view!.previousElementSibling).toBe(pane());

    // The last band is the actions row: nothing trails the two bands before the page.
    const chrome = bands();
    expect(chrome[chrome.length - 1]).toHaveAccessibleName("Document actions");
  });

  it("keeps a summoned tool inside the panel host rather than adding a band above the page", async () => {
    backend = shellWithDocument();
    render(<Root />);
    await openDocument();

    // Choose Organize from its card, the way a user reaches a tool.
    fireEvent.click(screen.getByRole("tab", { name: /all tools/i }));
    const grid = screen.getByRole("list", { name: "Tool catalogue" });
    fireEvent.click(within(grid).getByRole("button", { name: "Organize pages" }));
    await waitFor(() =>
      expect(screen.getByRole("region", { name: "Organize pages" })).toBeInTheDocument(),
    );

    // The tool's settings render *inside* the one tool-settings band; they do not add a second
    // band above the page. That is the difference between a launcher and a scrollbar, and it is
    // what stops the column re-forming as one fieldset per tool.
    expect(settings().contains(screen.getByRole("region", { name: "Organize pages" }))).toBe(true);
    expect(bands()).toHaveLength(CHROME_BANDS);
    expect(
      Array.from(pane().children).filter((el) => el.tagName === "FIELDSET"),
    ).toEqual([]);
  });

  it("leaves nothing in the content column above the pane, where bands() cannot look", async () => {
    backend = shellWithDocument();
    render(<Root />);
    await openDocument();

    // The precondition: the pane really is a child of `.content`, so walking its siblings is a
    // walk over the column a user scrolls. A helper that threw here would be measuring nothing.
    expect(pane().parentElement).toBe(document.querySelector(".content"));

    // The column above the pane is where `App` mounts document-level chrome (the signature badge,
    // the protect/sign actions, the indexing line). None of those is a *settings* surface, and none
    // takes layout space above the page the way a tool's fieldset did. The transient status/alert
    // lines `IndexingIndicator` renders are exempt, exactly as `bands()` exempts them.
    expect(
      abovePane(),
      "a settings surface is mounted in the content column above the pane, where bands() cannot see it",
    ).toEqual([]);
  });
});
