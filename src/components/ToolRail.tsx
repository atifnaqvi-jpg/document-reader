import { useState } from "react";
import type { ReactNode } from "react";
import {
  IconChevronDown,
  IconEditText,
  IconGrid,
  IconPencil,
  IconPin,
  IconPointer,
  IconRedact,
  IconShapes,
  IconType,
} from "./icons";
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
  /**
   * How the tool is used, shown in the settings panel. Carried here rather than duplicated in
   * the panel so the two cannot drift: the panel describes the variant the rail put in force.
   */
  hint: string;
}

export interface RailMode {
  id: string;
  /** The icon's accessible name, and the group's, so a test names the mode not a glyph. */
  label: string;
  /** Rendered on the icon button, so it reads as a picture rather than a letter. */
  icon: ReactNode;
  variants: RailVariant[];
}

/**
 * The mode and variant that own `kind`, or `null` for no tool.
 *
 * The rail is the only thing that chooses a tool (P3.6 S2.3), so the panel that configures it
 * must be able to name what is in force without keeping a second copy of the choice. Reading it
 * back from `RAIL_MODES` means the panel and the tick in the dropdown cannot disagree.
 */
export function selectionForTool(
  kind: AnnotationKind | null,
): { mode: RailMode; variant: RailVariant } | null {
  if (kind === null) return null;
  for (const mode of RAIL_MODES) {
    const variant = mode.variants.find((candidate) => candidate.kind === kind);
    if (variant) return { mode, variant };
  }
  return null;
}

export const RAIL_MODES: RailMode[] = [
  {
    id: "comment",
    label: "Comment",
    icon: <IconPencil size={16} />,
    variants: [
      { kind: "highlight", label: "Highlight", hint: "Drag over text" },
      { kind: "underline", label: "Underline", hint: "Drag under text" },
      { kind: "strikeout", label: "Strike out", hint: "Drag over text" },
      { kind: "squiggly", label: "Squiggly", hint: "Drag under text" },
    ],
  },
  {
    id: "text",
    label: "Text",
    icon: <IconType size={16} />,
    variants: [
      { kind: "note", label: "Note", hint: "Click to place, then type" },
      { kind: "textbox", label: "Text box", hint: "Drag a box, then type" },
      { kind: "callout", label: "Callout", hint: "Drag a box, then drag from it to point" },
      { kind: "typewriter", label: "Typewriter", hint: "Drag a box, then type" },
    ],
  },
  {
    id: "draw",
    label: "Draw",
    icon: <IconShapes size={16} />,
    variants: [
      { kind: "ink", label: "Ink", hint: "Drag to draw" },
      { kind: "line", label: "Line", hint: "Drag from one end to the other" },
      { kind: "arrow", label: "Arrow", hint: "Drag from tail to tip" },
      { kind: "rect", label: "Box", hint: "Drag to draw a box" },
      { kind: "oval", label: "Oval", hint: "Drag a box" },
    ],
  },
];

export function ToolRail({
  onChoose,
  organizeActive = false,
  onOrganize,
  onRedact,
}: {
  /**
   * Called whenever the user chooses a mode, a variant, Select or Redact (P3.7.1).
   *
   * The shell uses it to dismiss a panel opened from the catalogue: the panel shows the tool
   * chosen *most recently*, and a press on the rail is a newer choice than the card. Without it a
   * rail press would leave Organize's settings in the panel while the page drew annotations.
   */
  onChoose?: () => void;
  /**
   * Whether the `organize` tool owns the panel (P3.7.2).
   *
   * Organize is not a pointer mode -- it has no overlay and does not draw -- so the rail cannot
   * read it from its own state. The shell owns which panel is open and reports it here, so the
   * icon's pressed state names the same choice the card does.
   */
  organizeActive?: boolean;
  /** Asks the shell to summon the `organize` tool's panel (P3.7.2). */
  onOrganize?: () => void;
  /**
   * Asks the shell to summon the `redact` tool's panel (P3.7.4).
   *
   * The Redact icon is a mode switch *and* the way to reach redaction's mark-building controls
   * without leaving the document: its panel lists the marks, the text search and Apply, and it is
   * the same panel the catalogue card opens. Arming the mode and opening its panel together keeps
   * what a drag does and where its settings live in agreement.
   */
  onRedact?: () => void;
} = {}) {
  const {
    activeTool,
    setActiveTool,
    redactMode,
    setRedactMode,
    textEditMode,
    setTextEditMode,
    toolPinned,
    setToolPinned,
  } = useEditor();
  // Which mode's variant dropdown is open, if any. One at a time: two open menus would offer two
  // different "current" tools on the same page.
  const [openMenu, setOpenMenu] = useState<string | null>(null);

  const chooseVariant = (kind: AnnotationKind) => {
    // A chosen annotation kind owns the page, so redaction and text-edit mode must yield --
    // otherwise the overlay is unmounted by the viewer and the press would appear to do nothing.
    setRedactMode(false);
    setTextEditMode(false);
    setActiveTool(kind);
    setOpenMenu(null);
    onChoose?.();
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
          setTextEditMode(false);
          setOpenMenu(null);
          onChoose?.();
        }}
      >
        <IconPointer size={16} />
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
                  onChoose?.();
                  return;
                }
                chooseVariant(pressedVariant.kind);
              }}
            >
              {mode.icon}
            </button>
            <button
              type="button"
              className="tool-rail-caret"
              aria-label={`${mode.label} variants`}
              aria-haspopup="menu"
              aria-expanded={open}
              onClick={() => setOpenMenu(open ? null : mode.id)}
            >
              <IconChevronDown size={10} />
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

      {/* P3.7.2: organize is a tool, not a pointer mode -- it configures pages rather than drawing
          on them -- so it gets its own icon rather than joining `RAIL_MODES`. Before this the only
          way to reach it was the catalogue, which meant a user editing a document had to leave it
          to find the tool. Pressing it summons the same panel its catalogue card does, and the
          pressed state names the same choice. */}
      <button
        type="button"
        className="tool-rail-icon"
        aria-label="Organize"
        aria-pressed={organizeActive}
        title="Organize pages"
        onClick={() => {
          setTextEditMode(false);
          setOpenMenu(null);
          onOrganize?.();
        }}
      >
        <IconGrid size={16} />
      </button>

      <button
        type="button"
        className="tool-rail-icon"
        aria-label="Redact"
        aria-pressed={redactMode}
        title="Redact"
        onClick={() => {
          setOpenMenu(null);
          setTextEditMode(false);
          if (redactMode) {
            setRedactMode(false);
            onChoose?.();
            return;
          }
          onChoose?.();
          // Redaction is a full-surface mode too, so it takes the page from the annotation tool.
          setActiveTool(null);
          setRedactMode(true);
          // P3.7.4: the mark-building controls live in the redact panel, so arming the mode also
          // opens that panel. Without this the user could mark but not see the mark list or Apply
          // without leaving the document for the catalogue.
          onRedact?.();
        }}
      >
        <IconRedact size={16} />
      </button>

      {/* P3.14.1 D4: the on-page text-edit mode. The panel's toggle switches the same one
          state; pressing this icon leaves every other pointer mode so the click on the page
          cannot be claimed by two layers at once. */}
      <button
        type="button"
        className="tool-rail-icon"
        aria-label="Edit text"
        aria-pressed={textEditMode}
        title="Edit text on the page"
        onClick={() => {
          setOpenMenu(null);
          setTextEditMode(!textEditMode);
          onChoose?.();
        }}
      >
        <IconEditText size={16} />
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
        <IconPin size={16} />
      </button>
    </nav>
  );
}
