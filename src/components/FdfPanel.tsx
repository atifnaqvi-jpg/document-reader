import { useState } from "react";
import { save as saveFileDialog } from "@tauri-apps/plugin-dialog";
import { exportFdf, importFdf, saveFdf, toAppError } from "../api/invoke";

/** Reads a chosen file as text, the way `CommentPane` does (FileReader works in jsdom). */
function readFileText(file: File): Promise<string> {
  return new Promise((resolve, reject) => {
    const reader = new FileReader();
    reader.onload = () => resolve(String(reader.result ?? ""));
    reader.onerror = () => reject(reader.error ?? new Error("the file could not be read"));
    reader.readAsText(file);
  });
}

/**
 * The "Export/Import FDF" panel (P3.12.5, design D6).
 *
 * FDF is the Adobe form-data container, added beside XFDF (which stays supported in the Comments
 * pane). Export reads the values the document actually holds and writes them to a path the user
 * picks; import parses an FDF, fills the values that name this form's fillable fields into a new
 * sibling copy, and reports both the copy and the skipped count — a value that does not match is
 * counted, never silently dropped.
 */
export function FdfPanel({ documentId }: { documentId: string | null }) {
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [status, setStatus] = useState<string | null>(null);

  const handleExport = async () => {
    if (!documentId) return;
    setBusy(true);
    setError(null);
    setStatus(null);
    try {
      const result = await exportFdf(documentId);
      // The dialog is asked *before* anything is written, so a cancelled save leaves no file
      // and no status claiming one was written.
      const path = await saveFileDialog({
        defaultPath: "form-data.fdf",
        filters: [{ name: "FDF", extensions: ["fdf"] }],
      });
      if (typeof path !== "string") return;
      await saveFdf(result.contents, path);
      setStatus(
        `Exported ${result.exported} field value${result.exported === 1 ? "" : "s"} to ${path}.`,
      );
    } catch (e) {
      setError(`Export failed: ${toAppError(e).message}`);
    } finally {
      setBusy(false);
    }
  };

  const handleImport = async (file: File) => {
    if (!documentId) return;
    setBusy(true);
    setError(null);
    setStatus(null);
    try {
      const contents = await readFileText(file);
      const result = await importFdf(documentId, contents);
      setStatus(
        `Imported ${result.imported} field value${result.imported === 1 ? "" : "s"} into \
${result.path}.${result.skipped > 0 ? ` ${result.skipped} skipped.` : ""}`,
      );
    } catch (e) {
      setError(`Import failed: ${toAppError(e).message}`);
    } finally {
      setBusy(false);
    }
  };

  return (
    <section className="fdf-panel" role="region" aria-label="Export/Import FDF">
      <p className="fdf-hint muted">
        Carry this form&apos;s field values as an Adobe FDF file. XFDF (annotations) stays in the
        Comments pane.
      </p>
      <div className="fdf-actions">
        <button type="button" onClick={handleExport} disabled={!documentId || busy}>
          Export FDF
        </button>
        <label className="fdf-import">
          Import FDF
          <input
            type="file"
            accept=".fdf,application/vnd.fdf"
            disabled={!documentId || busy}
            onChange={(event) => {
              const file = event.target.files?.[0];
              // Reset first: choosing the same file twice fires no change event otherwise.
              event.target.value = "";
              if (file) void handleImport(file);
            }}
          />
        </label>
      </div>
      {error ? (
        <p className="fdf-error muted" role="alert">
          {error}
        </p>
      ) : null}
      {status ? (
        <p className="fdf-status muted" role="status">
          {status}
        </p>
      ) : null}
    </section>
  );
}
