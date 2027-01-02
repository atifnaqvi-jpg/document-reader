import { useTheme } from "../theme/ThemeProvider";
import type { LibraryEntry } from "../api/types";
import { Menu } from "./Menu";
import { IconMaximize, IconMinimize, IconMoon, IconSun } from "./icons";
import type { NavigationTarget } from "./Menu";
import { BrandMark } from "./BrandMark";
import type { ViewerFit, ViewerLayout } from "./ViewerPane";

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
  /** P3.18.1 D5: forwarded to the View menu's Library-pane toggle. */
  libraryOpen: boolean;
  onToggleLibrary: () => void;
  /** P3.18.1 D3: forwarded to the View menu's Find text entry. */
  onFindText: () => void;
  /** P3.10.5: forwarded to the View menu's thumbnails-pane toggle. */
  thumbnailsOpen: boolean;
  onToggleThumbnails: () => void;
  /**
   * P3.7d D-1: reach the tool catalogue from the Menu. The Menu lives in the toolbar, which the
   * "Hide side panels" chrome toggle does **not** hide, so this is the route back to the
   * catalogue when its tab is closed (and, D-2, when the side panels are hidden).
   */
  onOpenTools: () => void;
  /** P3.10.1: forwarded to the View menu's Page layout entries. */
  getLayout: () => ViewerLayout;
  onSetLayout: (layout: ViewerLayout) => void;
  /** P3.10.3: forwarded to the View menu's Zoom to fit entries. */
  getFit: () => ViewerFit | null;
  onSetFit: (fit: ViewerFit) => void;
  /** P3.11.1: forwarded to the View menu's Autoscroll toggle. */
  getAutoscroll: () => boolean;
  onToggleAutoscroll: () => void;
  /** P3.11.3: forwarded to the View menu's Reflow toggle. */
  getReflow: () => boolean;
  onToggleReflow: () => void;
  /** P3.11.4: forwarded to the View menu's Read aloud toggle. */
  getReadAloud: () => boolean;
  onToggleReadAloud: () => void;
  /** P3.11.6: forwarded to the Menu's Settings entry. */
  onOpenSettings: () => void;
  /** P3.16.1: forwarded to the Menu's PDF/A and standards check entry. */
  onOpenPdfa: () => void;
  /** P3.16.2: forwarded to the Menu's Print comment summaries entry. */
  onPrintComments: () => void;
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
  const { theme, toggleTheme } = useTheme();

  return (
    <header className="toolbar">
      <div className="toolbar-left">
        <BrandMark label="DocuPro" />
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
          libraryOpen={libraryOpen}
          onToggleLibrary={onToggleLibrary}
          onFindText={onFindText}
          thumbnailsOpen={thumbnailsOpen}
          onToggleThumbnails={onToggleThumbnails}
          onOpenTools={onOpenTools}
          getLayout={getLayout}
          onSetLayout={onSetLayout}
          getFit={getFit}
          onSetFit={onSetFit}
          getAutoscroll={getAutoscroll}
          onToggleAutoscroll={onToggleAutoscroll}
          getReflow={getReflow}
          onToggleReflow={onToggleReflow}
          getReadAloud={getReadAloud}
          onToggleReadAloud={onToggleReadAloud}
          onOpenSettings={onOpenSettings}
          onOpenPdfa={onOpenPdfa}
          onPrintComments={onPrintComments}
        />
        <button type="button" onClick={onOpen} disabled={busy}>
          {busy ? "Opening…" : "Open…"}
        </button>
      </div>
      <div className="toolbar-right">
        <button type="button" onClick={toggleTheme} title="Toggle theme">
          {theme === "dark" ? <IconSun size={15} /> : <IconMoon size={15} />}
          {theme === "dark" ? "Light" : "Dark"}
        </button>
        {/* A direct entry point next to the menu entry: both flip the same state (D7). */}
        <button
          type="button"
          onClick={onToggleFullscreen}
          title={isFullscreen ? "Exit fullscreen (F11)" : "Enter fullscreen (F11)"}
          aria-pressed={isFullscreen}
        >
          {isFullscreen ? <IconMinimize size={15} /> : <IconMaximize size={15} />}
          {isFullscreen ? "Exit fullscreen" : "Fullscreen"}
        </button>
      </div>
    </header>
  );
}
