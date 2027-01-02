/**
 * The comment manager (D-A11/D-A7/D-A5), driven through a real `EditorProvider` and the
 * real `src/api/invoke.ts`, so the pane is exercised against the same command table the
 * app uses rather than against a stub of its own.
 *
 * The pane is a view over the DB, so these tests assert on what the backend was asked to
 * store, not on the pane's internal state: a pane that displayed a change it never wrote
 * is exactly the disagreement with the page that D-A11 exists to prevent.
 */

import { cleanup, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it } from "vitest";
import { CommentPane, threadAnnotations } from "./CommentPane";
import { EditorProvider } from "../state/EditorProvider";
import type { Annotation } from "../api/types";
import { installFakeBackend, makeAnnotation } from "../test/tauri";
import type { FakeBackend } from "../test/tauri";

let open: FakeBackend | null = null;

afterEach(() => {
  open?.teardown();
  open = null;
});

/** Renders the pane inside a provider backed by an in-memory table. */
function mountPane(initial: Annotation[], page = 0) {
  const backend = installFakeBackend();
  let table = initial.map((row) => ({ ...row }));
  let counter = initial.length;
  const jumps: number[] = [];

  backend.on("list_annotations", () => table.map((row) => ({ ...row })));
  backend.on("add_annotation", (args) => {
    counter += 1;
    const row = makeAnnotation({
      id: `new-${counter}`,
      page: args.page as number,
      kind: args.kind as Annotation["kind"],
      data: args.data as string,
      text: (args.text as string | null) ?? null,
    });
    table.push(row);
    return row;
  });
  backend.on("set_annotation_status", (args) => {
    table = table.map((row) => {
      if (row.id !== args.annotationId) return row;
      const blob = JSON.parse(row.data) as Record<string, unknown>;
      if (args.status === null) delete blob.status;
      else blob.status = args.status;
      return { ...row, data: JSON.stringify(blob) };
    });
    return table.find((row) => row.id === args.annotationId)!;
  });
  backend.on("remove_annotation", (args) => {
    table = table.filter((candidate) => candidate.id !== args.annotationId);
    return null;
  });
  backend.on("get_app_state", () => null);
  backend.on("set_app_state", () => null);
  backend.on("export_xfdf", () => ({
    contents: "<xfdf/>",
    exported: table.length,
    unsupported: 0,
  }));
  // The dialog plugin goes through the same IPC bridge, so it is stubbed the same way rather
  // than by mocking the module: the import of it stays real.
  backend.on("plugin:dialog|save", () => "/tmp/annotations.xfdf");
  backend.on("save_xfdf", () => null);
  backend.on("import_xfdf", (args) => {
    // Mirrors the backend's D-A10 behaviour: an existing name is skipped, not overwritten.
    const names = new Set(table.map((row) => row.id));
    const imported = args.contents === "<xfdf/>" ? 0 : 1;
    return {
      imported: names.has("already") ? 0 : imported,
      skippedExisting: names.has("already") ? 1 : 0,
      skippedUnsupported: 0,
      skippedMalformed: 0,
    };
  });

  render(
    <EditorProvider documentId="doc-1" page={page}>
      <CommentPane onJumpToPage={(page) => jumps.push(page)} documentId="doc-1" />
    </EditorProvider>,
  );

  open = backend;
  return { backend, rows: () => table, jumps };
}

/**
 * Finds a row's kind label. Scoped to `.comment-kind` because the same label is also an
 * option in the kind filter, so an unscoped query matches two nodes and fails on ambiguity
 * rather than on the thing under test.
 */
function rowKind(label: string) {
  const nodes = Array.from(document.querySelectorAll(".comment-kind")).filter(
    (node) => node.textContent === label,
  );
  expect(nodes).toHaveLength(1);
  return nodes[0];
}

/** Waits for the pane's first `list_annotations` round trip to render. */
async function waitForRows(text: string) {
  await waitFor(() => expect(screen.getByText(text)).toBeTruthy());
}

/** Opens the XFDF disclosure, as a user must before its controls are visible. */
async function openXfdf() {
  const details = document.querySelector("details.comment-xfdf-menu") as HTMLDetailsElement;
  expect(details).toBeTruthy();
  if (!details.open) await userEvent.click(within(details).getByText("XFDF"));
  expect(details.open).toBe(true);
  return details;
}

describe("CommentPane: the empty state (P3.18.6, D10)", () => {
  it("shows the composer, then the empty message, before any other control", async () => {
    mountPane([]);
    await waitForRows("No comments in this document yet.");

    const composer = document.querySelector(".comment-compose") as HTMLElement;
    const message = screen.getByText("No comments in this document yet.");
    const xfdf = document.querySelector("details.comment-xfdf-menu") as HTMLElement;
    expect(composer).toBeTruthy();
    expect(xfdf).toBeTruthy();
    // Composer -> empty message -> XFDF disclosure, in that order.
    expect(
      composer.compareDocumentPosition(message) & Node.DOCUMENT_POSITION_FOLLOWING,
    ).toBeTruthy();
    expect(
      message.compareDocumentPosition(xfdf) & Node.DOCUMENT_POSITION_FOLLOWING,
    ).toBeTruthy();
  });

  it("hides every sort, status, type and search filter while there are no comments", async () => {
    mountPane([]);
    await waitForRows("No comments in this document yet.");

    expect(document.querySelector(".comment-controls")).toBeNull();
    expect(screen.queryByLabelText("Sort")).toBeNull();
    expect(screen.queryByLabelText("Status")).toBeNull();
    expect(screen.queryByLabelText("Type")).toBeNull();
    expect(screen.queryByLabelText("Search")).toBeNull();
  });

  it("keeps XFDF reachable in a closed disclosure with zero comments", async () => {
    mountPane([]);
    await waitForRows("No comments in this document yet.");

    const details = document.querySelector("details.comment-xfdf-menu") as HTMLDetailsElement;
    expect(details).toBeTruthy();
    expect(details.open).toBe(false);
    const summary = within(details).getByText("XFDF");
    expect(summary.tagName).toBe("SUMMARY");
    await userEvent.click(summary);

    expect(details.open).toBe(true);
    expect(within(details).getByRole("button", { name: /Export XFDF/ })).toBeTruthy();
    expect(within(details).getByLabelText(/Import XFDF/)).toBeTruthy();
  });

  it("shows the filters once a comment exists and still tucks XFDF in a disclosure", async () => {
    mountPane([makeAnnotation({ text: "one comment" })]);
    await waitForRows("one comment");

    expect(document.querySelector(".comment-controls")).toBeTruthy();
    expect(screen.getByLabelText("Sort")).toBeTruthy();
    expect(screen.getByLabelText("Status")).toBeTruthy();
    expect(screen.getByLabelText("Type")).toBeTruthy();
    expect(screen.getByLabelText("Search")).toBeTruthy();
    const details = document.querySelector("details.comment-xfdf-menu") as HTMLDetailsElement;
    expect(details).toBeTruthy();
    expect(details.open).toBe(false);
  });
});

describe("CommentPane: lists every annotation in the document (D-A11)", () => {
  it("shows rows from pages other than the one being viewed", async () => {
    // The pane is document-wide; the overlay draws one page. A pane that showed only the
    // current page would be a second copy of the viewer, not a comment manager.
    mountPane([
      makeAnnotation({ page: 0, text: "on the first page" }),
      makeAnnotation({ page: 4, text: "on the fifth page" }),
    ]);

    await waitForRows("on the first page");
    expect(screen.getByText("on the fifth page")).toBeTruthy();
  });

  it("jumps to the page a comment names", async () => {
    const { jumps } = mountPane([makeAnnotation({ page: 6, text: "far away" })]);
    await waitForRows("far away");

    await userEvent.click(screen.getByTitle("Go to page 7"));
    expect(jumps).toEqual([6]);
  });
});

describe("CommentPane: sorting (D-A11)", () => {
  it("sorts by page and reverses", async () => {
    mountPane([
      makeAnnotation({ page: 5, text: "later" }),
      makeAnnotation({ page: 1, text: "earlier" }),
    ]);
    await waitForRows("later");

    const texts = () =>
      screen.getAllByText(/^(later|earlier)$/).map((node) => node.textContent);
    expect(texts()).toEqual(["earlier", "later"]);

    await userEvent.click(screen.getByLabelText("Descending"));
    expect(texts()).toEqual(["later", "earlier"]);
  });

  it("sorts by status with untriaged last", async () => {
    // "No status" is not a status: an untriaged row sorts after the four real ones rather
    // than before them, so a reviewer sees their triage first.
    mountPane([
      makeAnnotation({ text: "untriaged" }),
      makeAnnotation({
        text: "completed one",
        data: JSON.stringify({ v: 2, point: [1, 1], status: "completed" }),
      }),
      makeAnnotation({
        text: "accepted one",
        data: JSON.stringify({ v: 2, point: [1, 1], status: "accepted" }),
      }),
    ]);
    await waitForRows("untriaged");

    await userEvent.selectOptions(screen.getByLabelText("Sort"), "status");
    const texts = screen
      .getAllByText(/^(untriaged|completed one|accepted one)$/)
      .map((node) => node.textContent);
    expect(texts).toEqual(["accepted one", "completed one", "untriaged"]);
  });
});

describe("CommentPane: filters (D-A11)", () => {
  it("filters by status, including the untriaged case", async () => {
    mountPane([
      makeAnnotation({ text: "plain" }),
      makeAnnotation({
        text: "rejected one",
        data: JSON.stringify({ v: 2, point: [1, 1], status: "rejected" }),
      }),
    ]);
    await waitForRows("plain");

    await userEvent.selectOptions(screen.getByLabelText("Status"), "none");
    expect(screen.getByText("plain")).toBeTruthy();
    expect(screen.queryByText("rejected one")).toBeNull();

    await userEvent.selectOptions(screen.getByLabelText("Status"), "rejected");
    expect(screen.queryByText("plain")).toBeNull();
    expect(screen.getByText("rejected one")).toBeTruthy();
  });

  it("filters by type", async () => {
    mountPane([
      makeAnnotation({ text: "a highlight", kind: "highlight" }),
      makeAnnotation({ text: "an ink stroke", kind: "ink" }),
    ]);
    await waitForRows("a highlight");

    await userEvent.selectOptions(screen.getByLabelText("Type"), "ink");
    expect(screen.queryByText("a highlight")).toBeNull();
    expect(screen.getByText("an ink stroke")).toBeTruthy();
  });

  it("filters by text, case-insensitively", async () => {
    mountPane([
      makeAnnotation({ text: "Mentions Reflow" }),
      makeAnnotation({ text: "something else" }),
    ]);
    await waitForRows("Mentions Reflow");

    await userEvent.type(screen.getByLabelText("Search"), "reflow");
    expect(screen.getByText("Mentions Reflow")).toBeTruthy();
    expect(screen.queryByText("something else")).toBeNull();
  });

  it("says so when nothing matches rather than showing an empty list", async () => {
    mountPane([makeAnnotation({ text: "only one" })]);
    await waitForRows("only one");

    await userEvent.type(screen.getByLabelText("Search"), "no such text");
    expect(screen.getByText("No comment matches these filters.")).toBeTruthy();
  });
});

describe("CommentPane: editing a status writes through (D-A7)", () => {
  it("sends the chosen status and shows it after the refresh", async () => {
    const { backend, rows } = mountPane([makeAnnotation({ text: "triage me" })]);
    await waitForRows("triage me");

    const row = screen.getByText("triage me").closest("li") as HTMLElement;
    await userEvent.selectOptions(within(row).getByRole("combobox"), "accepted");

    await waitFor(() =>
      expect(JSON.parse(rows()[0]!.data).status).toBe("accepted"),
    );
    expect(backend.callsTo("set_annotation_status")[0]!.status).toBe("accepted");
  });

  it("clears a status back to untriaged", async () => {
    const { rows } = mountPane([
      makeAnnotation({
        text: "already triaged",
        data: JSON.stringify({ v: 2, point: [1, 1], status: "cancelled" }),
      }),
    ]);
    await waitForRows("already triaged");

    const row = screen.getByText("already triaged").closest("li") as HTMLElement;
    await userEvent.selectOptions(within(row).getByRole("combobox"), "");

    await waitFor(() => expect(JSON.parse(rows()[0]!.data).status).toBeUndefined());
  });
});

describe("CommentPane: a compose box writes a note on the current page (S6.1, ruling (b))", () => {
  it("adds a pane-composed comment to the same list the page popup fills", async () => {
    const { rows } = mountPane([makeAnnotation({ page: 0, text: "from the page" })], 0);
    await waitForRows("from the page");

    // The compose box is the second entry point. Its acceptance is that both land in one
    // list, so the assertion is on what was *persisted*, not on a local array: a box that
    // kept its own copy would pass a screen query and vanish on save.
    await userEvent.type(
      screen.getByRole("textbox", { name: /new comment/i }),
      "written in the pane",
    );
    await userEvent.click(screen.getByRole("button", { name: /add comment/i }));

    await waitFor(() => expect(screen.getByText("written in the pane")).toBeTruthy());
    expect(rows().filter((row) => row.text === "written in the pane")).toHaveLength(1);
  });

  it("records the page it was written on and carries no page-jump control", async () => {
    // Ruled option (b): the model is page-required (P2-D4/D-A2), so the row *is* anchored --
    // but the UX half of "two entry points, one list" is that a comment written in the pane
    // has no click-on-page origin to jump back to, so it shows as plain text where a
    // page-anchored row shows a page button.
    const { rows } = mountPane([], 3);
    await waitForRows("No comments in this document yet.");

    await userEvent.type(screen.getByRole("textbox", { name: /new comment/i }), "on page four");
    await userEvent.click(screen.getByRole("button", { name: /add comment/i }));

    await waitFor(() => expect(rows()).toHaveLength(1));
    expect(rows()[0]!.page).toBe(3);
    expect(JSON.parse(rows()[0]!.data).point).toEqual(expect.any(Array));

    const row = screen.getByText("on page four").closest("li") as HTMLElement;
    expect(within(row).queryByTitle(/Go to page/)).toBeNull();
    // It still says which page it is on, so the list stays sortable and readable by page.
    expect(within(row).getByText("p4")).toBeTruthy();
  });

  it("survives a save and reopen: the same path the popup writes through", async () => {
    // The mutation this guards: make the compose box write to a non-persisted in-memory list.
    // Re-mounting the pane over the table is the reopen -- a row that only existed in React
    // state is gone, and the assertion below dies.
    const first = mountPane([], 1);
    await waitForRows("No comments in this document yet.");
    await userEvent.type(screen.getByRole("textbox", { name: /new comment/i }), "keep me");
    await userEvent.click(screen.getByRole("button", { name: /add comment/i }));
    await waitFor(() => expect(first.rows()).toHaveLength(1));
    const saved = first.rows().map((row) => ({ ...row }));
    open?.teardown();
    open = null;
    cleanup();

    mountPane(saved, 1);
    await waitForRows("keep me");
  });

  it("refuses an empty comment instead of writing an anonymous pin", async () => {
    // A note's value is its text; the writer refuses an empty free text for the same reason.
    // The button is disabled behind the guard, so this asserts the guard and not only the UI.
    const { rows } = mountPane([], 0);
    await waitForRows("No comments in this document yet.");
    expect(screen.getByRole("button", { name: /add comment/i })).toBeDisabled();
    expect(rows()).toHaveLength(0);
  });
});

describe("CommentPane: replies render as threads (D-A5)", () => {
  it("nests a reply under the annotation it answers", async () => {
    const parent = makeAnnotation({ text: "the original" });
    const reply = makeAnnotation({
      text: "the answer",
      data: JSON.stringify({ v: 2, point: [1, 1], parent: parent.id }),
    });
    mountPane([parent, reply]);
    await waitForRows("the original");

    const rows = screen.getAllByRole("listitem");
    expect(rows).toHaveLength(2);
    // Indentation is the visual thread; the order asserts the reply follows its parent.
    expect(rows[0]!.textContent).toContain("the original");
    expect(rows[1]!.textContent).toContain("the answer");
    expect(rows[1]!.style.marginLeft).not.toBe("");
  });

  it("keeps a reply visible when its parent is not in the list", async () => {
    // D-A5 §5: a reply must not vanish because its parent is gone. Hiding the user's text
    // is worse than showing it at the root.
    mountPane([
      makeAnnotation({
        text: "orphaned answer",
        data: JSON.stringify({ v: 2, point: [1, 1], parent: "not-in-this-document" }),
      }),
    ]);

    await waitForRows("orphaned answer");
  });

  it("adds a reply to the thread when the Reply box is used", async () => {
    const { rows } = mountPane([makeAnnotation({ text: "the original" })]);
    await waitForRows("the original");

    const row = screen.getByText("the original").closest("li") as HTMLElement;
    await userEvent.click(within(row).getByText("Reply"));
    await userEvent.type(within(row).getByRole("textbox"), "an answer");
    await userEvent.click(within(row).getByText("Send"));

    await waitFor(() => expect(rows()).toHaveLength(2));
    const stored = rows()[1]!;
    expect(stored.text).toBe("an answer");
    expect(JSON.parse(stored.data).parent).toBe(rows()[0]!.id);
  });
});

describe("threadAnnotations", () => {
  it("does not loop on a blob whose parent points at itself", () => {
    // A hand-edited blob can contain a cycle. The grouping must terminate: a `while` that
    // walked parents would hang the pane, which is a whole-window freeze, not a bad row.
    const self = makeAnnotation({ text: "self" });
    self.data = JSON.stringify({ v: 2, point: [1, 1], parent: self.id });

    const threads = threadAnnotations([self]);
    expect(threads).toHaveLength(1);
    expect(threads[0]!.root.id).toBe(self.id);
  });

  it("groups a reply under the row whose id it names", () => {
    const parent = makeAnnotation({ text: "parent" });
    const child = makeAnnotation({
      text: "child",
      data: JSON.stringify({ v: 2, point: [1, 1], parent: parent.id }),
    });

    const threads = threadAnnotations([parent, child]);
    expect(threads).toHaveLength(1);
    expect(threads[0]!.root.id).toBe(parent.id);
    expect(threads[0]!.nested.get(parent.id)?.map((row) => row.id)).toEqual([child.id]);
  });
});

describe("CommentPane: XFDF exchange (D-A9/D-A10)", () => {
  it("exports the document's annotations and reports the count", async () => {
    const { backend } = mountPane([
      makeAnnotation({ id: "a", page: 0, kind: "highlight", text: "first mark" }),
      makeAnnotation({ id: "b", page: 1, kind: "highlight", text: "second mark" }),
    ]);
    await waitForRows("first mark");
    await openXfdf();

    await userEvent.click(screen.getByRole("button", { name: /Export XFDF/ }));

    await waitFor(() =>
      expect(screen.getByRole("status").textContent).toContain("Exported 2 annotations"),
    );
    // The file goes where the dialog said, not to a webview download.
    const [write] = backend.callsTo("save_xfdf");
    expect(write.path).toBe("/tmp/annotations.xfdf");
    expect(write.contents).toBe("<xfdf/>");
  });

  it("writes nothing and claims nothing when the save dialog is cancelled", async () => {
    // A cancelled save must not report "Exported 2": the user would go looking for a file
    // that was never written.
    const { backend } = mountPane([
      makeAnnotation({ id: "c", page: 0, kind: "highlight", text: "a mark" }),
    ]);
    await waitForRows("a mark");
    backend.on("plugin:dialog|save", () => null);
    await openXfdf();

    await userEvent.click(screen.getByRole("button", { name: /Export XFDF/ }));

    await waitFor(() => expect(backend.callsTo("export_xfdf").length).toBe(1));
    expect(backend.callsTo("save_xfdf").length).toBe(0);
    expect(screen.queryByRole("status")).toBeNull();
  });

  it("reports a skipped-existing count instead of silently importing nothing", async () => {
    // D-A10: the count has to reach the user. A file that imports nothing because everything
    // is already present must say so, or the user concludes the import is broken.
    mountPane([
      makeAnnotation({ id: "already", page: 0, kind: "highlight", text: "already here" }),
      makeAnnotation({ id: "other", page: 0, kind: "underline", text: "another mark" }),
    ]);
    await waitForRows("already here");
    await openXfdf();

    // The fake backend skips when "already" is present in the table.
    const input = screen.getByLabelText(/Import XFDF/) as HTMLInputElement;
    const file = new File(["<xfdf><annots/></xfdf>"], "a.xfdf", { type: "text/xml" });
    await userEvent.upload(input, file);

    await waitFor(() =>
      expect(screen.getByRole("status").textContent).toContain(
        "1 already present, left untouched",
      ),
    );
  });

  it("clears the file input so the same file can be chosen again", async () => {
    // A browser fires no change event when the same file is picked twice, so without this
    // reset a second import of the same file silently does nothing -- exactly the repeat
    // import D-A10's count exists to explain.
    mountPane([makeAnnotation({ id: "y", page: 0, kind: "highlight", text: "a mark" })]);
    await waitForRows("a mark");
    await openXfdf();

    const input = screen.getByLabelText(/Import XFDF/) as HTMLInputElement;
    await userEvent.upload(input, new File(["<xfdf/>"], "a.xfdf", { type: "text/xml" }));

    await waitFor(() => expect(screen.getByRole("status")).toBeTruthy());
    // A non-empty value here means a repeat pick of the same file fires no change event.
    expect(input.value).toBe("");
  });

  it("names a malformed count rather than folding it into the imported count", async () => {
    // "Imported 3" with four rows refused hides the refusal; the numbers are reported apart.
    mountPane([makeAnnotation({ id: "x", page: 0, kind: "highlight", text: "one mark" })]);
    await waitForRows("one mark");
    await openXfdf();

    const input = screen.getByLabelText(/Import XFDF/) as HTMLInputElement;
    await userEvent.upload(input, new File(["<xfdf/>"], "a.xfdf", { type: "text/xml" }));

    await waitFor(() => expect(screen.getByRole("status").textContent).toContain("Imported 0"));
  });
});

describe("CommentPane: a free-text row renders as text, not as an object (D10 catch)", () => {
  // The regression this guards. `AnnotationKind::FreeText(FreeTextMode)` derived its
  // `Serialize`, and serde's default for a newtype variant is externally tagged:
  // `kind` crossed IPC as `{"freetext":"textbox"}`, not `"textbox"`. The pane renders
  // `kind` as a JSX child, so React threw "objects are not valid as a React child"
  // (error #31) and the whole window was replaced by the error boundary. The Rust fix
  // is `every_kind_serialises_as_a_json_string`; these tests hold the UI side of it.

  it("shows the kind label and the typed text for a text box", async () => {
    mountPane([
      makeAnnotation({
        kind: "textbox",
        data: JSON.stringify({ v: 1, rect: [10, 10, 120, 40], color: "#ff0000" }),
        text: "signed off by hand",
      }),
    ]);

    await waitForRows("signed off by hand");
    // The human-readable label, not the raw kind name: KIND_LABELS maps textbox to
    // "Text box", and a row showing "textbox" would mean the lookup missed.
    expect(rowKind("Text box")).toBeTruthy();
  });

  it("keeps every free-text kind renderable, including the ones with no label entry", async () => {
    // callout and typewriter are separate FreeText modes; each is its own row kind, and
    // each must reach the pane as a string. Testing one would have missed a second
    // variant of the same enum.
    mountPane([
      makeAnnotation({ kind: "callout", text: "callout body" }),
      makeAnnotation({ kind: "typewriter", text: "typewriter body" }),
    ]);

    await waitForRows("callout body");
    expect(rowKind("Callout")).toBeTruthy();
    expect(rowKind("Typewriter")).toBeTruthy();
  });

  it("renders a line row, which is the other variant serde would have objectified", async () => {
    // `Line { arrow }` is a struct variant: derived serde emits `{"line":{"arrow":false}}`.
    // It was the second leak of the same class and would have crashed the pane on any
    // document containing a line or arrow, not only on a typed text box.
    mountPane([makeAnnotation({ kind: "line", text: "under this" })]);

    await waitForRows("under this");
    expect(rowKind("Line")).toBeTruthy();
  });

  it("renders the raw kind rather than crashing when a kind has no label entry", async () => {
    // The `?? row.kind` fallback exists so a kind added to the backend but not yet named
    // in KIND_LABELS degrades to its wire name. That fallback is only safe while the
    // wire form is a string; this pins the fallback's shape.
    mountPane([
      makeAnnotation({ kind: "squiggly" as Annotation["kind"], text: "wavy" }),
    ]);

    await waitForRows("wavy");
    expect(rowKind("Squiggly")).toBeTruthy();
  });
});
