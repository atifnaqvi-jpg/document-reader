import { useState } from "react";
import type { AnnotationKind } from "../api/types";
import { useEditor } from "../state/EditorProvider";

/**
 * The tool rail (P3.6 S2.1).
 *
 * Each icon is a **mode**, and a mode whose icon covers more than one behaviour carries a
 * **variant dropdown** (design §4.1). This is the structural change the shell exists for: the
 * previous palette listed every kind in one flat row, so the page had no notion of which mode
 * was in force and nothing could say "the comment tool, currently underline".
 *
 * ## Why the modes are data, not markup
 *
 * `RAIL_MODES` is exported and total over `AnnotationKind`: a kind with no rail entry is a tool
 * the mode surface cannot reach, and the suite fails on that rather than on a missing label.
 * The grouping is the shipped set -- markup, text, and drawing -- not a speculative catalogue.
 *
 * ## Exclusivity
 *
 * One mode owns the page at a time. Choosing a variant turns redaction off, and choosing redaction
 * clears the annotation tool; two full-surface pointer layers at once would make what a drag means
 * depend on z-order, which is the rule `EditorProvider` already applies between its own modes.
 */

export interface RailVariant {
  kind: AnnotationKind;
  /** The label the user reads in the dropdown; the same words the palette used. */
  label: string;
}

export interface RailMode {
  id: string;
  /** The icon's accessible name, and the group's, so a test names the mode not a glyph. */
  label: string;
  /** Rendered on the icon button, so it reads as a picture rather than a letter. */
  glyph: string;
  variants: RailVariant[];
}

export const RAIL_MODES: RailMode[] = [
  {
    id: "comment",
    label: "Comment",
    glyph: "✎",
    variants: [
      { kind: "highlight", label: "Highlight" },
      { kind: "underline", label: "Underline" },
      { kind: "strikeout", label: "Strike out" },
      { kind: "squiggly", label: "Squiggly" },
    ],
  },
  {
    id: "text",
    label: "Text",
    glyph: "T",
    variants: [
      { kind: "note", label: "Note" },
      { kind: "textbox", label: "Text box" },
      { kind: "callout", label: "Callout" },
      { kind: "typewriter", label: "Typewriter" },
    ],
  },
  {
    id: "draw",
    label: "Draw",
    glyph: "◇",
    variants: [
      { kind: "ink", label: "Ink" },
      { kind: "line", label: "Line" },
      { kind: "arrow", label: "Arrow" },
      { kind: "rect", label: "Box" },
      { kind: "oval", label: "Oval" },
    ],
  },
];

export function ToolRail() {
  const { activeTool, setActiveTool, redactMode, setRedactMode, toolPinned, setToolPinned } =
    useEditor();
  // Which mode's variant dropdown is open, if any. One at a time: two open menus would offer two
  // different "current" tools on the same page.
  const [openMenu, setOpenMenu] = useState<string | null>(null);

  const chooseVariant = (kind: AnnotationKind) => {
    // A chosen annotation kind owns the page, so redaction must yield -- otherwise the overlay is
    // unmounted by the viewer and the press would appear to do nothing.
    setRedactMode(false);
    setActiveTool(kind);
    setOpenMenu(null);
  };

  const noModeActive = activeTool === null && !redactMode;

  return (
    <nav className="tool-rail" aria-label="Tool modes">
      <button
        type="button"
        className="tool-rail-icon"
        aria-label="Select"
        aria-pressed={noModeActive}
        title="Select"
        onClick={() => {
          setActiveTool(null);
          setRedactMode(false);
          setOpenMenu(null);
        }}
      >
        ⌖
      </button>

      {RAIL_MODES.map((mode) => {
        const current = mode.variants.find((variant) => variant.kind === activeTool) ?? null;
        const active = current !== null;
        const open = openMenu === mode.id;
        // Pressing the icon uses the mode's current variant, or its first when nothing is chosen.
        // Pressing it again while active returns to Select, the same toggle the palette had.
        const pressedVariant = current ?? mode.variants[0];

        return (
          <div
            key={mode.id}
            className="tool-rail-mode"
            role="group"
            aria-label={mode.label}
          >
            <button
              type="button"
              className="tool-rail-icon"
              aria-label={mode.label}
              aria-pressed={active}
              title={current ? `${mode.label} — ${current.label}` : mode.label}
              onClick={() => {
                if (active) {
                  setActiveTool(null);
                  setOpenMenu(null);
                  return;
                }
                chooseVariant(pressedVariant.kind);
              }}
            >
              {mode.glyph}
            </button>
            <button
              type="button"
              className="tool-rail-caret"
              aria-label={`${mode.label} variants`}
              aria-haspopup="menu"
              aria-expanded={open}
              onClick={() => setOpenMenu(open ? null : mode.id)}
            >
              ▾
            </button>

            {open ? (
              <div className="tool-rail-menu" role="menu" aria-label={`${mode.label} variants`}>
                {mode.variants.map((variant) => (
                  <button
                    key={variant.kind}
                    type="button"
                    role="menuitemradio"
                    aria-checked={activeTool === variant.kind}
                    className={activeTool === variant.kind ? "checked" : undefined}
                    onClick={() => chooseVariant(variant.kind)}
                  >
                    {variant.label}
                  </button>
                ))}
              </div>
            ) : null}
          </div>
        );
      })}

      <button
        type="button"
        className="tool-rail-icon"
        aria-label="Redact"
        aria-pressed={redactMode}
        title="Redact"
        onClick={() => {
          setOpenMenu(null);
          if (redactMode) {
            setRedactMode(false);
            return;
          }
          // Redaction is a full-surface mode too, so it takes the page from the annotation tool.
          setActiveTool(null);
          setRedactMode(true);
        }}
      >
        ▨
      </button>

      {/* P3.6 S2.2 (Q4): one flag for the whole rail, not per-kind -- the design asks for the
          behaviour, not a per-tool setting, and a single control says what the next placement
          will do. Pinned is the default, so a user who never presses it keeps the behaviour the
          palette had; pressed means the tool stays for repeated use, unpressed means one shot. */}
      <button
        type="button"
        className="tool-rail-icon tool-rail-pin"
        aria-label="Keep tool active"
        aria-pressed={toolPinned}
        title={toolPinned ? "Tool stays active after each mark" : "Tool reverts to Select after one mark"}
        onClick={() => setToolPinned(!toolPinned)}
      >
        ⌾
      </button>
    </nav>
  );
}
