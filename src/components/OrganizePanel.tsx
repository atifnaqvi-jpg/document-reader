/**
 * P3.4: the organize-completion surface — insert, combine, crop, page numbering.
 *
 * These four extend the page surface that already does rotate/delete/move/extract/split. They live
 * in one panel because they are all **in-process lopdf operations** on the page tree (D-O9): none
 * touches the qpdf sidecar, so none shares compress's failure story and none belongs beside it.
 *
 * Two things are stated here rather than left to be discovered:
 *
 * 1. **A crop hides, it does not delete.** `/CropBox` is a view property like `/Rotate`: the content
 *    outside the box stays in the file and stays extractable. A user who crops a confidential
 *    column believing it is gone has been misled by a silent UI, so the panel says the opposite in
 *    plain words, and `editor::pages::crop_pages` leaves the content stream untouched to match.
 *
 * 2. **Every operation writes a sibling copy; the original file is never modified.** That is the
 *    same rule the rest of the page surface follows, and the panel names the convention before the
 *    click rather than after.
 */

import { useCallback, useState } from "react";
import {
  combineDocuments,
  cropPages,
  deletePages,
  insertPages,
  numberPages,
  restorePage,
  restoreRotation,
  rotatePage,
  toAppError,
} from "../api/invoke";
import type { CropResult } from "../api/invoke";
import { useEditor } from "../state/EditorProvider";

/** Where a stamped number goes. */
export type NumberPlacement = "top" | "bottom";

export interface OrganizePanelProps {
  documentId: string;
  /** 1-based page numbers the user has selected. */
  selectedPages: number[];
  /**
   * Total pages, so an insert point of `pageCount + 1` (append) can be offered.
   *
   * `null` when the library row does not know yet -- `LibraryEntry::pages` is optional, and an
   * import that has not been counted has none. The insert-point bound is then omitted rather than
   * guessed: `max = 1` from a fabricated 0 would forbid every position but the first, which is
   * worse than no bound at all.
   */
  pageCount: number | null;
  /** Opens a file picker and resolves to the chosen paths. Injected so tests need no dialog. */
  pickFiles?: (multiple: boolean) => Promise<string[]>;
  onWrote?: (path: string) => void;
}

const NO_PICKER = "file picking is not available in this build";

export function OrganizePanel({
  documentId,
  selectedPages,
  pageCount,
  pickFiles,
  onWrote,
}: OrganizePanelProps) {
  const { recordPageOp } = useEditor();
  const [busy, setBusy] = useState(false);
  const [message, setMessage] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);

  const [insertBefore, setInsertBefore] = useState(1);
  const [numberFrom, setNumberFrom] = useState(1);
  const [placement, setPlacement] = useState<NumberPlacement>("bottom");
  const [crop, setCrop] = useState({ x0: 0, y0: 0, x1: 612, y1: 792 });

  const guard = useCallback(
    async (action: () => Promise<void>) => {
      setBusy(true);
      setError(null);
      setMessage(null);
      try {
        await action();
      } catch (thrown) {
        setError(toAppError(thrown).message);
      } finally {
        setBusy(false);
      }
    },
    [],
  );

  const doInsert = useCallback(
    () =>
      guard(async () => {
        if (!pickFiles) throw new Error(NO_PICKER);
        const [donor] = await pickFiles(false);
        if (!donor) return;
        const path = await insertPages(documentId, donor, insertBefore);
        setMessage(`Inserted before page ${insertBefore}. Written to ${path}`);
        onWrote?.(path);
      }),
    [documentId, guard, insertBefore, onWrote, pickFiles],
  );

  const doCombine = useCallback(
    () =>
      guard(async () => {
        if (!pickFiles) throw new Error(NO_PICKER);
        const donors = await pickFiles(true);
        if (donors.length === 0) return;
        const path = await combineDocuments(documentId, donors);
        setMessage(
          `Combined ${donors.length} document${donors.length === 1 ? "" : "s"}. Written to ${path}`,
        );
        onWrote?.(path);
      }),
    [documentId, guard, onWrote, pickFiles],
  );

  // C-9 / U-3 (option (c)): rotate and delete kept their undo wiring when they moved here --
  // one stack entry per command, undo restores the prior rotation / page at its index.
  const doRotate = useCallback(
    () =>
      guard(async () => {
        const page = selectedPages[0];
        if (page === undefined) throw new Error("select the page to rotate first");
        const result = await rotatePage(documentId, page, 90);
        recordPageOp({
          label: "Rotate 90°",
          undo: async () => {
            await restoreRotation(documentId, page, result.before);
          },
          redo: async () => {
            await rotatePage(documentId, page, 90);
          },
        });
        setMessage(`${result.path} (page now ${result.rotation}°)`);
        onWrote?.(result.path);
      }),
    [documentId, guard, onWrote, recordPageOp, selectedPages],
  );

  const doDelete = useCallback(
    () =>
      guard(async () => {
        const page = selectedPages[0];
        if (page === undefined) throw new Error("select the page to delete first");
        const result = await deletePages(documentId, [page]);
        recordPageOp({
          label: "Delete page",
          undo: async () => {
            // Restoring in reading order keeps each index meaning its original position.
            for (const removed of result.removed) {
              await restorePage(documentId, removed.index, removed.pageRef, removed.rotation);
            }
          },
          redo: async () => {
            await deletePages(documentId, [page]);
          },
        });
        setMessage(result.path);
        onWrote?.(result.path);
      }),
    [documentId, guard, onWrote, recordPageOp, selectedPages],
  );

  const doCrop = useCallback(
    () =>
      guard(async () => {
        if (selectedPages.length === 0) {
          throw new Error("select the pages to crop first");
        }
        const outcome: CropResult = await cropPages(
          documentId,
          selectedPages,
          crop.x0,
          crop.y0,
          crop.x1,
          crop.y1,
        );
        setMessage(
          `Cropped ${outcome.pages} page${outcome.pages === 1 ? "" : "s"}. Written to ${outcome.path}`,
        );
        onWrote?.(outcome.path);
      }),
    [crop, documentId, guard, onWrote, selectedPages],
  );

  const doNumber = useCallback(
    () =>
      guard(async () => {
        // "Number every page" needs the count. With none, `length: 0` would number nothing and
        // still report success -- so this refuses with the reason instead of writing a no-op.
        if (selectedPages.length === 0 && pageCount === null) {
          throw new Error(
            "the page count is not known yet, so \"every page\" cannot be resolved; " +
              "select a page or reopen the document once it has been counted",
          );
        }
        const pages =
          selectedPages.length > 0
            ? selectedPages
            : Array.from({ length: pageCount ?? 0 }, (_, index) => index + 1);
        const path = await numberPages(
          documentId,
          pages,
          numberFrom,
          placement === "top",
        );
        setMessage(
          `Numbered ${pages.length} page${pages.length === 1 ? "" : "s"} from ${numberFrom}. ` +
            `Written to ${path}`,
        );
        onWrote?.(path);
      }),
    [documentId, guard, numberFrom, onWrote, pageCount, placement, selectedPages],
  );

  return (
    <section className="organize-panel" aria-label="Organize pages">
      <p className="organize-note">
        Every action here writes a new copy beside your document. The original file is never
        modified.
      </p>

      <fieldset disabled={busy}>
        <legend>Rotate or delete a page</legend>
        <p>
          Rotate turns the selected page 90° clockwise; Delete removes it. Both write a new copy
          and can be undone.
        </p>
        <button type="button" onClick={doRotate}>
          Rotate 90°
        </button>
        <button type="button" onClick={doDelete}>
          Delete page
        </button>
      </fieldset>

      <fieldset disabled={busy}>
        <legend>Insert pages from another document</legend>
        <label>
          Before page{" "}
          <input
            type="number"
            min={1}
            max={pageCount === null ? undefined : pageCount + 1}
            value={insertBefore}
            onChange={(event) => setInsertBefore(Number(event.target.value))}
          />
        </label>
        <button type="button" onClick={doInsert}>
          Choose a document…
        </button>
      </fieldset>

      <fieldset disabled={busy}>
        <legend>Combine documents</legend>
        <p>Appends the documents you pick, in the order you pick them.</p>
        <button type="button" onClick={doCombine}>
          Choose documents…
        </button>
      </fieldset>

      <fieldset disabled={busy}>
        <legend>Crop the selected pages</legend>
        <p className="crop-caveat">
          A crop changes what is displayed and printed. It <strong>does not delete</strong>{" "}
          anything: the content outside the box stays in the file. To remove content for good, use
          Redact.
        </p>
        {(["x0", "y0", "x1", "y1"] as const).map((key) => (
          <label key={key}>
            {key.toUpperCase()}{" "}
            <input
              type="number"
              value={crop[key]}
              onChange={(event) =>
                setCrop((previous) => ({ ...previous, [key]: Number(event.target.value) }))
              }
            />
          </label>
        ))}
        <button type="button" onClick={doCrop}>
          Crop {selectedPages.length || 0} selected page
          {selectedPages.length === 1 ? "" : "s"}
        </button>
      </fieldset>

      <fieldset disabled={busy}>
        <legend>Page numbering</legend>
        <label>
          First number{" "}
          <input
            type="number"
            min={0}
            value={numberFrom}
            onChange={(event) => setNumberFrom(Number(event.target.value))}
          />
        </label>
        <label>
          Position{" "}
          <select
            value={placement}
            onChange={(event) => setPlacement(event.target.value as NumberPlacement)}
          >
            <option value="bottom">Bottom centre</option>
            <option value="top">Top centre</option>
          </select>
        </label>
        <button type="button" onClick={doNumber}>
          {selectedPages.length > 0
            ? `Number ${selectedPages.length} selected page${selectedPages.length === 1 ? "" : "s"}`
            : "Number every page"}
        </button>
      </fieldset>

      {message ? (
        <p className="organize-message" role="status">
          {message}
        </p>
      ) : null}
      {error ? (
        <p className="organize-error" role="alert">
          {error}
        </p>
      ) : null}
    </section>
  );
}
