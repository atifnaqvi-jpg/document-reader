/**
 * P3.7d D-2: hiding the side panels must not take the tool catalogue away.
 *
 * ## The defect this row exists for
 *
 * "Hide side panels" is focus mode, and it is a *reading* choice. `docs/UX-DESIGN.md` §2.1 scopes
 * it to the Library sidebar, the Search sidebar and the metadata block — nothing else — because
 * those are reference material beside the page being read. Two things nevertheless stood between
 * the user and the tools in focus mode:
 *
 * 1. **The panel was styled away.** `.workspace.chrome-hidden .tools-panel { display: none }` was
 *    added with S1.2, so the `All tools` tab and the Menu item both set `toolsPanelOpen`, the panel
 *    rendered — and the browser did not paint it. A control that succeeds while its result is
 *    invisible is the P3.4 class: present in the DOM, absent to the user.
 * 2. **No test hid the panels and then opened the catalogue**, so nothing could have caught it.
 *
 * ## What this file proves, and what it deliberately cannot
 *
 * This mounts the app, turns focus mode on the way a user does, and then opens the catalogue and
 * summons a tool. That is the *reachability* half: the entry point still exists and still works in
 * focus mode. It cannot prove the panel is *painted*, because jsdom has no layout engine and vitest
 * stubs `App.css`, so `display: none` is invisible from here. The visibility half is the stylesheet
 * guard in `src-tauri/tests/app_css_chrome.rs`
 * (`the_focus_mode_still_hides_the_panes_but_not_the_tool_panel`), which reads the rule that was the
 * actual defect. Two halves of one bug; neither implies the other.
 *
 * ## The mutations each case is written against
 *
 * - Remove the Menu's `All tools` item (D-1's route back, which is the catalogue's only entry point
 *   once the tab strip is out of reach) → the first case cannot find it and dies. This is the
 *   plan's stated mutation: "hide the only remaining entry point → the assertion dies."
 * - Let the Menu item open the panel but not restore/select its tab → the panel still appears, so
 *   this file would pass; that is D-1's guard (`App.all-tools-restore.test.tsx`), not this one.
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

const library = () => screen.getByRole("complementary", { name: "Library" });
const panel = () => screen.queryByRole("complementary", { name: "All tools panel" });
const settings = () => screen.getByRole("region", { name: "Tool settings" });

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

/** Opens the library document through the row a user clicks. */
async function openDocument() {
  fireEvent.click(await within(library()).findByText("Maastricht"));
  await waitFor(() => expect(screen.getByLabelText("Page number")).toBeInTheDocument());
}

/** Turns focus mode on through the Menu, the way the View menu exposes it. */
function hideSidePanels() {
  fireEvent.click(screen.getByRole("button", { name: "Menu" }));
  fireEvent.click(screen.getByRole("menuitem", { name: "Hide side panels" }));
}

describe("P3.7d D-2: the tool catalogue is reachable with the side panels hidden", () => {
  it("opens the catalogue from the Menu in focus mode and summons a tool", async () => {
    backend = shellWithDocument();
    render(<Root />);
    await openDocument();

    hideSidePanels();

    // Precondition, asserted rather than assumed: focus mode is really on. Without this the case
    // could pass through a Menu that never hid anything, which is not the state under test.
    const workspace = document.querySelector(".workspace");
    expect(workspace?.classList.contains("chrome-hidden")).toBe(true);

    // The catalogue's route is the Menu, which focus mode does not hide. (The tab strip is the
    // other route and also survives, but the Menu is the one a stranded user reaches for.)
    fireEvent.click(screen.getByRole("button", { name: "Menu" }));
    fireEvent.click(await screen.findByRole("menuitem", { name: "All tools" }));

    // The catalogue is open...
    await waitFor(() => expect(panel()).toBeInTheDocument());
    const grid = within(panel()!).getByRole("list", { name: "Tool catalogue" });
    expect(grid).toBeInTheDocument();

    // ...and a tool can be summoned from it, not merely browsed. This is the "and a tool summoned"
    // half of the acceptance: a catalogue whose cards do nothing would satisfy "it opened".
    fireEvent.click(within(grid).getByRole("button", { name: "Organize pages" }));
    await waitFor(() =>
      expect(screen.getByRole("region", { name: "Organize pages" })).toBeInTheDocument(),
    );
    expect(within(settings()).getByText("Organize pages")).toBeInTheDocument();

    // The document is still there: focus mode hid the panes, not the page, and summoning a tool
    // did not replace it.
    expect(screen.getByRole("heading", { name: "Maastricht" })).toBeInTheDocument();
  });
});
