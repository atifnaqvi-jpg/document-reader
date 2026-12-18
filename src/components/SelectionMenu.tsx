import { useCallback, useEffect, useRef, useState } from "react";
import type { PointerEvent as ReactPointerEvent } from "react";
import { getPageTextRuns, indexDocument, toAppError } from "../api/invoke";
import type {
  AnnotationKind,
  HighlightData,
  IndexStatus,
  LibraryEntry,
  PageOutcome,
  PageTextRun,
} from "../api/types";
import { isImageOnlyPage, pageOutcome, textRunIdKey } from "../api/types";
import { useIndexStatus } from "../hooks/useIndexStatus";
import { DEFAULT_STYLES, useEditor } from "../state/EditorProvider";
import { dragToRect, pdfToPage } from "../state/geometry";
import type { UiRect } from "../state/geometry";
import type { PageMetrics } from "./AnnotationOverlay";

/**
 * The selectable-text layer and its selection menu (P3.8.6 — S5.1 and S5.2).
 *
 * ## The selection surface
 *
 * The viewer renders each page as a raster `<img>`. P3.8.3/P3.8.4 made the selectable text a real
 * PDF text layer (invisible, `3 Tr`) in the searchable copy, and `get_page_text_runs` reads it —
 * including the recognised words on a scanned page. This layer places one transparent DOM span
 * per run at the run's own box (through `pdfToPage`, the same conversion the highlight overlay
 * and the text picker use), so the browser's own text selection works on the page without a
 * second coordinate path. It is **derived from** the real PDF layer, not a replacement for it:
 * the durable layer is still the PDF content.
 *
 * It is shown only in ordinary reading; the text picker, redaction and Fill & Sign own the
 * pointer in their modes and are mutually exclusive with it, as they already are with each other.
 *
 * ## The two questions the menu answers (S5.1, S5.2)
 *
 * - **S5.2:** the menu anchors to the selection, not the pointer. Its position comes from the
 *   bounding box of the selected runs (or the dragged rectangle on a page with no text layer),
 *   never from the mouse coordinates.
 * - **S5.1:** "Recognize text" is offered when the page is not born-digital, read from the
 *   per-page `PageOutcome` P3.8.5 exposes: `recognised` (a scanned page whose text is the derived
 *   layer) or `nothing` (`isImageOnlyPage` — no text layer and nothing recognisable). A
 *   born-digital page (`textLayer`) has its own text and does not offer it, and an unknown page
 *   does not either (unknown is not image-only). Invoking it runs `index_document` for the
 *   document, the same command the OCR panel uses; automatic indexing at import is unchanged
 *   (Q3: an addition, not a replacement).
 * - Where the page's text is not its own — `recognised`, or `nothing` where the drag selects a
 *   region because there is no text to select — the menu quotes P3.8.1 §2 verbatim, limits
 *   included. A born-digital page does not: the statement is about recognition.
 */

/** P3.8.1 §2's statement, quoted verbatim wherever the product speaks about recognised text. */
export const RECOGNISED_SELECTION_STATEMENT =
  "Selectable text from recognition — and it can be wrong. Recognised text is selectable from a derived layer — and the layer can be wrong. On a scanned page the selectable text is derived from recognition and may be imperfect: a word can be misread, split or misplaced, and the layer is not the page's original text because the page had none. A wrong layer is invisible by construction — nothing on the page shows that a selected word was recognised incorrectly. No claim of recognition accuracy is made. English only and Windows only are unchanged.";

const MARK_ACTIONS: { kind: AnnotationKind; label: string; glyph: string }[] = [
  { kind: "highlight", label: "Highlight", glyph: "▮" },
  { kind: "underline", label: "Underline", glyph: "U" },
  { kind: "strikeout", label: "Strikeout", glyph: "S" },
];

interface SelectionState {
  /** Selected text; empty when the selection is a region on a page with no text layer. */
  text: string;
  /** Page-space box the menu anchors to. */
  box: UiRect;
  /** Runs the selection intersects, for the markup actions. */
  runs: PageTextRun[];
}

function runBox(run: PageTextRun, metrics: PageMetrics): UiRect | null {
  if (!run.rect) return null;
  return pdfToPage(run.rect, metrics.scale, metrics.pageHeightPoints);
}

function union(boxes: UiRect[]): UiRect | null {
  if (boxes.length === 0) return null;
  const x0 = Math.min(...boxes.map((box) => box.x));
  const y0 = Math.min(...boxes.map((box) => box.y));
  const x1 = Math.max(...boxes.map((box) => box.x + box.width));
  const y1 = Math.max(...boxes.map((box) => box.y + box.height));
  return { x: x0, y: y0, width: x1 - x0, height: y1 - y0 };
}

/** Whether the page is scanned — i.e. its text (if any) came from recognition, not the page. */
function isScannedPage(status: IndexStatus | null, page: number): boolean {
  const outcome: PageOutcome | null = pageOutcome(status, page);
  return isImageOnlyPage(status, page) || outcome?.outcome === "recognised";
}

export function SelectionMenu({
  entry,
  page,
  metrics,
}: {
  entry: LibraryEntry;
  page: number;
  metrics: PageMetrics | null;
}) {
  const { create } = useEditor();
  const { status } = useIndexStatus(entry.id);
  const [runs, setRuns] = useState<PageTextRun[]>([]);
  const [selection, setSelection] = useState<SelectionState | null>(null);
  const [dragRect, setDragRect] = useState<UiRect | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const layerRef = useRef<HTMLDivElement | null>(null);
  const dragStart = useRef<{ x: number; y: number } | null>(null);

  const scanned = isScannedPage(status, page);
  const noTextLayer = runs.length === 0;

  // Read the page's text layer for selection. The same read the text picker uses, but fetched for
  // reading rather than only while that picker is on; a refusal simply leaves no selectable
  // spans and is not raised over the page.
  useEffect(() => {
    let cancelled = false;
    setSelection(null);
    setError(null);
    getPageTextRuns(entry.id, page)
      .then((list) => {
        if (!cancelled) setRuns(list);
      })
      .catch(() => {
        if (!cancelled) setRuns([]);
      });
    return () => {
      cancelled = true;
    };
  }, [entry.id, page]);

  const clearSelection = useCallback(() => {
    setSelection(null);
    window.getSelection()?.removeAllRanges();
  }, []);

  const readTextSelection = useCallback(() => {
    const layer = layerRef.current;
    if (!layer || !metrics) return;
    const current = window.getSelection();
    if (!current || current.isCollapsed || current.rangeCount === 0) {
      // A region selection (no text layer) is owned by the drag handlers, not by this read.
      setSelection((previous) => (previous && previous.text === "" ? previous : null));
      return;
    }
    const range = current.getRangeAt(0);
    if (!layer.contains(range.commonAncestorContainer)) {
      setSelection(null);
      return;
    }
    const text = current.toString().trim();
    if (!text) {
      setSelection((previous) => (previous && previous.text === "" ? previous : null));
      return;
    }
    const spans = Array.from(layer.querySelectorAll<HTMLElement>("[data-run-key]"));
    const selectedRuns = runs.filter((run) => {
      if (!run.rect) return false;
      const key = textRunIdKey(run.runId);
      const span = spans.find((element) => element.dataset.runKey === key);
      if (!span) return false;
      try {
        return range.intersectsNode(span);
      } catch {
        return false;
      }
    });
    const box = union(
      selectedRuns.map((run) => runBox(run, metrics)).filter((b): b is UiRect => b !== null),
    );
    if (!box) return;
    setSelection({ text, box, runs: selectedRuns });
  }, [metrics, runs]);

  // Clicking outside the layer (and its menu) dismisses; Escape dismisses too.
  useEffect(() => {
    if (!selection) return;
    const onKey = (event: KeyboardEvent) => {
      if (event.key !== "Escape") return;
      event.preventDefault();
      event.stopPropagation();
      clearSelection();
    };
    const onDown = (event: MouseEvent) => {
      const layer = layerRef.current;
      if (layer && !layer.contains(event.target as Node)) clearSelection();
    };
    window.addEventListener("keydown", onKey, true);
    document.addEventListener("mousedown", onDown);
    return () => {
      window.removeEventListener("keydown", onKey, true);
      document.removeEventListener("mousedown", onDown);
    };
  }, [selection, clearSelection]);

  const localPoint = (event: ReactPointerEvent) => {
    const bounds = layerRef.current?.getBoundingClientRect();
    const left = bounds?.left ?? 0;
    const top = bounds?.top ?? 0;
    return { x: event.clientX - left, y: event.clientY - top };
  };

  // On a page with no text layer there is nothing to select as text, so a drag selects the region
  // the user wants recognised — the surface where text is unselectable.
  const regionSelection = scanned && noTextLayer;
  const onPointerDown = (event: ReactPointerEvent) => {
    if (!regionSelection) return;
    const point = localPoint(event);
    dragStart.current = point;
    setDragRect({ x: point.x, y: point.y, width: 0, height: 0 });
    setSelection(null);
  };
  const onPointerMove = (event: ReactPointerEvent) => {
    if (!dragStart.current) return;
    const point = localPoint(event);
    setDragRect(dragToRect(dragStart.current, point));
  };
  const onPointerUp = (event: ReactPointerEvent) => {
    if (!dragStart.current) return;
    const point = localPoint(event);
    const rect = dragToRect(dragStart.current, point);
    dragStart.current = null;
    setDragRect(null);
    if (rect.width >= 4 && rect.height >= 4) {
      setSelection({ text: "", box: rect, runs: [] });
    } else {
      setSelection(null);
    }
  };

  const copySelection = useCallback(async () => {
    if (!selection || !selection.text) return;
    try {
      if (typeof navigator === "undefined" || !navigator.clipboard?.writeText) {
        throw new Error("The clipboard is not available in this window.");
      }
      await navigator.clipboard.writeText(selection.text);
      clearSelection();
    } catch (cause: unknown) {
      setError(cause instanceof Error ? cause.message : toAppError(cause).message);
    }
  }, [selection, clearSelection]);

  const markSelection = useCallback(
    async (kind: AnnotationKind) => {
      if (!selection || selection.runs.length === 0) return;
      const rects = selection.runs
        .map((run) => run.rect)
        .filter((rect): rect is NonNullable<typeof rect> => rect !== null)
        .map((rect): [number, number, number, number] => [rect.x0, rect.y0, rect.x1, rect.y1]);
      if (rects.length === 0) return;
      const style = DEFAULT_STYLES[kind];
      const data: HighlightData = { v: 1, rects, color: style.color, opacity: style.opacity };
      const written = await create(page, kind, data, selection.text);
      if (written) clearSelection();
    },
    [selection, create, page, clearSelection],
  );

  const recognise = useCallback(async () => {
    setBusy(true);
    setError(null);
    try {
      await indexDocument(entry.id);
      clearSelection();
    } catch (cause: unknown) {
      setError(toAppError(cause).message);
    } finally {
      setBusy(false);
    }
  }, [entry.id, clearSelection]);

  if (!metrics) return null;

  const anchor = selection
    ? { x: selection.box.x + selection.box.width / 2, y: selection.box.y }
    : null;

  return (
    <div
      ref={layerRef}
      className="selection-layer"
      data-testid="selection-layer"
      data-region-selection={regionSelection ? "true" : "false"}
      onMouseUp={readTextSelection}
      onPointerDown={onPointerDown}
      onPointerMove={onPointerMove}
      onPointerUp={onPointerUp}
    >
      {runs.map((run) => {
        const box = runBox(run, metrics);
        if (!box) return null;
        const key = textRunIdKey(run.runId);
        return (
          <span
            key={key}
            data-run-key={key}
            className="selection-run"
            style={{
              left: `${box.x}px`,
              top: `${box.y}px`,
              width: `${Math.max(1, box.width)}px`,
              height: `${Math.max(1, box.height)}px`,
              fontSize: `${run.fontSize * metrics.scale}px`,
            }}
          >
            {run.text}
          </span>
        );
      })}

      {dragRect ? (
        <div
          className="selection-marquee"
          style={{
            left: `${dragRect.x}px`,
            top: `${dragRect.y}px`,
            width: `${dragRect.width}px`,
            height: `${dragRect.height}px`,
          }}
        />
      ) : null}

      {selection && anchor ? (
        <div
          className="selection-menu"
          role="menu"
          aria-label="Selection actions"
          style={{ left: `${anchor.x}px`, top: `${anchor.y}px` }}
        >
          {selection.text ? (
            <>
              <div
                className="selection-menu-row selection-menu-icons"
                role="group"
                aria-label="Quick actions"
              >
                <button
                  type="button"
                  aria-label="Copy"
                  title="Copy"
                  onClick={() => void copySelection()}
                >
                  <span aria-hidden="true">⧉</span>
                </button>
                {MARK_ACTIONS.map((action) => (
                  <button
                    key={action.kind}
                    type="button"
                    aria-label={action.label}
                    title={action.label}
                    onClick={() => void markSelection(action.kind)}
                  >
                    <span aria-hidden="true">{action.glyph}</span>
                  </button>
                ))}
              </div>
              <div
                className="selection-menu-row selection-menu-labels"
                role="group"
                aria-label="More actions"
              >
                <button type="button" onClick={() => void copySelection()}>
                  Copy text
                </button>
                {scanned ? (
                  <button type="button" onClick={() => void recognise()} disabled={busy}>
                    {busy ? "Recognising…" : "Recognize text"}
                  </button>
                ) : null}
              </div>
            </>
          ) : scanned ? (
            <div
              className="selection-menu-row selection-menu-labels"
              role="group"
              aria-label="More actions"
            >
              <button type="button" onClick={() => void recognise()} disabled={busy}>
                {busy ? "Recognising…" : "Recognize text"}
              </button>
            </div>
          ) : null}
          {scanned ? (
            <p className="selection-menu-note muted">{RECOGNISED_SELECTION_STATEMENT}</p>
          ) : null}
          {error ? (
            <p className="selection-menu-error" role="alert">
              {error}
            </p>
          ) : null}
        </div>
      ) : null}
    </div>
  );
}
