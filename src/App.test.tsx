/**
 * `App` renders. That is the whole claim, and before this file nothing made it (D10).
 *
 * ## Why this is worth a file of its own
 *
 * Every other frontend test mounts a component or a provider. None mounted `App`, so the
 * one component that composes the whole shell — providers, toolbar, library, viewer, the
 * error banner — had no test that would fail if it could not render. `App.select.test.ts`
 * is named for `App` but imports only a pure helper from it, and says so.
 *
 * The gap mattered: a user reported that placing a text box blanked the window, and the
 * suite was green throughout. A blank window is a render throw that unmounted the root, so
 * "does `App` render at all, with nothing to show" is the cheapest possible test of the one
 * symptom the user could actually see.
 *
 * ## What makes this a real render, and what it deliberately does not assert
 *
 * The backend is the project's fake IPC boundary, so `invoke.ts`'s argument mapping runs
 * for real and only the process boundary is faked. The library is empty, which is the
 * first-run shape and needs no document.
 *
 * There is no viewer without a document, so this does not reach `ViewerPane` — the crash
 * path itself. It cannot: reproducing that needs PDFium under WebView2, which jsdom does not
 * have. `ErrorBoundary.test.tsx` covers the catch; this covers the mount. Neither is a
 * substitute for the boundary printing a real stack in the field.
 */

import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, describe, expect, it } from "vitest";
import App from "./App";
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

/** The library read every mount performs, so `App` can settle without a real database. */
function mountingBackend(): FakeBackend {
  const fake = installFakeBackend();
  fake.on("list_library", () => []);
  fake.on("get_app_state", () => null);
  fake.on("set_app_state", () => null);
  // The window is the source of truth for fullscreen (D11), so `ReadingMode` reads it on
  // mount. Unhandled, that read rejects and the app renders its own `FULLSCREEN_UNAVAILABLE`
  // banner -- a real error path, but not the one under test here, and the banner's
  // `role="alert"` would be mistaken for the boundary's panel.
  fake.on("plugin:window|is_fullscreen", () => false);
  return fake;
}

describe("App", () => {
  it("renders the shell with an empty library", async () => {
    backend = mountingBackend();

    const { container } = render(<App />);

    // The toolbar is outside every pane that a document would populate, so its presence is
    // the signal that the shell mounted rather than a pane that happens to render first.
    expect(await screen.findByRole("img", { name: "DocuPro" })).toBeInTheDocument();
    expect(container.querySelector(".toolbar")).not.toBeNull();
  });

  it("asks the backend for the library exactly once on mount", async () => {
    backend = mountingBackend();

    render(<App />);

    // One read per mount is the behaviour; a second would mean an effect re-firing on a
    // dependency that changes identity every render, which is how a render loop starts.
    await waitFor(() => expect(backend!.callsTo("list_library").length).toBeGreaterThan(0));
    expect(backend!.callsTo("list_library").length).toBe(1);
  });

  it("mounts through the production root, boundary included", async () => {
    backend = mountingBackend();

    // `Root` is what `main.tsx` renders, so this is the tree the user's window gets --
    // StrictMode, boundary and all. Mounting `App` directly would leave the outermost
    // wrapper untested, and the wrapper is the D10 instrument.
    render(<Root />);

    expect(await screen.findByRole("img", { name: "DocuPro" })).toBeInTheDocument();
    // The boundary's panel must be absent: it only appears on a throw. Identified by its own
    // id, not by `role="alert"` -- the app's error banner carries that role too.
    expect(screen.queryByTestId("render-error-panel")).toBeNull();
  });
});

/**
 * D13: opening a document from the library must not blank the window. This is the whole of
 * the 1.4.0 blocker, exercised through the tree the user's window actually mounts.
 *
 * ## What this reproduces that the pane-level guard cannot
 *
 * The pane-level tests in `EditorPane.test.tsx` drive the null-to-document transition directly.
 * This one goes through `Root` (StrictMode, boundary, providers, library, viewer) and *clicks a
 * library row*, which is the user's own gesture. It matters because the click is what makes
 * `App` hand a real entry down while the pane is already mounted in its empty state -- and
 * because a throw here would be caught by the boundary, turning a crash into a rendered error
 * panel rather than a test failure. Asserting the panel is absent is therefore the assertion
 * that the open path did not throw.
 *
 * ## Two documents, neither with annotations
 *
 * The report first came from one document, then from a second with different content, which
 * ruled out "the annotation list is the trigger". Both cases are mounted here with an empty
 * annotation list, so the test states the narrowed claim directly: the fault is in the
 * document-open path every PDF shares, not in data that only some documents have.
 */

describe("App: opening any document does not blank the window (D13)", () => {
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

  /** A mounted shell whose library holds two flat PDFs, and no annotations anywhere. */
  function shellWithTwoDocuments(): FakeBackend {
    const fake = installFakeBackend();
    fake.on("list_library", () => [pdf("lea", "LEA"), pdf("maastricht", "Maastricht")]);
    fake.on("get_app_state", () => null);
    fake.on("set_app_state", () => null);
    fake.on("plugin:window|is_fullscreen", () => false);
    // Every document-open read the viewer and provider perform on mount.
    fake.on("list_annotations", () => []);
    fake.on("list_form_fields", () => []);
    fake.on("get_document_page_count", () => 3);
    fake.on("get_document_page_render", () => ({
      page: 0,
      width: 612,
      height: 792,
      pngBase64: "",
    }));
    return fake;
  }

  it.each([
    ["the first document", "LEA"],
    ["a second document with different content", "Maastricht"],
  ])("opens %s without a render error", async (_label, title) => {
    backend = shellWithTwoDocuments();

    render(<Root />);

    // The row exists, so the click below is a real library interaction and not a no-op.
    const row = await within(library()).findByText(title);

    // `fireEvent` rather than `userEvent`: the throw happens synchronously during the state
    // update the click schedules, and a synchronous dispatch keeps the failure attributed to
    // this call rather than to whichever await settles next.
    fireEvent.click(row);

    // The boundary only renders its panel on a throw. Its absence is the assertion that the
    // open path did not blow up -- and it is checked by test id, because the app's own error
    // banner also carries `role="alert"`.
    await waitFor(() => expect(screen.queryByTestId("render-error-panel")).toBeNull());

    // ...and the reason: the document really opened. Without this the assertion above would
    // pass on a shell that never changed state at all.
    await waitFor(() => expect(screen.getByLabelText("Page number")).toBeInTheDocument());
  });
});

/**
 * D18: **a user must be able to reach compress.** This is a reachability test, not a unit test.
 *
 * The defect it exists for: `CompressDialog` was complete, `compress_document` was registered and
 * covered by acceptance rows, and **no component imported the dialog**. The 1.5.0 installer shipped
 * with no compress control in any panel. Every existing guard passed, because each asked a narrower
 * question -- `command_callers.rs` asks whether `invoke.ts` names the command (it did), and the
 * acceptance rows ask what the Rust does once called (it compresses).
 *
 * So this test asks the only question that was unanswered: with a document open in the real `App`,
 * is there a compress control a user can click, and does clicking it open the surface? It goes
 * through `Root` -- StrictMode, error boundary, providers -- because that is the tree the window
 * mounts, and it clicks a library row the way the D13 test does.
 *
 * It deliberately does **not** assert anything about the compression itself. That is the acceptance
 * rows' job. A test that asserted both would fail for two unrelated reasons and say neither.
 */
describe("App: compress is reachable with a document open (D18)", () => {
  const entry: LibraryEntry = {
    id: "lea",
    title: "LEA",
    author: null,
    pages: 3,
    format: "pdf",
    path: "/books/lea.pdf",
    missing: false,
    addedAt: 1,
    lastOpenedAt: 2,
    encrypted: false,
  };

  /** The shell with one document open and a sidecar that is present. */
  function shellWithDocument(available: boolean): FakeBackend {
    const fake = installFakeBackend();
    fake.on("list_library", () => [entry]);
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
    fake.on("compress_availability", () => {
      if (available) return null;
      // The real message shape: `Sidecar::resolve`'s own sentence, as a plain string.
      throw "the bundled compress engine (qpdf) was not found beside the application";
    });
    return fake;
  }

  /**
   * Opens the `pages` panel through the catalog card a user clicks (P3.7.3). Compress moved into
   * that panel, so this is now the way a user reaches it: opening the All tools tab and choosing
   * "Compress a PDF", whose card summons the `pages` panel that holds the compress trigger.
   */
  async function openCompressPanel() {
    fireEvent.click(screen.getByRole("tab", { name: /all tools/i }));
    fireEvent.click(
      within(screen.getByRole("list", { name: "Tool catalogue" })).getByRole("button", {
        name: /compress a pdf/i,
      }),
    );
    await screen.findByRole("group", { name: "Pages and export" });
  }

  it("shows a compress control that a user can click to open the surface", async () => {
    backend = shellWithDocument(true);

    render(<Root />);
    fireEvent.click(await within(library()).findByText("LEA"));
    await openCompressPanel();

    // Reachability, stated as the user's gesture: the control is in the rendered tree...
    const trigger = await screen.findByRole("button", { name: /compress/i });
    expect(trigger).toBeInTheDocument();
    // ...it is enabled, so clicking it is something a user can actually do...
    expect(trigger).toBeEnabled();

    fireEvent.click(trigger);

    // ...and clicking it opens the surface, identified by what only the dialog says: the lossy
    // option's disclosure. Asserting the heading alone would pass on a dialog that forgot the
    // three disclosures D-O10/Q2 require.
    expect(await screen.findByRole("button", { name: /^compress$/i })).toBeInTheDocument();
    expect(screen.getByText(/off by default/i)).toBeInTheDocument();
  });

  it("keeps the control visible and explains itself when the engine is missing", async () => {
    backend = shellWithDocument(false);

    render(<Root />);
    fireEvent.click(await within(library()).findByText("LEA"));
    await openCompressPanel();

    // Present, not vanished -- a hidden control is the defect this whole file is about.
    const trigger = await screen.findByRole("button", { name: /compress/i });
    expect(trigger).toBeInTheDocument();
    // Disabled, with the backend's own sentence beside it: a disabled button with no reason
    // leaves a user with nothing to act on.
    await waitFor(() => expect(trigger).toBeDisabled());
    expect(screen.getByText(/was not found beside the application/i)).toBeInTheDocument();
  });
});

/**
 * D19: the organize-completion features must be reachable too.
 *
 * Found by writing the reachability table, not by a failing test: `OrganizePanel` had no importer
 * and no test file at all, so insert, combine, crop and numbering -- four P3.4 features -- were as
 * invisible as compress. Asserted by the surface's own headings, because each one is a distinct
 * capability and "the panel mounted" would pass with three of the four deleted.
 */
describe("App: organize is reachable with a document open (D19)", () => {
  it("exposes insert, combine, crop and numbering to a user", async () => {
    const fake = installFakeBackend();
    fake.on("list_library", () => [
      {
        id: "lea",
        title: "LEA",
        author: null,
        pages: 3,
        format: "pdf",
        path: "/books/lea.pdf",
        missing: false,
        addedAt: 1,
        lastOpenedAt: 2,
        encrypted: false,
      } satisfies LibraryEntry,
    ]);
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
    backend = fake;

    render(<Root />);
    fireEvent.click(await within(library()).findByText("LEA"));

    // P3.7.1: organize is no longer always mounted above the page. It is the `organize` tool's
    // panel, opened from its catalogue card, and this reaches it the way a user does. What the
    // row still proves is unchanged: every one of the four features is reachable, not merely that
    // a panel exists. Opening the card is the load-bearing step here (before P3.7 the fieldsets
    // mounted on their own, which is the always-on column this phase deletes).
    fireEvent.click(screen.getByRole("tab", { name: /all tools/i }));
    fireEvent.click(
      within(screen.getByRole("list", { name: "Tool catalogue" })).getByRole("button", {
        name: "Organize pages",
      }),
    );

    // Each heading is one of the four features. A mount-only assertion would pass with any of
    // these fieldsets deleted, which is exactly the class of silence this pair of guards exists
    // for.
    expect(
      await screen.findByRole("group", { name: /insert pages from another document/i }),
    ).toBeInTheDocument();
    expect(screen.getByRole("group", { name: /combine documents/i })).toBeInTheDocument();
    expect(screen.getByRole("group", { name: /crop the selected pages/i })).toBeInTheDocument();
    expect(screen.getByRole("group", { name: /page numbering/i })).toBeInTheDocument();

    // And the crop caveat, which is a product decision rather than decoration: a user who believes
    // a crop deletes content has been misled by the UI.
    expect(screen.getByText(/does not delete/i)).toBeInTheDocument();
  });
});

/**
 * D21, correction 2: **the line a user is told to read has to be in the column they are reading.**
 *
 * The defect this exists for, exactly as the user met it: a scanned passport page, a word printed
 * on it, a search that returned nothing, and under the search box only the static hint — "Text is
 * indexed when a document is opened, so a document added before now may still be indexing". That
 * sentence invites the user to wait. The run had already finished. The outcome line that explained
 * the empty list existed, and was rendered in `.content`, above the viewer.
 *
 * So this is a *reachability* test in the D18 sense: not "does the sentence exist" — it did, and it
 * was tested — but "does the pane that shows the empty result carry it". `SearchPane`'s own tests
 * prove the component renders the reason when given `docId`; this proves `App` gives it the open
 * document. Measured: with `docId={null}` hardcoded at the call site, every other frontend test
 * stayed green, because no test went through `App` to the search box.
 */
describe("App: the search pane explains an empty result with the open document's outcome (D21)", () => {
  const scanned: LibraryEntry = {
    id: "passport",
    title: "scanned-passport.pdf",
    author: null,
    pages: 1,
    format: "pdf",
    path: "/books/passport.pdf",
    missing: false,
    addedAt: 1,
    lastOpenedAt: 2,
    encrypted: false,
  };

  it("shows the recognition reason under the search box, not only the indexing hint", async () => {
    const fake = installFakeBackend();
    fake.on("list_library", () => [scanned]);
    fake.on("get_app_state", () => null);
    fake.on("set_app_state", () => null);
    fake.on("plugin:window|is_fullscreen", () => false);
    fake.on("list_annotations", () => []);
    fake.on("list_form_fields", () => []);
    fake.on("get_document_page_count", () => 1);
    fake.on("get_document_page_render", () => ({
      page: 0,
      width: 612,
      height: 792,
      pngBase64: "",
    }));
    // The shape the failing run left behind: one page, recognised, zero words.
    fake.on("get_index_status", () => ({
      state: "done",
      done: 1,
      total: 1,
      pagesText: 0,
      pagesRecognized: 0,
      pagesImageOnly: 1,
      pagesSkipped: 0,
      imageOnlyReason: "text recognition found no words on the page",
    }));
    fake.on("search", () => []);
    backend = fake;

    render(<Root />);
    fireEvent.click(await within(library()).findByText("scanned-passport.pdf"));
    await waitFor(() => expect(screen.getByLabelText("Page number")).toBeInTheDocument());

    // P3.18.1 D3: Search is closed by default; Ctrl+F is its launcher.
    fireEvent.keyDown(window, { key: "f", ctrlKey: true });
    const box = await screen.findByRole("searchbox");
    fireEvent.change(box, { target: { value: "Passport" } });

    // Scoped to the search sidebar: the phrase also appears in `.content`, and a document-wide
    // query would pass on the very defect this test exists for.
    const sidebar = document.querySelector(".search-sidebar");
    expect(sidebar).not.toBeNull();
    await waitFor(() => {
      expect(sidebar).toHaveTextContent(/1 page had no text to recognise/i);
    });
    expect(sidebar).toHaveTextContent(/found no words on the page/i);
  });
});
