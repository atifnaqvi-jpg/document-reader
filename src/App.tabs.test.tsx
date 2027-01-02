/**
 * P3.6 S1.1: the tab strip, mounted in the real application.
 *
 * ## What this asserts, and why it is an `App`-level test
 *
 * The design (`docs/P3.6a-UX-ARCHITECTURE-DESIGN.md` §2) says one tab strip carries a **fixed
 * Home tab**, a **closable `All tools` tab**, and **one closable tab per open document**. Three
 * claims, each of which a component test could satisfy while the shell never rendered the strip
 * at all — the P3.4 defect class, where `CompressDialog` existed and was imported by nothing. So
 * the test mounts `Root` (StrictMode, boundary, providers), clicks library rows the way a user
 * does, and counts what the user can see.
 *
 * ## The mutation this is written against
 *
 * Give Home a close control and the second test must die. It is written that way round on
 * purpose: the rule is not "Home is a tab", it is "Home has no close affordance", and only an
 * assertion about the absence of a control can tell the two apart.
 *
 * ## Why `role="tab"` rather than counting buttons
 *
 * A tab is not a button: it is a navigation surface whose accessible name may legitimately repeat
 * the document's title. Counting `button`s would collide with the library row of the same name and
 * force the strip's markup to be shaped around the test. The close control is a real `button`
 * inside the tab, which is also what lets the test ask "does *this* tab have one".
 */

import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, describe, expect, it } from "vitest";
import { Root } from "./root";
import { installFakeBackend, type FakeBackend } from "./test/tauri";
import type { LibraryEntry } from "./api/types";

let backend: FakeBackend | null = null;

// The library sidebar's landmark. Since S1.4 Home lists recent document titles too, a click on
// a library row must be scoped to the library to stay unambiguous.
const library = () => screen.getByRole("complementary", { name: "Library" });

afterEach(() => {
  backend?.teardown();
  backend = null;
});

const pdf = (id: string, title: string): LibraryEntry => ({
  id,
  title,
  author: null,
  pages: 3,
  format: "pdf",
  path: `/books/${id}.pdf`,
  missing: false,
  addedAt: 1,
  lastOpenedAt: 2,
  encrypted: false,
});

/** A mounted shell holding two documents, with every read the viewer and providers make. */
function shellWithTwoDocuments(): FakeBackend {
  const fake = installFakeBackend();
  fake.on("list_library", () => [pdf("lea", "LEA"), pdf("maastricht", "Maastricht")]);
  fake.on("get_app_state", () => null);
  fake.on("set_app_state", () => null);
  fake.on("plugin:window|is_fullscreen", () => false);
  fake.on("list_annotations", () => []);
  fake.on("list_form_fields", () => []);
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

/** Opens both library documents through the rows a user actually clicks. */
async function openBothDocuments() {
  fireEvent.click(await within(library()).findByText("LEA"));
  fireEvent.click(await within(library()).findByText("Maastricht"));
  await waitFor(() => expect(screen.getByLabelText("Page number")).toBeInTheDocument());
}

describe("App: the tab strip (P3.6 S1.1)", () => {
  it("shows a fixed Home tab and one closable tab per open document", async () => {
    backend = shellWithTwoDocuments();

    render(<Root />);
    await openBothDocuments();

    // Home, All tools, LEA, Maastricht. Four, and the arithmetic is the claim: a fixed Home plus
    // three closable surfaces (the catalogue and two documents).
    const tabs = await screen.findAllByRole("tab");
    expect(tabs).toHaveLength(4);

    // Home is one of them and it carries no close control -- the whole point of "fixed".
    const home = screen.getByRole("tab", { name: "Home" });
    expect(within(home).queryByRole("button")).toBeNull();

    // ...while the catalogue and both documents are closable. Scoped to the strip: the document
    // view now has its own closable pane (`Close Comments`, P3.6 S3.1), which is not a tab
    // control and must not be counted as one.
    const strip = screen.getByRole("tablist", { name: "Open tabs" });
    expect(within(strip).getAllByRole("button", { name: /^Close / })).toHaveLength(3);
    expect(screen.getByRole("button", { name: "Close All tools tab" })).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Close LEA" })).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Close Maastricht" })).toBeInTheDocument();
  });

  it("removes the All tools tab from the strip when it is closed", async () => {
    backend = shellWithTwoDocuments();

    render(<Root />);
    await openBothDocuments();

    fireEvent.click(screen.getByRole("button", { name: "Close All tools tab" }));

    // Gone from the strip, and the count follows: closing is not decoration.
    expect(screen.queryByRole("tab", { name: /all tools/i })).toBeNull();
    expect(screen.getAllByRole("tab")).toHaveLength(3);
    // The documents are untouched by the catalogue tab closing.
    expect(screen.getByRole("tab", { name: /LEA/ })).toBeInTheDocument();
    expect(screen.getByRole("tab", { name: /Maastricht/ })).toBeInTheDocument();
  });

  it("switches the document when a document tab is clicked", async () => {
    backend = shellWithTwoDocuments();

    render(<Root />);
    await openBothDocuments();

    // Maastricht was opened last, so it is the one on screen.
    expect(screen.getByRole("heading", { name: "Maastricht" })).toBeInTheDocument();

    fireEvent.click(screen.getByRole("tab", { name: /LEA/ }));

    // The viewer now shows LEA. A strip whose tabs only highlight would pass a count assertion
    // and still not be a tab strip; this is the assertion that it navigates.
    await waitFor(() =>
      expect(screen.getByRole("heading", { name: "LEA" })).toBeInTheDocument(),
    );
  });

  it("closes only the document whose tab was closed", async () => {
    backend = shellWithTwoDocuments();

    render(<Root />);
    await openBothDocuments();

    fireEvent.click(screen.getByRole("button", { name: "Close LEA" }));

    // The tab is gone...
    expect(screen.queryByRole("tab", { name: /LEA/ })).toBeNull();
    // ...but the document is still in the library, because closing a tab is not removal (D14).
    expect(within(library()).getByText("LEA")).toBeInTheDocument();
    // ...and the document the user was reading is still on screen.
    expect(screen.getByRole("heading", { name: "Maastricht" })).toBeInTheDocument();
    expect(screen.getByLabelText("Page number")).toBeInTheDocument();
  });
});
