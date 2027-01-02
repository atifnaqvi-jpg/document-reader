/**
 * P3.6 S2.3: the left panel configures; the rail changes the mode (design §1).
 *
 * ## The rule this pins
 *
 * The rail is the **mode switch** and the panel only configures the mode the rail put in
 * force. Two things follow, and both are statements about the running shell rather than about
 * a component:
 *
 *   1. switching a mode on the rail **updates the panel's contents** -- the panel names the
 *      mode/variant now in force and offers that tool's settings;
 *   2. the panel contains **no mode-switching control**. A panel that also lists the tools is
 *      the flat palette this step removes, and it leaves two surfaces able to change the mode,
 *      which is the structural defect the shell exists to delete.
 *
 * ## Why it mounts the real app
 *
 * The P3.4 defect class is a surface that passes its own tests and is imported by nothing. The
 * claim "the rail updates the panel" is about two objects in the mounted shell, so this drives
 * `Root` and reads the accessibility tree -- the same shape S1.2 and S1.4 use.
 *
 * ## The mutations this is written against
 *
 * 1. Hardcode the panel's label -> `follows the rail` dies.
 * 2. Put the tool buttons back in the panel -> `is not a mode switch` dies.
 * 3. Stop the rail writing the active tool -> both the panel label and its settings vanish,
 *    so every case here dies at the first assertion.
 */

import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, describe, expect, it } from "vitest";
import { Root } from "./root";
import { RAIL_MODES } from "./components/ToolRail";
import { installFakeBackend, type FakeBackend } from "./test/tauri";
import type { LibraryEntry } from "./api/types";

let backend: FakeBackend | null = null;

// The library sidebar's landmark. Home lists recent titles too, so library clicks are scoped.
const library = () => screen.getByRole("complementary", { name: "Library" });

/** The panel the rail configures. The accessible name is what distinguishes it from the rail. */
const settings = () => screen.getByRole("region", { name: "Tool settings" });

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

/** Opens the document through the row a user actually clicks, so the pane is mounted for real. */
async function openDocument() {
  fireEvent.click(await within(library()).findByText("Maastricht"));
  await waitFor(() => expect(screen.getByLabelText("Page number")).toBeInTheDocument());
}

/** The rail's mode group, by the mode's accessible name. */
const mode = (label: string) => screen.getByRole("group", { name: label });

/** Chooses one variant from a rail mode's dropdown, the way a user reaches a tool. */
function chooseVariant(modeLabel: string, variantLabel: string) {
  fireEvent.click(within(mode(modeLabel)).getByRole("button", { name: `${modeLabel} variants` }));
  fireEvent.click(screen.getByRole("menuitemradio", { name: variantLabel }));
}

/** Every label a mode-switching control could carry: the modes, the variants and Select/Redact. */
const MODE_SWITCH_LABELS = new Set<string>([
  "Select",
  "Redact",
  ...RAIL_MODES.map((entry) => entry.label),
  ...RAIL_MODES.flatMap((entry) => entry.variants.map((variant) => variant.label)),
]);

describe("P3.6 S2.3: the rail switches the mode and the panel follows it", () => {
  it("names the rail's mode in the panel, and updates when the rail changes it", async () => {
    backend = shellWithDocument();
    render(<Root />);
    await openDocument();

    // Nothing chosen yet: the panel says Select and offers no tool settings, because there is
    // no tool to configure.
    expect(within(settings()).getByText("Select")).toBeInTheDocument();
    expect(within(settings()).queryByLabelText("Colour")).toBeNull();

    chooseVariant("Comment", "Highlight");
    // The panel names the mode *and* the variant -- the rail's choice, not a private default.
    expect(within(settings()).getByText("Comment — Highlight")).toBeInTheDocument();
    // And it configures it: the comment tool has a colour, and an opacity its blob carries.
    expect(within(settings()).getByLabelText("Colour")).toBeInTheDocument();
    expect(within(settings()).getByLabelText("Opacity")).toBeInTheDocument();

    // Switching to a different mode changes the panel's contents rather than adding to them.
    chooseVariant("Draw", "Ink");
    expect(within(settings()).getByText("Draw — Ink")).toBeInTheDocument();
    expect(within(settings()).queryByText("Comment — Highlight")).toBeNull();
    // The draw tools carry no opacity field, so the panel must stop offering the control.
    expect(within(settings()).queryByLabelText("Opacity")).toBeNull();

    // The variant, not just the mode, is what the panel names: the rail's tick and the panel
    // agree about which tool a press on the page will use.
    chooseVariant("Comment", "Underline");
    expect(within(settings()).getByText("Comment — Underline")).toBeInTheDocument();
  });

  it("names Redact when the redaction mode owns the page", async () => {
    backend = shellWithDocument();
    render(<Root />);
    await openDocument();

    chooseVariant("Comment", "Highlight");
    expect(within(settings()).getByText("Comment — Highlight")).toBeInTheDocument();

    fireEvent.click(screen.getByRole("button", { name: "Redact" }));
    // P3.7.4: the rail's Redact icon now also summons the redact panel, which carries its own
    // "Redact" heading beside the panel's mode label -- so the name appears more than once, the
    // same as "Pages and export" and "Organize pages". The panel still names the mode the rail
    // put in force, which is what this case pins.
    expect(within(settings()).getAllByText("Redact").length).toBeGreaterThan(0);
    // Redaction is not an annotation tool, so there is nothing to style.
    expect(within(settings()).queryByLabelText("Colour")).toBeNull();
  });
});

describe("P3.6 S2.3: the panel is not a mode switch", () => {
  it("offers no control that names a mode or a variant", async () => {
    backend = shellWithDocument();
    render(<Root />);
    await openDocument();
    chooseVariant("Comment", "Highlight");

    const panel = settings();
    // Every control in the panel, by the roles that can carry a click: the flat palette this
    // step deletes was a row of `<button>`s named after the tools.
    const controls = [
      ...within(panel).queryAllByRole("button"),
      ...within(panel).queryAllByRole("menuitemradio"),
    ];
    const switching = controls
      .map((control) => control.textContent?.trim() ?? "")
      .filter((label) => MODE_SWITCH_LABELS.has(label));
    expect(
      switching,
      "the panel must not be able to change the mode; the rail is the only mode surface",
    ).toEqual([]);

    // The removal is total: the old palette's tool buttons are gone from the pane, not merely
    // renamed, so a user cannot reach a mode from anywhere but the rail.
    for (const label of ["Highlight", "Text box", "Ink", "Box", "Oval"]) {
      expect(screen.queryByRole("button", { name: label }), label).toBeNull();
    }
  });
});
