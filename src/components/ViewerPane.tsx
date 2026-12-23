import { forwardRef, useCallback, useEffect, useImperativeHandle, useRef, useState } from "react";
import {
  getAppState,
  getDocumentPageCount,
  getDocumentPageRender,
  listFormFields,
  pageImageSrc,
  saveFormFields,
  setAppState,
  toAppError,
} from "../api/invoke";
import type { AppError, FormField, LibraryEntry, RenderedPage } from "../api/types";
import { AnnotationOverlay } from "./AnnotationOverlay";
import { FormOverlay } from "./FormOverlay";
import { FillSignSurface } from "./FillSignSurface";
import { RedactionOverlay } from "./RedactionOverlay";
import type { PageMetrics } from "./AnnotationOverlay";
import { TextRunOverlay, EncryptedBanner } from "./TextEdit";
import { SelectionMenu } from "./SelectionMenu";
import { useEditor } from "../state/EditorProvider";

/** Zoom levels offered by the viewer. Scale multiplies the PDF's nominal 96 DPI. */
const ZOOM_LEVELS = [0.5, 0.75, 1, 1.5, 2, 3] as const;
const DEFAULT_ZOOM = 2;

/** Page layouts offered by the viewer (P3.10.1, design D2/D11). */
export type ViewerLayout = "single" | "continuous" | "facing" | "continuous-facing";
export const VIEWER_LAYOUTS: readonly ViewerLayout[] = [
  "single",
  "continuous",
  "facing",
  "continuous-facing",
];
const DEFAULT_LAYOUT: ViewerLayout = "single";
/** AppState key for the persisted layout preference (design D6). */
export const LAYOUT_KEY = "reading.layout";

function parseLayout(stored: string | null): ViewerLayout {
  return VIEWER_LAYOUTS.includes(stored as ViewerLayout)
    ? (stored as ViewerLayout)
    : DEFAULT_LAYOUT;
}

/** A request to move the viewer to a page. The nonce makes an identical request (same
 * page, same document — e.g. clicking the same search hit twice) retrigger the effect. */
export interface JumpRequest {
  page: number;
  nonce: number;
}

/**
 * Commands the viewer exposes to the rest of the app (P1.9 D6). The menu lives in App
 * while the page and zoom state live here, so the menu drives the viewer through this
 * handle rather than the state being lifted — the P1 architecture keeps viewer state
 * local on purpose.
 */
export interface ViewerHandle {
  step: (delta: number) => void;
  goToFirst: () => void;
  goToLast: () => void;
  zoomIn: () => void;
  zoomOut: () => void;
  /** Current page, zero-based, for "bookmark this page". */
  getCurrentPage: () => number;
  /** P3.10.1: the page layout, local to the viewer like zoom (design D15). */
  getLayout: () => ViewerLayout;
  setLayout: (layout: ViewerLayout) => void;
}

export const ViewerPane = forwardRef<ViewerHandle, {
  entry: LibraryEntry | null;
  jump?: JumpRequest | null;
  /**
   * P2-D9: whether the annotation layer is composited into the raster. Owned by the
   * caller because the View menu drives it and the two must not disagree.
   */
  annotationsVisible?: boolean;
  /** Reports the visible page up so the editor can scope its annotation list. */
  onPageChange?: (page: number) => void;
}>(function ViewerPane({ entry, jump, onPageChange, annotationsVisible = true }, ref) {

  const [page, setPage] = useState(0);
  const [pageCount, setPageCount] = useState<number | null>(null);
  const [zoom, setZoom] = useState<number>(DEFAULT_ZOOM);
  const [layout, setLayoutState] = useState<ViewerLayout>(DEFAULT_LAYOUT);
  const [layoutReady, setLayoutReady] = useState(false);
  const [rendered, setRendered] = useState<RenderedPage | null>(null);
  const [error, setError] = useState<AppError | null>(null);
  const [rendering, setRendering] = useState(false);
  /**
   * The document's form fields, loaded once per document (P3.3 D6).
   *
   * Read separately from the page render because a field's page is a property of the document,
   * not of the page being shown: fetching it per page would re-walk `/AcroForm` on every turn
   * and could still disagree between pages. An empty array means "no form", which is a normal
   * state for most PDFs and must not surface an error.
   */
  const [formFields, setFormFields] = useState<FormField[]>([]);
  /**
   * The most recent fill refusal, reported **beside** the page (P3.3 D6).
   *
   * Kept apart from `error` on purpose. `error` means "this page could not be shown", and it
   * replaces the page with a notice — correct for a render failure, wrong for a refused fill: the
   * document is fine, the user's text simply was not written. Reusing `error` here unmounted the
   * page and the overlay mid-edit, which is a worse outcome than the refusal itself.
   */
  const [fillError, setFillError] = useState<AppError | null>(null);
  /**
   * Why a signature placement was refused. Kept apart from `fillError`, which holds a failed
   * command: a refusal is a rule the user hit (I-F7), so showing it as a backend error would
   * suggest the app is broken rather than that the placement was not allowed.
   */
  const [signNotice, setSignNotice] = useState<string | null>(null);
  /**
   * Field values the user has changed but not saved (P3.3 D8).
   *
   * The overlay reports them and never writes, so this array is the whole of "there are unsaved
   * form edits". It drives the Save control, and its emptiness is what makes Save meaningful: no
   * pending values, nothing to write.
   */
  const [pendingFills, setPendingFills] = useState<{ name: string; value: string }[]>([]);
  /** Bumped after each successful save so the overlay drops its drafts (P3.3 D7). */
  const [formSavedAt, setFormSavedAt] = useState(0);
  const [savingForm, setSavingForm] = useState(false);
  const {
    annotations,
    activeTool,
    textEditMode,
    setTextEditMode,
    pageRuns,
    redactMode,
    redactionMarks,
    addRedactionMark,
    fillSignMode,
    fillSignKind,
    fillSignText,
  } = useEditor();

  // Renders are async and can be superseded by a newer page/zoom request. Tracking the
  // in-flight request lets a stale response be dropped instead of flashing over the
  // current page. The backend caches by (doc, page, scale), so a late result is never
  // wasted, only out of order.
  const requestRef = useRef(0);

  const docId = entry?.id ?? null;
  const jumpPage = jump?.page ?? null;
  const jumpNonce = jump?.nonce ?? 0;

  // Reset per-document state when the selection changes, so the page number of the
  // previous document does not carry into the new one.
  useEffect(() => {
    setPage(0);
    setRendered(null);
    setError(null);
    setPageCount(entry?.pages ?? null);
    // A refusal belongs to the document it was raised against, so it must not follow the user
    // to the next one.
    setFillError(null);
    setSignNotice(null);
    // Unsaved edits belong to the document too: carrying them onto another document would write
    // one document's values into another's fields.
    setPendingFills([]);

    if (!docId) return;
    let cancelled = false;
    // The import-time page count can be null, so an authoritative count is fetched
    // from the renderer.
    getDocumentPageCount(docId)
      .then((count) => {
        if (!cancelled) setPageCount(count);
      })
      .catch((e) => {
        if (!cancelled) setError(toAppError(e));
      });
    return () => {
      cancelled = true;
    };
  }, [docId, entry?.pages]);

  // Latest count, readable from the jump effect without making `pageCount` a dependency:
  // including it would re-run the jump whenever the count arrives and yank the user back
  // to the hit page after they had already navigated away.
  const pageCountRef = useRef<number | null>(null);
  pageCountRef.current = pageCount;

  // Persisted layout preference (P3.10.1, design D6). Read back on mount, matching ReadingMode's
  // durable-copy approach, and write only after the read-back so the default cannot overwrite a
  // stored choice before it arrives.
  useEffect(() => {
    let cancelled = false;
    getAppState(LAYOUT_KEY)
      .then((stored) => {
        if (!cancelled) setLayoutState(parseLayout(stored));
      })
      .catch(() => {
        // A missing row is the normal first run; keep the default.
      })
      .finally(() => {
        if (!cancelled) setLayoutReady(true);
      });
    return () => {
      cancelled = true;
    };
  }, []);

  useEffect(() => {
    if (!layoutReady) return;
    void setAppState(LAYOUT_KEY, layout).catch(() => {
      // Persistence is best-effort; reading must not break if the DB is unavailable.
    });
  }, [layout, layoutReady]);

  // The form's fields are a property of the document, so they load once per document rather
  // than per page (P3.3 D6). A failure here is not fatal to viewing: the page still renders
  // and only the interactive layer is missing, so the error is logged rather than raised over
  // the page — a form reader that refuses to show the page because the form could not be read
  // would be worse than one that shows it inert.
  useEffect(() => {
    setFormFields([]);
    if (!docId) return;
    let cancelled = false;
    listFormFields(docId)
      .then((fields) => {
        if (!cancelled) setFormFields(fields);
      })
      .catch((e) => {
        // A file the forms engine cannot parse is a flat-looking document, not an error state:
        // `open_bytes` refuses XFA and malformed forms by name, and the viewer's job here is
        // still to show the pages. The refusal is reported where a *fill* is requested.
        console.warn("could not read the document's form fields", toAppError(e));
      });
    return () => {
      cancelled = true;
    };
  }, [docId]);

  /**
   * Writes every pending field value in one file, when the user asks (P3.3 D8, P2-D2).
   *
   * Nothing else in this component writes. Typing and clicking are local state, because the P2
   * rule is that the user decides when anything is written — a tick that produced a file was a
   * write the user never requested. One call here means one versioned copy for one save, not one
   * per field.
   *
   * The fields adopted are the ones re-read from the copy, so the controls show the file's answer
   * rather than the strings typed. The page image still shows the original, which is correct: the
   * original is unmodified.
   */
  const saveFormEdits = useCallback(async () => {
    if (!docId || pendingFills.length === 0 || savingForm) return;
    setSavingForm(true);
    try {
      const result = await saveFormFields(docId, pendingFills);
      setFormFields(result.fields);
      setPendingFills([]);
      // Bumping this is what tells the overlay the save landed, so it drops its drafts and defers
      // to the saved values (D7).
      setFormSavedAt((current) => current + 1);
      setFillError(null);
    } catch (e) {
      // A refusal is about the document, not the viewer: the page and the overlay stay mounted so
      // the user's unsaved text is not destroyed by an error that is not about the text.
      setFillError(toAppError(e));
    } finally {
      setSavingForm(false);
    }
  }, [docId, pendingFills, savingForm]);

  // A search hit asks the viewer to go to a specific page. Clamping happens here rather
  // than at the call site because `pageCount` is only authoritative after the count
  // request resolves, so the caller cannot know the last page. The nonce means clicking
  // the same hit twice still re-fires.
  const lastJumpNonce = useRef(0);
  useEffect(() => {
    if (jumpPage === null || jumpNonce === lastJumpNonce.current) return;
    lastJumpNonce.current = jumpNonce;

    const count = pageCountRef.current;
    const target = count !== null ? Math.min(jumpPage, Math.max(0, count - 1)) : jumpPage;
    setPage(Math.max(0, target));
  }, [jumpPage, jumpNonce]);

  useEffect(() => {
    if (!docId) return;

    const request = ++requestRef.current;
    setRendering(true);
    setError(null);

    getDocumentPageRender(docId, page, zoom, annotationsVisible)
      .then((result) => {
        if (request !== requestRef.current) return;
        setRendered(result);
      })
      .catch((e) => {
        if (request !== requestRef.current) return;
        setError(toAppError(e));
      })
      .finally(() => {
        if (request === requestRef.current) setRendering(false);
      });
  }, [docId, page, zoom, annotationsVisible]);

  const step = useCallback(
    (delta: number) => {
      setPage((current) => {
        const next = current + delta;
        if (next < 0) return 0;
        if (pageCount !== null && next > pageCount - 1) return pageCount - 1;
        return next;
      });
    },
    [pageCount],
  );

  const goToFirst = useCallback(() => setPage(0), []);
  const goToLast = useCallback(() => {
    if (pageCount !== null) setPage(Math.max(0, pageCount - 1));
  }, [pageCount]);

  const zoomBy = useCallback((delta: number) => {
    setZoom((current) => {
      const index = ZOOM_LEVELS.indexOf(current as (typeof ZOOM_LEVELS)[number]);
      // An unlisted value (only reachable if the list changes shape) falls back to the
      // nearest step rather than jumping to an end of the range.
      const from = index === -1 ? ZOOM_LEVELS.indexOf(DEFAULT_ZOOM) : index;
      const next = Math.min(Math.max(from + delta, 0), ZOOM_LEVELS.length - 1);
      return ZOOM_LEVELS[next];
    });
  }, []);

  // The page state the menu reads for "bookmark this page", kept in a ref so the handle
  // does not change identity on every page turn.
  const pageRef = useRef(page);
  pageRef.current = page;

  const layoutRef = useRef(layout);
  layoutRef.current = layout;
  const setLayout = useCallback((next: ViewerLayout) => {
    setLayoutState(parseLayout(next));
  }, []);

  // Report the visible page upward for the editor's benefit. Kept in a ref too, so a
  // caller passing an inline lambda does not re-run the effect on every render.
  const onPageChangeRef = useRef(onPageChange);
  onPageChangeRef.current = onPageChange;
  useEffect(() => {
    onPageChangeRef.current?.(page);
  }, [page]);

  useImperativeHandle(
    ref,
    () => ({
      step,
      goToFirst,
      goToLast,
      zoomIn: () => zoomBy(1),
      zoomOut: () => zoomBy(-1),
      getCurrentPage: () => pageRef.current,
      getLayout: () => layoutRef.current,
      setLayout,
    }),
    [step, goToFirst, goToLast, zoomBy, setLayout],
  );

  // Keyboard navigation: a reader is a keyboard-first surface, and arrows/PageUp/Down
  // are what people reach for before any on-screen control.
  useEffect(() => {
    if (!docId) return;
    const onKey = (event: KeyboardEvent) => {
      if (event.key === "ArrowRight" || event.key === "PageDown") {
        event.preventDefault();
        step(1);
      } else if (event.key === "ArrowLeft" || event.key === "PageUp") {
        event.preventDefault();
        step(-1);
      } else if (event.key === "Home") {
        event.preventDefault();
        setPage(0);
      } else if (event.key === "End" && pageCount !== null) {
        event.preventDefault();
        setPage(pageCount - 1);
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [docId, pageCount, step]);

  // Escape leaves the text picker (P2.4). It claims the key in the capture phase, before
  // ReadingModeProvider sees it, so one Escape cannot both leave the picker and drop out
  // of fullscreen -- the same rule the menu follows for its own panel.
  useEffect(() => {
    if (!textEditMode) return;
    const onKey = (event: KeyboardEvent) => {
      if (event.key !== "Escape") return;
      event.preventDefault();
      setTextEditMode(false);
    };
    window.addEventListener("keydown", onKey, true);
    return () => window.removeEventListener("keydown", onKey, true);
  }, [textEditMode, setTextEditMode]);

  if (!entry) {
    return (
      <div className="pane-empty">
        <p>No document open.</p>
        <p className="muted">Select a document from the library, or open a new file.</p>
      </div>
    );
  }

  const lastPage = pageCount !== null ? pageCount - 1 : null;

  return (
    <div className="viewer" data-layout={layout}>
      <header className="viewer-header">
        <h1>{entry.title ?? "(untitled)"}</h1>
        <div className="viewer-controls">
          <button
            type="button"
            onClick={() => step(-1)}
            disabled={page === 0}
            aria-label="Previous page"
          >
            ‹
          </button>
          <span className="page-indicator">
            {pageCount === null ? page + 1 : `${page + 1} / ${pageCount}`}
          </span>
          <button
            type="button"
            onClick={() => step(1)}
            disabled={lastPage !== null && page >= lastPage}
            aria-label="Next page"
          >
            ›
          </button>
          <label className="zoom-control">
            Zoom
            <select value={zoom} onChange={(event) => setZoom(Number(event.target.value))}>
              {ZOOM_LEVELS.map((level) => (
                <option key={level} value={level}>
                  {Math.round(level * 100)}%
                </option>
              ))}
            </select>
          </label>
          {/* The only control that writes form data (P3.3 D8). Disabled with nothing pending,
              because a save that writes an unchanged copy is a file the user did not ask for. */}
          <button
            type="button"
            className="viewer-save-forms"
            onClick={() => void saveFormEdits()}
            disabled={pendingFills.length === 0 || savingForm}
            title={
              pendingFills.length === 0
                ? "No unsaved form changes"
                : `Save ${pendingFills.length} changed field${pendingFills.length === 1 ? "" : "s"} to a new copy`
            }
          >
            {savingForm ? "Saving…" : "Save form edits"}
          </button>
        </div>
        <dl className="metadata">
          <div>
            <dt>Author</dt>
            <dd>{entry.author ?? "—"}</dd>
          </div>
          <div>
            <dt>Format</dt>
            <dd>{entry.format.toUpperCase()}</dd>
          </div>
          <div>
            <dt>Path</dt>
            <dd className="path">{entry.path}</dd>
          </div>
        </dl>
      </header>

      {/* P2.4 T7: a protected document opened and reads normally; only in-place editing is
          unavailable. The notice says that much and names the explicit way forward, so nothing
          here is modal or alarming. It sits **above** the page area in the viewer column (P3.6
          S3.3, design §2), not inside `.viewer-canvas`: a banner at the top of the scroll range
          scrolls out of view with the page it describes, and takes a line of the scroll rather
          than shrinking the visible page. In flow above a `flex: 1` canvas, it shrinks the page. */}
      <EncryptedBanner entry={entry} />

      <div className="viewer-canvas">
        {error ? (
          <div className="render-error" role="alert">
            <p>
              {error.code === "RENDER_UNAVAILABLE"
                ? "This format cannot be displayed as pages."
                : "Could not render this page."}
            </p>
            <p className="muted">{error.message}</p>
          </div>
        ) : null}

        {rendered && !error ? (
          <div className="page-stage">
            <img
              className="page-image"
              src={pageImageSrc(rendered)}
              // Explicit pixel size from the backend (P1-D2): the container is sized
              // before the PNG decodes, so a page turn does not reflow the viewer.
              width={rendered.width}
              height={rendered.height}
              alt={`Page ${page + 1}`}
            />
            {/* P3.8.6: the selectable text layer (S5.1/S5.2), derived from the page's real PDF
                text layer through `get_page_text_runs`. It sits under the interactive overlays so
                form widgets and the active tool still win their clicks, and it is not mounted in
                the modes that own the pointer (text picker, redaction, Fill & Sign, a drawing
                tool) -- those are already mutually exclusive with each other for the same reason. */}
            {!redactMode && !textEditMode && !fillSignMode && !activeTool ? (
              <SelectionMenu
                entry={entry}
                page={page}
                metrics={pageMetrics(rendered, page, zoom)}
              />
            ) : null}
            {/* The text picker replaces the annotation overlay rather than stacking on it:
                both are full-surface pointer targets, and two live layers would make what a
                click means depend on z-order. Leaving edit mode restores the overlay. */}
            {redactMode ? (
              // Redaction outranks the other two layers: it is the only one whose next action is
              // irreversible, so a click meant to mark must never land on an annotation instead.
              <RedactionOverlay
                metrics={pageMetrics(rendered, page, zoom)}
                marks={redactionMarks.filter((mark) => mark.page === page)}
                onMark={(rect) => addRedactionMark(page, rect)}
                enabled
              />
            ) : textEditMode ? (
              <TextRunOverlay metrics={pageMetrics(rendered, page, zoom)} runs={pageRuns} />
            ) : fillSignMode ? (
              // A drawn signature is a drag over the page, so it needs the surface to itself: with
              // the annotation layer live underneath, a stroke would also create an ink row.
              <FillSignSurface
                metrics={pageMetrics(rendered, page, zoom)}
                runs={pageRuns}
                mode={fillSignKind}
                typedText={fillSignText}
                onRefused={setSignNotice}
              />
            ) : (
              <>
                {annotationsVisible ? (
                  <AnnotationOverlay
                    metrics={pageMetrics(rendered, page, zoom)}
                    annotations={annotations}
                  />
                ) : null}
                {/* Forms sit above annotations and below redaction and text edit (§10-F1). A
                    widget is a control the user types into, so it must win a click over a
                    highlight drawn in the same place; a redaction mark must win over both,
                    because it is the only one whose next action cannot be undone. */}
                {formFields.length > 0 ? (
                  <FormOverlay
                    metrics={pageMetrics(rendered, page, zoom)}
                    fields={formFields}
                    onPendingChange={setPendingFills}
                    savedAt={formSavedAt}
                  />
                ) : null}
              </>
            )}
            {/* The refusal notice (P3.6 S3.2, design §2). It **overlays** the page rather than
                sitting below it: a sentence explaining a refused stroke must appear where the
                stroke was, and a notice in the scrolling column landed under the raster and took
                a line of layout whether or not anything had been refused. It is a descendant of
                `.page-stage`, so it is anchored to the sheet (`position: absolute`; the CSS fact
                is guarded in `tests/app_css_chrome.rs`). A refusal is not an error -- the document
                is fine -- so it is a status, not an alert. */}
            {signNotice ? (
              <p className="page-toast" data-testid="page-toast" role="status">
                {signNotice}
              </p>
            ) : null}
          </div>
        ) : null}

        {rendering ? <p className="muted">Rendering page…</p> : null}

        {fillError ? (
          <p className="form-error" role="alert">
            {fillError.message}
          </p>
        ) : null}
      </div>
    </div>
  );
});

/**
 * PDF points for a rendered page.
 *
 * The backend renders at the PDF's nominal 96 DPI multiplied by `scale`, and a PDF point
 * is 1/72", so points = renderedPixels / scale. Deriving it here keeps the viewer from
 * needing a second round trip just to learn the page box.
 */
function pagePoints(rendered: RenderedPage, scale: number): number {
  const safeScale = scale > 0 ? scale : 1;
  return rendered.height / safeScale;
}

function pageMetrics(
  rendered: RenderedPage,
  pageNumber: number,
  scale: number,
): PageMetrics {
  return {
    pageNumber,
    width: rendered.width,
    height: rendered.height,
    pageHeightPoints: pagePoints(rendered, scale),
    scale,
  };
}
