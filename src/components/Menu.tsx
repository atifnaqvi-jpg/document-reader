import { useEffect, useRef, useState } from "react";
import type { ReactNode } from "react";
import { addBookmark, listBookmarks, removeBookmark, toAppError } from "../api/invoke";
import type { AppError, Bookmark, LibraryEntry } from "../api/types";
import { Notices } from "./Notices";
import { IconMenu, IconX } from "./icons";
import { VIEWER_FIT_LABELS, VIEWER_FITS, VIEWER_LAYOUTS } from "./ViewerPane";
import type { ViewerFit, ViewerLayout } from "./ViewerPane";

const LAYOUT_LABELS: Record<ViewerLayout, string> = {
  single: "Single",
  continuous: "Continuous",
  facing: "Facing",
  "continuous-facing": "Continuous facing",
};

/**
 * The top-bar menu (docs/P1.9-DESIGN.md D5).
 *
 * One button opening one panel of labelled groups, rather than a row of dropdown roots:
 * the toolbar has to survive a 700px window, and a single root keeps focus handling to
 * one place (D9).
 *
 * Only items that already work are present. Nothing here is a placeholder for a
 * feature that does not exist yet.
 */

interface Props {
  busy: boolean;
  entry: LibraryEntry | null;
  onOpen: () => void;
  isFullscreen: boolean;
  chromeHidden: boolean;
  /**
   * P2-D9: false while the viewer is showing the untouched original. Disabled without a
   * document because "original" means nothing with nothing open.
   */
  annotationsVisible: boolean;
  onToggleFullscreen: () => void;
  onToggleChrome: () => void;
  onToggleAnnotations: () => void;
  /** Move the viewer; resolved against the viewer handle by the caller. */
  onNavigate: (where: NavigationTarget) => void;
  onOpenBookmark: (page: number) => void;
  /** Zero-based current page, read at the moment "Add bookmark" is chosen. */
  getCurrentPage: () => number;
  /** P3.6 S3.1: whether the Comments pane is showing, and the View-menu toggle for it. */
  commentsOpen: boolean;
  onToggleComments: () => void;
  /** P3.18.1 D5: whether the Library pane is showing, and its View-menu toggle. */
  libraryOpen: boolean;
  onToggleLibrary: () => void;
  /** P3.18.1 D3: opens the Search column and focuses its input (same as Ctrl+F). */
  onFindText: () => void;
  /** P3.10.5: whether the thumbnails navigation pane is showing, and its View-menu toggle. */
  thumbnailsOpen: boolean;
  onToggleThumbnails: () => void;
  /**
   * P3.7d D-1: open the tool catalogue, restoring its tab if it was closed.
   *
   * The Menu is in the toolbar, which the "Hide side panels" toggle does not hide, so this is a
   * route to the tools that survives both a closed `All tools` tab and hidden side panels.
   */
  onOpenTools: () => void;
  /** P3.10.1: the viewer's layout, read at the moment the menu renders. */
  getLayout: () => ViewerLayout;
  onSetLayout: (layout: ViewerLayout) => void;
  /** P3.10.3: the viewer's zoom-to-fit choice, read at the moment the menu renders. */
  getFit: () => ViewerFit | null;
  onSetFit: (fit: ViewerFit) => void;
  /** P3.11.1: whether the viewer is autoscrolling, read at the moment the menu renders. */
  getAutoscroll: () => boolean;
  onToggleAutoscroll: () => void;
  /** P3.11.3: whether the viewer is in the reflow reading view. */
  getReflow: () => boolean;
  onToggleReflow: () => void;
  /** P3.11.4: whether the current page is being read aloud through the OS speech engine. */
  getReadAloud: () => boolean;
  onToggleReadAloud: () => void;
  /** P3.11.6: opens the Settings dialog (the Default PDF row lives there). */
  onOpenSettings: () => void;
  /** P3.16.1: opens the PDF/A and standards check dialog from the File group. */
  onOpenPdfa: () => void;
  /** P3.16.2: writes the comment-summary copy and opens the OS print verb. */
  onPrintComments: () => void;
}

export type NavigationTarget = "first" | "previous" | "next" | "last";

export function Menu({
  busy,
  entry,
  onOpen,
  isFullscreen,
  chromeHidden,
  annotationsVisible,
  onToggleFullscreen,
  onToggleChrome,
  onToggleAnnotations,
  onNavigate,
  onOpenBookmark,
  getCurrentPage,
  commentsOpen,
  onToggleComments,
  libraryOpen,
  onToggleLibrary,
  onFindText,
  thumbnailsOpen,
  onToggleThumbnails,
  onOpenTools,
  getLayout,
  onSetLayout,
  getFit,
  onSetFit,
  getAutoscroll,
  onToggleAutoscroll,
  getReflow,
  onToggleReflow,
  getReadAloud,
  onToggleReadAloud,
  onOpenSettings,
  onOpenPdfa,
  onPrintComments,
}: Props) {
  const [open, setOpen] = useState(false);
  // P2.7.6 §4: the notice must be reachable without a document, so it lives in the menu
  // rather than in a document-scoped pane.
  const [noticesOpen, setNoticesOpen] = useState(false);
  const [bookmarks, setBookmarks] = useState<Bookmark[]>([]);
  const [error, setError] = useState<AppError | null>(null);
  const rootRef = useRef<HTMLDivElement | null>(null);
  const buttonRef = useRef<HTMLButtonElement | null>(null);

  // Close on outside click and on Escape. Escape is also how fullscreen is left, but
  // ReadingModeProvider only acts on it when the menu is not the focus of attention —
  // closing the menu is the narrower, expected meaning.
  useEffect(() => {
    if (!open) return;

    const onPointerDown = (event: MouseEvent) => {
      if (rootRef.current && !rootRef.current.contains(event.target as Node)) {
        setOpen(false);
      }
    };
    const onKey = (event: KeyboardEvent) => {
      if (event.key === "Escape") {
        // Claim the key so ReadingModeProvider does not also exit fullscreen: closing the
        // menu is the narrower, expected meaning.
        event.preventDefault();
        event.stopPropagation();
        setOpen(false);
        buttonRef.current?.focus();
      }
    };
    document.addEventListener("mousedown", onPointerDown);
    // Capture so the menu closes before fullscreen handling sees Escape.
    window.addEventListener("keydown", onKey, true);
    return () => {
      document.removeEventListener("mousedown", onPointerDown);
      window.removeEventListener("keydown", onKey, true);
    };
  }, [open]);

  // Bookmarks are per-document and can change while the menu is closed (a document is
  // replaced by a re-import), so they are refetched on open rather than cached.
  useEffect(() => {
    if (!open) return;
    if (!entry) {
      setBookmarks([]);
      setError(null);
      return;
    }
    let cancelled = false;
    listBookmarks(entry.id)
      .then((list) => {
        if (!cancelled) setBookmarks(list);
      })
      .catch((cause: unknown) => {
        if (!cancelled) setError(toAppError(cause));
      });
    return () => {
      cancelled = true;
    };
  }, [open, entry]);

  const handleAddBookmark = () => {
    if (!entry) return;
    const page = getCurrentPage();
    addBookmark(entry.id, page, null, null)
      .then(() => listBookmarks(entry.id))
      .then(setBookmarks)
      .then(() => setOpen(false))
      .catch((cause: unknown) => setError(toAppError(cause)));
  };

  const handleRemoveBookmark = (bookmarkId: string) => {
    removeBookmark(bookmarkId)
      .then(() => (entry ? listBookmarks(entry.id) : Promise.resolve([])))
      .then(setBookmarks)
      .catch((cause: unknown) => setError(toAppError(cause)));
  };

  return (
    <div className="menu-root" ref={rootRef}>
      <button
        type="button"
        ref={buttonRef}
        className="menu-button"
        aria-haspopup="menu"
        aria-expanded={open}
        onClick={() => setOpen((value) => !value)}
      >
        <IconMenu size={15} />
        Menu
      </button>

      {open ? (
        <div className="menu-panel" role="menu" aria-label="Main menu">
          <p className="menu-group">File</p>
          <button
            type="button"
            role="menuitem"
            disabled={busy}
            onClick={() => {
              setOpen(false);
              onOpen();
            }}
          >
            {busy ? "Opening…" : "Open…"}
          </button>
          <button
            type="button"
            role="menuitem"
            disabled={!entry}
            onClick={() => {
              setOpen(false);
              onOpenPdfa();
            }}
          >
            PDF/A and standards check
          </button>
          <button
            type="button"
            role="menuitem"
            disabled={!entry}
            onClick={() => {
              setOpen(false);
              onPrintComments();
            }}
          >
            Print comment summaries
          </button>
          <button
            type="button"
            role="menuitem"
            onClick={() => {
              setOpen(false);
              setNoticesOpen(true);
            }}
          >
            About and notices
          </button>

          <p className="menu-group">View</p>
          {/* P3.18.1 D3: the Search column is closed by default; Ctrl+F and this entry are its
              launchers (the Find text catalogue card is the third). */}
          <button
            type="button"
            role="menuitem"
            onClick={() => {
              setOpen(false);
              onFindText();
            }}
          >
            Find text
            <span className="menu-hint">Ctrl+F</span>
          </button>
          <button
            type="button"
            role="menuitem"
            onClick={() => {
              setOpen(false);
              onToggleFullscreen();
            }}
          >
            {isFullscreen ? "Exit fullscreen" : "Enter fullscreen"}
            <span className="menu-hint">F11</span>
          </button>
          <button
            type="button"
            role="menuitem"
            onClick={() => {
              setOpen(false);
              onToggleChrome();
            }}
          >
            {chromeHidden ? "Show side panels" : "Hide side panels"}
          </button>
          {/* P3.18.1 D5: the Library is closable like every other pane; this is its route back. */}
          <button
            type="button"
            role="menuitem"
            aria-pressed={libraryOpen}
            onClick={() => {
              setOpen(false);
              onToggleLibrary();
            }}
          >
            {libraryOpen ? "Hide library pane" : "Show library pane"}
          </button>
          {/* P3.7d D-1: the route back to the catalogue. The `All tools` tab is closable and, before
              this, nothing restored it — closing it stranded the catalogue for the session. The
              Menu is never hidden by "Hide side panels" (D-2), so it is also the entry point when
              the side panels are away. `onOpenTools` re-opens the panel *and* restores the tab. */}
          <button
            type="button"
            role="menuitem"
            onClick={() => {
              setOpen(false);
              onOpenTools();
            }}
          >
            All tools
          </button>
          <button
            type="button"
            role="menuitem"
            disabled={!entry}
            aria-pressed={annotationsVisible}
            onClick={() => {
              setOpen(false);
              onToggleAnnotations();
            }}
          >
            {annotationsVisible ? "View original" : "View annotated"}
          </button>
          {/* P3.6 S3.1: the Comments pane's close control hides it; this is how a user who closed
              it brings it back. Disabled with no document, because the pane is a document-level
              view and there is nothing to browse without one. */}
          <button
            type="button"
            role="menuitem"
            disabled={!entry}
            aria-pressed={commentsOpen}
            onClick={() => {
              setOpen(false);
              onToggleComments();
            }}
          >
            {commentsOpen ? "Hide comments pane" : "Show comments pane"}
          </button>
          {/* P3.10.5: the thumbnails navigation pane lives beside the Library, toggled from the
              View menu (design D5, §5). Disabled with no document, like the Comments pane. */}
          <button
            type="button"
            role="menuitem"
            disabled={!entry}
            aria-pressed={thumbnailsOpen}
            onClick={() => {
              setOpen(false);
              onToggleThumbnails();
            }}
          >
            {thumbnailsOpen ? "Hide thumbnails pane" : "Show thumbnails pane"}
          </button>

          {/* P3.11.1: autoscroll is a viewer mode, not a rail tool (design D2, §5). */}
          <button
            type="button"
            role="menuitem"
            disabled={!entry}
            aria-pressed={getAutoscroll()}
            onClick={() => {
              setOpen(false);
              onToggleAutoscroll();
            }}
          >
            Autoscroll
          </button>

          {/* P3.11.3: reflow is a reading view, not an editing surface (design D4, §5). */}
          <button
            type="button"
            role="menuitem"
            disabled={!entry}
            aria-pressed={getReflow()}
            onClick={() => {
              setOpen(false);
              onToggleReflow();
            }}
          >
            Reflow
          </button>

          {/* P3.11.4: read aloud reads the current page through the OS speech engine (design D5). */}
          <button
            type="button"
            role="menuitem"
            disabled={!entry}
            aria-pressed={getReadAloud()}
            onClick={() => {
              setOpen(false);
              onToggleReadAloud();
            }}
          >
            Read aloud
          </button>

          <p className="menu-group">Page layout</p>
          {VIEWER_LAYOUTS.map((layout) => (
            <button
              key={layout}
              type="button"
              role="menuitem"
              disabled={!entry}
              aria-pressed={getLayout() === layout}
              onClick={() => {
                setOpen(false);
                onSetLayout(layout);
              }}
            >
              {LAYOUT_LABELS[layout]}
            </button>
          ))}

          <p className="menu-group">Zoom to fit</p>
          {VIEWER_FITS.map((option) => (
            <button
              key={option}
              type="button"
              role="menuitem"
              disabled={!entry}
              aria-pressed={getFit() === option}
              onClick={() => {
                setOpen(false);
                onSetFit(option);
              }}
            >
              {VIEWER_FIT_LABELS[option]}
            </button>
          ))}

          <p className="menu-group">Go</p>
          <MenuItem
            disabled={!entry}
            onClick={() => runNavigation("first")}
            hint="Home"
          >
            First page
          </MenuItem>
          <MenuItem
            disabled={!entry}
            onClick={() => runNavigation("previous")}
            hint="←"
          >
            Previous page
          </MenuItem>
          <MenuItem disabled={!entry} onClick={() => runNavigation("next")} hint="→">
            Next page
          </MenuItem>
          <MenuItem disabled={!entry} onClick={() => runNavigation("last")} hint="End">
            Last page
          </MenuItem>

          <p className="menu-group">Bookmarks</p>
          <MenuItem disabled={!entry} onClick={handleAddBookmark}>
            Add bookmark (page {getCurrentPage() + 1})
          </MenuItem>
          {entry ? (
            bookmarks.length > 0 ? (
              <ul className="menu-bookmarks">
                {bookmarks.map((bookmark) => (
                  <li key={bookmark.id}>
                    <button
                      type="button"
                      role="menuitem"
                      className="menu-bookmark"
                      onClick={() => {
                        setOpen(false);
                        // A bookmark made before page metadata was known has no page yet;
                        // there is nowhere to navigate to, so leave the reader put.
                        if (bookmark.page !== null) onOpenBookmark(bookmark.page);
                      }}
                    >
                      {bookmark.page !== null ? `Page ${bookmark.page + 1}` : "No page"}
                      {bookmark.label ? ` — ${bookmark.label}` : ""}
                    </button>
                    <button
                      type="button"
                      className="menu-bookmark-remove"
                      aria-label={`Remove bookmark${bookmark.page !== null ? ` on page ${bookmark.page + 1}` : ""}`}
                      onClick={() => handleRemoveBookmark(bookmark.id)}
                    >
                      <IconX size={13} />
                    </button>
                  </li>
                ))}
              </ul>
            ) : (
              <p className="menu-empty muted">No bookmarks yet.</p>
            )
          ) : (
            <p className="menu-empty muted">Open a document to bookmark pages.</p>
          )}

          <p className="menu-group">Settings</p>
          <button
            type="button"
            role="menuitem"
            onClick={() => {
              setOpen(false);
              onOpenSettings();
            }}
          >
            Settings…
          </button>

          {error ? (
            <p className="menu-error" role="alert">
              {error.code}: {error.message}
            </p>
          ) : null}
        </div>
      ) : null}

      {noticesOpen ? <Notices onClose={() => setNoticesOpen(false)} /> : null}
    </div>
  );

  function runNavigation(where: NavigationTarget) {
    setOpen(false);
    onNavigate(where);
  }
}

/** A menu row with an optional accelerator hint on the right. */
function MenuItem({
  children,
  onClick,
  disabled,
  hint,
}: {
  children: ReactNode;
  onClick: () => void;
  disabled?: boolean;
  hint?: string;
}) {
  return (
    <button type="button" role="menuitem" disabled={disabled} onClick={onClick}>
      {children}
      {hint ? <span className="menu-hint">{hint}</span> : null}
    </button>
  );
}
