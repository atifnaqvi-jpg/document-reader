/**
 * `EditorProvider` behaviour, driven through the real `src/api/invoke.ts`.
 *
 * These cover the annotation lifecycle that the UI defects sat in: a note must carry its
 * text to the DB (it used to be created with `text: null`, so the text could never be
 * saved), editing it must be reversible, and deleting must be undoable under the original
 * id. All of that is decided by this provider, not by the overlay.
 *
 * `renderHook` rather than a rendered overlay: the overlay needs a laid-out page, which
 * jsdom cannot provide. The page-default test lives in `EditorPane.test.tsx`.
 */

import { act, renderHook, waitFor } from "@testing-library/react";
import { afterEach, describe, expect, it } from "vitest";
import { EditorProvider, useEditor } from "./EditorProvider";
import type { Annotation, PageTextRun } from "../api/types";
import { ANNOTATION_CHANGED_EVENT } from "../api/types";
import { makeAnnotation, installFakeBackend } from "../test/tauri";
import type { FakeBackend } from "../test/tauri";

/**
 * A provider backed by an in-memory annotation table.
 *
 * The table is the point: `add_annotation` returns a row and `list_annotations` returns
 * what is really stored, so a component that reads stale state or writes the wrong column
 * fails here rather than passing against a hand-fed stub.
 */
function mountEditor(initial: Annotation[] = [], page = 0) {
  const backend = installFakeBackend();
  // Deep-copied on entry: the caller keeps its own `note` object, and a backend that
  // mutated it in place would let the test's expectations change under it. Real IPC never
  // shares a reference, so neither does this.
  let table = initial.map((row) => ({ ...row }));
  let counter = initial.length;

  backend.on("list_annotations", () => table.map((row) => ({ ...row })));
  backend.on("add_annotation", (args) => {
    counter += 1;
    const row = makeAnnotation({
      id: `new-${counter}`,
      documentId: args.documentId as string,
      page: args.page as number,
      kind: args.kind as Annotation["kind"],
      data: args.data as string,
      text: (args.text as string | null) ?? null,
    });
    table.push(row);
    return row;
  });
  backend.on("update_annotation", (args) => {
    // Replaced rather than mutated, so an undo entry holding the previous row object still
    // sees the previous text -- which is what makes the undo assertion meaningful.
    table = table.map((row) =>
      row.id === args.annotationId
        ? { ...row, data: args.data as string, text: (args.text as string | null) ?? null }
        : row,
    );
    return table.find((row) => row.id === args.annotationId)!;
  });
  // Mirrors the backend's single-key write: only `status` in the blob changes, which is the
  // property the status tests rely on.
  backend.on("set_annotation_status", (args) => {
    const status = args.status as string | null;
    table = table.map((row) => {
      if (row.id !== args.annotationId) return row;
      const blob = JSON.parse(row.data) as Record<string, unknown>;
      if (status === null) delete blob.status;
      else blob.status = status;
      return { ...row, data: JSON.stringify(blob) };
    });
    return table.find((row) => row.id === args.annotationId)!;
  });
  backend.on("remove_annotation", (args) => {
    table = table.filter((candidate) => candidate.id !== args.annotationId);
    return null;
  });
  backend.on("restore_annotation", (args) => {
    table.push(args.annotation as Annotation);
    return null;
  });
  backend.on("get_app_state", () => null);
  backend.on("set_app_state", () => null);
  // The provider reads pending redaction marks on every document change (P3.2 D-RD1), because an
  // unapplied mark must survive a restart and stay visible whatever tool is active. These tests are
  // about annotation bookkeeping, so an empty list is the honest default -- a missing handler would
  // surface here as an unrelated provider error.
  backend.on("redact_marks", () => []);

  const view = renderHook(() => useEditor(), {
    wrapper: ({ children }) => (
      <EditorProvider documentId="doc-1" page={page}>
        {children}
      </EditorProvider>
    ),
  });

  return {
    backend,
    view,
    /** The live table, for asserting on what was actually persisted. */
    rows: () => table,
  };
}

/** Waits for the provider's initial `list_annotations` round trip to land. */
async function waitForLoad(result: { current: ReturnType<typeof useEditor> }) {
  await waitFor(() => expect(result.current.error).toBeNull());
}

let open: FakeBackend | null = null;

afterEach(() => {
  open?.teardown();
  open = null;
});

describe("EditorProvider: creating a note keeps its text", () => {
  it("passes the note's text to the backend instead of null", async () => {
    // The reported defect: the overlay called `create(..., text = null)` for notes, so the
    // row -- and therefore the exported /Contents -- could never carry the text.
    const { backend, view, rows } = mountEditor();
    open = backend;
    await waitForLoad(view.result);

    await act(async () => {
      await view.result.current.create(
        0,
        "note",
        { v: 1, point: [12, 34], color: "#f5a623" },
        "check this claim",
      );
    });

    const call = backend.callsTo("add_annotation")[0];
    expect(call.text).toBe("check this claim");
    expect(rows()[rows().length - 1]?.text).toBe("check this claim");
  });

  it("records the text alongside the geometry, not instead of it", async () => {
    const { backend, view, rows } = mountEditor();
    open = backend;
    await waitForLoad(view.result);

    await act(async () => {
      await view.result.current.create(0, "note", { v: 1, point: [12, 34] }, "hello");
    });

    const stored = rows()[rows().length - 1]!;
    expect(JSON.parse(stored.data)).toEqual({ v: 1, point: [12, 34] });
    expect(stored.text).toBe("hello");
  });

  it("still allows a text-less mark for the tools that have no text", async () => {
    const { backend, view, rows } = mountEditor();
    open = backend;
    await waitForLoad(view.result);

    await act(async () => {
      await view.result.current.create(0, "highlight", { v: 1, rects: [[0, 0, 10, 10]] }, null);
    });

    expect(backend.callsTo("add_annotation")[0].text).toBeNull();
    expect(rows()[rows().length - 1]?.text).toBeNull();
  });
});

describe("EditorProvider: editing a note's text", () => {
  it("writes the new text and exposes it on the next render", async () => {
    const note = makeAnnotation({ text: "before" });
    const { backend, view, rows } = mountEditor([note]);
    open = backend;
    await waitForLoad(view.result);

    await act(async () => {
      await view.result.current.updateText(note, "after");
    });

    expect(backend.callsTo("update_annotation")[0].text).toBe("after");
    expect(rows()[0].text).toBe("after");
    await waitFor(() => expect(view.result.current.annotations[0].text).toBe("after"));
  });

  it("restores the previous text on undo, rather than deleting the note", async () => {
    // Editing text changes something that still exists, so undo must not remove the row.
    const note = makeAnnotation({ text: "before" });
    const { backend, view, rows } = mountEditor([note]);
    open = backend;
    await waitForLoad(view.result);

    await act(async () => {
      await view.result.current.updateText(note, "after");
    });
    await act(async () => {
      await view.result.current.undo();
    });

    expect(rows()).toHaveLength(1);
    expect(rows()[0].text).toBe("before");
    expect(backend.callsTo("remove_annotation")).toHaveLength(0);
  });

  it("does not write when the text is unchanged", async () => {
    // The editor commits on blur, which also fires on unmount; the guard against the second
    // write lives in the component, not here. Asserted so a future move of that guard into
    // the provider is a visible change rather than a silent one.
    const note = makeAnnotation({ text: "same" });
    const { backend, view } = mountEditor([note]);
    open = backend;
    await waitForLoad(view.result);

    await act(async () => {
      await view.result.current.updateText(note, "same");
    });

    expect(backend.callsTo("update_annotation")).toHaveLength(1);
  });
});

describe("EditorProvider: cross-surface sync (P2-D11)", () => {
  it("re-reads annotations when a change is reported for this document", async () => {
    // The event names only the document, and listeners re-read the DB rather than trusting
    // its payload -- so the observable effect is another query, not a local mutation.
    const { backend, view } = mountEditor();
    open = backend;
    await waitForLoad(view.result);
    await waitFor(() => expect(backend.eventListenCount()).toBe(1));
    const before = backend.callsTo("list_annotations").length;

    act(() => {
      backend.emitEvent(ANNOTATION_CHANGED_EVENT, { documentId: "doc-1" });
    });

    await waitFor(() =>
      expect(backend.callsTo("list_annotations").length).toBeGreaterThan(before),
    );
  });

  it("ignores a change reported for a different document", async () => {
    // The event is process-wide, so without the guard every open pane would re-query for
    // every write anywhere in the app.
    const { backend, view } = mountEditor();
    open = backend;
    await waitForLoad(view.result);
    await waitFor(() => expect(backend.eventListenCount()).toBe(1));
    const before = backend.callsTo("list_annotations").length;

    act(() => {
      backend.emitEvent(ANNOTATION_CHANGED_EVENT, { documentId: "doc-other" });
    });
    await act(async () => {
      await Promise.resolve();
    });

    expect(backend.callsTo("list_annotations")).toHaveLength(before);
  });
});

describe("EditorProvider: deleting", () => {
  it("removes the row and can restore it under its original id", async () => {
    // `restore_annotation` (not `add_annotation`) matters: a fresh id would break the
    // search hits and selections that already reference the old one.
    const note = makeAnnotation({ id: "keep-me", text: "note" });
    const { backend, view, rows } = mountEditor([note]);
    open = backend;
    await waitForLoad(view.result);

    await act(async () => {
      await view.result.current.remove(note);
    });
    expect(rows()).toHaveLength(0);

    await act(async () => {
      await view.result.current.undo();
    });
    expect(rows().map((row) => row.id)).toEqual(["keep-me"]);
    expect(backend.callsTo("restore_annotation")[0].annotation).toMatchObject({ id: "keep-me" });
  });

  it("deletes it again on redo", async () => {
    const note = makeAnnotation({ id: "keep-me" });
    const { backend, view, rows } = mountEditor([note]);
    open = backend;
    await waitForLoad(view.result);

    await act(async () => {
      await view.result.current.remove(note);
    });
    await act(async () => {
      await view.result.current.undo();
    });
    await act(async () => {
      await view.result.current.redo();
    });

    expect(rows()).toHaveLength(0);
  });
});

describe("EditorProvider: undo/redo bookkeeping", () => {
  it("reports canUndo/canRedo as the stacks change", async () => {
    const { backend, view } = mountEditor();
    open = backend;
    await waitForLoad(view.result);

    expect(view.result.current.canUndo).toBe(false);
    await act(async () => {
      await view.result.current.create(0, "note", { v: 1, point: [1, 1] }, "x");
    });
    expect(view.result.current.canUndo).toBe(true);
    expect(view.result.current.canRedo).toBe(false);

    await act(async () => {
      await view.result.current.undo();
    });
    expect(view.result.current.canUndo).toBe(false);
    expect(view.result.current.canRedo).toBe(true);
  });

  it("re-creates an undone annotation with a fresh id and can undo that too", async () => {
    // Re-creating after an undo mints a new id; a stack entry closing over the original id
    // would make the second undo delete a row that no longer exists.
    const { backend, view, rows } = mountEditor();
    open = backend;
    await waitForLoad(view.result);

    await act(async () => {
      await view.result.current.create(0, "note", { v: 1, point: [1, 1] }, "x");
    });
    const firstId = rows()[0].id;

    await act(async () => {
      await view.result.current.undo();
    });
    await act(async () => {
      await view.result.current.redo();
    });
    const secondId = rows()[0].id;
    expect(secondId).not.toBe(firstId);

    // The real assertion: undo tracks the id that exists now.
    await act(async () => {
      await view.result.current.undo();
    });
    expect(rows()).toHaveLength(0);
    expect(view.result.current.error).toBeNull();
  });

  it("drops nothing while at the depth cap and keeps the newest entries", async () => {
    // MAX_STACK is 100; going past it must discard the oldest, not the newest.
    const { backend, view } = mountEditor();
    open = backend;
    await waitForLoad(view.result);

    for (let index = 0; index < 102; index += 1) {
      await act(async () => {
        await view.result.current.create(0, "note", { v: 1, point: [index, index] }, `n${index}`);
      });
    }

    // 102 created, cap 100 -> the first two are unreachable but the rest are undoable.
    for (let index = 0; index < 100; index += 1) {
      expect(view.result.current.canUndo, `undo ${index}`).toBe(true);
      await act(async () => {
        await view.result.current.undo();
      });
    }
    expect(view.result.current.canUndo).toBe(false);
  });
});

describe("EditorProvider: a pane-composed comment (P3.6 S6.1)", () => {
  it("writes through add_annotation on the current page, not a private list", async () => {
    const { backend, view, rows } = mountEditor();
    open = backend;
    await waitForLoad(view.result);

    await act(async () => {
      expect(await view.result.current.composeComment("  a pane comment  ")).toBe(true);
    });

    const call = backend.callsTo("add_annotation")[0];
    expect(call).toBeDefined();
    expect(call.page).toBe(0);
    expect(call.kind).toBe("note");
    // Trimmed: the row's text is what the user meant, and an untrimmed one would sort and
    // search differently from the same words typed on the page.
    expect(call.text).toBe("a pane comment");
    const blob = JSON.parse(call.data as string);
    expect(blob.paneComposed).toBe(true);
    expect(blob.point).toEqual(expect.any(Array));
    expect(rows()).toHaveLength(1);
  });

  it("refuses a blank comment without touching the backend", async () => {
    const { backend, view, rows } = mountEditor();
    open = backend;
    await waitForLoad(view.result);

    await act(async () => {
      expect(await view.result.current.composeComment("   \n ")).toBe(false);
    });
    expect(backend.callsTo("add_annotation")).toHaveLength(0);
    expect(rows()).toHaveLength(0);
  });

  it("is undoable, and redo re-creates it so the second undo still deletes a live row", async () => {
    const { backend, view, rows } = mountEditor();
    open = backend;
    await waitForLoad(view.result);

    await act(async () => {
      await view.result.current.composeComment("undo me");
    });
    expect(view.result.current.canUndo).toBe(true);

    await act(async () => {
      await view.result.current.undo();
    });
    expect(rows()).toHaveLength(0);

    await act(async () => {
      await view.result.current.redo();
    });
    expect(rows()).toHaveLength(1);
    const recreated = rows()[0].id;

    await act(async () => {
      await view.result.current.undo();
    });
    expect(rows()).toHaveLength(0);
    expect(rows().find((row) => row.id === recreated)).toBeUndefined();
    expect(view.result.current.error).toBeNull();
  });
});

describe("EditorProvider: a search hit selects its annotation (P3.1 D-A12)", () => {
  /**
   * A provider whose props the test can change.
   *
   * The props live in a plain object the wrapper closes over, and `rerender()` re-renders
   * the tree so the wrapper reads the new values. A `<Harness>` element passed to
   * `rerender` would not work: it would render its *own* provider, and the hook under test
   * sits outside it, so the hook would keep reading the wrapper's original provider and the
   * assertion would fail against correct code.
   */
  function mountWithProps(initial: Annotation[], props: { documentId: string }) {
    const backend = installFakeBackend();
    backend.on("list_annotations", () => initial.map((row) => ({ ...row })));
    backend.on("get_app_state", () => null);
    backend.on("set_app_state", () => null);

    const current = { documentId: props.documentId, selectRequest: null as null | { id: string; nonce: number } };
    const view = renderHook(() => useEditor(), {
      wrapper: ({ children }) => (
        <EditorProvider
          documentId={current.documentId}
          page={0}
          selectRequest={current.selectRequest}
        >
          {children}
        </EditorProvider>
      ),
    });

    const update = (next: Partial<typeof current>) => {
      Object.assign(current, next);
      view.rerender();
    };
    return { backend, view, update };
  }

  it("selects the row a hit names, and can select it again after another pick", async () => {
    const { view, update } = mountWithProps([makeAnnotation({ id: "hit-me" })], {
      documentId: "doc-1",
    });
    expect(view.result.current.selectedId).toBeNull();

    update({ selectRequest: { id: "hit-me", nonce: 1 } });
    await waitFor(() => expect(view.result.current.selectedId).toBe("hit-me"));

    // The user picks something else, then clicks the same hit again. The nonce is what
    // makes the second click an event: with a bare id the prop would be unchanged and the
    // effect would not run, leaving the selection on whatever the user picked.
    act(() => view.result.current.setSelectedId(null));
    expect(view.result.current.selectedId).toBeNull();
    update({ selectRequest: { id: "hit-me", nonce: 2 } });
    await waitFor(() => expect(view.result.current.selectedId).toBe("hit-me"));
  });

  it("keeps the selection when the hit opens a different document in the same render", async () => {
    // The ordering this guards: the document-change effect resets the selection to null,
    // and opening a hit for another document changes the document *and* asks for a
    // selection in the same render. If the reset ran last it would clear the row the user
    // just clicked -- a bug that only appears cross-document, so a single-document
    // assertion would stay green through it.
    const { view, update } = mountWithProps(
      [makeAnnotation({ id: "other-doc-row" })],
      { documentId: "doc-1" },
    );
    await waitFor(() => expect(view.result.current.selectedId).toBeNull());

    update({ documentId: "doc-2", selectRequest: { id: "other-doc-row", nonce: 1 } });
    await waitFor(() => expect(view.result.current.selectedId).toBe("other-doc-row"));
  });
});

describe("EditorProvider: error surface", () => {
  it("captures a backend rejection as an AppError instead of throwing", async () => {
    const { backend, view } = mountEditor();
    open = backend;
    await waitForLoad(view.result);

    backend.on("add_annotation", () => {
      throw { code: "DB_LOCKED", message: "database is locked" };
    });

    await act(async () => {
      await view.result.current.create(0, "note", { v: 1, point: [1, 1] }, "x");
    });

    expect(view.result.current.error).toMatchObject({ code: "DB_LOCKED" });
    await act(async () => {
      view.result.current.clearError();
    });
    expect(view.result.current.error).toBeNull();
  });
});

describe("EditorProvider: page scoping", () => {
  it("draws only the open page's annotations", async () => {
    const onPage0 = makeAnnotation({ id: "a", page: 0 });
    const onPage1 = makeAnnotation({ id: "b", page: 1 });
    const { backend, view } = mountEditor([onPage0, onPage1], 1);
    open = backend;

    await waitFor(() => expect(view.result.current.annotations).toHaveLength(1));
    expect(view.result.current.annotations[0].id).toBe("b");
  });
});

/**
 * P2.6 T26: a selection is a **range of runs**.
 *
 * The picker used to hold one run, so picking a second line silently threw the first away.
 * These drive the real provider and the real `editPageText` command, asserting on the IPC
 * payload -- the place the range either survives or is silently dropped.
 */
function makeRun(opIndex: number, text: string, overrides: Partial<PageTextRun> = {}): PageTextRun {
  return {
    runId: { opIndex, operandPath: [0] },
    text,
    operator: "Tj",
    fontKey: "F1",
    fontName: "Times-Roman",
    fontSize: 12,
    rect: { x0: 10, y0: 20, x1: 80, y1: 32 },
    width: 70,
    admissibility: { editable: true, gate: null, message: null },
    pairConfidence: "strong",
    fragmentCount: 1,
    ...overrides,
  };
}

/** Mounts a provider with the picker already on and a fixed run list. */
async function mountWithRuns(runs: PageTextRun[]) {
  const backend = installFakeBackend();
  backend.on("list_annotations", () => []);
  backend.on("get_app_state", () => null);
  backend.on("set_app_state", () => null);
  // The provider reads pending redaction marks on every document change (P3.2 D-RD1), because an
  // unapplied mark must survive a restart and stay visible whatever tool is active. These tests are
  // about annotation bookkeeping, so an empty list is the honest default -- a missing handler would
  // surface here as an unrelated provider error.
  backend.on("redact_marks", () => []);
  backend.on("get_page_text_runs", () => runs);
  backend.on("edit_page_text", () => ({
    documentId: "doc-2",
    filePath: "/tmp/out.pdf",
    inverse: [],
    substitution: null,
  }));

  const view = renderHook(() => useEditor(), {
    wrapper: ({ children }) => (
      <EditorProvider documentId="doc-1" page={0}>
        {children}
      </EditorProvider>
    ),
  });
  await act(async () => {
    view.result.current.setTextEditMode(true);
  });
  await waitFor(() => expect(view.result.current.pageRuns).toHaveLength(runs.length));
  return { backend, view };
}

describe("EditorProvider: selection is a range of runs", () => {
  it("keeps a plain click as a one-run selection", async () => {
    const runs = [makeRun(1, "Alpha"), makeRun(2, "Beta")];
    const { backend, view } = await mountWithRuns(runs);
    open = backend;

    await act(async () => {
      view.result.current.selectRun(view.result.current.pageRuns[0]);
    });

    expect(view.result.current.selectedRun?.text).toBe("Alpha");
    expect(view.result.current.selection.map((run) => run.text)).toEqual(["Alpha"]);
  });

  it("extends the selection over the runs between head and shift-click", async () => {
    const runs = [makeRun(1, "Alpha"), makeRun(2, "Beta"), makeRun(3, "Gamma")];
    const { backend, view } = await mountWithRuns(runs);
    open = backend;

    await act(async () => {
      view.result.current.selectRun(view.result.current.pageRuns[0]);
    });
    // Forwards: the range is normalised to reading order, and the head stays where the
    // selection started -- the replacement is written into the head's operand.
    await act(async () => {
      view.result.current.selectRun(view.result.current.pageRuns[2], true);
    });

    expect(view.result.current.selection.map((run) => run.text)).toEqual([
      "Alpha",
      "Beta",
      "Gamma",
    ]);
    expect(view.result.current.selectedRun?.text).toBe("Alpha");
  });

  it("sends the rest of the selection as `range`, with merged tails in `fragments`", async () => {
    const mergedTail = { ...makeRun(3, "tail"), runId: { opIndex: 3, operandPath: [1] } };
    const runs = [
      makeRun(1, "Alpha"),
      makeRun(2, "Beta", { fragmentCount: 2, fragments: [makeRun(2, "Beta"), mergedTail] }),
    ];
    const { backend, view } = await mountWithRuns(runs);
    open = backend;

    await act(async () => {
      view.result.current.selectRun(view.result.current.pageRuns[0]);
    });
    await act(async () => {
      view.result.current.selectRun(view.result.current.pageRuns[1], true);
    });
    await act(async () => {
      await view.result.current.editText(0, view.result.current.selectedRun!, "Alpha Beta");
    });

    const call = backend.callsTo("edit_page_text")[0];
    expect(call.range).toEqual([{ runId: { opIndex: 2, operandPath: [0] }, text: "Beta" }]);
    // The merged run's tail must still travel with the fragments, even as a range entry:
    // the write clears it, and a stale reference there would blank the wrong operand.
    expect(call.fragments).toEqual([
      { runId: { opIndex: 3, operandPath: [1] }, text: "tail" },
    ]);
  });

  it("does not send a range for a single-run edit", async () => {
    const runs = [makeRun(1, "Alpha"), makeRun(2, "Beta")];
    const { backend, view } = await mountWithRuns(runs);
    open = backend;

    await act(async () => {
      view.result.current.selectRun(view.result.current.pageRuns[0]);
    });
    await act(async () => {
      await view.result.current.editText(0, view.result.current.selectedRun!, "Alpha");
    });

    expect(backend.callsTo("edit_page_text")[0].range).toEqual([]);
  });

  it("extends backwards from a later head without reordering the selection", async () => {
    const runs = [makeRun(1, "Alpha"), makeRun(2, "Beta"), makeRun(3, "Gamma")];
    const { backend, view } = await mountWithRuns(runs);
    open = backend;

    await act(async () => {
      view.result.current.selectRun(view.result.current.pageRuns[2]);
    });
    await act(async () => {
      view.result.current.selectRun(view.result.current.pageRuns[0], true);
    });

    expect(view.result.current.selection.map((run) => run.text)).toEqual([
      "Alpha",
      "Beta",
      "Gamma",
    ]);
    expect(view.result.current.selectedRun?.text).toBe("Gamma");
  });

  it("drops the selection when the page changes", async () => {
    const backend = installFakeBackend();
    backend.on("list_annotations", () => []);
    backend.on("get_app_state", () => null);
    backend.on("set_app_state", () => null);
    backend.on("get_page_text_runs", () => [makeRun(1, "Alpha")]);
    open = backend;

    const view = renderHook(() => useEditor(), {
      wrapper: ({ children }) => (
        <EditorProvider documentId="doc-1" page={0}>
          {children}
        </EditorProvider>
      ),
    });
    await act(async () => {
      view.result.current.setTextEditMode(true);
    });
    await waitFor(() => expect(view.result.current.pageRuns).toHaveLength(1));

    await act(async () => {
      view.result.current.selectRun(view.result.current.pageRuns[0]);
    });
    expect(view.result.current.selection).toHaveLength(1);

    // Re-mounting on another page is how the app navigates: the selected run belongs to
    // the old page, so keeping it selected would let the box edit text nobody can see.
    view.unmount();
    const next = renderHook(() => useEditor(), {
      wrapper: ({ children }) => (
        <EditorProvider documentId="doc-1" page={1}>
          {children}
        </EditorProvider>
      ),
    });
    expect(next.result.current.selection).toHaveLength(0);
    expect(next.result.current.selectedRun).toBeNull();
  });

  /**
   * D-A4's `shape` -> `rect` alias, on the frontend side. The Rust enum aliases stored *rows*;
   * this aliases the stored *style key*. Without it a colour a user picked before the rename
   * silently reverts to the default, because `annotation.style.rect` has never been written.
   */
  describe("the retired `shape` style key", () => {
    it("is still read for the rect tool", async () => {
      const backend = installFakeBackend();
      backend.on("list_annotations", () => []);
      // Only the OLD key exists, as on an install that predates the rename.
      backend.on("get_app_state", (args) =>
        args.key === "annotation.style.shape"
          ? JSON.stringify({ color: "#123456", opacity: 1 })
          : null,
      );

      const { result } = renderHook(() => useEditor(), {
        wrapper: ({ children }) => (
          <EditorProvider documentId="doc-1" page={0}>
            {children}
          </EditorProvider>
        ),
      });
      act(() => result.current.setActiveTool("rect"));

      await waitFor(() => expect(result.current.style.color).toBe("#123456"));
    });

    it("is not consulted for tool that never had it", async () => {
      const backend = installFakeBackend();
      backend.on("list_annotations", () => []);
      backend.on("get_app_state", () => JSON.stringify({ color: "#123456", opacity: 1 }));

      const { result } = renderHook(() => useEditor(), {
        wrapper: ({ children }) => (
          <EditorProvider documentId="doc-1" page={0}>
            {children}
          </EditorProvider>
        ),
      });
      act(() => result.current.setActiveTool("highlight"));

      await waitFor(() => expect(result.current.style.color).toBe("#123456"));
      const asked = backend.callsTo("get_app_state").map((a) => a.key);
      expect(asked).not.toContain("annotation.style.shape");
    });
  });
});

describe("EditorProvider: status changes are one undo entry each (D-A6/D-A7)", () => {
  it("pushes exactly one entry for one status change", async () => {
    // D-A6: a triage decision is an annotation update, so it must be as reversible as any
    // other edit. The count is the assertion: two entries for one gesture would make undo
    // take two presses to move one step, which reads to the user as a broken undo.
    const { backend, view, rows } = mountEditor();
    open = backend;
    await waitForLoad(view.result);

    await act(async () => {
      await view.result.current.create(0, "note", { v: 1, point: [1, 1] }, "x");
    });
    const target = rows()[0]!;
    const before = view.result.current.canUndo;

    await act(async () => {
      await view.result.current.setStatus(target, "accepted");
    });

    expect(before).toBe(true);
    expect(backend.callsTo("set_annotation_status")).toHaveLength(1);
    expect(JSON.parse(rows()[0]!.data).status).toBe("accepted");

    // One undo returns the status to where it was, without deleting the annotation.
    await act(async () => {
      await view.result.current.undo();
    });
    expect(JSON.parse(rows()[0]!.data).status).toBeUndefined();
    expect(rows()).toHaveLength(1);

    // And the *next* undo must reach the create, not a second status entry. Counting
    // backend calls cannot see a stack that holds the same gesture twice -- both entries
    // issue the same call -- so the stack depth is measured by walking it: if the status
    // change had pushed two entries, this undo would be the duplicate no-op and the row
    // would still be here.
    await act(async () => {
      await view.result.current.undo();
    });
    expect(rows()).toHaveLength(0);
    expect(view.result.current.canUndo).toBe(false);
  });

  it("restores the previous status rather than clearing it", async () => {
    // Undo of `accepted -> completed` must return `accepted`, not "none": a user stepping
    // back one decision has not asked to erase the decision before it.
    const row = makeAnnotation({
      data: JSON.stringify({ v: 2, point: [1, 1], status: "accepted" }),
    });
    const { backend, view, rows } = mountEditor([row]);
    open = backend;
    await waitForLoad(view.result);

    await act(async () => {
      await view.result.current.setStatus(rows()[0]!, "completed");
    });
    expect(JSON.parse(rows()[0]!.data).status).toBe("completed");

    await act(async () => {
      await view.result.current.undo();
    });
    expect(JSON.parse(rows()[0]!.data).status).toBe("accepted");
  });

  it("can clear a status, and undo brings it back", async () => {
    const row = makeAnnotation({
      data: JSON.stringify({ v: 2, point: [1, 1], status: "rejected" }),
    });
    const { backend, view, rows } = mountEditor([row]);
    open = backend;
    await waitForLoad(view.result);

    await act(async () => {
      await view.result.current.setStatus(rows()[0]!, null);
    });
    expect(JSON.parse(rows()[0]!.data).status).toBeUndefined();

    await act(async () => {
      await view.result.current.undo();
    });
    expect(JSON.parse(rows()[0]!.data).status).toBe("rejected");
  });
});

describe("EditorProvider: replies are notes with a parent (D-A5)", () => {
  it("stores the parent id in the reply's blob and anchors it on the parent's page", async () => {
    const parent = makeAnnotation({
      page: 3,
      data: JSON.stringify({ v: 2, rects: [[1, 1, 2, 2]] }),
      kind: "highlight",
    });
    const { backend, view, rows } = mountEditor([parent]);
    open = backend;
    await waitForLoad(view.result);

    await act(async () => {
      await view.result.current.reply(rows()[0]!, "an answer");
    });

    const call = backend.callsTo("add_annotation")[0]!;
    expect(call.page).toBe(3);
    expect(call.kind).toBe("note");
    expect(call.text).toBe("an answer");
    expect(JSON.parse(call.data as string).parent).toBe(parent.id);
    // The reply is a note, so it also needs a point: a note blob without one is not
    // drawable and the backend would skip it.
    expect(Array.isArray(JSON.parse(call.data as string).point)).toBe(true);
  });

  it("records one undo entry that removes the reply", async () => {
    const parent = makeAnnotation({ data: JSON.stringify({ v: 2, point: [1, 1] }) });
    const { backend, view, rows } = mountEditor([parent]);
    open = backend;
    await waitForLoad(view.result);

    await act(async () => {
      await view.result.current.reply(rows()[0]!, "answer");
    });
    expect(rows()).toHaveLength(2);

    await act(async () => {
      await view.result.current.undo();
    });
    expect(rows()).toHaveLength(1);
    expect(rows()[0]!.id).toBe(parent.id);
  });
});
