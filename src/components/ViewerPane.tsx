import {
  forwardRef,
  useCallback,
  useEffect,
  useImperativeHandle,
  useMemo,
  useRef,
  useState,
} from "react";
import {
  getAppState,
  getDocumentPageCount,
  getDocumentPageRender,
  getDocumentPageText,
  getPageTextRuns,
  listFormFields,
  saveFormFields,
  setAppState,
  speakText,
  stopSpeaking,
  toAppError,
} from "../api/invoke";
import type {
  AppError,
  FormField,
  LibraryEntry,
  PageTextRun,
  RenderedPage,
} from "../api/types";
import { EncryptedBanner } from "./TextEdit";
import { IconChevronLeft, IconChevronRight } from "./icons";
import { PageStage, ViewerStrip, quantisedScale, stripUnits } from "./ViewerStrip";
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
/** P3.11.1: the slow, fixed autoscroll rate, in CSS pixels per second. */
const AUTOSCROLL_PX_PER_SECOND = 40;

function parseLayout(stored: string | null): ViewerLayout {
  return VIEWER_LAYOUTS.includes(stored as ViewerLayout)
    ? (stored as ViewerLayout)
    : DEFAULT_LAYOUT;
}

/** Zoom-to-fit choices (P3.10.3, design D10). `null` means the manual zoom is in force. */
export type ViewerFit = "page" | "width" | "height" | "actual";
export const VIEWER_FITS: readonly ViewerFit[] = ["page", "width", "height", "actual"];
export const VIEWER_FIT_LABELS: Record<ViewerFit, string> = {
  page: "Fit page",
  width: "Fit width",
  height: "Fit height",
  actual: "Actual size",
};
/** AppState key for the persisted fit preference (design D6). */
export const FIT_KEY = "reading.fit";

function parseFit(stored: string | null): ViewerFit | null {
  return VIEWER_FITS.includes(stored as ViewerFit) ? (stored as ViewerFit) : null;
}

/** The render scale the provider honours; also keeps a degenerate column from producing 0. */
function clampFitScale(scale: number): number {
  return Math.min(8, Math.max(0.1, scale));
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
  /** P3.10.3: the zoom-to-fit choice, local to the viewer like zoom (design D15). */
  getFit: () => ViewerFit | null;
  setFit: (fit: ViewerFit | null) => void;
  /** P3.11.1: whether the page column is autoscrolling (design D2). */
  getAutoscroll: () => boolean;
  toggleAutoscroll: () => void;
  /** P3.11.3: whether the viewer is showing the reflow text view (design D4). */
  getReflow: () => boolean;
  toggleReflow: () => void;
  /** P3.11.4: whether the current page is being read aloud (design D5). */
  getReadAloud: () => boolean;
  toggleReadAloud: () => void;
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
  const [fit, setFitState] = useState<ViewerFit | null>(null);
  const [fitReady, setFitReady] = useState(false);
  /** P3.11.1: autoscroll is a viewer mode local to this pane, not persisted (design D2). */
  const [autoscroll, setAutoscrollState] = useState(false);
  /** P3.11.3: the reading reflow view (design D4), also a local viewer mode. */
  const [reflow, setReflowState] = useState(false);
  const [reflowRuns, setReflowRuns] = useState<PageTextRun[]>([]);
  const [reflowLoading, setReflowLoading] = useState(false);
  const [reflowError, setReflowError] = useState<AppError | null>(null);
  /** P3.11.4: read aloud is a local viewer mode too (design D5). */
  const [readAloud, setReadAloudState] = useState(false);
  const [readAloudError, setReadAloudError] = useState<AppError | null>(null);
  /** P3.11.2: where the zoom floating menu is anchored, in viewer coordinates; null = closed. */
  const [zoomMenu, setZoomMenu] = useState<{ x: number; y: number } | null>(null);
  /** The page column's usable box (the canvas content box), live from ResizeObserver. */
  const [column, setColumn] = useState<{ width: number; height: number } | null>(null);
  /** Nominal (scale 1) page dimensions learned from the first render of each page. */
  const [pageSizes, setPageSizes] = useState<
    Record<number, { width: number; height: number }>
  >({});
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
   * Why a signature placement was refused, and the page it was raised on. Kept apart from
   * `fillError`, which holds a failed command: a refusal is a rule the user hit (I-F7), so
   * showing it as a backend error would suggest the app is broken rather than that the
   * placement was not allowed.
   */
  const [signNotice, setSignNotice] = useState<{ page: number; reason: string } | null>(null);
  /**
   * Field values the user has changed but not saved (P3.3 D8), keyed by page so a continuous
   * strip with overlays on several pages keeps each page's pending values apart.
   *
   * The overlay reports them and never writes, so this map is the whole of "there are unsaved
   * form edits". It drives the Save control, and its emptiness is what makes Save meaningful: no
   * pending values, nothing to write.
   */
  const [pendingByPage, setPendingByPage] = useState<
    Record<number, { name: string; value: string }[]>
  >({});
  const pendingFills = useMemo(() => Object.values(pendingByPage).flat(), [pendingByPage]);
  /** Bumped after each successful save so the overlay drops its drafts (P3.3 D7). */
  const [formSavedAt, setFormSavedAt] = useState(0);
  const [savingForm, setSavingForm] = useState(false);
  const { allAnnotations, textEditMode, setTextEditMode, pageRuns, runsByPage, selectedRun } =
    useEditor();

  const facing = layout === "facing" || layout === "continuous-facing";
  const continuousLayout = layout === "continuous" || layout === "continuous-facing";
  // P3.10.2/P3.10.4: every layout except single renders through the strip; facing spreads
  // group pages into units (design D12).
  const usesStrip = layout !== "single" && pageCount !== null && pageCount > 0;
  const stripLayoutUnits = useMemo(
    () => (pageCount !== null ? stripUnits(pageCount, facing) : []),
    [pageCount, facing],
  );

  // P3.10.3 (design D4/D9/D10): a continuous scale computed from the page column and the page's
  // nominal size. Fit height fits the tallest page known so far, so the whole strip shares one
  // scale; Actual size is scale 1.0 (the viewer's nominal). With no geometry or no rendered page
  // yet, the manual zoom stays in force until both arrive. In facing the fitted width is the
  // spread's width, summed from the pages' rotated rendered dimensions (design D12).
  const fitScale = useMemo(() => {
    if (fit === null) return null;
    if (fit === "actual") return 1;
    if (!column) return null;
    const known = Object.values(pageSizes);
    const reference = pageSizes[page] ?? known[0];
    if (!reference) return null;
    let referenceWidth = reference.width;
    if (facing) {
      const unit = stripLayoutUnits.find((candidate) => candidate.pages.includes(page));
      if (unit) {
        referenceWidth = unit.pages.reduce(
          (sum, target) => sum + (pageSizes[target]?.width ?? reference.width),
          0,
        );
      }
    }
    if (fit === "width") return clampFitScale(column.width / referenceWidth);
    const tallest = known.reduce(
      (max, size) => Math.max(max, size.height),
      reference.height,
    );
    if (fit === "height") return clampFitScale(column.height / tallest);
    return clampFitScale(
      Math.min(column.width / referenceWidth, column.height / reference.height),
    );
  }, [fit, column, pageSizes, page, facing, stripLayoutUnits]);
  const effectiveZoom = fitScale ?? zoom;

  // Renders are async and can be superseded by a newer page/zoom request. Tracking the
  // in-flight request lets a stale response be dropped instead of flashing over the
  // current page. The backend caches by (doc, page, scale), so a late result is never
  // wasted, only out of order.
  const requestRef = useRef(0);
  const viewerRef = useRef<HTMLDivElement | null>(null);
  const canvasRef = useRef<HTMLDivElement | null>(null);
  const scrollOriginRef = useRef<"command" | "scroll" | null>(null);

  const docId = entry?.id ?? null;
  const jumpPage = jump?.page ?? null;
  const jumpNonce = jump?.nonce ?? 0;

  // The page state the menu reads for "bookmark this page", kept in a ref so the handle
  // does not change identity on every page turn.
  const pageRef = useRef(page);
  pageRef.current = page;

  const reportPending = useCallback(
    (targetPage: number, values: { name: string; value: string }[]) => {
      setPendingByPage((current) => {
        const previous = current[targetPage] ?? [];
        if (
          previous.length === values.length &&
          previous.every(
            (row, index) =>
              row.name === values[index].name && row.value === values[index].value,
          )
        ) {
          return current;
        }
        return { ...current, [targetPage]: values };
      });
    },
    [],
  );

  const reportSignNotice = useCallback((targetPage: number, reason: string) => {
    setSignNotice({ page: targetPage, reason });
  }, []);

  // First render of a page tells us its nominal size at scale 1 (P3.10.3, design D4/D10). Kept
  // from the first render so a later fit-scaled render cannot feed back into the fit arithmetic.
  const reportPageSize = useCallback(
    (targetPage: number, result: RenderedPage, scale: number) => {
      if (!(scale > 0)) return;
      const width = result.width / scale;
      const height = result.height / scale;
      if (!(width > 0) || !(height > 0)) return;
      setPageSizes((current) => {
        if (current[targetPage]) return current;
        return { ...current, [targetPage]: { width, height } };
      });
    },
    [],
  );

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
    setPendingByPage({});
    // Page dimensions are a property of this document's pages, so they are re-learned.
    setPageSizes({});
    // Autoscroll belongs to the reading session of the document it was started in.
    setAutoscrollState(false);
    setReflowState(false);
    setReadAloudState(false);
    setReadAloudError(null);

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

  // Persisted zoom-to-fit preference (P3.10.3, design D6), read back on mount and written only
  // after the read-back so the default cannot overwrite a stored choice before it arrives.
  useEffect(() => {
    let cancelled = false;
    getAppState(FIT_KEY)
      .then((stored) => {
        if (!cancelled) setFitState(parseFit(stored));
      })
      .catch(() => {
        // A missing row is the normal first run; keep the default manual zoom.
      })
      .finally(() => {
        if (!cancelled) setFitReady(true);
      });
    return () => {
      cancelled = true;
    };
  }, []);

  useEffect(() => {
    if (!fitReady) return;
    void setAppState(FIT_KEY, fit ?? "").catch(() => {
      // Persistence is best-effort; a failed save must not interrupt reading.
    });
  }, [fit, fitReady]);

  // Fit measures the page column as it actually is (design D9): the canvas content box, live
  // from ResizeObserver, so opening or closing a pane re-fits the page without a new choice.
  useEffect(() => {
    const element = canvasRef.current;
    if (!element) return;

    const apply = (width: number, height: number) => {
      if (!(width > 0) || !(height > 0)) return;
      setColumn((current) =>
        current &&
        Math.abs(current.width - width) < 0.5 &&
        Math.abs(current.height - height) < 0.5
          ? current
          : { width, height },
      );
    };

    const measure = () => {
      const rect = element.getBoundingClientRect();
      const style = window.getComputedStyle(element);
      const paddingX =
        (Number.parseFloat(style.paddingLeft) || 0) +
        (Number.parseFloat(style.paddingRight) || 0);
      const paddingY =
        (Number.parseFloat(style.paddingTop) || 0) +
        (Number.parseFloat(style.paddingBottom) || 0);
      apply(rect.width - paddingX, rect.height - paddingY);
    };

    measure();
    window.addEventListener("resize", measure);
    let observer: ResizeObserver | null = null;
    if (typeof ResizeObserver !== "undefined") {
      observer = new ResizeObserver((entries) => {
        for (const entry of entries) {
          apply(entry.contentRect.width, entry.contentRect.height);
        }
      });
      observer.observe(element);
    }
    return () => {
      window.removeEventListener("resize", measure);
      observer?.disconnect();
    };
  }, [docId]);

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
      setPendingByPage({});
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
    scrollOriginRef.current = "command";
    setPage(Math.max(0, target));
  }, [jumpPage, jumpNonce]);

  useEffect(() => {
    if (!docId || usesStrip || reflow) return;

    const request = ++requestRef.current;
    setRendering(true);
    setError(null);
    const requestedScale = effectiveZoom;

    getDocumentPageRender(docId, page, requestedScale, annotationsVisible)
      .then((result) => {
        if (request !== requestRef.current) return;
        setRendered(result);
        reportPageSize(page, result, quantisedScale(requestedScale));
      })
      .catch((e) => {
        if (request !== requestRef.current) return;
        setError(toAppError(e));
      })
      .finally(() => {
        if (request === requestRef.current) setRendering(false);
      });
  }, [
    docId,
    page,
    effectiveZoom,
    annotationsVisible,
    usesStrip,
    reflow,
    reportPageSize,
  ]);

  // P3.11.3 (design D4): the reflow reading view shows the current page's extracted text.
  // Fetched only while reflow is on, so ordinary reading pays nothing for the extraction.
  useEffect(() => {
    if (!reflow || !docId) {
      setReflowRuns([]);
      setReflowError(null);
      setReflowLoading(false);
      return;
    }
    let cancelled = false;
    setReflowLoading(true);
    setReflowError(null);
    getPageTextRuns(docId, page)
      .then((runs) => {
        if (!cancelled) setReflowRuns(runs);
      })
      .catch((e: unknown) => {
        if (!cancelled) {
          setReflowRuns([]);
          setReflowError(toAppError(e));
        }
      })
      .finally(() => {
        if (!cancelled) setReflowLoading(false);
      });
    return () => {
      cancelled = true;
    };
  }, [reflow, docId, page]);

  const step = useCallback(
    (delta: number) => {
      scrollOriginRef.current = "command";
      setPage((current) => {
        if (facing && stripLayoutUnits.length > 0) {
          const index = stripLayoutUnits.findIndex((unit) =>
            unit.pages.includes(current),
          );
          if (index === -1) return current;
          const nextIndex = Math.min(
            Math.max(index + delta, 0),
            stripLayoutUnits.length - 1,
          );
          if (nextIndex === index) return current;
          return stripLayoutUnits[nextIndex].pages[0];
        }
        const next = current + delta;
        if (next < 0) return 0;
        if (pageCount !== null && next > pageCount - 1) return pageCount - 1;
        return next;
      });
    },
    [pageCount, facing, stripLayoutUnits],
  );

  const goToFirst = useCallback(() => {
    scrollOriginRef.current = "command";
    setPage(0);
  }, []);
  const goToLast = useCallback(() => {
    if (pageCount !== null) {
      scrollOriginRef.current = "command";
      setPage(Math.max(0, pageCount - 1));
    }
  }, [pageCount]);

  const zoomBy = useCallback(
    (delta: number) => {
      setFitState(null);
      setZoom((current) => {
        const base = fit !== null ? effectiveZoom : current;
        // Fit can sit at an unlisted scale, so step from the nearest listed level.
        let index = 0;
        let best = Infinity;
        ZOOM_LEVELS.forEach((level, position) => {
          const distance = Math.abs(level - base);
          if (distance < best) {
            best = distance;
            index = position;
          }
        });
        const next = Math.min(Math.max(index + delta, 0), ZOOM_LEVELS.length - 1);
        return ZOOM_LEVELS[next];
      });
    },
    [fit, effectiveZoom],
  );

  const layoutRef = useRef(layout);
  layoutRef.current = layout;
  const setLayout = useCallback((next: ViewerLayout) => {
    setLayoutState(parseLayout(next));
  }, []);

  const fitRef = useRef(fit);
  fitRef.current = fit;
  const setFit = useCallback((next: ViewerFit | null) => {
    setFitState(next === null ? null : parseFit(next));
  }, []);

  const autoscrollRef = useRef(autoscroll);
  autoscrollRef.current = autoscroll;
  const toggleAutoscroll = useCallback(() => {
    setAutoscrollState((on) => !on);
  }, []);

  const reflowRef = useRef(reflow);
  reflowRef.current = reflow;
  const toggleReflow = useCallback(() => {
    setReflowState((on) => !on);
  }, []);

  const readAloudRef = useRef(readAloud);
  readAloudRef.current = readAloud;
  const toggleReadAloud = useCallback(() => {
    setReadAloudState((on) => !on);
  }, []);
  // P3.11.4 (design D5): the page and document the current utterance was started for, and
  // whether the backend has been asked to speak and not yet told to stop.
  const readAloudRunRef = useRef<{ docId: string; page: number } | null>(null);
  const speakingRef = useRef(false);
  const stopReading = useCallback(() => {
    if (!speakingRef.current) return;
    speakingRef.current = false;
    void stopSpeaking().catch(() => {});
  }, []);

  // Leaving the mode (or closing the document) stops the utterance.
  useEffect(() => {
    if (readAloud) return;
    readAloudRunRef.current = null;
    stopReading();
  }, [readAloud, stopReading]);

  // Read the current page's extracted text through the OS speech engine. A page turn stops the
  // utterance and leaves the mode off rather than starting the next page on its own.
  useEffect(() => {
    if (!readAloud || !docId) return;
    const started = readAloudRunRef.current;
    if (started && (started.docId !== docId || started.page !== page)) {
      readAloudRunRef.current = null;
      stopReading();
      setReadAloudState(false);
      return;
    }
    readAloudRunRef.current = { docId, page };
    let cancelled = false;
    setReadAloudError(null);
    getDocumentPageText(docId, page)
      .then((text) => {
        if (cancelled) return;
        const spoken = text.trim();
        if (spoken === "") {
          readAloudRunRef.current = null;
          setReadAloudError({
            code: "NO_TEXT",
            message: "This page has no text to read aloud.",
          });
          setReadAloudState(false);
          return;
        }
        speakingRef.current = true;
        return speakText(spoken).catch((error: unknown) => {
          if (cancelled) return;
          speakingRef.current = false;
          readAloudRunRef.current = null;
          setReadAloudError(toAppError(error));
          setReadAloudState(false);
        });
      })
      .catch((error: unknown) => {
        if (cancelled) return;
        readAloudRunRef.current = null;
        setReadAloudError(toAppError(error));
        setReadAloudState(false);
      });
    return () => {
      cancelled = true;
    };
  }, [readAloud, docId, page, stopReading]);
  // P3.11.1 (design D2): pause while a pointer or key is held, resume on release.
  const autoscrollPausedRef = useRef(false);
  useEffect(() => {
    autoscrollPausedRef.current = false;
    if (!autoscroll) return;
    const pause = () => {
      autoscrollPausedRef.current = true;
    };
    const resume = () => {
      autoscrollPausedRef.current = false;
    };
    window.addEventListener("pointerdown", pause, true);
    window.addEventListener("pointerup", resume, true);
    window.addEventListener("pointercancel", resume, true);
    window.addEventListener("keydown", pause, true);
    window.addEventListener("keyup", resume, true);
    return () => {
      window.removeEventListener("pointerdown", pause, true);
      window.removeEventListener("pointerup", resume, true);
      window.removeEventListener("pointercancel", resume, true);
      window.removeEventListener("keydown", pause, true);
      window.removeEventListener("keyup", resume, true);
      autoscrollPausedRef.current = false;
    };
  }, [autoscroll]);

  // P3.11.1: advance the page column continuously. The canvas is the scroll container in
  // every layout, so one loop serves single, continuous and facing alike.
  useEffect(() => {
    if (!autoscroll || !docId) return;
    const container = canvasRef.current;
    if (!container) return;
    let frame = 0;
    let last: number | null = null;
    let carry = 0;
    const tick = (now: number) => {
      if (last !== null && !autoscrollPausedRef.current) {
        const elapsed = Math.min(Math.max(now - last, 0), 250);
        const distance = carry + (elapsed / 1000) * AUTOSCROLL_PX_PER_SECOND;
        const whole = Math.trunc(distance);
        carry = distance - whole;
        if (whole > 0) container.scrollTop += whole;
      }
      last = now;
      frame = window.requestAnimationFrame(tick);
    };
    frame = window.requestAnimationFrame(tick);
    return () => window.cancelAnimationFrame(frame);
  }, [autoscroll, docId]);

  // P3.11.2 (design D3): Ctrl+scroll (wheel zoom) opens a floating menu over the page with
  // the zoom steps. The listener is native and non-passive so the browser's own zoom does not
  // also fire; a plain scroll is left alone to scroll the page column.
  useEffect(() => {
    setZoomMenu(null);
    const element = canvasRef.current;
    if (!element || !docId) return;
    const onWheel = (event: WheelEvent) => {
      if (!event.ctrlKey && !event.metaKey) return;
      event.preventDefault();
      const rect = viewerRef.current?.getBoundingClientRect();
      setZoomMenu({
        x: Math.max(0, rect ? event.clientX - rect.left : event.clientX),
        y: Math.max(0, rect ? event.clientY - rect.top : event.clientY),
      });
    };
    element.addEventListener("wheel", onWheel, { passive: false });
    return () => element.removeEventListener("wheel", onWheel);
  }, [docId]);

  // Escape dismisses the zoom menu, claiming the key before ReadingModeProvider sees it (the
  // same rule the main menu follows for its own panel).
  useEffect(() => {
    if (!zoomMenu) return;
    const onKey = (event: KeyboardEvent) => {
      if (event.key !== "Escape") return;
      event.preventDefault();
      event.stopPropagation();
      setZoomMenu(null);
    };
    window.addEventListener("keydown", onKey, true);
    return () => window.removeEventListener("keydown", onKey, true);
  }, [zoomMenu]);

  const chooseZoom = useCallback((value: string) => {
    if (value === "fit") return;
    setFitState(null);
    setZoom(Number(value));
  }, []);

  // Report the visible page upward for the editor's benefit. Kept in a ref too, so a
  // caller passing an inline lambda does not re-run the effect on every render.
  const onPageChangeRef = useRef(onPageChange);
  onPageChangeRef.current = onPageChange;
  useEffect(() => {
    onPageChangeRef.current?.(page);
  }, [page]);

  // P3.10.2: in the strip, the page under the viewport is the active page (design D7).
  // jsdom has no layout (a zero-height container), so this only runs where geometry exists;
  // tests drive the active page through the viewer's own commands.
  const handleCanvasScroll = useCallback(() => {
    if (!usesStrip || !continuousLayout) return;
    const container = canvasRef.current;
    if (!container) return;
    const containerRect = container.getBoundingClientRect();
    if (containerRect.height <= 0) return;
    const center = containerRect.top + containerRect.height / 2;
    let nearest: number | null = null;
    let nearestDistance = Infinity;
    for (const unit of Array.from(
      container.querySelectorAll<HTMLElement>(".strip-unit"),
    )) {
      const rect = unit.getBoundingClientRect();
      if (rect.height <= 0) continue;
      const distance = Math.abs(rect.top + rect.height / 2 - center);
      if (distance < nearestDistance) {
        nearestDistance = distance;
        const value = Number(unit.dataset.stripPage);
        nearest = Number.isFinite(value) ? value : null;
      }
    }
    if (nearest !== null && nearest !== pageRef.current) {
      scrollOriginRef.current = "scroll";
      setPage(nearest);
    }
  }, [usesStrip, continuousLayout]);

  // A command (step, goToFirst/Last, a search hit or bookmark) scrolls the strip so the
  // target page is under the viewport. A scroll-driven page change does not re-scroll:
  // otherwise the active-page update would fight the user's own scrolling.
  useEffect(() => {
    const origin = scrollOriginRef.current;
    scrollOriginRef.current = null;
    if (!usesStrip || !continuousLayout || origin === "scroll") return;
    const container = canvasRef.current;
    if (!container) return;
    const containerRect = container.getBoundingClientRect();
    if (containerRect.height <= 0) return;
    const target = container.querySelector<HTMLElement>(
      `.strip-unit[data-strip-page="${page}"]`,
    );
    if (!target) return;
    const targetRect = target.getBoundingClientRect();
    if (targetRect.height <= 0) return;
    container.scrollTop +=
      targetRect.top + targetRect.height / 2 - (containerRect.top + containerRect.height / 2);
  }, [usesStrip, continuousLayout, page]);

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
      getFit: () => fitRef.current,
      setFit,
      getAutoscroll: () => autoscrollRef.current,
      toggleAutoscroll,
      getReflow: () => reflowRef.current,
      toggleReflow,
      getReadAloud: () => readAloudRef.current,
      toggleReadAloud,
    }),
    [
      step,
      goToFirst,
      goToLast,
      zoomBy,
      setLayout,
      setFit,
      toggleAutoscroll,
      toggleReflow,
      toggleReadAloud,
    ],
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
        scrollOriginRef.current = "command";
        setPage(0);
      } else if (event.key === "End" && pageCount !== null) {
        event.preventDefault();
        scrollOriginRef.current = "command";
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
      if (event.key !== "Escape" || event.defaultPrevented) return;
      // P3.14.1 D4: with the inline box open, Escape cancels the edit (the box's own
      // listener); only an Escape with no box open leaves text-edit mode.
      if (selectedRun) return;
      event.preventDefault();
      setTextEditMode(false);
    };
    window.addEventListener("keydown", onKey, true);
    return () => window.removeEventListener("keydown", onKey, true);
  }, [textEditMode, setTextEditMode, selectedRun]);

  if (!entry) {
    return (
      <div className="pane-empty">
        <p>No document open.</p>
        <p className="muted">Select a document from the library, or open a new file.</p>
      </div>
    );
  }

  const lastPage = pageCount !== null ? pageCount - 1 : null;
  const facingIndex = facing
    ? stripLayoutUnits.findIndex((unit) => unit.pages.includes(page))
    : -1;
  const activeUnit = facingIndex !== -1 ? stripLayoutUnits[facingIndex] : null;
  const atFirst = facing ? facingIndex <= 0 : page === 0;
  const atLast = facing
    ? facingIndex === -1 || facingIndex >= stripLayoutUnits.length - 1
    : lastPage !== null && page >= lastPage;
  // P3.18.5 D9: the page number is editable in the merged pager, so the trailing label carries
  // only the total (or the spread range when a facing spread is shown).
  const pageLabel = (() => {
    if (pageCount === null) return null;
    if (activeUnit && activeUnit.pages.length > 1) {
      const first = activeUnit.pages[0] + 1;
      const last = activeUnit.pages[activeUnit.pages.length - 1] + 1;
      return `${first}–${last} / ${pageCount}`;
    }
    return `/ ${pageCount}`;
  })();

  return (
    <div
      className="viewer"
      ref={viewerRef}
      data-layout={layout}
      data-fit={fit ?? "none"}
      data-autoscroll={autoscroll ? "on" : "off"}
      data-reflow={reflow ? "on" : "off"}
      data-read-aloud={readAloud ? "on" : "off"}
    >
      <header className="viewer-header">
        <h1>{entry.title ?? "(untitled)"}</h1>
        <div className="viewer-controls">
          <button
            type="button"
            onClick={() => step(-1)}
            disabled={atFirst}
            aria-label="Previous page"
          >
            <IconChevronLeft size={15} />
          </button>
          <input
            type="number"
            className="page-number"
            min={1}
            max={pageCount ?? undefined}
            aria-label="Page number"
            value={page + 1}
            onChange={(event) => {
              const raw = event.target.value;
              const next = Number(raw);
              if (raw === "" || !Number.isFinite(next) || next < 1) return;
              if (pageCount === 0) return;
              const upper = pageCount ?? Number.MAX_SAFE_INTEGER;
              const clamped = Math.min(Math.max(1, Math.trunc(next)), upper);
              scrollOriginRef.current = "command";
              setPage(clamped - 1);
            }}
          />
          {pageLabel ? <span className="page-indicator">{pageLabel}</span> : null}
          <button
            type="button"
            onClick={() => step(1)}
            disabled={atLast}
            aria-label="Next page"
          >
            <IconChevronRight size={15} />
          </button>
          <label className="zoom-control">
            Zoom
            <select
              value={fit ? "fit" : String(zoom)}
              onChange={(event) => chooseZoom(event.target.value)}
            >
              {fit ? (
                <option value="fit">
                  {VIEWER_FIT_LABELS[fit]} ({Math.round(effectiveZoom * 100)}%)
                </option>
              ) : null}
              {ZOOM_LEVELS.map((level) => (
                <option key={level} value={String(level)}>
                  {Math.round(level * 100)}%
                </option>
              ))}
            </select>
          </label>
          {/* The only control that writes form data (P3.3 D8). P3.18.2 D6: it renders only
              while there is a form change to save (or that save is in flight), so the document
              header does not carry a permanently disabled button. */}
          {pendingFills.length > 0 || savingForm ? (
            <button
              type="button"
              className="viewer-save-forms"
              onClick={() => void saveFormEdits()}
              disabled={savingForm}
              title={`Save ${pendingFills.length} changed field${pendingFills.length === 1 ? "" : "s"} to a new copy`}
            >
              {savingForm ? "Saving…" : "Save form edits"}
            </button>
          ) : null}
        </div>
        {/* P3.18.5 D9: Author/Format/Path are reference material, not reading material; the
            title stays visible and the rest is one disclosure. */}
        <details className="doc-details">
          <summary>Details</summary>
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
        </details>
      </header>

      {/* P2.4 T7: a protected document opened and reads normally; only in-place editing is
          unavailable. The notice says that much and names the explicit way forward, so nothing
          here is modal or alarming. It sits **above** the page area in the viewer column (P3.6
          S3.3, design §2), not inside `.viewer-canvas`: a banner at the top of the scroll range
          scrolls out of view with the page it describes, and takes a line of the scroll rather
          than shrinking the visible page. In flow above a `flex: 1` canvas, it shrinks the page. */}
      <EncryptedBanner entry={entry} />

      {readAloudError ? (
        <p className="form-error" role="alert">
          Could not read aloud. {readAloudError.message}
        </p>
      ) : null}

      <div
        className="viewer-canvas"
        ref={canvasRef}
        onScroll={handleCanvasScroll}
      >
        {reflow ? (
          <>
            {reflowError ? (
              <p className="form-error" role="alert">
                Could not extract this page's text. {reflowError.message}
              </p>
            ) : null}
            {reflowLoading && reflowRuns.length === 0 ? (
              <p className="muted">Loading text…</p>
            ) : null}
            <div className="reflow-view">
              {/* P3.11.3 (design D4): a reading view, not the page of record; the text is
                  the page's extracted runs, one font, no page image. */}
              <article className="reflow-column" aria-label="Reflow text">
                {reflowRuns.length > 0 ? (
                  reflowRuns.map((run, index) => (
                    <p className="reflow-line" key={`${run.runId.opIndex}-${index}`}>
                      {run.text}
                    </p>
                  ))
                ) : reflowLoading ? null : (
                  <p className="muted">This page has no extractable text.</p>
                )}
              </article>
            </div>
          </>
        ) : usesStrip ? (
          <>
            <ViewerStrip
              entry={entry}
              pageCount={pageCount ?? 0}
              activePage={page}
              zoom={effectiveZoom}
              layout={layout}
              annotationsVisible={annotationsVisible}
              allAnnotations={allAnnotations}
              runs={pageRuns}
              runsByPage={runsByPage}
              formFields={formFields}
              formSavedAt={formSavedAt}
              signNotice={signNotice}
              onPendingChange={reportPending}
              onSignNotice={reportSignNotice}
              onPageSize={reportPageSize}
            />
            {fillError ? (
              <p className="form-error" role="alert">
                {fillError.message}
              </p>
            ) : null}
          </>
        ) : (
          <>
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
              <PageStage
                entry={entry}
                page={page}
                rendered={rendered}
                zoom={effectiveZoom}
                annotations={allAnnotations.filter((row) => row.page === page)}
                runs={pageRuns}
                formFields={formFields}
                formSavedAt={formSavedAt}
                annotationsVisible={annotationsVisible}
                signNotice={
                  signNotice && signNotice.page === page ? signNotice.reason : null
                }
                onPendingChange={reportPending}
                onSignNotice={reportSignNotice}
              />
            ) : null}

            {rendering ? <p className="muted">Rendering page…</p> : null}

            {fillError ? (
              <p className="form-error" role="alert">
                {fillError.message}
              </p>
            ) : null}
          </>
        )}
      </div>

      {/* P3.11.2 (design D3, S3.2): the zoom floating menu overlays the page rather than
          taking a line of the column, and offers the viewer's zoom steps. */}
      {zoomMenu ? (
        <div
          className="zoom-menu"
          role="menu"
          aria-label="Zoom"
          data-testid="zoom-menu"
          style={{ left: `${zoomMenu.x}px`, top: `${zoomMenu.y}px` }}
        >
          {ZOOM_LEVELS.map((level) => (
            <button
              key={level}
              type="button"
              role="menuitem"
              aria-current={fit === null && zoom === level ? "true" : undefined}
              onClick={() => {
                chooseZoom(String(level));
                setZoomMenu(null);
              }}
            >
              {Math.round(level * 100)}%
            </button>
          ))}
        </div>
      ) : null}
    </div>
  );
});
