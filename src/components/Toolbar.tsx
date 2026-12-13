import { useTheme } from "../theme/ThemeProvider";
import type { LibraryEntry } from "../api/types";
import { Menu } from "./Menu";
import type { NavigationTarget } from "./Menu";

interface Props {
  busy: boolean;
  onOpen: () => void;
  entry: LibraryEntry | null;
  isFullscreen: boolean;
  chromeHidden: boolean;
  /** P2-D9: forwarded to the View menu. */
  annotationsVisible: boolean;
  onToggleFullscreen: () => void;
  onToggleChrome: () => void;
  onToggleAnnotations: () => void;
  onNavigate: (where: NavigationTarget) => void;
  onOpenBookmark: (page: number) => void;
  getCurrentPage: () => number;
  /** P3.6 S3.1: forwarded to the View menu's Comments-pane toggle. */
  commentsOpen: boolean;
  onToggleComments: () => void;
}

export function Toolbar({
  busy,
  onOpen,
  entry,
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
}: Props) {
  const { theme, toggleTheme } = useTheme();

  return (
    <header className="toolbar">
      <div className="toolbar-left">
        <span className="app-name">DocuPro</span>
        <Menu
          busy={busy}
          entry={entry}
          onOpen={onOpen}
          isFullscreen={isFullscreen}
          chromeHidden={chromeHidden}
          annotationsVisible={annotationsVisible}
          onToggleFullscreen={onToggleFullscreen}
          onToggleChrome={onToggleChrome}
          onToggleAnnotations={onToggleAnnotations}
          onNavigate={onNavigate}
          onOpenBookmark={onOpenBookmark}
          getCurrentPage={getCurrentPage}
          commentsOpen={commentsOpen}
          onToggleComments={onToggleComments}
        />
        <button type="button" onClick={onOpen} disabled={busy}>
          {busy ? "Opening…" : "Open…"}
        </button>
      </div>
      <div className="toolbar-right">
        <button type="button" onClick={toggleTheme} title="Toggle theme">
          {theme === "dark" ? "☀ Light" : "☾ Dark"}
        </button>
        {/* A direct entry point next to the menu entry: both flip the same state (D7). */}
        <button
          type="button"
          onClick={onToggleFullscreen}
          title={isFullscreen ? "Exit fullscreen (F11)" : "Enter fullscreen (F11)"}
          aria-pressed={isFullscreen}
        >
          {isFullscreen ? "⛗ Exit fullscreen" : "⛶ Fullscreen"}
        </button>
      </div>
    </header>
  );
}
