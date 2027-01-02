/**
 * P3.7.4: Redact and Fill & Sign are tool-owned panels, not always-on columns.
 *
 * ## The defect this row exists for
 *
 * `App` mounted both `RedactPanel` and `FillSignPanel` unconditionally beside the page, no matter
 * what the user was doing. Redaction's mark list, its search field and its destructive Apply, and
 * Fill & Sign's signature-type choice and placement toggle, were permanently stacked over the
 * document. Together with the fieldsets P3.7.1-P3.7.3 moved, that is the column that pushed the page
 * ~470 px down at 200% zoom (1.6.2 hand test). A card that scrolls to a permanently mounted panel
 * is not a launcher -- the P3.4 class once more.
 *
 * ## What moves, and what stays a modal
 *
 * Both tools already draw on the page, so their *settings* belong beside the drawing: Redact's
 * mark-building controls (start marking, find text, the mark list) and Fill & Sign's signature type
 * and placement toggle. The destructive act stays explicit -- Apply is still its own press, not a
 * side effect of choosing the tool (the row's "confirmation stays a modal" holds in the sense that
 * applying is never inlined into merely opening the panel).
 *
 * ## Why this mounts the application and clicks
 *
 * Same reason as P3.7.1-P3.7.3: "the panel renders the tool the user chose" is a statement about two
 * objects in the mounted shell. A source-text assertion would pass on a component this file never
 * mounts, which is exactly how the P3.4 surfaces shipped invisible. So this drives `Root`, opens a
 * document through the library row, opens the catalogue through the tab, and clicks the card.
 *
 * ## The mutations this is written against
 *
 * 1. Leave `RedactPanel` or `FillSignPanel` mounted unconditionally in the document column -> every
 *    case dies on the screen-wide absence precondition.
 * 2. Make the `Redact a PDF` or `Fill & Sign` card a no-op -> the summoning case dies when its
 *    control never appears.
 * 3. Delete a moved control while moving it -> the capability assertion fails by the control's
 *    label, so a move that silently lost a capability fails by name rather than passing on
 *    "a panel mounted".
 * 4. Let the rail's Redact icon configure the page without opening its panel -> the rail case dies,
 *    because the mark-building controls would be unreachable from where the user is.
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
  fake.on("get_page_text_runs", () => []);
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

/** Opens the document through the row a user actually clicks. */
async function openDocument() {
  fireEvent.click(await within(library()).findByText("Maastricht"));
  await waitFor(() => expect(screen.getByLabelText("Page number")).toBeInTheDocument());
}

/** The panel region, by the accessible name S2.3 gave it. */
const settings = () => screen.getByRole("region", { name: "Tool settings" });

/** The catalogue grid, by the accessible name given to its `<ul>`. */
const grid = () => screen.getByRole("list", { name: "Tool catalogue" });

/** Opens the catalogue through the tab a user clicks. */
function openCatalogue() {
  fireEvent.click(screen.getByRole("tab", { name: /all tools/i }));
}

/**
 * Redact's mark-building controls, searched across the **whole document**, not just the panel.
 *
 * The row's rule is "no tool renders itself outside the host". A second, unconditional mount in the
 * document column is exactly the always-on panel P3.7 deletes, so this asks the whole screen; the
 * cases assert absence with no tool chosen and presence exactly once when redact is.
 */
const redactHeading = () => screen.queryByRole("heading", { name: "Redact" });
const startMarking = () => screen.queryByRole("button", { name: /start marking/i });

/** Fill & Sign's placement control, by the label only its panel carries. */
const placeSignature = () => screen.queryByRole("button", { name: /place a signature/i });

describe("P3.7.4: Redact and Fill & Sign own their panels", () => {
  it("with no tool chosen, mounts neither panel's settings", async () => {
    backend = shellWithDocument();
    render(<Root />);
    await openDocument();

    // The document and its editor are open, but no tool is summoned, so neither tool's settings
    // may be. This is the precondition a re-mounted column kills.
    expect(screen.queryByRole("region", { name: "Editing tools" })).not.toBeNull();
    expect(redactHeading()).toBeNull();
    expect(startMarking()).toBeNull();
    expect(placeSignature()).toBeNull();
    // Named controls, not merely the panel: a fieldset split could leave one control behind.
    expect(screen.queryByLabelText(/find text/i)).toBeNull();
    expect(screen.queryByRole("radio", { name: /typed/i })).toBeNull();
    expect(within(settings()).getByText("Select")).toBeInTheDocument();
  });

  it("choosing Redact a PDF renders its mark-building controls and nothing else", async () => {
    backend = shellWithDocument();
    render(<Root />);
    await openDocument();

    // Precondition, asserted: the panel is not on screen at all before the choice.
    expect(redactHeading()).toBeNull();

    openCatalogue();
    fireEvent.click(within(grid()).getByRole("button", { name: "Redact a PDF" }));

    await waitFor(() => expect(redactHeading()).toBeInTheDocument());

    // Exactly one: the host renders it and nothing else renders a second copy in the column.
    expect(screen.getAllByRole("heading", { name: "Redact" })).toHaveLength(1);

    // Every mark-building capability the panel had, by the label a user reads. A move that dropped
    // one fails here by name.
    expect(within(settings()).getByRole("button", { name: /start marking/i })).toBeInTheDocument();
    expect(within(settings()).getByLabelText(/find text/i)).toBeInTheDocument();
    expect(within(settings()).getByRole("button", { name: /mark all/i })).toBeInTheDocument();
    // Apply is still its own destructive press, disabled with no marks pending -- the row's
    // "confirmation stays a modal" is the same guarantee that applying is never inlined.
    expect(within(settings()).getByRole("button", { name: /apply 0 marks/i })).toBeDisabled();

    // "And nothing else": the Fill & Sign tool was not chosen, so none of its controls are here.
    expect(placeSignature()).toBeNull();
    expect(within(settings()).queryByRole("radio", { name: /typed/i })).toBeNull();

    // A tool owns its panel; it does not displace the document.
    expect(screen.getByRole("heading", { name: "Maastricht" })).toBeInTheDocument();
  });

  it("choosing Fill & Sign renders its settings and nothing else", async () => {
    backend = shellWithDocument();
    render(<Root />);
    await openDocument();
    expect(placeSignature()).toBeNull();

    openCatalogue();
    fireEvent.click(within(grid()).getByRole("button", { name: "Fill & Sign" }));
    await waitFor(() => expect(placeSignature()).toBeInTheDocument());

    // Exactly one, and the disclosure that makes the tool honest is carried with it.
    expect(screen.getAllByRole("button", { name: /place a signature/i })).toHaveLength(1);
    expect(within(settings()).getByRole("radio", { name: /drawn/i })).toBeInTheDocument();
    expect(within(settings()).getByRole("radio", { name: /typed/i })).toBeInTheDocument();
    expect(within(settings()).getByText(/not a digital signature/i)).toBeInTheDocument();

    // The redact tool was not chosen; its destructive controls are not on screen.
    expect(redactHeading()).toBeNull();
    expect(startMarking()).toBeNull();

    // The document stays mounted beside the tool's panel.
    expect(screen.getByRole("heading", { name: "Maastricht" })).toBeInTheDocument();
  });

  it("one panel at a time: summoning Fill & Sign replaces Redact's panel", async () => {
    backend = shellWithDocument();
    render(<Root />);
    await openDocument();

    openCatalogue();
    fireEvent.click(within(grid()).getByRole("button", { name: "Redact a PDF" }));
    await waitFor(() => expect(redactHeading()).toBeInTheDocument());

    // Open the catalogue again (the card closes it) and choose the other tool.
    openCatalogue();
    fireEvent.click(within(grid()).getByRole("button", { name: "Fill & Sign" }));
    await waitFor(() => expect(placeSignature()).toBeInTheDocument());

    // One tool owns the panel; choosing a second replaces the first rather than stacking two.
    expect(redactHeading()).toBeNull();
    expect(startMarking()).toBeNull();
  });

  it("the rail's Redact icon opens the same panel and yields the page mode to it", async () => {
    backend = shellWithDocument();
    render(<Root />);
    await openDocument();

    // An annotation tool owns the page first, so this is a real transition.
    fireEvent.click(screen.getByRole("button", { name: "Comment variants" }));
    fireEvent.click(screen.getByRole("menuitemradio", { name: "Highlight" }));
    expect(within(settings()).getByLabelText("Colour")).toBeInTheDocument();

    fireEvent.click(screen.getByRole("button", { name: "Redact" }));

    // The redaction panel is reachable from the rail without leaving the document, and it is the
    // one place its mark-building controls live. The rail icon is the mode switch, so it arms
    // marking as it always did -- the panel then shows "Stop marking" and the mark list it builds.
    await waitFor(() => expect(redactHeading()).toBeInTheDocument());
    expect(screen.getAllByRole("heading", { name: "Redact" })).toHaveLength(1);
    expect(within(settings()).getByRole("button", { name: /stop marking/i })).toBeInTheDocument();
    expect(within(settings()).getByLabelText(/find text/i)).toBeInTheDocument();

    // The annotation tool yielded: one tool is in force, not two. `aria-pressed` on the rail's
    // Redact icon reports the mark mode, which the panel's own Start marking control also drives.
    expect(screen.getByRole("button", { name: "Redact" })).toHaveAttribute("aria-pressed", "true");
    expect(screen.getByRole("button", { name: "Comment" })).toHaveAttribute(
      "aria-pressed",
      "false",
    );
    expect(within(settings()).queryByLabelText("Colour")).toBeNull();
  });
});
