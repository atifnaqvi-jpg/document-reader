import { useCallback, useRef, useState } from "react";
import type { PageMetrics } from "./AnnotationOverlay";
import { useEditor } from "../state/EditorProvider";
import { dragToRect, isDrawable, pointToPdf, type UiRect } from "../state/geometry";

/**
 * Prepare Form's "draw region on page" surface (hand test 2026-12-27).
 *
 * One shot: armed by the panel's "Draw region on page" button, it takes the next drag on the
 * page, converts the box to PDF points, and disarms itself. The panel mirrors the region into
 * its X/Y/W/H inputs, and the page keeps the pending outline (ViewerStrip's
 * `prepare-form-region`) until the field is created or another region is drawn.
 */
export function PrepareFormRegionSurface({ metrics }: { metrics: PageMetrics }) {
  const { setPrepareFormDraw, setPrepareFormRegion } = useEditor();
  const surfaceRef = useRef<HTMLDivElement | null>(null);
  const start = useRef<{ x: number; y: number } | null>(null);
  const [draft, setDraft] = useState<UiRect | null>(null);

  const localPoint = useCallback((event: React.PointerEvent) => {
    const bounds = surfaceRef.current?.getBoundingClientRect();
    if (!bounds) return { x: 0, y: 0 };
    return { x: event.clientX - bounds.left, y: event.clientY - bounds.top };
  }, []);

  const handlePointerDown = useCallback(
    (event: React.PointerEvent) => {
      event.currentTarget.setPointerCapture?.(event.pointerId);
      const point = localPoint(event);
      start.current = point;
      setDraft({ x: point.x, y: point.y, width: 0, height: 0 });
    },
    [localPoint],
  );

  const handlePointerMove = useCallback(
    (event: React.PointerEvent) => {
      if (!start.current) return;
      setDraft(dragToRect(start.current, localPoint(event)));
    },
    [localPoint],
  );

  const handlePointerUp = useCallback(
    (event: React.PointerEvent) => {
      const origin = start.current;
      start.current = null;
      setDraft(null);
      if (!origin) return;
      const box = dragToRect(origin, localPoint(event));
      // A stray click is not a region: the mode stays armed for the next drag.
      if (!isDrawable(box, metrics.scale)) return;
      const [ax, ay] = pointToPdf(box.x, box.y, metrics.scale, metrics.pageHeightPoints);
      const [bx, by] = pointToPdf(
        box.x + box.width,
        box.y + box.height,
        metrics.scale,
        metrics.pageHeightPoints,
      );
      setPrepareFormRegion({
        page: metrics.pageNumber,
        rect: [Math.min(ax, bx), Math.min(ay, by), Math.max(ax, bx), Math.max(ay, by)],
      });
      setPrepareFormDraw(false);
    },
    [localPoint, metrics, setPrepareFormDraw, setPrepareFormRegion],
  );

  return (
    <div
      ref={surfaceRef}
      data-testid="prepare-form-surface"
      className="prepare-form-surface"
      onPointerDown={handlePointerDown}
      onPointerMove={handlePointerMove}
      onPointerUp={handlePointerUp}
      style={{ position: "absolute", inset: 0, cursor: "crosshair", touchAction: "none" }}
    >
      {draft ? (
        <div
          data-testid="prepare-form-draft"
          style={{
            position: "absolute",
            left: draft.x,
            top: draft.y,
            width: draft.width,
            height: draft.height,
            border: "1px dashed #1a73e8",
            pointerEvents: "none",
          }}
        />
      ) : null}
    </div>
  );
}
