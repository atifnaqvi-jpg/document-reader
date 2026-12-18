/**
 * P3.7.3: the page and export tools, as a tool-owned panel.
 *
 * ## Why these are one panel
 *
 * Rotate, delete, extract, split, flatten, watermark, compress and decrypt all act on the
 * document's **pages**, not on the current selection. Before P3.7 they were an always-mounted
 * `Pages and export` fieldset above the viewer, so the page did not begin until ~470 px down at
 * 200% zoom (1.6.2 hand test). They are the `pages` panel now: a card summons it, it opens beside
 * the document, and the document stays mounted.
 *
 * ## Why the page box is not here
 *
 * The `Page` number input is the *page indicator* P3.7.5 keeps in the persistent row: it says
 * which page the tools target, the same way Undo/Redo/Save are always available. Only the
 * operations moved, and `EditorPane` passes the selected page down, so the two halves still agree
 * about what "this page" means without a second copy of the state.
 *
 * ## Every operation writes a sibling copy
 *
 * The note stating that is not decoration: D2 promises the original is never changed, and the
 * surface says so before the click rather than after. Compress and decrypt report through the same
 * saved-path channel as the five page buttons, so one banner serves the whole group.
 */

import { useState } from "react";
import {
  addWatermark,
  deletePages,
  exportFlattened,
  extractPages,
  restorePage,
  restoreRotation,
  rotatePage,
  splitDocument,
  toAppError,
} from "../api/invoke";
import type { AppError } from "../api/types";
import { useEditor } from "../state/EditorProvider";
import { CompressAction } from "./CompressDialog";

export function PagesPanel({
  documentId,
  documentPath,
  page,
}: {
  documentId: string;
  /** The file path, so the decrypt confirmation names a specific document (P2.4 T8). */
  documentPath: string;
  /** The one-based page the tools act on, from the persistent page indicator. */
  page: number;
}) {
  const { decryptCopyToFile, recordPageOp } = useEditor();

  const [saving, setSaving] = useState(false);
  const [savedPath, setSavedPath] = useState<string | null>(null);
  const [saveError, setSaveError] = useState<AppError | null>(null);
  const [watermark, setWatermark] = useState("");
  // P2.4 T8: removing protection is deliberate, so it is a three-step flow -- open the form,
  // read what it will do, then confirm with the password. `pendingDecrypt` holds the typed
  // password only long enough to submit it (T10 keeps it out of persistence and events).
  const [decryptOpen, setDecryptOpen] = useState(false);
  const [decryptPassword, setDecryptPassword] = useState("");
  const [decrypting, setDecrypting] = useState(false);

  /**
   * Runs a page/export operation, which always produces a new file rather than touching
   * the original.
   */
  const runDerived = async (operation: () => Promise<string | string[]>) => {
    setSaving(true);
    setSaveError(null);
    setSavedPath(null);
    try {
      const result = await operation();
      setSavedPath(Array.isArray(result) ? result.join("\n") : result);
    } catch (e) {
      setSaveError(toAppError(e));
    } finally {
      setSaving(false);
    }
  };

  /**
   * Removes protection from a copy (P2.4 T8).
   *
   * Only reached after the confirmation has been read, and the password is cleared from
   * component state as soon as the call returns, whether it worked or not: a rejected
   * password must not linger in a field for the next attempt to submit by accident.
   */
  const confirmDecrypt = async () => {
    setDecrypting(true);
    setSaveError(null);
    try {
      const outcome = await decryptCopyToFile(decryptPassword);
      if (outcome) {
        setSavedPath(outcome.path);
        setDecryptOpen(false);
      }
    } finally {
      setDecryptPassword("");
      setDecrypting(false);
    }
  };

  return (
    <fieldset className="editor-pages">
      <legend>Pages and export</legend>
      <button
        type="button"
        disabled={saving}
        onClick={() =>
          runDerived(async () => {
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
            return `${result.path} (page now ${result.rotation}°)`;
          })
        }
      >
        Rotate 90°
      </button>
      <button
        type="button"
        disabled={saving}
        onClick={() =>
          runDerived(async () => {
            const result = await deletePages(documentId, [page]);
            recordPageOp({
              label: "Delete page",
              undo: async () => {
                // Restoring in reading order keeps each index meaning its original position.
                for (const removed of result.removed) {
                  await restorePage(
                    documentId,
                    removed.index,
                    removed.pageRef,
                    removed.rotation,
                  );
                }
              },
              redo: async () => {
                await deletePages(documentId, [page]);
              },
            });
            return result.path;
          })
        }
      >
        Delete page
      </button>
      <button
        type="button"
        disabled={saving}
        onClick={() => runDerived(() => extractPages(documentId, [page]))}
      >
        Extract page
      </button>
      <button
        type="button"
        disabled={saving}
        onClick={() => runDerived(() => splitDocument(documentId, page))}
      >
        Split here
      </button>
      <button
        type="button"
        disabled={saving}
        onClick={() => runDerived(() => exportFlattened(documentId))}
      >
        Export flattened
      </button>
      <label>
        Watermark
        <input
          type="text"
          value={watermark}
          placeholder="DRAFT"
          onChange={(event) => setWatermark(event.target.value)}
        />
      </label>
      <button
        type="button"
        disabled={saving || watermark.trim() === ""}
        onClick={() => runDerived(() => exportFlattened(documentId, watermark))}
      >
        Export with watermark
      </button>
      <button
        type="button"
        disabled={saving || watermark.trim() === ""}
        onClick={() => runDerived(() => addWatermark(documentId, watermark))}
      >
        Watermark a copy
      </button>
      {/* D18: compress writes a `(compressed)` sibling and never touches the original, exactly
          like the buttons above it. It moved here with them in P3.7.3: it is a page/document write,
          and a user who has just split or flattened a document is already in the right place to
          compress it. */}
      <CompressAction documentId={documentId} />
      {/* T8: the only path from a protected document to an editable one. Offered whether or not
          the open document is protected, because the user may be about to open one; the
          confirmation states plainly that protection is dropped on the new copy only. */}
      <button
        type="button"
        title="Save an unprotected copy of a password-protected document"
        onClick={() => {
          setSaveError(null);
          setSavedPath(null);
          setDecryptPassword("");
          setDecryptOpen(true);
        }}
        disabled={decrypting}
      >
        Decrypt a copy…
      </button>
      <p className="muted">These write a new file. The original is never changed.</p>

      {savedPath ? (
        <p className="editor-saved" role="status">
          Saved to <span className="path">{savedPath}</span>
        </p>
      ) : null}

      {decryptOpen ? (
        <div className="editor-confirm danger" role="dialog" aria-label="Confirm decrypt">
          <p>
            Save an unprotected copy of <span className="path">{documentPath}</span>?
          </p>
          <p className="muted">
            Protection will be removed on the new copy only. The original file is not
            changed and stays protected. Nothing is re-encrypted.
          </p>
          <label>
            Password
            <input
              type="password"
              value={decryptPassword}
              // Autofocus because the dialog exists to take one value; the field is not
              // persisted anywhere and is cleared as soon as the call returns (T10).
              autoFocus
              onChange={(event) => setDecryptPassword(event.target.value)}
            />
          </label>
          <div>
            <button
              type="button"
              onClick={() => void confirmDecrypt()}
              disabled={decrypting || decryptPassword === ""}
            >
              {decrypting ? "Decrypting…" : "Decrypt a copy"}
            </button>
            <button
              type="button"
              onClick={() => {
                setDecryptPassword("");
                setDecryptOpen(false);
              }}
              disabled={decrypting}
            >
              Cancel
            </button>
          </div>
        </div>
      ) : null}

      {saveError ? (
        <div className="editor-error" role="alert">
          <p>{saveError.message}</p>
          <button type="button" onClick={() => setSaveError(null)}>
            Dismiss
          </button>
        </div>
      ) : null}
    </fieldset>
  );
}
