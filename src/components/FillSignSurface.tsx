import { useCallback, useMemo, useRef, useState } from "react";
import type { AnnotationKind, PageTextRun } from "../api/types";
import { useEditor } from "../state/EditorProvider";
import {
  snapTargetAt,
  signatureFreeTextData,
  signatureImageData,
  signatureInkData,
  type SignatureImage,
  type SignatureMode,
  type SnapTarget,
} from "../state/fillsign";

export type { SignatureMode };
import type { PageMetrics } from "./AnnotationOverlay";
import { dragToRect, isDrawable, pdfToPage, pointToPdf, type UiRect } from "../state/geometry";

/**
 * The Fill & Sign placement surface (`docs/P3.3a-fill-and-sign-DESIGN.md` §5, §10).
 *
 * ## What this component is for, stated as the defect it closes
 *
 * The backend has written visual signatures since P3.3a's engine work: `annotate.rs` labels a row
 * whose blob carries `visualSignature`, and `apply_annotations` draws that label into page content.
 * But **nothing in `src/` ever set the flag**, so `is_visual_signature` was false for every row a
 * user could create and the feature was unreachable. This surface is the caller that declares the
 * intent (D-N6).
 *
 * ## Why it is its own layer rather than a tool in the annotation palette
 *
 * The rail (`ToolRail`, P3.6 S2.3) writes rows of a kind the user picks. A signature is the
 * same row kind (`ink`, or `textbox` for the typed case) but with a *different guarantee attached*: D-N2's label
 * is written into the artifact, and I-F6 says no code path may return a cryptographic verdict for
 * it. Making it a palette entry would put "Ink" and "Signature" in one list where the only visible
 * difference is a checkbox's worth of JSON -- which is exactly how the flag came to be forgotten.
 *
 * ## Two modes, one geometry
 *
 * Drawn and typed differ only in the data written; both resolve their box through the same
 * {@link snapTargetAt}, so the descender correction cannot be right for one and wrong for the other.
 */

/**
 * The ink colour. Fixed, not a palette: D-N5/Q4 fixes the pen weight and a signature is
 * conventionally a dark mark, and offering six colours would imply a styling feature this phase
 * does not have. Stated so the absence reads as a decision rather than an oversight.
 */
const SIGNATURE_COLOUR = "#1a1a1a";

export interface FillSignSurfaceProps {
  metrics: PageMetrics | null;
  /**
   * The current page's runs, used only to snap. Injected rather than read from the editor context
   * so the surface is testable without a live document, and so the one thing this component does
   * with geometry can be exercised directly.
   */
  runs: readonly PageTextRun[];
  mode: SignatureMode;
  /** The typed signature's text, collected before placement. */
  typedText: string;
  /** Called when the placement is rejected, so the reason reaches the user rather than the log. */
  onRefused?: (reason: string) => void;
  /** The image chosen in the panel, required in `image` mode. */
  image?: SignatureImage | null;
}

interface Point {
  x: number;
  y: number;
}

/**
 * The placement layer. Renders a full-surface pointer div only while `mode` is active.
 *
 * Deliberately does not render its own Save: §5 requires the existing Save to commit, because one
 * user action must not produce two files. Saving is `save_edits`, which writes a sibling copy.
 */
export function FillSignSurface({
  metrics,
  runs,
  mode,
  typedText,
  onRefused,
  image = null,
}: FillSignSurfaceProps) {
  const { create } = useEditor();
  const surfaceRef = useRef<HTMLDivElement | null>(null);
  const [inkPoints, setInkPoints] = useState<Point[]>([]);
  const [preview, setPreview] = useState<SnapTarget | null>(null);
  const [imageDraft, setImageDraft] = useState<UiRect | null>(null);
  const [typedDraft, setTypedDraft] = useState<UiRect | null>(null);
  const drawing = useRef(false);
  const imageStart = useRef<Point | null>(null);
  // Typed signatures can be drawn as a box too (hand test 2026-12-27, Q2 option b): a click
  // still snaps to a text line, a drag places the text in the box the user drew.
  const typedStart = useRef<Point | null>(null);

  /** Pointer position relative to the overlay, which is what all geometry assumes. */
  const localPoint = useCallback((event: React.PointerEvent): Point => {
    const bounds = surfaceRef.current?.getBoundingClientRect();
    if (!bounds) return { x: 0, y: 0 };
    return { x: event.clientX - bounds.left, y: event.clientY - bounds.top };
  }, []);

  /** The page-space point under a UI point, which is what snapping compares against. */
  const toPdf = useCallback(
    (point: Point): Point => {
      if (!metrics) return point;
      const [x, y] = pointToPdf(point.x, point.y, metrics.scale, metrics.pageHeightPoints);
      return { x, y };
    },
    [metrics],
  );

  /**
   * The snap target under a UI point, or `null`.
   *
   * The tolerance is one line height of the *nearest* run rather than a fixed number of points, so
   * a 6.96pt line and a 24pt line do not share a threshold. Using the default 12pt font size as
   * the yardstick would make the snap jump a whole line on dense forms like the LEA fixture.
   */
  const targetAt = useCallback(
    (point: Point): SnapTarget | null => {
      const pdf = toPdf(point);
      const tolerance = metrics ? 12 / Math.max(metrics.scale, 0.01) : 12;
      return snapTargetAt(runs, pdf, tolerance);
    },
    [metrics, runs, toPdf],
  );

  const handlePointerDown = useCallback(
    (event: React.PointerEvent) => {
      if (!metrics) return;
      event.currentTarget.setPointerCapture?.(event.pointerId);
      const point = localPoint(event);
      if (mode === "image") {
        imageStart.current = point;
        setImageDraft({ x: point.x, y: point.y, width: 0, height: 0 });
        return;
      }
      if (mode === "typed") {
        typedStart.current = point;
        setTypedDraft(null);
        return;
      }
      drawing.current = true;
      setInkPoints([point]);
    },
    [localPoint, metrics, mode],
  );

  const handlePointerMove = useCallback(
    (event: React.PointerEvent) => {
      if (!metrics) return;
      const point = localPoint(event);

      if (mode === "image" && imageStart.current) {
        setImageDraft(dragToRect(imageStart.current, point));
        return;
      }
      if (mode === "typed" && typedStart.current) {
        setTypedDraft(dragToRect(typedStart.current, point));
        return;
      }
      if (drawing.current) {
        setInkPoints((previous) => [...previous, point]);
        return;
      }
      // D-N8: the snap is shown before it commits, so an unwanted snap is visible rather than
      // silent. Nothing is previewed for a suspicious box because there is nothing honest to show.
      setPreview(targetAt(point));
    },
    [localPoint, metrics, mode, targetAt],
  );

  const handlePointerLeave = useCallback(() => {
    setPreview(null);
  }, []);

  const handlePointerUp = useCallback(
    async (event: React.PointerEvent) => {
      if (!metrics) return;
      const point = localPoint(event);
      if (mode === "image") {
        const start = imageStart.current ?? point;
        imageStart.current = null;
        const box = dragToRect(start, point);
        setImageDraft(null);
        if (!image) {
          onRefused?.("Choose a PNG or JPEG image before placing an image signature.");
          return;
        }
        if (!isDrawable(box, metrics.scale)) {
          onRefused?.("That box is too small to place the image.");
          return;
        }
        const [a, b] = [
          pointToPdf(box.x, box.y, metrics.scale, metrics.pageHeightPoints),
          pointToPdf(box.x + box.width, box.y + box.height, metrics.scale, metrics.pageHeightPoints),
        ];
        await create(
          metrics.pageNumber,
          "image" as AnnotationKind,
          signatureImageData(
            {
              x0: Math.min(a[0], b[0]),
              y0: Math.min(a[1], b[1]),
              x1: Math.max(a[0], b[0]),
              y1: Math.max(a[1], b[1]),
            },
            image,
          ),
          null,
        );
        return;
      }
      drawing.current = false;
      const points = [...inkPoints, point];
      setInkPoints([]);

      if (mode === "typed") {
        const origin = typedStart.current;
        typedStart.current = null;
        setTypedDraft(null);
        const text = typedText.trim();
        if (!text) {
          onRefused?.("A typed signature needs text before it can be placed.");
          return;
        }
        // A drag is a box the user drew: the text is placed in it, wherever it is (a scanned
        // page has no text line to snap to). A plain click falls back to the line snap.
        const dragged = dragToRect(origin ?? point, point);
        if (origin && isDrawable(dragged, metrics.scale)) {
          const [ax, ay] = pointToPdf(
            dragged.x,
            dragged.y,
            metrics.scale,
            metrics.pageHeightPoints,
          );
          const [bx, by] = pointToPdf(
            dragged.x + dragged.width,
            dragged.y + dragged.height,
            metrics.scale,
            metrics.pageHeightPoints,
          );
          await create(
            metrics.pageNumber,
            "textbox" as AnnotationKind,
            signatureFreeTextData(
              {
                x0: Math.min(ax, bx),
                y0: Math.min(ay, by),
                x1: Math.max(ax, bx),
                y1: Math.max(ay, by),
              },
              SIGNATURE_COLOUR,
              text,
            ),
            text,
          );
          return;
        }
        const target = targetAt(point);
        if (!target) {
          onRefused?.(
            "Nothing on this line to sign against. Drag a box for the text, or draw it instead.",
          );
          return;
        }
        await create(
          metrics.pageNumber,
          // The typed case reuses the existing free-text kind rather than inventing one: the
          // writer already resolves a `/DA` against the annotation's own `/DR`.
          "textbox" as AnnotationKind,
          signatureFreeTextData(target.rect, SIGNATURE_COLOUR, text),
          text,
        );
        return;
      }

      // Drawn: the strokes are the mark. A tap is a dot, not a stray click -- the dot of a
      // small "i" is a single point (hand test 2026-12-27 round 3). Consecutive duplicate
      // points are collapsed, so a tap and a zero-length drag are both written as a dot.
      const stroke = collapseStroke(
        points.map((p) => pointToPdf(p.x, p.y, metrics.scale, metrics.pageHeightPoints)),
      );
      if (stroke.length === 0) return;
      // A non-finite coordinate would be written into the PDF as a broken operand.
      if (!stroke.every(([x, y]) => Number.isFinite(x) && Number.isFinite(y))) {
        onRefused?.("That stroke has no usable coordinates, so it was not placed.");
        return;
      }

      await create(
        metrics.pageNumber,
        "ink" as AnnotationKind,
        signatureInkData([stroke], SIGNATURE_COLOUR),
        null,
      );
    },
    [create, image, inkPoints, localPoint, metrics, mode, onRefused, targetAt, typedText],
  );

  const previewBox = useMemo(() => {
    if (!preview || !metrics) return null;
    return pdfToPage(preview.rect, metrics.scale, metrics.pageHeightPoints);
  }, [metrics, preview]);

  if (!metrics) return null;

  return (
    <div
      ref={surfaceRef}
      data-testid="fillsign-surface"
      className="fillsign-surface"
      onPointerDown={handlePointerDown}
      onPointerMove={handlePointerMove}
      onPointerUp={handlePointerUp}
      onPointerLeave={handlePointerLeave}
      style={{
        position: "absolute",
        inset: 0,
        // The mark is drawn, so the pointer must not select text underneath it.
        cursor: "crosshair",
        touchAction: "none",
      }}
    >
      {previewBox ? (
        <div
          data-testid="fillsign-snap-preview"
          // Dashed rather than solid: it is a proposal, and it must not look like a placed mark.
          style={{
            position: "absolute",
            left: previewBox.x,
            top: previewBox.y,
            width: previewBox.width,
            height: previewBox.height,
            border: "1px dashed #1a73e8",
            pointerEvents: "none",
          }}
        />
      ) : null}
      {imageDraft ? (
        <div
          data-testid="fillsign-image-preview"
          style={{
            position: "absolute",
            left: imageDraft.x,
            top: imageDraft.y,
            width: imageDraft.width,
            height: imageDraft.height,
            border: "1px dashed #1a73e8",
            pointerEvents: "none",
          }}
        >
          {image ? (
            <img
              data-testid="fillsign-image-preview-img"
              src={`data:${image.mime};base64,${image.data}`}
              alt=""
              style={{ width: "100%", height: "100%", objectFit: "contain" }}
            />
          ) : null}
        </div>
      ) : null}
      {typedDraft ? (
        <div
          data-testid="fillsign-typed-preview"
          style={{
            position: "absolute",
            left: typedDraft.x,
            top: typedDraft.y,
            width: typedDraft.width,
            height: typedDraft.height,
            border: "1px dashed #1a73e8",
            pointerEvents: "none",
          }}
        />
      ) : null}
      {inkPoints.length > 1 ? (
        <svg
          data-testid="fillsign-ink-preview"
          // Without width/height the svg lays out at the replaced-element default (300x150)
          // and clips the trace, which is why the draft was invisible until the stroke
          // committed (hand test 2026-12-27). `AnnotationOverlay` sizes its own draft svg.
          width={metrics.width}
          height={metrics.height}
          style={{ position: "absolute", inset: 0, pointerEvents: "none" }}
        >
          <polyline
            points={inkPoints.map((p) => `${p.x},${p.y}`).join(" ")}
            fill="none"
            stroke={SIGNATURE_COLOUR}
            strokeWidth={2}
          />
        </svg>
      ) : null}
    </div>
  );
}

/** Collapses consecutive duplicate points; a one-point stroke is a dot. */
export function collapseStroke(stroke: readonly [number, number][]): [number, number][] {
  const collapsed: [number, number][] = [];
  for (const point of stroke) {
    const last = collapsed[collapsed.length - 1];
    if (!last || last[0] !== point[0] || last[1] !== point[1]) {
      collapsed.push([point[0], point[1]]);
    }
  }
  return collapsed;
}

/** Total path length of a page-space stroke. */
export function strokeLength(stroke: readonly [number, number][]): number {
  let total = 0;
  for (let i = 1; i < stroke.length; i += 1) {
    total += Math.hypot(stroke[i][0] - stroke[i - 1][0], stroke[i][1] - stroke[i - 1][1]);
  }
  return total;
}
