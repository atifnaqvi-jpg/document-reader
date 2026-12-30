/**
 * P3.16.3 — the Compare files panel (design D8/D9).
 *
 * The open document is the left (before) side of the comparison. The panel picks the second
 * document from the library list or by Browse…, lists one row per page that differs — pages
 * added, removed or reordered, changed text runs with before/after, annotations added or
 * removed — and clicking a row jumps the viewer to that page and highlights the changed runs
 * in the open document. Compare writes nothing.
 */

import { useCallback, useEffect, useState } from "react";
import { open as openFileDialog } from "@tauri-apps/plugin-dialog";
import { compareDocuments, getPageTextRuns, toAppError } from "../api/invoke";
import type { ComparePageDiff, CompareResult, LibraryEntry } from "../api/types";
import { useEditor } from "../state/EditorProvider";

function plural(count: number, singular: string, pluralForm: string): string {
  return `${count} ${count === 1 ? singular : pluralForm}`;
}

function rowSummary(row: ComparePageDiff): string {
  const parts: string[] = [];
  if (row.kind === "added") parts.push("Page added");
  else if (row.kind === "removed") parts.push("Page removed");
  else if (row.kind === "reordered") {
    parts.push(
      row.otherPage ? `Page reordered to page ${row.otherPage}` : "Page reordered",
    );
  } else parts.push("Changed");
  if (row.textChanges.length > 0) {
    parts.push(`${plural(row.textChanges.length, "text run", "text runs")} changed`);
  }
  if (row.annotationsAdded.length > 0) {
    parts.push(`${plural(row.annotationsAdded.length, "annotation", "annotations")} added`);
  }
  if (row.annotationsRemoved.length > 0) {
    parts.push(
      `${plural(row.annotationsRemoved.length, "annotation", "annotations")} removed`,
    );
  }
  return `Page ${row.page} — ${parts.join(", ")}`;
}

export function ComparePanel({
  documentId,
  entries,
  onNavigateToPage,
}: {
  documentId: string | null;
  entries: LibraryEntry[];
  onNavigateToPage?: (page: number) => void;
}) {
  const { setCompareHighlight, setSelectedId } = useEditor();
  const [otherId, setOtherId] = useState("");
  const [otherLabel, setOtherLabel] = useState<string | null>(null);
  const [result, setResult] = useState<CompareResult | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [activeRow, setActiveRow] = useState<number | null>(null);

  const choices = entries.filter((entry) => entry.id !== documentId);

  useEffect(() => {
    setOtherId("");
    setOtherLabel(null);
    setResult(null);
    setError(null);
    setActiveRow(null);
    setCompareHighlight(null);
  }, [documentId, setCompareHighlight]);

  useEffect(
    () => () => {
      setCompareHighlight(null);
    },
    [setCompareHighlight],
  );

  const runCompare = useCallback(
    async (
      second: { otherDocumentId?: string; otherPath?: string },
      label: string,
    ) => {
      if (!documentId) return;
      setBusy(true);
      setError(null);
      setResult(null);
      setActiveRow(null);
      setCompareHighlight(null);
      try {
        setResult(await compareDocuments(documentId, second));
        setOtherLabel(label);
      } catch (cause: unknown) {
        setError(toAppError(cause).message);
      } finally {
        setBusy(false);
      }
    },
    [documentId, setCompareHighlight],
  );

  const browse = useCallback(async () => {
    try {
      const picked = await openFileDialog({
        multiple: false,
        filters: [{ name: "PDF", extensions: ["pdf"] }],
      });
      if (typeof picked !== "string") return;
      setOtherId("");
      await runCompare({ otherPath: picked }, picked);
    } catch (cause: unknown) {
      setError(toAppError(cause).message);
    }
  }, [runCompare]);

  const chooseRow = useCallback(
    async (row: ComparePageDiff, index: number) => {
      if (!documentId) return;
      setActiveRow(index);
      const page = row.page - 1;
      onNavigateToPage?.(page);
      // The open document is the before side, so the changed runs that exist here carry the
      // before text. A run added only in the other document has no box on this page.
      const wanted = new Set(
        row.textChanges.map((change) => change.before).filter((text) => text !== ""),
      );
      try {
        const runs = await getPageTextRuns(documentId, page);
        const matched = runs.filter((run) => wanted.has(run.text));
        setCompareHighlight(matched.length > 0 ? { page, runs: matched } : null);
      } catch {
        setCompareHighlight(null);
      }
      if (row.annotationsRemoved.length > 0) {
        setSelectedId(row.annotationsRemoved[0].id);
      }
    },
    [documentId, onNavigateToPage, setCompareHighlight, setSelectedId],
  );

  return (
    <section className="compare-panel" role="region" aria-label="Compare files">
      <h3 className="compare-title">Compare files</h3>
      <p className="muted">
        The open document is the before side; pick a second document to compare it with.
      </p>
      <label className="compare-picker">
        Compare with
        <select
          aria-label="Compare with"
          value={otherId}
          disabled={busy}
          onChange={(event) => {
            const id = event.target.value;
            setOtherId(id);
            if (!id) {
              setResult(null);
              setOtherLabel(null);
              setCompareHighlight(null);
              return;
            }
            const found = entries.find((entry) => entry.id === id);
            void runCompare(
              { otherDocumentId: id },
              found?.title ?? found?.path ?? id,
            );
          }}
        >
          <option value="">Choose a document…</option>
          {choices.map((entry) => (
            <option key={entry.id} value={entry.id}>
              {entry.title ?? entry.path}
            </option>
          ))}
        </select>
      </label>
      <button type="button" onClick={() => void browse()} disabled={busy}>
        Browse…
      </button>

      {otherLabel && result ? (
        <p className="compare-target" data-testid="compare-target">
          Comparing with {otherLabel}
        </p>
      ) : null}
      {error ? (
        <p className="compare-error" role="alert">
          {error}
        </p>
      ) : null}

      {result ? (
        result.differences.length === 0 ? (
          <p data-testid="compare-no-differences">No differences.</p>
        ) : (
          <div>
            <p>
              {plural(result.differences.length, "page differs", "pages differ")}.
            </p>
            <ul
              className="compare-differences"
              aria-label="Differences"
              data-testid="compare-differences"
            >
              {result.differences.map((row, index) => (
                <li key={`${row.page}:${row.kind}:${row.otherPage ?? "left"}:${index}`}>
                  <button
                    type="button"
                    className={`compare-row${activeRow === index ? " selected" : ""}`}
                    aria-pressed={activeRow === index}
                    onClick={() => void chooseRow(row, index)}
                  >
                    <span className="compare-row-summary">{rowSummary(row)}</span>
                    {row.textChanges.map((change, changeIndex) => (
                      <span
                        key={`change:${changeIndex}`}
                        className="compare-text-change"
                        data-testid="compare-text-change"
                      >
                        {change.before || "(added)"} → {change.after || "(removed)"}
                      </span>
                    ))}
                    {row.annotationsAdded.map((annotation, at) => (
                      <span
                        key={`added:${annotation.id}:${at}`}
                        className="compare-annotation"
                        data-testid="compare-annotation-added"
                      >
                        Added {annotation.kind}: {annotation.text || "(no text)"}
                      </span>
                    ))}
                    {row.annotationsRemoved.map((annotation, at) => (
                      <span
                        key={`removed:${annotation.id}:${at}`}
                        className="compare-annotation"
                        data-testid="compare-annotation-removed"
                      >
                        Removed {annotation.kind}: {annotation.text || "(no text)"}
                      </span>
                    ))}
                  </button>
                </li>
              ))}
            </ul>
          </div>
        )
      ) : null}
    </section>
  );
}
