import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { getDocumentPageRender, pageImageSrc, toAppError } from "../api/invoke";
import type {
  Annotation,
  AppError,
  FormField,
  LibraryEntry,
  PageTextRun,
  RenderedPage,
} from "../api/types";
import { useEditor } from "../state/EditorProvider";
import { pdfToPage } from "../state/geometry";
import { AnnotationOverlay } from "./AnnotationOverlay";
import type { PageMetrics } from "./AnnotationOverlay";
import { FillSignSurface } from "./FillSignSurface";
import { PrepareFormRegionSurface } from "./PrepareFormRegionSurface";
import { FormOverlay } from "./FormOverlay";
import { RedactionOverlay } from "./RedactionOverlay";
import { SelectionMenu } from "./SelectionMenu";
import { InlineEditBox, TextRunOverlay } from "./TextEdit";
import type { ViewerLayout } from "./ViewerPane";

/**
 * P3.10.2: the windowed page strip.
 *
 * Continuous layouts mount only the pages around the page under the viewport (viewport ± 1
 * unit), one `get_document_page_render` call per mounted page, and release the rest: an
 * unmounted page's raster and overlays are dropped from React state, while the backend's
 * LRU owns the raster cache (design D2/D13/D14). Far units keep an empty spacer so the
 * scroll range stays stable.
 *
 * A unit is what the window counts in: one page in continuous layout, or a facing spread
 * (design D12: cover alone on the right, then 2-up spreads, an odd tail alone on the left).
 * Overlays attach per page inside a unit, so an annotation or form widget on page 2 is drawn
 * on page 2 and not on the page currently under the viewport (design D7).
 */

export type StripAlign = "left" | "center" | "right";

export interface StripUnit {
  key: string;
  pages: number[];
  align: StripAlign;
}

/**
 * The units of a strip. Facing layouts put the cover alone on the right, pair the rest into
 * 2-up spreads, and leave an odd tail alone on the left (design D12). Other layouts are one
 * page per unit.
 */
export function stripUnits(pageCount: number, facing = false): StripUnit[] {
  if (!facing) {
    return Array.from({ length: pageCount }, (_, page) => ({
      key: `page-${page}`,
      pages: [page],
      align: "center" as const,
    }));
  }
  if (pageCount <= 0) return [];
  const units: StripUnit[] = [{ key: "page-0", pages: [0], align: "right" }];
  let next = 1;
  while (next < pageCount) {
    if (next + 1 < pageCount) {
      units.push({
        key: `spread-${next}-${next + 1}`,
        pages: [next, next + 1],
        align: "center",
      });
      next += 2;
    } else {
      units.push({ key: `page-${next}`, pages: [next], align: "left" });
      next += 1;
    }
  }
  return units;
}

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

/**
 * The scale the backend really renders at (P3.10.3 / render.rs `quantised_scale`): the cache
 * key quantises the requested scale to 1/4 steps from 0.25x to 8x, and the raster is rendered
 * at that same step so the key and the pixels agree. Dividing a raster's pixel width by the
 * *requested* scale would therefore be wrong by up to a quarter step \u2014 the 1.8.0 hand test
 * caught pages measured at the wrong size after a sub-1.0 fit. Mirror the rule here.
 */
export const QUANTISED_SCALE_STEP = 0.25;
export const MIN_QUANTISED_STEPS = 1;
export const MAX_QUANTISED_STEPS = 32;

export function quantisedScale(scale: number): number {
  if (!Number.isFinite(scale) || scale <= 0) {
    return MIN_QUANTISED_STEPS * QUANTISED_SCALE_STEP;
  }
  const steps = Math.round(scale / QUANTISED_SCALE_STEP);
  const clamped = Math.min(Math.max(steps, MIN_QUANTISED_STEPS), MAX_QUANTISED_STEPS);
  return clamped * QUANTISED_SCALE_STEP;
}

export function pageMetrics(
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

export interface PageStageProps {
  entry: LibraryEntry;
  page: number;
  rendered: RenderedPage;
  zoom: number;
  /** Annotations belonging to this page only. */
  annotations: Annotation[];
  /** The page's text runs; the active page's list, empty on a non-active page. */
  runs: PageTextRun[];
  formFields: FormField[];
  formSavedAt: number;
  annotationsVisible: boolean;
  signNotice: string | null;
  onPendingChange: (page: number, values: { name: string; value: string }[]) => void;
  onSignNotice: (page: number, reason: string) => void;
}

/** One rendered page and the overlays that belong to it (layout-independent). */
export function PageStage({
  entry,
  page,
  rendered,
  zoom,
  annotations,
  runs,
  formFields,
  formSavedAt,
  annotationsVisible,
  signNotice,
  onPendingChange,
  onSignNotice,
}: PageStageProps) {
  const {
    activeTool,
    redactMode,
    textEditMode,
    selectedRun,
    selectedRunPage,
    ensurePageRuns,
    fillSignMode,
    fillSignKind,
    fillSignText,
    fillSignImage,
    prepareFormDraw,
    prepareFormRegion,
    prepareFormPending,
    redactionMarks,
    addRedactionMark,
    accessibilityHighlight,
    accessibilityReadingOrder,
    compareHighlight,
  } = useEditor();
  const metrics = pageMetrics(rendered, page, quantisedScale(zoom));
  const pendingRegion =
    prepareFormRegion && prepareFormRegion.page === page
      ? pdfToPage(
          {
            x0: prepareFormRegion.rect[0],
            y0: prepareFormRegion.rect[1],
            x1: prepareFormRegion.rect[2],
            y1: prepareFormRegion.rect[3],
          },
          metrics.scale,
          metrics.pageHeightPoints,
        )
      : null;
  const handlePending = useCallback(
    (values: { name: string; value: string }[]) => onPendingChange(page, values),
    [onPendingChange, page],
  );

  // P3.14.1 D3: every visible page carries its own clickable runs, not only the active page.
  useEffect(() => {
    if (textEditMode) ensurePageRuns(page);
  }, [textEditMode, ensurePageRuns, page]);

  return (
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
        <SelectionMenu entry={entry} page={page} metrics={metrics} />
      ) : null}
      {/* The text picker replaces the annotation overlay rather than stacking on it:
          both are full-surface pointer targets, and two live layers would make what a
          click means depend on z-order. Leaving edit mode restores the overlay. */}
      {redactMode ? (
        // Redaction outranks the other two layers: it is the only one whose next action is
        // irreversible, so a click meant to mark must never land on an annotation instead.
        <RedactionOverlay
          metrics={metrics}
          marks={redactionMarks.filter((mark) => mark.page === page)}
          onMark={(rect) => addRedactionMark(page, rect)}
          enabled
        />
      ) : textEditMode ? (
        <TextRunOverlay metrics={metrics} runs={runs} />
      ) : fillSignMode ? (
        // A drawn signature is a drag over the page, so the surface takes the pointer. The
        // annotations still draw underneath it, inert (pointer-events: none), because a mark
        // placed while placing stayed invisible until "Stop placing" unmounted the surface
        // (hand test 2026-12-27: the image did not show where it was placed until that).
        <>
          {annotationsVisible ? (
            <div style={{ position: "absolute", inset: 0, pointerEvents: "none" }}>
              <AnnotationOverlay metrics={metrics} annotations={annotations} />
            </div>
          ) : null}
          <FillSignSurface
            metrics={metrics}
            runs={runs}
            mode={fillSignKind}
            typedText={fillSignText}
            image={fillSignImage}
            onRefused={(reason) => onSignNotice(page, reason)}
          />
        </>
      ) : prepareFormDraw ? (
        <PrepareFormRegionSurface metrics={metrics} />
      ) : (
        <>
          {annotationsVisible ? (
            <AnnotationOverlay metrics={metrics} annotations={annotations} />
          ) : null}
          {/* Forms sit above annotations and below redaction and text edit (§10-F1). A
              widget is a control the user types into, so it must win a click over a
              highlight drawn in the same place; a redaction mark must win over both,
              because it is the only one whose next action cannot be undone. */}
          {formFields.length > 0 ? (
            <FormOverlay
              metrics={metrics}
              fields={formFields}
              onPendingChange={handlePending}
              savedAt={formSavedAt}
            />
          ) : null}
        </>
      )}
      {/* P3.14.1 D6: the inline edit box sits over the selected run on its own page. */}
      {textEditMode && selectedRun && selectedRunPage === page ? (
        <InlineEditBox metrics={metrics} run={selectedRun} page={page} />
      ) : null}
      {/* P3.15.1: the selected tag node's content boxes on this page. Pointer-inert: it marks
          what the node owns without stealing a click from the page's tools. */}
      {accessibilityHighlight && accessibilityHighlight.page === page ? (
        <div
          className="a11y-highlight-layer"
          data-testid="a11y-highlight"
          aria-hidden="true"
        >
          {accessibilityHighlight.runs.map((run, index) => {
            if (!run.rect) return null;
            const box = pdfToPage(run.rect, metrics.scale, metrics.pageHeightPoints);
            return (
              <div
                key={`a11y:${index}`}
                className="a11y-content-box"
                data-testid="a11y-content-box"
                style={{
                  position: "absolute",
                  left: box.x,
                  top: box.y,
                  width: box.width,
                  height: box.height,
                }}
              />
            );
          })}
        </div>
      ) : null}
      {/* P3.16.3: a Compare row's changed runs, drawn in the same run boxes the text picker and
          the accessibility highlight use. Pointer-inert: it marks the difference without taking
          a click from the page's tools. */}
      {compareHighlight && compareHighlight.page === page ? (
        <div
          className="compare-highlight-layer"
          data-testid="compare-highlight"
          aria-hidden="true"
        >
          {compareHighlight.runs.map((run, index) => {
            if (!run.rect) return null;
            const box = pdfToPage(run.rect, metrics.scale, metrics.pageHeightPoints);
            return (
              <div
                key={`compare:${index}`}
                className="compare-content-box"
                data-testid="compare-content-box"
                style={{
                  position: "absolute",
                  left: box.x,
                  top: box.y,
                  width: box.width,
                  height: box.height,
                }}
              />
            );
          })}
        </div>
      ) : null}
      {/* P3.15.2: the reading-order numbers for the leaf text-bearing tag nodes on this page,
          placed at the run that carries each node's content. Pointer-inert like the highlight. */}
      {accessibilityReadingOrder && accessibilityReadingOrder.page === page ? (
        <div
          className="a11y-order-layer"
          data-testid="a11y-reading-order"
          aria-hidden="true"
        >
          {accessibilityReadingOrder.items.map((item) => {
            const box = pdfToPage(item.rect, metrics.scale, metrics.pageHeightPoints);
            return (
              <div
                key={`a11y-order:${item.position}`}
                className="a11y-order-badge"
                data-testid="a11y-order-badge"
                style={{ left: box.x, top: box.y }}
              >
                {item.position}
              </div>
            );
          })}
        </div>
      ) : null}
      {/* The Prepare Form pending region (hand test 2026-12-27): the box the user drew, kept
          visible on the page after the one-shot draw surface disarms itself. */}
      {pendingRegion ? (
        <div
          data-testid="prepare-form-region"
          style={{
            position: "absolute",
            left: pendingRegion.x,
            top: pendingRegion.y,
            width: pendingRegion.width,
            height: pendingRegion.height,
            border: "1px dashed #1a73e8",
            pointerEvents: "none",
          }}
        />
      ) : null}
      {/* Pending Prepare Form fields (hand test 2026-12-27, Q4 option a): each added field is
          drawn on its page with its name above it, until Save form writes them in one copy. */}
      {prepareFormPending
        .filter((field) => field.page === page)
        .map((field, index) => {
          const box = pdfToPage(
            { x0: field.rect[0], y0: field.rect[1], x1: field.rect[2], y1: field.rect[3] },
            metrics.scale,
            metrics.pageHeightPoints,
          );
          return (
            <div
              key={`${field.name}-${index}`}
              data-testid="prepare-form-pending"
              style={{
                position: "absolute",
                left: box.x,
                top: box.y,
                width: box.width,
                height: box.height,
                border: "1px dashed #1a73e8",
                pointerEvents: "none",
              }}
            >
              <span
                data-testid="prepare-form-pending-label"
                style={{
                  position: "absolute",
                  left: 0,
                  top: -15,
                  fontSize: 11,
                  color: "#1a73e8",
                  whiteSpace: "nowrap",
                }}
              >
                {field.name}
              </span>
            </div>
          );
        })}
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
  );
}

interface StripPageProps {
  entry: LibraryEntry;
  page: number;
  zoom: number;
  annotationsVisible: boolean;
  allAnnotations: Annotation[];
  runs: PageTextRun[];
  formFields: FormField[];
  formSavedAt: number;
  signNotice: string | null;
  estimatedHeight: number;
  onPendingChange: (page: number, values: { name: string; value: string }[]) => void;
  onSignNotice: (page: number, reason: string) => void;
  onHeight: (page: number, height: number) => void;
  onPageSize: (page: number, rendered: RenderedPage, scale: number) => void;
}

/** One page in the strip: fetches its own raster and releases it on unmount. */
function StripPage({
  entry,
  page,
  zoom,
  annotationsVisible,
  allAnnotations,
  runs,
  formFields,
  formSavedAt,
  signNotice,
  estimatedHeight,
  onPendingChange,
  onSignNotice,
  onHeight,
  onPageSize,
}: StripPageProps) {
  const [rendered, setRendered] = useState<RenderedPage | null>(null);
  const [error, setError] = useState<AppError | null>(null);
  const [rendering, setRendering] = useState(false);
  const requestRef = useRef(0);

  useEffect(() => {
    const request = ++requestRef.current;
    setRendering(true);
    setError(null);
    getDocumentPageRender(entry.id, page, zoom, annotationsVisible)
      .then((result) => {
        if (request === requestRef.current) {
          setRendered(result);
          onPageSize(page, result, quantisedScale(zoom));
        }
      })
      .catch((cause) => {
        if (request === requestRef.current) setError(toAppError(cause));
      })
      .finally(() => {
        if (request === requestRef.current) setRendering(false);
      });
    return () => {
      // Drop an in-flight answer when this page leaves the window, so a released page
      // cannot write its raster back into state after unmount.
      requestRef.current += 1;
    };
  }, [entry.id, page, zoom, annotationsVisible, onPageSize]);

  // Keep the far-page spacer at the page's real aspect ratio once it has rendered once.
  useEffect(() => {
    if (!rendered) return;
    const scale = quantisedScale(zoom);
    onHeight(page, rendered.height / scale);
  }, [page, rendered, zoom, onHeight]);

  return (
    <div
      className="strip-page"
      style={rendered ? undefined : { minHeight: estimatedHeight }}
    >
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
          zoom={zoom}
          annotations={allAnnotations.filter((row) => row.page === page)}
          runs={runs}
          formFields={formFields}
          formSavedAt={formSavedAt}
          annotationsVisible={annotationsVisible}
          signNotice={signNotice}
          onPendingChange={onPendingChange}
          onSignNotice={onSignNotice}
        />
      ) : null}
      {rendering && !rendered ? <p className="muted">Rendering page…</p> : null}
    </div>
  );
}

export interface ViewerStripProps {
  entry: LibraryEntry;
  pageCount: number;
  activePage: number;
  zoom: number;
  layout: ViewerLayout;
  annotationsVisible: boolean;
  allAnnotations: Annotation[];
  runs: PageTextRun[];
  runsByPage: Record<number, PageTextRun[]>;
  formFields: FormField[];
  formSavedAt: number;
  signNotice: { page: number; reason: string } | null;
  onPendingChange: (page: number, values: { name: string; value: string }[]) => void;
  onSignNotice: (page: number, reason: string) => void;
  onPageSize: (page: number, rendered: RenderedPage, scale: number) => void;
}

export function ViewerStrip({
  entry,
  pageCount,
  activePage,
  zoom,
  layout,
  annotationsVisible,
  allAnnotations,
  runs,
  runsByPage,
  formFields,
  formSavedAt,
  signNotice,
  onPendingChange,
  onSignNotice,
  onPageSize,
}: ViewerStripProps) {
  const facing = layout === "facing" || layout === "continuous-facing";
  const continuous = layout === "continuous" || layout === "continuous-facing";
  const units = useMemo(() => stripUnits(pageCount, facing), [pageCount, facing]);
  const foundIndex = units.findIndex((unit) => unit.pages.includes(activePage));
  const activeIndex = foundIndex === -1 ? 0 : foundIndex;
  // Continuous layouts window to viewport ± 1 unit; facing shows one spread at a time.
  const windowStart = continuous ? Math.max(0, activeIndex - 1) : activeIndex;
  const windowEnd = continuous
    ? Math.min(units.length - 1, activeIndex + 1)
    : activeIndex;
  const shownUnits = continuous
    ? units.map((unit, index) => ({
        unit,
        mounted: index >= windowStart && index <= windowEnd,
      }))
    : units[activeIndex]
      ? [{ unit: units[activeIndex], mounted: true }]
      : [];

  const [heights, setHeights] = useState<Record<number, number>>({});
  const reportHeight = useCallback((page: number, height: number) => {
    setHeights((current) =>
      current[page] === height ? current : { ...current, [page]: height },
    );
  }, []);
  const estimatedHeight = useCallback(
    (page: number) => {
      const base = heights[page] ?? 792;
      return Math.max(1, Math.round(base * (zoom > 0 ? zoom : 1)));
    },
    [heights, zoom],
  );

  return (
    <div className="viewer-strip">
      {shownUnits.map(({ unit, mounted }) => {
        return (
          <div
            className="strip-unit"
            key={unit.key}
            data-strip-page={unit.pages[0]}
            data-align={unit.align}
          >
            {unit.pages.map((page) =>
              mounted ? (
                <StripPage
                  key={`${entry.id}:${page}`}
                  entry={entry}
                  page={page}
                  zoom={zoom}
                  annotationsVisible={annotationsVisible}
                  allAnnotations={allAnnotations}
                  runs={runsByPage[page] ?? (page === activePage ? runs : [])}
                  formFields={formFields}
                  formSavedAt={formSavedAt}
                  signNotice={
                    signNotice && signNotice.page === page ? signNotice.reason : null
                  }
                  estimatedHeight={estimatedHeight(page)}
                  onPendingChange={onPendingChange}
                  onSignNotice={onSignNotice}
                  onHeight={reportHeight}
                  onPageSize={onPageSize}
                />
              ) : (
                <div
                  key={`${entry.id}:${page}:placeholder`}
                  className="strip-placeholder"
                  aria-hidden="true"
                  style={{ height: estimatedHeight(page) }}
                />
              ),
            )}
          </div>
        );
      })}
    </div>
  );
}
