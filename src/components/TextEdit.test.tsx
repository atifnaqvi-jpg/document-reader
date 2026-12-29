/**
 * P2.4 text editing, driven through the real `src/api/invoke.ts` and the fake IPC boundary.
 *
 * Four things are pinned here, and each one is a promise the design document makes to the
 * user rather than an implementation detail:
 *
 * 1. The picker lists a page's runs and an edit really travels to `edit_page_text`.
 * 2. A replacement that overflows the run's width is **refused**, and the refusal reports
 *    both measured widths and points at the annotation tool (T3d/O1). A refusal the user
 *    cannot act on is the failure Q2 exists to prevent.
 * 3. A protected document shows the calm read-only notice and offers no picker at all
 *    (T7) — it does not offer an edit the backend would always reject.
 * 4. Removing protection is confirmed before it happens and only then calls
 *    `decrypt_copy` (T8).
 *
 * The page raster is a fixed stub: nothing asserted here depends on pixels, only on the
 * commands that cross the wire.
 */

import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it } from "vitest";
import { EditorPane } from "./EditorPane";
import { ViewerPane } from "./ViewerPane";
import { EditorProvider } from "../state/EditorProvider";
import type { LibraryEntry, PageTextRun } from "../api/types";
import { installFakeBackend } from "../test/tauri";
import type { FakeBackend } from "../test/tauri";

const RENDERED = { bytes: "AAAA", width: 612, height: 792 };

const entry: LibraryEntry = {
  id: "doc-1",
  title: "A Book",
  author: null,
  pages: 3,
  format: "pdf",
  path: "/books/a.pdf",
  missing: false,
  addedAt: 1,
  lastOpenedAt: 2,
  encrypted: false,
};

/** One run as the backend describes it: an address, a width, and a verdict. */
function makeRun(overrides: Partial<PageTextRun> = {}): PageTextRun {
  return {
    runId: { opIndex: 7, operandPath: [1] },
    text: "hello",
    operator: "Tj",
    fontKey: "F1",
    fontName: "Helvetica",
    fontSize: 12,
    rect: { x0: 72, y0: 600, x1: 200, y1: 612 },
    width: 120,
    admissibility: { editable: true, gate: null, message: null },
    pairConfidence: "strong",
    fragmentCount: 1,
    ...overrides,
  };
}

/**
 * Mounts the whole editing surface for one document.
 *
 * Both panes are rendered for real: the picker's state lives in the provider, so splitting
 * them would test a wiring that does not exist.
 */
function mountEditor(overrides: Partial<LibraryEntry> = {}, opts: { panelTool?: "pages" | "textedit" } = {}) {
  const backend = installFakeBackend();
  backend.on("list_annotations", () => []);
  backend.on("get_app_state", () => null);
  backend.on("set_app_state", () => null);
  backend.on("get_document_page_render", () => RENDERED);
  backend.on("get_document_page_count", () => 3);
  backend.on("compress_availability", () => null);

  const merged = { ...entry, ...overrides };
  const view = render(
    <EditorProvider documentId={merged.id} page={0}>
      {/* P3.7.6: the text picker is the `textedit` panel now, not an always-mounted fieldset above
          the page. A test that exercises it mounts the panel the way the shell does, reaching the
          toggle through the same host every other tool uses. P3.7.3: decrypt lives in `pages`. */}
      <EditorPane
        entry={merged}
        currentPage={0}
        panelTool={opts.panelTool ?? "textedit"}
      />
      <ViewerPane entry={merged} />
    </EditorProvider>,
  );
  return { backend, view, entry: merged };
}

/** Turns the picker on, which is what fetches the runs. */
async function startEditing() {
  await screen.findByRole("button", { name: "Edit text on this page" });
  await userEvent.click(screen.getByRole("button", { name: "Edit text on this page" }));
}

let open: FakeBackend | null = null;

afterEach(() => {
  open?.teardown();
  open = null;
});

describe("P2.4 picker: runs are listed and a chosen run edits", () => {
  it("lists the page's runs and fires edit_page_text with the run's address", async () => {
    const run = makeRun();
    const mounted = mountEditor();
    open = mounted.backend;
    mounted.backend.on("get_page_text_runs", () => [run]);
    mounted.backend.on("edit_page_text", () => ({
      path: "/books/a (edited 1).pdf",
      inverse: { page: 0, opIndex: 7, operandPath: [1], oldBytes: [104], newBytes: [106] },
      text: "jello",
    }));

    await startEditing();

    // The run appears in the panel's list *and* as a clickable box over the page: two
    // surfaces, one source of truth.
    const list = await screen.findByRole("list", { name: "Text runs on this page" });
    const listed = within(list).getByRole("button", { name: /hello/ });
    expect(screen.getAllByRole("button", { name: /^Edit text: hello/ })).toHaveLength(1);

    await userEvent.click(listed);
    const field = await screen.findByLabelText('Edit "hello" on the page');
    await userEvent.clear(field);
    await userEvent.type(field, "jello");

    await userEvent.click(screen.getByRole("button", { name: "Commit text edit" }));

    await waitFor(() => expect(mounted.backend.callsTo("edit_page_text")).toHaveLength(1));
    const call = mounted.backend.callsTo("edit_page_text")[0]!;
    expect(call.documentId).toBe("doc-1");
    expect(call.page).toBe(0);
    expect(call.runId).toEqual({ opIndex: 7, operandPath: [1] });
    // The text the user was shown travels with the request, so the backend can refuse a
    // target that changed underneath them (T4) rather than editing the wrong bytes.
    expect(call.expected).toBe("hello");
    expect(call.replacement).toBe("jello");
    // The measured width travels too: the width gate must compare against the same metric
    // the picker showed (T3d).
    expect(call.oldWidth).toBe(120);
    expect(call.fontName).toBe("Helvetica");
    expect(call.fontSize).toBe(12);
    // O-ST2-4: the toggle defaults on, so the backend is free to substitute.
    expect(call.allowSubstitution).toBe(true);
    await screen.findByText(/a \(edited 1\)\.pdf/);
  });
});

describe("P2.4 refusal: an overflow is refused with both measured widths", () => {
  it("shows the backend's refusal verbatim and writes nothing", async () => {
    const run = makeRun();
    const mounted = mountEditor();
    open = mounted.backend;
    mounted.backend.on("get_page_text_runs", () => [run]);

    // The tolerance is the backend's rule -- refuse only past
    // `old_width + max(0.5pt, 1% of old_width)` (O1/T3d) -- and the frontend must not
    // second-guess it with arithmetic of its own. What the frontend owes the user is
    // **both** measured widths, unedited, next to the suggested alternative.
    const oldWidth = run.width!;
    const newWidth = 152.3;
    const refusal =
      `the replacement needs ${newWidth.toFixed(1)}pt, available ${oldWidth.toFixed(1)}pt; ` +
      `select a narrower range, or use the annotation tools to add a note ` +
      `(gate: fits-width)`;
    mounted.backend.on("edit_page_text", () => {
      throw { code: "TEXT_RUN_NOT_EDITABLE", message: refusal };
    });

    await startEditing();
    const list = await screen.findByRole("list", { name: "Text runs on this page" });
    await userEvent.click(within(list).getByRole("button", { name: /hello/ }));
    const field = await screen.findByLabelText('Edit "hello" on the page');
    await userEvent.clear(field);
    await userEvent.type(field, "a very much longer string");
    await userEvent.click(screen.getByRole("button", { name: "Commit text edit" }));

    const alerts = await screen.findAllByRole("alert");
    // Exactly one surface shows it. Two copies of the same refusal would be a UI defect of
    // its own, and it is what caught the pane and the panel both rendering the error.
    expect(alerts).toHaveLength(1);
    // Verbatim, so both measured widths survive to the user.
    expect(alerts[0]!.textContent).toBe(refusal);
    expect(alerts[0]!.textContent).toContain("152.3pt");
    expect(alerts[0]!.textContent).toContain("120.0pt");

    // The request was made -- and refused, so nothing was written.
    expect(mounted.backend.callsTo("edit_page_text")).toHaveLength(1);
    expect(screen.queryByText(/Saved to/)).toBeNull();
  });

  it("refuses a too-wide run before the user types, quoting both widths", async () => {
    // P2.4 §4: "refusal reasons are pre-computed, not discovered after typing". A run the
    // write path would refuse carries its verdict with it, so the picker greys it out and
    // the panel shows the reason -- which for the width gate means both measured widths.
    const refusal =
      "the replacement needs 240.0pt, available 118.5pt; select a narrower range, or use " +
      "the annotation tools to add a note (gate: fits-width)";
    const run = makeRun({
      admissibility: { editable: false, gate: "fits-width", message: refusal },
    });
    const mounted = mountEditor();
    open = mounted.backend;
    mounted.backend.on("get_page_text_runs", () => [run]);
    mounted.backend.on("edit_page_text", () => {
      throw new Error("a refused run must never reach the backend");
    });

    await startEditing();
    const list = await screen.findByRole("list", { name: "Text runs on this page" });
    // The gate badge names the violated gate on the listed run itself.
    expect(within(list).getByText("fits-width")).toBeTruthy();

    await userEvent.click(within(list).getByRole("button", { name: /hello/ }));
    const status = await screen.findByText(new RegExp("240.0pt"));
    expect(status).toHaveTextContent("118.5pt");

    // And the form is not offered: the replacement box and the apply button are disabled,
    // so the edit cannot even be attempted.
    expect(screen.getByLabelText('Edit "hello" on the page')).toBeDisabled();
    expect(screen.getByRole("button", { name: "Commit text edit" })).toBeDisabled();
    expect(mounted.backend.callsTo("edit_page_text")).toHaveLength(0);
  });
});

describe("P2.4 Stage 2: font substitution is disclosed and toggleable", () => {
  it("shows the substitution note verbatim and can dismiss it (T10)", async () => {
    const run = makeRun();
    const mounted = mountEditor();
    open = mounted.backend;
    mounted.backend.on("get_page_text_runs", () => [run]);

    const note = "edited with Helvetica substituting ABCDEF+FixtureSubset";
    mounted.backend.on("edit_page_text", () => ({
      path: "/books/a (edited 1).pdf",
      inverse: { page: 0, opIndex: 7, operandPath: [1], oldBytes: [104], newBytes: [106] },
      text: "jello",
      substitution: "Helvetica",
      note,
    }));

    await startEditing();
    const list = await screen.findByRole("list", { name: "Text runs on this page" });
    await userEvent.click(within(list).getByRole("button", { name: /hello/ }));
    const field = await screen.findByLabelText('Edit "hello" on the page');
    await userEvent.clear(field);
    await userEvent.type(field, "jello");
    await userEvent.click(screen.getByRole("button", { name: "Commit text edit" }));

    // The disclosure is shown verbatim, so the user learns the typeface changed.
    await screen.findByText(note);
    await userEvent.click(
      screen.getByRole("button", { name: "Dismiss font substitution notice" }),
    );
    await waitFor(() => expect(screen.queryByText(note)).toBeNull());
  });

  it("warns when a tagged run's ActualText could not be updated (P2.7.1 T30)", async () => {
    const run = makeRun();
    const mounted = mountEditor();
    open = mounted.backend;
    mounted.backend.on("get_page_text_runs", () => [run]);

    mounted.backend.on("edit_page_text", () => ({
      path: "/books/a (edited 1).pdf",
      inverse: { page: 0, opIndex: 7, operandPath: [1], oldBytes: [104], newBytes: [106] },
      text: "jello",
      substitution: null,
      note: null,
      // The span's ActualText is shared with another sequence, so the write left it alone.
      actualTextPreserved: false,
    }));

    await startEditing();
    const list = await screen.findByRole("list", { name: "Text runs on this page" });
    await userEvent.click(within(list).getByRole("button", { name: /hello/ }));
    const field = await screen.findByLabelText('Edit "hello" on the page');
    await userEvent.clear(field);
    await userEvent.type(field, "jello");
    await userEvent.click(screen.getByRole("button", { name: "Commit text edit" }));

    // Silence here would leave the page and its accessible text disagreeing unremarked.
    await screen.findByText(/screen readers will still read the previous wording/);
    await userEvent.click(
      screen.getByRole("button", { name: "Dismiss accessibility text notice" }),
    );
    await waitFor(() =>
      expect(screen.queryByText(/screen readers will still read/)).toBeNull(),
    );
  });

  it("shows no accessibility warning when ActualText was rewritten or absent", async () => {
    const run = makeRun();
    const mounted = mountEditor();
    open = mounted.backend;
    mounted.backend.on("get_page_text_runs", () => [run]);
    mounted.backend.on("edit_page_text", () => ({
      path: "/books/a (edited 1).pdf",
      inverse: { page: 0, opIndex: 7, operandPath: [1], oldBytes: [104], newBytes: [106] },
      text: "jello",
      substitution: null,
      note: null,
      actualTextPreserved: true,
    }));

    await startEditing();
    const list = await screen.findByRole("list", { name: "Text runs on this page" });
    await userEvent.click(within(list).getByRole("button", { name: /hello/ }));
    const field = await screen.findByLabelText('Edit "hello" on the page');
    await userEvent.clear(field);
    await userEvent.type(field, "jello");
    await userEvent.click(screen.getByRole("button", { name: "Commit text edit" }));

    await waitFor(() =>
      expect(mounted.backend.callsTo("edit_page_text")).toHaveLength(1),
    );
    expect(screen.queryByText(/screen readers will still read/)).toBeNull();
  });

  it("sends allowSubstitution=false once the toggle is turned off (O-ST2-4)", async () => {
    const run = makeRun();
    const mounted = mountEditor();
    open = mounted.backend;
    mounted.backend.on("get_page_text_runs", () => [run]);
    mounted.backend.on("edit_page_text", () => ({
      path: "/books/a (edited 1).pdf",
      inverse: { page: 0, opIndex: 7, operandPath: [1], oldBytes: [104], newBytes: [106] },
      text: "jello",
      substitution: null,
      note: null,
    }));

    await startEditing();
    const list = await screen.findByRole("list", { name: "Text runs on this page" });
    await userEvent.click(within(list).getByRole("button", { name: /hello/ }));
    const field = await screen.findByLabelText('Edit "hello" on the page');
    await userEvent.clear(field);
    await userEvent.type(field, "jello");

    const toggle = screen.getByRole("checkbox", {
      name: /Substitute a standard font/,
    }) as HTMLInputElement;
    expect(toggle.checked).toBe(true);
    await userEvent.click(toggle);

    await userEvent.click(screen.getByRole("button", { name: "Commit text edit" }));

    await waitFor(() => expect(mounted.backend.callsTo("edit_page_text")).toHaveLength(1));
    expect(mounted.backend.callsTo("edit_page_text")[0]!.allowSubstitution).toBe(false);
  });

  it("surfaces a SUBSTITUTE_REFUSED refusal on the panel", async () => {
    const run = makeRun();
    const mounted = mountEditor();
    open = mounted.backend;
    mounted.backend.on("get_page_text_runs", () => [run]);
    mounted.backend.on("edit_page_text", () => {
      throw {
        code: "SUBSTITUTE_REFUSED",
        message:
          "this run's font does not contain the glyphs the replacement needs, and " +
          "substitution is turned off; select a narrower range, or use the annotation " +
          "tools to add a note",
      };
    });

    await startEditing();
    const list = await screen.findByRole("list", { name: "Text runs on this page" });
    await userEvent.click(within(list).getByRole("button", { name: /hello/ }));
    const field = await screen.findByLabelText('Edit "hello" on the page');
    await userEvent.clear(field);
    await userEvent.type(field, "jello");
    await userEvent.click(screen.getByRole("button", { name: "Commit text edit" }));

    const alert = await screen.findByRole("alert");
    expect(alert).toHaveTextContent(/use the annotation tools to add a note/);
    // It belongs to the panel, not the pane: the pane does not duplicate it.
    expect(screen.getAllByRole("alert")).toHaveLength(1);
  });
});

describe("P2.4 encrypted documents are read-only", () => {
  it("shows the banner and offers no picker", async () => {
    // P3.7.6: mount the `pages` panel, because the explicit way *out* it must name -- Decrypt a
    // copy -- lives there now. The "no picker" assertion is screen-wide, so it does not depend on
    // which panel is open; the picker toggle is the `textedit` panel's, and it must be absent for a
    // protected document wherever the user looks.
    const mounted = mountEditor({ encrypted: true }, { panelTool: "pages" });
    open = mounted.backend;
    // Registered, so the assertions below about the picker are about the UI's behaviour rather
    // than about the fake's refusal to answer. P3.8.6's reading selection layer does read the
    // page's text runs; a protected document still reads normally (P2.4 T7), so that read is
    // allowed — what must never appear is the picker or an edit request.
    mounted.backend.on("get_page_text_runs", () => {
      throw { code: "ENCRYPTED_READ_ONLY", message: "opened read-only" };
    });

    const banner = await screen.findByText(/Password-protected/);
    expect(banner).toBeTruthy();
    // The banner is one status region; the picker panel is replaced by its read-only
    // notice, so the only status text on screen is the banner's.
    const status = await screen.findByRole("status");
    expect(status).toHaveTextContent(/read-only/i);
    expect(status).toHaveTextContent(/original stays protected/i);

    // No way in: the picker toggle is absent, no run is listed, and no edit was ever requested.
    // (The reading selection layer may read the page's runs — it is not the picker — so the
    // property here is the absence of the picker and of any edit, not of that read.)
    expect(screen.queryByRole("button", { name: "Edit text on this page" })).toBeNull();
    expect(screen.queryByRole("list", { name: "Text runs on this page" })).toBeNull();
    expect(screen.queryByRole("button", { name: "Commit text edit" })).toBeNull();
    expect(mounted.backend.callsTo("edit_page_text")).toHaveLength(0);
    // The explicit way out is named, both in the banner and in the panel's notice.
    expect(screen.getAllByText(/Decrypt a copy/).length).toBeGreaterThan(0);
    expect(screen.getByRole("button", { name: /Decrypt a copy/ })).toBeEnabled();
  });
});

describe("P2.4 decrypt-a-copy requires confirmation", () => {
  it("calls decrypt_copy only after the password is confirmed", async () => {
    const mounted = mountEditor({ encrypted: true }, { panelTool: "pages" });
    open = mounted.backend;
    mounted.backend.on("decrypt_copy", () => ({
      path: "/books/a (unprotected).pdf",
      pages: 3,
    }));

    await userEvent.click(screen.getByRole("button", { name: /Decrypt a copy/ }));

    const dialog = await screen.findByRole("dialog", { name: "Confirm decrypt" });
    // The confirmation has to say what the flow does, not merely "are you sure?".
    expect(dialog).toHaveTextContent(/new copy only/i);
    expect(dialog).toHaveTextContent(/original file is not changed/i);

    // Nothing has happened yet, and the confirm is not offered without a password.
    expect(mounted.backend.callsTo("decrypt_copy")).toHaveLength(0);
    const confirm = within(dialog).getByRole("button", { name: "Decrypt a copy" });
    expect(confirm).toBeDisabled();

    await userEvent.type(within(dialog).getByLabelText("Password"), "s3cret");
    await userEvent.click(confirm);

    await waitFor(() => expect(mounted.backend.callsTo("decrypt_copy")).toHaveLength(1));
    const call = mounted.backend.callsTo("decrypt_copy")[0]!;
    expect(call.documentId).toBe("doc-1");
    expect(call.password).toBe("s3cret");
    // The copy's path is reported through the same channel as every other write.
    await screen.findByText(/a \(unprotected\)\.pdf/);
  });
});

/**
 * P2.4.1 fragment merging, as the *user* sees it.
 *
 * Three promises, and each is the reason the phase exists:
 *
 * 1. A word the producer split into per-glyph operands is **one** picker entry, and it says
 *    how many fragments it joined (T10-style disclosure) instead of silently rewriting five
 *    operands on one click.
 * 2. The fragments are still reachable — two levels, collapsed by default (O-Pair-3).
 * 3. Applying it sends the tail fragments on the wire, so the backend clears them in the same
 *    atomic pass (T18).
 */
describe("P2.4.1 merged runs: one entry, expandable fragments, one atomic write", () => {
  /** The five per-glyph fragments of "Hello", as the backend pairs them. */
  function helloFragments(): PageTextRun[] {
    const glyphs = ["H", "e", "l", "l", "o"];
    return glyphs.map((glyph, index) =>
      makeRun({
        runId: { opIndex: 7 + index, operandPath: [1] },
        text: glyph,
        rect: { x0: 72 + index * 6, y0: 600, x1: 72 + (index + 1) * 6, y1: 612 },
        width: 6,
      }),
    );
  }

  it("lists a merged run once, discloses the fragment count, and expands to fragments", async () => {
    const fragments = helloFragments();
    const word = makeRun({
      runId: { opIndex: 7, operandPath: [1] },
      text: "Hello",
      width: 30,
      fragmentCount: 5,
      fragments,
    });
    const mounted = mountEditor();
    open = mounted.backend;
    mounted.backend.on("get_page_text_runs", () => [word]);

    await startEditing();
    const list = await screen.findByRole("list", { name: "Text runs on this page" });
    // One entry for the word, not five.
    expect(within(list).getByRole("button", { name: /^Hello Helvetica/ })).toBeInTheDocument();
    // T10-style disclosure: the merge says so.
    expect(within(list).getByText(/combines 5 fragments of Helvetica/)).toBeInTheDocument();

    // O-Pair-3: collapsed by default -- the individual glyphs are not listed yet.
    expect(within(list).queryByText("H")).toBeNull();

    await userEvent.click(
      within(list).getByRole("button", { name: /Show the 5 fragments of "Hello"/ }),
    );
    const expanded = within(list).getByRole("list", { name: /Fragments of "Hello"/ });
    // Each glyph appears once per occurrence: "l" twice.
    expect(within(expanded).getAllByText("H")).toHaveLength(1);
    expect(within(expanded).getAllByText("e")).toHaveLength(1);
    expect(within(expanded).getAllByText("l")).toHaveLength(2);
    expect(within(expanded).getAllByText("o")).toHaveLength(1);
  });

  it("lists merged runs before single runs", async () => {
    const fragments = helloFragments();
    const merged = makeRun({
      runId: { opIndex: 7, operandPath: [1] },
      text: "Hello",
      fragmentCount: 5,
      fragments,
    });
    const single = makeRun({ runId: { opIndex: 40, operandPath: [1] }, text: "solo" });
    const mounted = mountEditor();
    open = mounted.backend;
    // Deliberately single-first on the wire, so the picker's own ordering is what is asserted.
    mounted.backend.on("get_page_text_runs", () => [single, merged]);

    await startEditing();
    const list = await screen.findByRole("list", { name: "Text runs on this page" });
    const order = within(list)
      .getAllByRole("button")
      .map((button) => button.textContent ?? "")
      .filter((text) => text.includes("Hello") || text.includes("solo"));
    expect(order[0]).toContain("Hello");
    expect(order[1]).toContain("solo");
  });

  it("sends the tail fragments with the edit so the write is one atomic pass", async () => {
    const fragments = helloFragments();
    const word = makeRun({
      runId: { opIndex: 7, operandPath: [1] },
      text: "Hello",
      width: 30,
      fragmentCount: 5,
      fragments,
    });
    const mounted = mountEditor();
    open = mounted.backend;
    mounted.backend.on("get_page_text_runs", () => [word]);
    mounted.backend.on("edit_page_text", () => ({
      path: "/books/a (edited 1).pdf",
      inverse: { page: 0, opIndex: 7, operandPath: [1], oldBytes: [72], newBytes: [72] },
      text: "Hello!",
    }));

    await startEditing();
    const list = await screen.findByRole("list", { name: "Text runs on this page" });
    await userEvent.click(within(list).getByRole("button", { name: /^Hello Helvetica/ }));

    // The form discloses the merge before the user applies it.
    expect(
      screen.getByText(/combines 5 fragments of Helvetica in one write/),
    ).toBeInTheDocument();

    const field = await screen.findByLabelText('Edit "Hello" on the page');
    await userEvent.clear(field);
    await userEvent.type(field, "Hello!");
    await userEvent.click(screen.getByRole("button", { name: "Commit text edit" }));

    await waitFor(() => expect(mounted.backend.callsTo("edit_page_text")).toHaveLength(1));
    const call = mounted.backend.callsTo("edit_page_text")[0]!;
    // The head runs the edit; the four tails travel with it, each carrying the text the
    // picker showed so the backend re-validates before clearing (T4/T18).
    // `expected` is the head *operand* ("H"), not the run's joined display text ("Hello"):
    // the backend compares it with the bytes in the content stream.
    expect(call.expected).toBe("H");
    expect(call.fragments).toEqual([
      { runId: { opIndex: 8, operandPath: [1] }, text: "e" },
      { runId: { opIndex: 9, operandPath: [1] }, text: "l" },
      { runId: { opIndex: 10, operandPath: [1] }, text: "l" },
      { runId: { opIndex: 11, operandPath: [1] }, text: "o" },
    ]);
  });

  it("flags a weakly paired run as matched to the nearest box (T21)", async () => {
    // T21: a weak pair is still offered — refusing it would be the 0.4.0 defect — but it says
    // it matched the nearest box rather than a containing one, so the user knows why the write
    // path will re-check it.
    const run = makeRun({ pairConfidence: "weak" });
    const mounted = mountEditor();
    open = mounted.backend;
    mounted.backend.on("get_page_text_runs", () => [run]);

    await startEditing();
    const list = await screen.findByRole("list", { name: "Text runs on this page" });
    expect(within(list).getByText("nearest box")).toBeInTheDocument();
    // Still editable: a weak pair is geometry, not a refusal.
    const button = within(list).getByRole("button", { name: /hello/ });
    expect(button).not.toHaveClass("refused");
  });

  it("sends no fragments for an ordinary single run", async () => {
    const run = makeRun();
    const mounted = mountEditor();
    open = mounted.backend;
    mounted.backend.on("get_page_text_runs", () => [run]);
    mounted.backend.on("edit_page_text", () => ({
      path: "/books/a (edited 1).pdf",
      inverse: { page: 0, opIndex: 7, operandPath: [1], oldBytes: [104], newBytes: [106] },
      text: "jello",
    }));

    await startEditing();
    const list = await screen.findByRole("list", { name: "Text runs on this page" });
    await userEvent.click(within(list).getByRole("button", { name: /hello/ }));
    const field = await screen.findByLabelText('Edit "hello" on the page');
    await userEvent.clear(field);
    await userEvent.type(field, "jello");
    await userEvent.click(screen.getByRole("button", { name: "Commit text edit" }));

    await waitFor(() => expect(mounted.backend.callsTo("edit_page_text")).toHaveLength(1));
    expect(mounted.backend.callsTo("edit_page_text")[0]!.fragments).toEqual([]);
  });
});

/**
 * P2.4.2 O-Chain-3: click targeting resolves group-first, not fragment-first.
 *
 * The 0.4.1 bug was that a chain-break orphan inherited the **line box** as its own geometry,
 * so a click anywhere on the line opened the orphan and a replacement was written into its
 * tail operand alone. The backend now flags such a pair `boxSuspicious` (T22); the overlay must
 * then let the honest run that really occupies the line take the click, leaving the orphan to
 * the panel list (fragment-level targeting after an explicit expand, O-Pair-3).
 */
describe("P2.4.2 click targeting: a line-sized orphan does not swallow the line", () => {
  it("does not draw a click target for a box-suspicious run covered by an honest run", async () => {
    // An honest run occupying most of the line ...
    const line = makeRun({
      runId: { opIndex: 1, operandPath: [1] },
      text: "DataScien",
      rect: { x0: 72, y0: 600, x1: 199.2, y1: 612 },
      width: 108,
    });
    // ... and the orphan `ce` whose *only* box is that same line, flagged by T22.
    const orphan = makeRun({
      runId: { opIndex: 2, operandPath: [2] },
      text: "ce",
      rect: { x0: 72, y0: 600, x1: 199.2, y1: 612 },
      width: 24,
      boxSuspicious: true,
    });
    const mounted = mountEditor();
    open = mounted.backend;
    mounted.backend.on("get_page_text_runs", () => [line, orphan]);

    await startEditing();

    // Both are listed in the panel — the orphan is reachable, with its flag shown.
    const list = await screen.findByRole("list", { name: "Text runs on this page" });
    expect(within(list).getByRole("button", { name: /ce/ })).toBeInTheDocument();
    expect(within(list).getByText("line box")).toBeInTheDocument();

    // But only the honest run gets a page click target: the orphan's line-sized box is
    // shadowed, so a click on the line cannot open the orphan (the 0.4.1 defect).
    expect(screen.getAllByRole("button", { name: /^Edit text: DataScien/ })).toHaveLength(1);
    expect(screen.queryByRole("button", { name: /^Edit text: ce/ })).toBeNull();
  });

  it("still draws a target for a box-suspicious run no honest run covers", async () => {
    // An orphan on its own — nothing honest covers its box, so it stays clickable.
    const orphan = makeRun({
      runId: { opIndex: 2, operandPath: [2] },
      text: "ce",
      rect: { x0: 400, y0: 600, x1: 520, y1: 612 },
      width: 24,
      boxSuspicious: true,
    });
    const mounted = mountEditor();
    open = mounted.backend;
    mounted.backend.on("get_page_text_runs", () => [orphan]);

    await startEditing();
    expect(screen.getAllByRole("button", { name: /^Edit text: ce/ })).toHaveLength(1);
  });
});


/**
 * P2.7.3 X1: a run inside a Form XObject is addressed by its `xobjectPath`, and that path is
 * part of what identifies it.
 *
 * Without the path in the identity, a page run at op 3 and a form run at op 3 are "the same
 * run": selecting one highlights the other, and the React keys collide so React reuses the
 * wrong element. The two runs below are deliberately given identical `opIndex` and
 * `operandPath` to make that collision the only thing the test can be measuring.
 */
describe("P2.7.3 X1: an XObject run is a distinct address", () => {
  it("keeps a page run and a form run at the same op index apart", async () => {
    const pageRun = makeRun({
      runId: { opIndex: 3, operandPath: [0] },
      text: "PAGE",
      rect: { x0: 72, y0: 700, x1: 130, y1: 712 },
    });
    const formRun = makeRun({
      runId: { opIndex: 3, operandPath: [0], xobjectPath: [{ name: [88, 49], opIndex: 2 }] },
      text: "FORM",
      rect: { x0: 72, y0: 600, x1: 130, y1: 612 },
    });
    const mounted = mountEditor();
    open = mounted.backend;
    mounted.backend.on("get_page_text_runs", () => [pageRun, formRun]);

    await startEditing();

    // Both are listed: the form's text is reachable, which is what closing matrix row A6 means.
    const list = await screen.findByRole("list", { name: "Text runs on this page" });
    expect(within(list).getByRole("button", { name: /PAGE/ })).toBeInTheDocument();
    expect(within(list).getByRole("button", { name: /FORM/ })).toBeInTheDocument();

    // And selecting the form run selects only it. The overlay's `selected` class is the
    // visible consequence: with an identity that ignored the path, the page run would light
    // up too, and the user would see two boxes selected for one click.
    await userEvent.click(within(list).getByRole("button", { name: /FORM/ }));
    expect(screen.getByLabelText('Edit "FORM" on the page')).toBeInTheDocument();
    const pageBox = screen.getByRole("button", { name: /^Edit text: PAGE/ });
    expect(pageBox.className).not.toMatch(/\bselected\b/);
    const formBox = screen.getByRole("button", { name: /^Edit text: FORM/ });
    expect(formBox.className).toMatch(/\bselected\b/);
  });
});
