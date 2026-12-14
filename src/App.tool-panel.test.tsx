/**
 * P3.7.1: the panel host renders the *active* tool's settings, and nothing else.
 *
 * ## The defect this row exists for
 *
 * `EditorPane` still stacked eight always-mounted fieldsets above the viewer; the page did not
 * begin until ~470 px down at 200% zoom (1.6.2 hand test). The catalogue's cards scrolled to
 * those sections rather than opening anything, so reachability passed while nothing was summoned.
 * The ruling is that **every tool owns its panel**: settings open beside the page and the page is
 * never displaced by a tool that is not in use.
 *
 * ## What this row is and is not
 *
 * P3.7.1 builds the *host* — one mount point, chosen by the active tool — and proves it with the
 * two settings components that exist today: the annotation style controls and `OrganizePanel`.
 * Moving the remaining groups (pages/export, redact, fill & sign) is P3.7.3 and P3.7.4. What this
 * case pins is the host's defining property: with no tool chosen there are no settings, and with a
 * tool chosen there is **that tool's** settings and no other tool's.
 *
 * ## Why it mounts the real application and clicks
 *
 * The P3.4 defect class is a surface that passes its own tests and is imported by nothing. "The
 * panel renders the tool the user chose" is a statement about two objects in the mounted shell, so
 * this drives `Root`, opens a document, opens the catalogue through the tab a user clicks, and
 * chooses the card. Neither the choice nor the panel is asserted against source text.
 *
 * ## The mutations this is written against
 *
 * 1. Render every tool's settings regardless of the active tool → the "and nothing else" assertions
 *    die (the style controls appear beside Organize's, which is the exact defect of the eight-fieldset
 *    column).
 * 2. Leave `OrganizePanel` mounted unconditionally in the document column → the "no tool chosen shows
 *    no settings" precondition dies (Organize is on screen before anything is chosen).
 * 3. Make the catalogue card a no-op → the "choosing organize renders Organize's settings" case dies
 *    at its first `waitFor`.
 */

import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, describe, expect, it } from "vitest";
import { Root } from "./root";
import { RAIL_MODES } from "./components/ToolRail";
import { installFakeBackend, type FakeBackend } from "./test/tauri";
import type { LibraryEntry } from "./api/types";

let backend: FakeBackend | null = null;

// Home lists recent document titles too, so a library click is scoped to the sidebar.
const library = () => screen.getByRole("complementary", { name: "Library" });

afterEach(() => {
  backend?.teardown();
  backend = null;
});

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
  fake.on("get_document_page_count", () => 3);
  fake.on("get_document_page_render", () => ({
    page: 0,
    width: 612,
    height: 792,
    pngBase64: "",
  }));
  fake.on("compress_availability", () => null);
  return fake;
}

/** Opens the library document through the row a user actually clicks. */
async function openDocument() {
  fireEvent.click(await within(library()).findByText("Maastricht"));
  await waitFor(() => expect(screen.getByLabelText("Page")).toBeInTheDocument());
}

/** The panel region, by the accessible name S2.3 gave it. */
const settings = () => screen.getByRole("region", { name: "Tool settings" });

/**
 * Organize's own settings surface, searched across the **whole document**, not just the panel.
 *
 * The row's rule is "no tool renders itself outside the host". Scoping this to the panel would
 * miss the exact defect P3.7 deletes: a second, unconditional mount in the document column. So
 * this asks the whole screen, and the cases assert it is absent with no tool chosen and present
 * exactly once when organise is.
 */
const organizeAnywhere = () => screen.queryByRole("region", { name: "Organize pages" });

/** The catalogue grid, by the accessible name given to its `<ul>`. */
const grid = () => screen.getByRole("list", { name: "Tool catalogue" });

/** Chooses one variant from a rail mode's dropdown, the way a user reaches a tool. */
function chooseVariant(modeLabel: string, variantLabel: string) {
  fireEvent.click(screen.getByRole("button", { name: `${modeLabel} variants` }));
  fireEvent.click(screen.getByRole("menuitemradio", { name: variantLabel }));
}

describe("P3.7.1: the panel host shows the active tool's settings and nothing else", () => {
  it("with no tool chosen, names the mode and offers no settings", async () => {
    backend = shellWithDocument();
    render(<Root />);
    await openDocument();

    // The panel is a stable region: it says Select before anything is chosen.
    expect(within(settings()).getByText("Select")).toBeInTheDocument();
    // And it offers no tool's settings. A fieldset mounted unconditionally above the page would
    // fail here, which is the defect P3.7 exists to remove.
    expect(within(settings()).queryByLabelText("Colour")).toBeNull();
    // Nor does any tool render itself outside the host: Organize is absent screen-wide, not merely
    // absent from the panel. An unconditional column mount of its settings is the exact defect.
    expect(organizeAnywhere()).toBeNull();
  });

  it("choosing organize renders Organize's settings and no other tool's", async () => {
    backend = shellWithDocument();
    render(<Root />);
    await openDocument();

    // Precondition, asserted rather than assumed: Organize's settings are not on screen at all
    // before the choice. Without this the case would pass if they were always mounted somewhere.
    expect(organizeAnywhere()).toBeNull();

    fireEvent.click(screen.getByRole("tab", { name: /all tools/i }));
    fireEvent.click(
      within(grid()).getByRole("button", { name: "Organize pages" }),
    );

    await waitFor(() => expect(organizeAnywhere()).toBeInTheDocument());

    // Exactly one: the host renders it, and nothing else renders a second copy in the column. Two
    // would mean the settings have two homes and the page is displaced by one of them again.
    expect(screen.getAllByRole("region", { name: "Organize pages" })).toHaveLength(1);

    // Organize's four settings groups, named by the legends a user reads.
    for (const legend of [
      "Insert pages from another document",
      "Combine documents",
      "Crop the selected pages",
      "Page numbering",
    ]) {
      expect(within(settings()).getByText(legend), legend).toBeInTheDocument();
    }

    // "And nothing else": the annotation style controls belong to a tool the user did not choose,
    // so they must not appear beside Organize's settings. This is the assertion a mutant that
    // renders every tool's settings kills.
    expect(within(settings()).queryByLabelText("Colour")).toBeNull();
    expect(within(settings()).queryByLabelText("Opacity")).toBeNull();

    // A tool owns its panel; it does not displace the page. The document stays mounted beside it.
    expect(screen.getByRole("heading", { name: "Maastricht" })).toBeInTheDocument();
  });

  it("choosing an annotation tool shows its style settings and hides organize", async () => {
    backend = shellWithDocument();
    render(<Root />);
    await openDocument();

    // Put Organize in the panel first, so the next assertion is a real transition rather than a
    // claim about a state that was never occupied.
    fireEvent.click(screen.getByRole("tab", { name: /all tools/i }));
    fireEvent.click(within(grid()).getByRole("button", { name: "Organize pages" }));
    await waitFor(() => expect(organizeAnywhere()).toBeInTheDocument());

    // Exactly one: the host renders it, and nothing else renders a second copy in the column. Two
    // would mean the settings have two homes and the page is displaced by one of them again.
    expect(screen.getAllByRole("region", { name: "Organize pages" })).toHaveLength(1);

    chooseVariant("Comment", "Highlight");

    // The panel is one tool's settings at a time: choosing an annotation tool replaces Organize's
    // settings rather than adding to them, and shows the style the chosen variant draws with.
    expect(organizeAnywhere()).toBeNull();
    expect(within(settings()).getByLabelText("Colour")).toBeInTheDocument();

    // The set of mode labels the rail exposes, read so a reordered rail cannot quietly retarget the
    // helper above without this test noticing (it would throw in `chooseVariant`).
    expect(RAIL_MODES.flatMap((mode) => mode.variants.map((variant) => variant.label))).toContain(
      "Highlight",
    );
  });
});
