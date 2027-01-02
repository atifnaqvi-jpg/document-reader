import type { ReactNode } from "react";
import type { LibraryEntry } from "../api/types";
import { IconHome, IconStar, IconX } from "./icons";

/**
 * Which surface the tab strip has focused (P3.6 S1.1).
 *
 * The document is not held here: the tab strip names what to show, `App` owns the open list.
 * `All tools` is not a member: it is a navigation surface for the tool panel (S1.2), and its
 * selected state is `toolsPanelOpen`, not a destination that replaces the document.
 */
export type ActiveTab = { kind: "home" } | { kind: "document"; id: string };

interface Props {
  active: ActiveTab;
  /** The catalogue tab is closable; false once the user has closed it. */
  allToolsOpen: boolean;
  /** Whether the tool panel the tab opens is showing. The tab's selected state (Q2a). */
  toolsPanelOpen: boolean;
  /** Open document tabs, in the order they were opened. */
  documents: LibraryEntry[];
  /** The document ids the user has starred (S1.3). A property of the document, not the strip. */
  favourites: Set<string>;
  onToggleFavourite: (entry: LibraryEntry) => void;
  onSelectHome: () => void;
  onSelectAllTools: () => void;
  onSelectDocument: (entry: LibraryEntry) => void;
  onCloseAllTools: () => void;
  onCloseDocument: (entry: LibraryEntry) => void;
}

/**
 * The window's tab strip (design §2).
 *
 * Home is the only fixed tab: no close control, and it is the icon alone. `All tools` and every
 * document are closable, and they are peers in one list so a document tab's position can later
 * carry the favourite toggle without a second container (S1.3).
 *
 * A tab is a `role="tab"` element rather than a `<button>`, which is also why the close control
 * can live *inside* it without nested-button markup: `Tab` is a focusable container, the close
 * control is its only button. That makes "Home has no close affordance" an assertion about
 * `within(home).queryByRole("button")` rather than about a count somewhere else.
 */
export function TabStrip({
  active,
  allToolsOpen,
  toolsPanelOpen,
  documents,
  favourites,
  onToggleFavourite,
  onSelectHome,
  onSelectAllTools,
  onSelectDocument,
  onCloseAllTools,
  onCloseDocument,
}: Props) {
  return (
    <div className="tab-strip" role="tablist" aria-label="Open tabs">
      <Tab
        label="Home"
        icon={<IconHome size={14} />}
        selected={active.kind === "home"}
        onSelect={onSelectHome}
      />
      {allToolsOpen ? (
        <Tab
          label="All tools"
          selected={toolsPanelOpen}
          onSelect={onSelectAllTools}
          onClose={onCloseAllTools}
          closeLabel="Close All tools tab"
        />
      ) : null}
      {documents.map((entry) => {
        const label = entry.title ?? "(untitled)";
        return (
          <Tab
            key={entry.id}
            label={label}
            selected={active.kind === "document" && active.id === entry.id}
            onSelect={() => onSelectDocument(entry)}
            onClose={() => onCloseDocument(entry)}
            closeLabel={`Close ${label}`}
            favourite={{
              on: favourites.has(entry.id),
              onToggle: () => onToggleFavourite(entry),
              label: `Favourite ${label}`,
            }}
          />
        );
      })}
    </div>
  );
}

function Tab({
  label,
  icon,
  selected,
  onSelect,
  onClose,
  closeLabel,
  favourite,
}: {
  label: string;
  /** Rendered instead of the label. The accessible name stays `label`. */
  icon?: ReactNode;
  selected: boolean;
  onSelect: () => void;
  onClose?: () => void;
  closeLabel?: string;
  /** The star a document tab carries (S1.3). Absent on Home and the catalogue, which are not documents. */
  favourite?: { on: boolean; onToggle: () => void; label: string };
}) {
  return (
    <div
      role="tab"
      aria-selected={selected}
      aria-label={label}
      title={label}
      tabIndex={selected ? 0 : -1}
      className={`tab${selected ? " active" : ""}`}
      onClick={onSelect}
      onKeyDown={(event) => {
        if (event.key !== "Enter" && event.key !== " ") return;
        event.preventDefault();
        onSelect();
      }}
    >
      <span className="tab-label" aria-hidden="true">
        {icon ?? label}
      </span>
      {favourite ? (
        <button
          type="button"
          className="tab-favourite"
          aria-label={favourite.label}
          aria-pressed={favourite.on}
          title={favourite.on ? "Remove from favourites" : "Add to favourites"}
          onClick={(event) => {
            // Like the close control: pressing the star must not also select the tab.
            event.stopPropagation();
            favourite.onToggle();
          }}
        >
          <IconStar size={14} filled={favourite.on} />
        </button>
      ) : null}
      {onClose ? (
        <button
          type="button"
          className="tab-close"
          aria-label={closeLabel}
          onClick={(event) => {
            // The close control sits inside the tab, so its click must not also select it.
            event.stopPropagation();
            onClose();
          }}
        >
          <IconX size={13} />
        </button>
      ) : null}
    </div>
  );
}
