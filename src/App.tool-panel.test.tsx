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
  await waitFor(() => expect(screen.getByLabelText("Page number")).toBeInTheDocument());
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

    // Organize's five settings groups, named by the legends a user reads.
    for (const legend of [
      "Rotate or delete a page",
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

/**
 * P3.7.2: organize is reachable from **both** surfaces that name a tool — its catalogue card and
 * the rail's Organize icon — and both open the same single panel.
 *
 * The card path landed with P3.7.1. The row's open work is the rail icon: before this, organize
 * could be reached only by opening the catalogue, so a user working on a document had no way to
 * get to it from where they were. The acceptance is a statement about the mounted shell, so this
 * drives `Root` and presses the control a user presses.
 *
 * The mutations this is written against:
 * 1. Re-mount `OrganizePanel` unconditionally in the column → the "no tool chosen shows no
 *    settings" precondition dies, exactly as in P3.7.1 (the absence must be screen-wide).
 * 2. Give the rail icon no `onChooseTool` (a button that does nothing) → the first case dies when
 *    the panel never appears.
 * 3. Let organise open **without** yielding the page mode → the second case dies: the Comment
 *    group stays pressed while the panel configures Organize, so two tools claim to be in force.
 */
describe("P3.7.2: the rail's Organize icon summons the same panel as its card", () => {
  it("opens organize from the rail, and Select closes it", async () => {
    backend = shellWithDocument();
    render(<Root />);
    await openDocument();

    // Precondition, asserted: no tool is chosen, and no tool renders itself anywhere on screen.
    expect(organizeAnywhere()).toBeNull();
    expect(within(settings()).getByText("Select")).toBeInTheDocument();

    const organizeIcon = screen.getByRole("button", { name: "Organize" });
    expect(organizeIcon).toHaveAttribute("aria-pressed", "false");
    fireEvent.click(organizeIcon);

    await waitFor(() => expect(organizeAnywhere()).toBeInTheDocument());
    // One panel, not a second copy: the rail opens the tool's one home.
    expect(screen.getAllByRole("region", { name: "Organize pages" })).toHaveLength(1);
    expect(within(settings()).getByText("Organize pages")).toBeInTheDocument();
    // The same four groups the card opens -- the icon is a launcher for this panel, not a stub.
    for (const legend of [
      "Insert pages from another document",
      "Combine documents",
      "Crop the selected pages",
      "Page numbering",
    ]) {
      expect(within(settings()).getByText(legend), legend).toBeInTheDocument();
    }
    // The page stays mounted beside it: a tool owns its panel, it does not displace the document.
    expect(screen.getByRole("heading", { name: "Maastricht" })).toBeInTheDocument();
    // And the rail says which tool is in force, the same as a chosen annotation mode does.
    expect(screen.getByRole("button", { name: "Organize" })).toHaveAttribute(
      "aria-pressed",
      "true",
    );

    // Select returns to the document and closes the tool's settings.
    fireEvent.click(screen.getByRole("button", { name: "Select" }));
    expect(organizeAnywhere()).toBeNull();
    expect(within(settings()).getByText("Select")).toBeInTheDocument();
  });

  it("summoning organize yields the page mode to it, so only one tool is in force", async () => {
    backend = shellWithDocument();
    render(<Root />);
    await openDocument();

    // An annotation tool owns the page first, so this is a real transition rather than a claim
    // about a state that was never occupied.
    chooseVariant("Comment", "Highlight");
    expect(within(settings()).getByLabelText("Colour")).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Comment" })).toHaveAttribute(
      "aria-pressed",
      "true",
    );

    // Reach organize the **other** way this time -- its catalogue card -- so the yield is proved
    // for both summoning surfaces, not just the one the first case pressed.
    fireEvent.click(screen.getByRole("tab", { name: /all tools/i }));
    fireEvent.click(within(grid()).getByRole("button", { name: "Organize pages" }));
    await waitFor(() => expect(organizeAnywhere()).toBeInTheDocument());

    // The panel configures Organize and shows none of the annotation style controls.
    expect(within(settings()).getByText("Organize pages")).toBeInTheDocument();
    expect(within(settings()).queryByLabelText("Colour")).toBeNull();
    // The page mode yielded: no rail icon claims the page while the panel configures Organize.
    expect(screen.getByRole("button", { name: "Comment" })).toHaveAttribute(
      "aria-pressed",
      "false",
    );
    expect(screen.getByRole("button", { name: "Organize" })).toHaveAttribute(
      "aria-pressed",
      "true",
    );
  });
});
