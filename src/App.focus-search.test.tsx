/**
 * P3.7d D-4: the `Find text` card must not succeed while its column stays invisible.
 *
 * ## The defect this row exists for
 *
 * Two rulings meet here and neither is wrong on its own:
 *
 * - **D-3 (option (b)):** the search column is kept and the catalogue's `Find text` card becomes
 *   its launcher — choosing the card sets `searchOpen`, and the reachability guard proves it.
 * - **D-2 / `docs/UX-DESIGN.md` §2.1:** focus mode ("Hide side panels") hides the Library, the
 *   Search column and the metadata block, and the stylesheet guard proves that rule is intact.
 *
 * Put together, in focus mode the card still runs, `searchOpen` goes true, the column mounts in
 * the DOM — and `.workspace.chrome-hidden .search-sidebar { display: none }` paints nothing. That
 * is the D-2 defect one surface over: a control that succeeds while its result is absent to the
 * user. The catalogue is reachable in focus mode (D-2's whole point), so its cards must work there.
 *
 * ## The fix this file holds
 *
 * A surface the user explicitly asks for must become visible. Choosing `Find text` while the side
 * panels are hidden restores the chrome, exactly as Menu → "Show side panels" would: `UX-DESIGN.md`
 * §2.1 keeps its literal meaning (focus mode hides the search column) while the card stops being a
 * dead control. Other cards need no such step — their tool panel is not hidden in focus mode (D-2).
 *
 * ## Why the chrome class is the assertion, and what jsdom cannot see
 *
 * vitest stubs `App.css` and jsdom has no layout engine, so a mounted test sees the column in the
 * tree whether or not a browser would paint it. The column's presence therefore proves only that
 * `searchOpen` flipped — which the defect already does. The load-bearing assertion is the state
 * that drives the stylesheet: `.workspace` must no longer carry `chrome-hidden` once the card is
 * chosen. The stylesheet half itself (focus mode hides the column) is `app_css_chrome.rs`'s.
 *
 * ## The mutations each case is written against
 *
 * - Remove the chrome restore from the `search` arm (`App.tsx`) → the first case fails on the
 *   remaining `chrome-hidden` class, naming the card by id.
 * - Restore the chrome unconditionally (`toggleChrome()` outside the `chromeHidden` guard) → the
 *   second case fails, because choosing the card from a normal reading session would hide the
 *   panes. The two cases are a pair for exactly that reason.
 */

import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, describe, expect, it } from "vitest";
import { Root } from "./root";
import { installFakeBackend, type FakeBackend } from "./test/tauri";

let backend: FakeBackend | null = null;

afterEach(() => {
  backend?.teardown();
  backend = null;
});

const searchColumn = () => screen.queryByRole("complementary", { name: "Search" });
const workspace = () => document.querySelector(".workspace") as HTMLElement;

/** A mounted shell with no document: `Find text` is a library-wide card and needs none. */
function shell(): FakeBackend {
  const fake = installFakeBackend();
  fake.on("list_library", () => []);
  fake.on("get_app_state", () => null);
  fake.on("set_app_state", () => null);
  fake.on("plugin:window|is_fullscreen", () => false);
  fake.on("get_index_trace_path", () => "");
  fake.on("get_index_status", () => null);
  return fake;
}

function openCatalogue() {
  fireEvent.click(screen.getByRole("button", { name: "☰ Menu" }));
  fireEvent.click(screen.getByRole("menuitem", { name: "All tools" }));
}

function chooseFindText() {
  const panel = screen.getByRole("complementary", { name: "All tools panel" });
  const grid = within(panel).getByRole("list", { name: "Tool catalogue" });
  fireEvent.click(within(grid).getByRole("button", { name: "Find text" }));
}

describe("P3.7d D-4: choosing Find text in focus mode reveals the column it opens", () => {
  it("restores the chrome when the card is chosen while the side panels are hidden", async () => {
    backend = shell();
    render(<Root />);

    // Precondition: the column is mounted by default (D-3) and its own close control removes it,
    // so "the card re-opens it" is a real assertion rather than an always-mounted column.
    await waitFor(() => expect(searchColumn()).toBeInTheDocument());
    fireEvent.click(screen.getByRole("button", { name: "Close Search" }));
    expect(searchColumn()).toBeNull();

    // Focus mode on, the way a user turns it on. The column is hidden from here on, both in the
    // DOM state under test and (by the stylesheet, D-2) to the user.
    fireEvent.click(screen.getByRole("button", { name: "☰ Menu" }));
    fireEvent.click(screen.getByRole("menuitem", { name: "Hide side panels" }));
    expect(workspace().classList.contains("chrome-hidden")).toBe(true);

    // The catalogue is reachable in focus mode (D-2's route), so its cards must work there.
    openCatalogue();
    const panel = await screen.findByRole("complementary", { name: "All tools panel" });
    expect(panel).toBeInTheDocument();
    chooseFindText();

    // The card opened the column...
    expect(searchColumn()).toBeInTheDocument();
    // ...and it is visible: focus mode no longer hides it. This is the assertion the defect fails;
    // without it the case would pass on the column merely being mounted inside a hidden pane.
    expect(workspace().classList.contains("chrome-hidden")).toBe(false);
  });

  it("leaves a normal reading session alone when the card is chosen", async () => {
    backend = shell();
    render(<Root />);

    await waitFor(() => expect(searchColumn()).toBeInTheDocument());
    fireEvent.click(screen.getByRole("button", { name: "Close Search" }));
    expect(searchColumn()).toBeNull();

    openCatalogue();
    await screen.findByRole("complementary", { name: "All tools panel" });
    chooseFindText();

    expect(searchColumn()).toBeInTheDocument();
    // Choosing a tool is not a reason to hide the panes the user can already see; only the
    // focus-mode case above needs the restore. An unconditional `toggleChrome()` dies here.
    expect(workspace().classList.contains("chrome-hidden")).toBe(false);
  });
});
