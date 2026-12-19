/**
 * C-9 / U-3: page operations enter the undo stack.
 *
 * The page commands write a derived copy beside the original rather than editing the
 * annotation table, and `runDerived` used to run them without recording anything, so
 * Rotate and Delete were the two edits the Undo button could not reach. The ruling is
 * option (c): keep the derived copy, record the page's prior state, and let undo restore
 * it. One command is one stack entry -- two presses to undo one rotation reads as broken
 * undo. They are rendered by the Organize pages panel (the catalogue hint always promised
 * rotate there), so the tests mount that panel.
 */

import { act, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, describe, expect, it } from "vitest";
import { OrganizePanel } from "./OrganizePanel";
import { PagesPanel } from "./PagesPanel";
import { EditorProvider, useEditor } from "../state/EditorProvider";
import { installFakeBackend, type FakeBackend } from "../test/tauri";

type RotationSnapshot = { rotation: number; explicit: boolean };
type PageRef = { number: number; generation: number };
type RemovedPage = { index: number; rotation: RotationSnapshot; pageRef: PageRef };

interface PageState {
  backend: FakeBackend;
  editor: () => ReturnType<typeof useEditor>;
  rotation: () => RotationSnapshot;
  pages: () => RemovedPage[];
}

let open: FakeBackend | null = null;

afterEach(() => {
  open?.teardown();
  open = null;
});

/**
 * A real `PagesPanel` inside a real `EditorProvider`, backed by a fake IPC boundary that
 * models the one page's rotation (or the three pages) the commands act on. The model is
 * updated by the same commands the product calls, so an undo that does not call
 * `restore_rotation` leaves the state rotated and fails here.
 */
function mountPages(
  options: { rotation?: RotationSnapshot; pages?: RemovedPage[]; page?: number } = {},
): PageState {
  const backend = installFakeBackend();
  open = backend;
  let rotation: RotationSnapshot = options.rotation ?? { rotation: 270, explicit: false };
  let pages: RemovedPage[] = (options.pages ?? []).map((page, index) => ({
    ...page,
    index: index + 1,
  }));
  let editor: ReturnType<typeof useEditor> | null = null;

  backend.on("list_annotations", () => []);
  backend.on("redact_marks", () => []);
  backend.on("get_app_state", () => null);
  backend.on("set_app_state", () => null);
  backend.on("compress_availability", () => null);
  backend.on("rotate_page", (args) => {
    const degrees = args.degrees as number;
    const before = { ...rotation };
    rotation = {
      rotation: (((rotation.rotation + degrees) % 360) + 360) % 360,
      explicit: true,
    };
    return { path: "/books/a (rotated 1).pdf", rotation: rotation.rotation, before };
  });
  backend.on("restore_rotation", (args) => {
    rotation = { ...(args.rotation as RotationSnapshot) };
    return "/books/a (rotation restored 1).pdf";
  });
  backend.on("delete_pages", (args) => {
    const numbers = args.pages as number[];
    const removed = pages.filter((page) => numbers.includes(page.index));
    pages = pages
      .filter((page) => !numbers.includes(page.index))
      .map((page, index) => ({ ...page, index: index + 1 }));
    return { path: "/books/a (pages removed 1).pdf", removed };
  });
  backend.on("restore_page", (args) => {
    const index = args.index as number;
    const next = [...pages];
    next.splice(index - 1, 0, {
      index,
      pageRef: args.pageRef as PageRef,
      rotation: args.rotation as RotationSnapshot,
    });
    pages = next.map((page, position) => ({ ...page, index: position + 1 }));
    return "/books/a (page restored 1).pdf";
  });
  backend.on("extract_pages", () => "/books/a (extracted 1).pdf");

  function Probe() {
    editor = useEditor();
    return null;
  }

  render(
    <EditorProvider documentId="doc-1" page={0}>
      <OrganizePanel
        documentId="doc-1"
        selectedPages={[options.page ?? 1]}
        pageCount={3}
        pickFiles={async () => []}
      />
      <Probe />
    </EditorProvider>,
  );

  return {
    backend,
    editor: () => {
      if (!editor) throw new Error("the provider has not rendered yet");
      return editor;
    },
    rotation: () => rotation,
    pages: () => pages,
  };
}

describe("C-9 / U-3: page operations enter the undo stack", () => {
  it("a page rotation is one undo and undo restores the previous rotation", async () => {
    // The prior state is the inherited case: the page states no /Rotate of its own and
    // takes 270 from its ancestor. Undo must restore *that* -- not rotate back, which
    // would leave an explicit /Rotate where there was none (design §4).
    const state = mountPages({ rotation: { rotation: 270, explicit: false } });
    await waitFor(() => expect(state.backend.callsTo("list_annotations")).toHaveLength(1));

    fireEvent.click(screen.getByRole("button", { name: "Rotate 90°" }));
    await waitFor(() => expect(state.backend.callsTo("rotate_page")).toHaveLength(1));
    expect(state.rotation()).toEqual({ rotation: 0, explicit: true });

    // Exactly one stack entry: one undo empties the stack.
    expect(state.editor().canUndo).toBe(true);
    await act(async () => {
      await state.editor().undo();
    });
    expect(state.editor().canUndo).toBe(false);
    expect(state.backend.callsTo("restore_rotation")).toHaveLength(1);
    expect(state.backend.callsTo("restore_rotation")[0].rotation).toEqual({
      rotation: 270,
      explicit: false,
    });
    expect(state.rotation()).toEqual({ rotation: 270, explicit: false });

    // Redo puts the turn back, through the same command the first click used.
    expect(state.editor().canRedo).toBe(true);
    await act(async () => {
      await state.editor().redo();
    });
    expect(state.backend.callsTo("rotate_page")).toHaveLength(2);
    expect(state.rotation()).toEqual({ rotation: 0, explicit: true });
    expect(state.editor().canRedo).toBe(false);
  });

  it("a page deletion is one undo and undo restores the page at its index", async () => {
    const state = mountPages({
      page: 2,
      pages: [
        { index: 1, rotation: { rotation: 0, explicit: false }, pageRef: { number: 11, generation: 0 } },
        { index: 2, rotation: { rotation: 90, explicit: true }, pageRef: { number: 22, generation: 0 } },
        { index: 3, rotation: { rotation: 0, explicit: false }, pageRef: { number: 33, generation: 0 } },
      ],
    });
    await waitFor(() => expect(state.backend.callsTo("list_annotations")).toHaveLength(1));

    fireEvent.click(screen.getByRole("button", { name: "Delete page" }));
    await waitFor(() => expect(state.backend.callsTo("delete_pages")).toHaveLength(1));
    expect(state.pages().map((page) => page.pageRef.number)).toEqual([11, 33]);

    // Exactly one entry for the one command.
    expect(state.editor().canUndo).toBe(true);
    await act(async () => {
      await state.editor().undo();
    });
    expect(state.editor().canUndo).toBe(false);
    expect(state.backend.callsTo("restore_page")).toHaveLength(1);
    const restored = state.backend.callsTo("restore_page")[0];
    expect(restored.index).toBe(2);
    expect(restored.pageRef).toEqual({ number: 22, generation: 0 });
    expect(restored.rotation).toEqual({ rotation: 90, explicit: true });
    expect(state.pages().map((page) => page.pageRef.number)).toEqual([11, 22, 33]);

    // Redo deletes it again.
    await act(async () => {
      await state.editor().redo();
    });
    expect(state.backend.callsTo("delete_pages")).toHaveLength(2);
    expect(state.pages().map((page) => page.pageRef.number)).toEqual([11, 33]);
  });

  it("leaves the other page operations undo-less (extract stays in Pages and export)", async () => {
    // The row names rotate and delete only; extract still writes a copy with no entry.
    // Extract lives in the Pages and export panel (PagesPanel), so mount that one for it.
    const backend = installFakeBackend();
    open = backend;
    let editor: ReturnType<typeof useEditor> | null = null;
    backend.on("list_annotations", () => []);
    backend.on("redact_marks", () => []);
    backend.on("get_app_state", () => null);
    backend.on("set_app_state", () => null);
    backend.on("compress_availability", () => null);
    backend.on("extract_pages", () => "/books/a (extracted 1).pdf");
    function Probe() {
      editor = useEditor();
      return null;
    }
    render(
      <EditorProvider documentId="doc-1" page={0}>
        <PagesPanel documentId="doc-1" documentPath="/books/a.pdf" page={1} />
        <Probe />
      </EditorProvider>,
    );
    await waitFor(() => expect(backend.callsTo("list_annotations")).toHaveLength(1));

    fireEvent.click(screen.getByRole("button", { name: "Extract page" }));
    await waitFor(() => expect(backend.callsTo("extract_pages")).toHaveLength(1));
    expect(editor!.canUndo).toBe(false);
  });
});
