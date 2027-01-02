import "./theme/tokens.css";
import "./App.css";

import { useCallback, useEffect, useRef, useState } from "react";
import { open as openFileDialog } from "@tauri-apps/plugin-dialog";
import {
  forgetDocument,
  getAppState,
  listAnnotations,
  listLibrary,
  openDocument,
  printComments as printCommentsCommand,
  setAppState,
  toAppError,
} from "./api/invoke";
import type { AppError, LibraryEntry, PrintCommentsOutcome } from "./api/types";
import { CommentPane } from "./components/CommentPane";
import { EditorPane } from "./components/EditorPane";
import type { PanelToolId } from "./components/EditorPane";
import { ErrorBanner, LibraryPane } from "./components/LibraryPane";
import { PasswordPrompt } from "./components/PasswordPrompt";
import type { PasswordAsk } from "./components/PasswordPrompt";
import { IndexingIndicator, SearchPane } from "./components/SearchPane";
import { SettingsDialog } from "./components/SettingsDialog";
import { PdfaDialog } from "./components/PdfaDialog";
import { PrintCommentsDialog } from "./components/PrintCommentsDialog";
import { AllToolsPanel } from "./components/AllToolsPanel";
import type { CatalogueEntry } from "./components/toolCatalogue";
import { HomeSurface } from "./components/HomeSurface";
import { TabStrip } from "./components/TabStrip";
import type { ActiveTab } from "./components/TabStrip";
import { ToolRail } from "./components/ToolRail";
import {
  FAVOURITES_KEY,
  parseFavourites,
  serialiseFavourites,
  toggleFavouriteIn,
} from "./state/favourites";
import { Toolbar } from "./components/Toolbar";
import { IconX } from "./components/icons";
import { ViewerPane } from "./components/ViewerPane";
import { SignatureBadgeChip } from "./components/SignatureBadge";
import { ThumbnailsPane } from "./components/ThumbnailsPane";
import type {
  JumpRequest,
  ViewerFit,
  ViewerHandle,
  ViewerLayout,
} from "./components/ViewerPane";
import type { NavigationTarget } from "./components/Menu";
import { EditorProvider } from "./state/EditorProvider";
import { ReadingModeProvider, useReadingMode } from "./state/ReadingMode";
import { ThemeProvider } from "./theme/ThemeProvider";

const OPEN_FILTERS = [
  { name: "Documents", extensions: ["pdf", "txt", "md"] },
];

function Workspace() {
  const [entries, setEntries] = useState<LibraryEntry[]>([]);
  const [selected, setSelected] = useState<LibraryEntry | null>(null);
  // The open document tabs (P3.6 S1.1). `selected` is the document the viewer shows; the tab
  // strip names every open document, so closing one closes *its* tab without touching the other.
  const [openDocuments, setOpenDocuments] = useState<LibraryEntry[]>([]);
  // Which surface the tab strip has focused. Home and All tools are single tabs; a document tab
  // is keyed by id. `selected` remains the viewer's source of truth; `active` merely decides
  // which body is on screen.
  const [active, setActive] = useState<ActiveTab>({ kind: "home" });
  // The catalogue tab is closable and its closure is independent of `active` (Q2a). The panel it
  // opens is a *separate* object with its own lifetime (`toolsPanelOpen`): closing this tab must
  // not dismiss the panel, which is exactly what S1.2 pins.
  const [allToolsOpen, setAllToolsOpen] = useState(true);
  // Whether the tool panel is showing. Opening it is what selecting the `All tools` tab does; it
  // outlives that tab's closure, and its own close control is the only thing that hides it.
  const [toolsPanelOpen, setToolsPanelOpen] = useState(false);
  // Whether the Comments pane is showing (P3.6 S3.1, P3.18.1 D4). Closed by default: a document
  // with annotations opens it when it is opened (see the effect below), and a manual close
  // sticks for that document. The pane's own close control hides it, and the View menu brings
  // it back. Design §5.4: a panel that cannot be closed is the anti-pattern this shell removes.
  const [commentsOpen, setCommentsOpen] = useState(false);
  // P3.18.1 D5: whether the Library pane is showing. Visible by default and closable from its
  // own control; the View menu brings it back.
  const [libraryOpen, setLibraryOpen] = useState(true);
  // Whether the thumbnails navigation pane is showing (P3.10.5, design D5). A reading sidebar
  // beside the Library, closed until the View menu opens it.
  const [thumbnailsOpen, setThumbnailsOpen] = useState(false);
  // P3.11.6: the Settings dialog, opened from the Menu (the Default PDF row lives there).
  const [settingsOpen, setSettingsOpen] = useState(false);
  // P3.16.1: the PDF/A and standards check dialog, opened from the File group.
  const [pdfaOpen, setPdfaOpen] = useState(false);
  // P3.16.2: the comment-summary print outcome, shown after the menu action runs.
  const [printOutcome, setPrintOutcome] = useState<PrintCommentsOutcome | null>(null);
  // Whether the search column is showing (P3.7d D-3; default changed by P3.18.1 D3). Closed by
  // default so the page is not crowded; Ctrl+F (the keydown effect below) and the View menu's
  // `Find text` entry open it, as does the catalogue's `Find text` card. Kept beside `commentsOpen`
  // because it is the same kind of shell fact: which column beside the page is showing.
  const [searchOpen, setSearchOpen] = useState(false);
  // Bumped by every launcher so a freshly mounted SearchPane focuses its input (D3).
  const [searchFocusNonce, setSearchFocusNonce] = useState(0);
  // The starred document ids (S1.3). A property of the document, so it survives the tab closing
  // and reopening. Read back on mount below; `favouritesReady` gates the write so the empty
  // default cannot overwrite a stored set before it arrives (the ReadingMode pattern).
  const [favourites, setFavourites] = useState<Set<string>>(new Set());
  const [favouritesReady, setFavouritesReady] = useState(false);
  // Bumped after a successful sign so the badge re-reads the file it describes.
  const [signedTick, setSignedTick] = useState(0);
  const [error, setError] = useState<AppError | null>(null);
  const [busy, setBusy] = useState(false);
  const [jump, setJump] = useState<JumpRequest | null>(null);
  const [selectRequest, setSelectRequest] = useState<{ id: string; nonce: number } | null>(
    null,
  );
  // The file chosen from the picker, pending its first import attempt. A state variable rather
  // than a local so the open path can stay a stable callback.
  const [pendingPath, setPendingPath] = useState<string | null>(null);
  // Non-null while a protected document is waiting for its password.
  const [passwordAsk, setPasswordAsk] = useState<PasswordAsk | null>(null);
  // Which page the viewer is showing, reported up only so the EditorProvider can scope
  // its annotation list. The viewer remains the owner of its own page state.
  const [visiblePage, setVisiblePage] = useState(0);
  const { isFullscreen, chromeHidden, error: fullscreenError, toggleFullscreen, toggleChrome } =
    useReadingMode();

  // P2-D9: annotated view is the default. Owned here because the View menu and the
  // viewer both need it, and only one of them may be the source of truth.
  const [annotationsVisible, setAnnotationsVisible] = useState(true);

  // The menu drives page/zoom through the viewer's own handle rather than by lifting
  // viewer state into App (P1.9 D6).
  const viewerRef = useRef<ViewerHandle | null>(null);

  const refreshLibrary = useCallback(async () => {
    const list = await listLibrary();
    setEntries(list);
    return list;
  }, []);

  useEffect(() => {
    refreshLibrary().catch((e) => setError(toAppError(e)));
  }, [refreshLibrary]);

  // Read the starred set back once (S1.3). A missing row is the normal first run and yields the
  // empty set; a read failure must not break the mount, so it is left alone rather than reported.
  useEffect(() => {
    let cancelled = false;
    getAppState(FAVOURITES_KEY)
      .then((raw) => {
        if (!cancelled) setFavourites(parseFavourites(raw));
      })
      .catch(() => {})
      .finally(() => {
        if (!cancelled) setFavouritesReady(true);
      });
    return () => {
      cancelled = true;
    };
  }, []);

  // Persist after the read-back, so the empty default cannot overwrite a stored set (S1.3).
  useEffect(() => {
    if (!favouritesReady) return;
    void setAppState(FAVOURITES_KEY, serialiseFavourites(favourites)).catch(() => {
      // A favourite is a preference; failing to save it must not interrupt the user.
    });
  }, [favourites, favouritesReady]);

  const toggleFavourite = useCallback((entry: LibraryEntry) => {
    setFavourites((current) => toggleFavouriteIn(current, entry.id));
  }, []);

  const handleOpen = useCallback(async () => {
    setError(null);
    try {
      const picked = await openFileDialog({ multiple: false, filters: OPEN_FILTERS });
      if (typeof picked !== "string") return;
      setPendingPath(picked);
    } catch (e) {
      setError(toAppError(e));
    }
  }, []);

  /**
   * Opens (or focuses) a document's tab.
   *
   * Selecting a document the user already has open must not add a second tab for it: the strip is
   * a set of surfaces, not a click history. A re-open therefore only focuses the existing tab and
   * makes its document active, keeping its position in the strip.
   */
  const openDocumentTab = useCallback((entry: LibraryEntry) => {
    setOpenDocuments((current) =>
      current.some((e) => e.id === entry.id) ? current : [...current, entry],
    );
    setActive({ kind: "document", id: entry.id });
  }, []);

  /**
   * Closes one document's tab (P3.6 S1.1). **The document stays in the library**: a tab is a view,
   * not a copy, and closing it is not removal (D14). If the closed document was the one on screen,
   * focus falls back to the previous document's tab, or to Home when none is left -- never to a
   * hidden `selected` the strip no longer names.
   */
  const closeDocumentTab = useCallback(
    (entry: LibraryEntry) => {
      const index = openDocuments.findIndex((e) => e.id === entry.id);
      const remaining = openDocuments.filter((e) => e.id !== entry.id);
      if (selected?.id === entry.id) {
        const fallback = remaining[index - 1] ?? remaining[index] ?? null;
        setSelected(fallback);
        setJump(null);
        setActive(fallback ? { kind: "document", id: fallback.id } : { kind: "home" });
      }
      setOpenDocuments(remaining);
    },
    [openDocuments, selected],
  );

  const closeAllToolsTab = useCallback(() => {
    setAllToolsOpen(false);
    // Q2a: closing the navigation surface does **not** close the panel it opened. Deliberately
    // no `setToolsPanelOpen(false)` here -- coupling them is the defect S1.2 guards against.
  }, []);

  /**
   * Selecting the `All tools` tab opens its panel. The tab is a navigation surface, not a page.
   *
   * P3.7d D-1: opening the panel also restores the tab that is its navigation surface. Before
   * this, `allToolsOpen` was only ever `false` after a close and nothing set it back, so the tab
   * was a one-way door: the panel could still be opened from Home or the Menu, but its tab could
   * never return and the catalogue had no route back. Q2a's independence is about *closing* (a
   * closed panel does not take the tab, S1.2); *opening* must guarantee the surface that shows
   * it exists. A restored tab with the panel open is selected (`selected = toolsPanelOpen`).
   */
  const openToolsPanel = useCallback(() => {
    setAllToolsOpen(true);
    setToolsPanelOpen(true);
  }, []);

  /**
   * Which tool owns the left panel's settings (P3.7.1). `null` means no tool is summoned and the
   * panel shows only the mode name. Kept here rather than in `EditorProvider` because a catalogue
   * card reveals the document by setting `active`, which unmounts the provider for a beat: a choice
   * held inside it would be lost the instant the card made it. It is a *shell* fact — which panel is
   * open — not editing state.
   */
  const [panelTool, setPanelTool] = useState<PanelToolId | null>(null);

  /**
   * Opens the Search column and focuses its input (P3.18.1 D3). Every launcher goes through
   * here: Ctrl+F, View -> Find text, and the catalogue's `Find text` card. A surface the user
   * explicitly asks for while the side panels are hidden must become visible rather than mount
   * into the chrome focus mode paints away (the same rule the thumbnails toggle applies).
   */
  const openSearch = useCallback(() => {
    setSearchOpen(true);
    setSearchFocusNonce((nonce) => nonce + 1);
    if (chromeHidden) toggleChrome();
  }, [chromeHidden, toggleChrome]);

  // Ctrl+F opens the Search column and focuses it, even when side panels are hidden.
  useEffect(() => {
    const onKey = (event: KeyboardEvent) => {
      if (!(event.ctrlKey || event.metaKey) || event.altKey) return;
      if (event.key.toLowerCase() !== "f") return;
      event.preventDefault();
      openSearch();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [openSearch]);

  /**
   * Choosing a catalogue card (P3.6 S4.1) is a *place to go*, not a settings form: it reveals the
   * document the tool acts on, opens that tool's panel (P3.7.1), and closes the browser behind it.
   * Every document-scoped tool lives in the document view, so landing there is what makes the card
   * a destination rather than a label.
   */
  const chooseCatalogueTool = useCallback(
    (entry: CatalogueEntry) => {
      setToolsPanelOpen(false);
      if (selected) setActive({ kind: "document", id: selected.id });
      // Only the tools that own a panel today are summoned; a card for a tool whose panel lands in
      // a later P3.7 row still reveals its document, which is where its surface already lives.
      // P3.7.3: `pages` owns rotate/delete/extract/split/flatten/watermark **and** compress, so
      // both the Export card and the Compress card summon it; the compress trigger lives inside.
      if (entry.id === "organize") setPanelTool("organize");
      else if (entry.id === "export" || entry.id === "compress") setPanelTool("pages");
      // P3.7.4: redact and Fill & Sign own their settings beside the page they draw on.
      else if (entry.id === "redact") setPanelTool("redact");
      else if (entry.id === "fillsign") setPanelTool("fillsign");
      else if (entry.id === "prepare-form") setPanelTool("prepare-form");
      // P3.12.5: FDF form-data import/export lives in its own panel beside the page.
      else if (entry.id === "fdf") setPanelTool("fdf");
      // P3.7.6: the text picker was the last settings block mounted above the page; it is now the
      // `textedit` panel, opened from this card like every other tool.
      else if (entry.id === "textedit") setPanelTool("textedit");
      // P3.7.7: the OCR surface was the last tool mounted for every open document regardless of
      // the tool chosen; it is now the `ocr` panel, opened from this card.
      else if (entry.id === "ocr") setPanelTool("ocr");
      // P3.7d D-4: the last two always-on actions join the host. Their cards already declared
      // `surface: "dialog"`; the trigger they name now lives inside the tool's own panel instead
      // of the document row, so it appears when the tool is chosen and not before.
      else if (entry.id === "protect") setPanelTool("protect");
      else if (entry.id === "certificate") setPanelTool("certificate");
      // P3.15.1: the accessibility suite's tags tree owns a panel beside the page.
      else if (entry.id === "accessibility") setPanelTool("accessibility");
      // P3.16.3: Compare files owns a left-column panel beside the page.
      else if (entry.id === "compare") setPanelTool("compare");
      // P3.7d D-3: `Find text` owns no panel -- it launches the search column beside the page.
      // Opening the column here is what makes the card a launcher rather than a label; the
      // column's declaration in the catalogue is `column` for the same reason. The card needs no
      // open document, so this runs on Home too: the column appears beside whatever is on screen.
      //
      // P3.7d D-4: the column lives in the chrome focus mode hides, so opening it while the side
      // panels are hidden would mount it and paint nothing -- D-2's defect one surface over. A
      // surface the user explicitly asks for must become visible, so asking for `Find text` is
      // also a request to see it (the same thing Menu -> "Show side panels" does). Guarded on
      // `chromeHidden` so a normal reading session is left exactly as it is.
      else if (entry.id === "search") {
        openSearch();
      }
    },
    [selected, openSearch],
  );

  /**
   * Imports a path, prompting for a password when the document needs one.
   *
   * The retry lives here rather than in a loop over `openDocument` because the prompt is a distinct
   * user gesture: each refusal must wait for a new answer, and a loop would either re-prompt
   * instantly or exhaust itself. `PASSWORD_REQUIRED` and `WRONG_PASSWORD` both lead back to the
   * prompt; only the second says the previous answer was wrong.
   */
  const openPath = useCallback(
    async (path: string, password?: string) => {
      setError(null);
      setBusy(true);
      try {
        const meta = await openDocument(path, password);
        const list = await refreshLibrary();
        // Opening a document starts from its first page, not wherever the previous
        // document was left, so any pending jump is dropped.
        setJump(null);
        const opened = list.find((e) => e.id === meta.id) ?? null;
        setSelected(opened);
        if (opened) openDocumentTab(opened);
        setPasswordAsk(null);
      } catch (e) {
        const failure = toAppError(e);
        if (failure.code === "PASSWORD_REQUIRED" || failure.code === "WRONG_PASSWORD") {
          // A refused password is already reported in the prompt, so no banner sits behind it
          // saying the same thing in a less useful way.
          setError(null);
          setPasswordAsk({ path, refused: failure.code === "WRONG_PASSWORD" });
        } else {
          setPasswordAsk(null);
          setError(failure);
        }
      } finally {
        setBusy(false);
      }
    },
    [refreshLibrary, openDocumentTab],
  );

  useEffect(() => {
    if (!pendingPath) return;
    const path = pendingPath;
    setPendingPath(null);
    void openPath(path);
  }, [pendingPath, openPath]);

  const handleSelect = useCallback(
    (entry: LibraryEntry) => {
      setJump(null);
      setSelected(entry);
      openDocumentTab(entry);
    },
    [openDocumentTab],
  );

  /**
   * Removes a document from the library (D14). **The file is never touched.**
   *
   * Ordered deliberately:
   *
   * 1. Clear the selection *first, and only if it is the document being removed*. The viewer
   *    and every pane below it read `selected`, so this is what returns the app to the empty
   *    state. Doing it before the await means the heavy panes are already unmounted when the
   *    backend work lands, rather than re-rendering against a row that is about to vanish.
   *    Removing a *different* document must not disturb what the user is reading, so the id is
   *    compared rather than clearing unconditionally.
   * 2. `setJump(null)` in the same step, because a pending page jump targets a page of a
   *    document the viewer no longer has; leaving it would fire against the empty state.
   * 3. Only then call the backend, and refresh the list from its answer.
   *
   * If the backend fails, the selection is *not* restored: the row is still there and the
   * refresh puts it back in the list, so the user can retry. Re-selecting it for them would
   * reopen a document they asked to close.
   */
  const handleForget = useCallback(
    async (entry: LibraryEntry) => {
      setJump(null);
      setSelected((current) => (current?.id === entry.id ? null : current));
      // A removed document has no surface left to show, so its tab must go too. Leaving it would
      // offer a tab that cannot render a document the library no longer holds.
      setOpenDocuments((current) => current.filter((e) => e.id !== entry.id));
      if (selected?.id === entry.id) setActive({ kind: "home" });
      try {
        await forgetDocument(entry.id);
      } finally {
        // Always re-read the library: on success the row is gone, and on failure the list must
        // not be left claiming a removal that did not happen.
        await refreshLibrary();
      }
    },
    [refreshLibrary, selected],
  );

  // A search hit selects a document and asks the viewer for a page. The nonce must change
  // even when the page does not, so clicking the same hit twice re-navigates.
  const handleOpenHit = useCallback(
    (entry: LibraryEntry, page: number, annotationId: string | null) => {
      setSelected(entry);
      openDocumentTab(entry);
      // A hit inside a note on another page has to move the viewer too, so annotation
      // hits navigate exactly like text hits (D5c).
      setJump((previous) => ({ page, nonce: (previous?.nonce ?? 0) + 1 }));
      // D-A12: a hit that names an annotation must also select it, so the hit resolves to
      // the mark and not merely to its page. Held here rather than in the pane because the
      // pane sits outside the provider; the nonce lets the same hit be reopened.
      setSelectRequest((previous) => nextSelectRequest(annotationId, previous));
    },
    [openDocumentTab],
  );

  const handleNavigate = useCallback((where: NavigationTarget) => {
    const viewer = viewerRef.current;
    if (!viewer) return;
    if (where === "first") viewer.goToFirst();
    else if (where === "last") viewer.goToLast();
    else if (where === "previous") viewer.step(-1);
    else viewer.step(1);
  }, []);

  // A bookmark click reuses the search-hit path, so the viewer's clamping and nonce
  // handling stay in one place.
  const handleOpenBookmark = useCallback(
    (page: number) => {
      if (!selected) return;
      setJump((previous) => ({ page, nonce: (previous?.nonce ?? 0) + 1 }));
    },
    [selected],
  );

  // P3.14.1: a list pick naming a run on another page moves the viewer there first. The
  // nonce lets a second pick on the same page re-trigger the jump.
  const handleNavigateToPage = useCallback((target: number) => {
    setJump((previous) => ({ page: target, nonce: (previous?.nonce ?? 0) + 1 }));
  }, []);

  const getCurrentPage = useCallback(() => viewerRef.current?.getCurrentPage() ?? 0, []);

  // P3.18.1 D4: a manual close sticks for that document for the session. A ref rather than
  // state: only the open-document effect reads it, and adding a document must not re-run it.
  const commentsDismissed = useRef<Set<string>>(new Set());
  const selectedId = selected?.id ?? null;
  useEffect(() => {
    if (!selectedId) return;
    let cancelled = false;
    listAnnotations(selectedId)
      .then((rows) => {
        if (cancelled) return;
        setCommentsOpen(rows.length > 0 && !commentsDismissed.current.has(selectedId));
      })
      .catch(() => {
        // A read failure leaves Comments closed; it is not worth an alert beside the page.
      });
    return () => {
      cancelled = true;
    };
  }, [selectedId]);

  const closeComments = useCallback(() => {
    if (selectedId) commentsDismissed.current.add(selectedId);
    setCommentsOpen(false);
  }, [selectedId]);

  const toggleComments = useCallback(() => {
    if (commentsOpen) {
      if (selectedId) commentsDismissed.current.add(selectedId);
      setCommentsOpen(false);
    } else {
      setCommentsOpen(true);
    }
  }, [commentsOpen, selectedId]);

  // P3.10.1: layout stays local to the viewer (D15); the menu reads and sets it through the handle.
  const getLayout = useCallback((): ViewerLayout => viewerRef.current?.getLayout() ?? "single", []);
  const setLayout = useCallback((layout: ViewerLayout) => {
    viewerRef.current?.setLayout(layout);
  }, []);

  // P3.10.3: fit stays local to the viewer too; the menu reaches it through the handle.
  const getFit = useCallback((): ViewerFit | null => viewerRef.current?.getFit() ?? null, []);
  const setFit = useCallback((fit: ViewerFit) => {
    viewerRef.current?.setFit(fit);
  }, []);

  // P3.11.1: autoscroll is local to the viewer and not persisted (design D2).
  const getAutoscroll = useCallback(
    () => viewerRef.current?.getAutoscroll() ?? false,
    [],
  );
  const toggleAutoscroll = useCallback(() => {
    viewerRef.current?.toggleAutoscroll();
  }, []);

  // P3.11.3: reflow is local to the viewer too (design D4).
  const getReflow = useCallback(() => viewerRef.current?.getReflow() ?? false, []);
  const toggleReflow = useCallback(() => {
    viewerRef.current?.toggleReflow();
  }, []);

  // P3.11.4: read aloud is local to the viewer like autoscroll and reflow (design D5).
  const getReadAloud = useCallback(() => viewerRef.current?.getReadAloud() ?? false, []);
  const toggleReadAloud = useCallback(() => {
    viewerRef.current?.toggleReadAloud();
  }, []);

  // A comment's page number is already in view-space terms (0-based), so it reuses the
  // bookmark path, which clamps and bumps the nonce in one place.
  const handleOpenHitPage = useCallback(
    (page: number) => {
      if (!selected) return;
      setJump((previous) => ({ page, nonce: (previous?.nonce ?? 0) + 1 }));
    },
    [selected],
  );

  // P3.10.5: the thumbnails pane's View-menu toggle. Like the `Find text` card (P3.7d D-4), a
  // surface the user asks for while the side panels are hidden must become visible rather than
  // mount into the chrome focus mode paints away.
  const toggleThumbnails = useCallback(() => {
    if (!thumbnailsOpen && chromeHidden) toggleChrome();
    setThumbnailsOpen((open) => !open);
  }, [thumbnailsOpen, chromeHidden, toggleChrome]);

  const runPrintComments = useCallback(async () => {
    if (!selected) return;
    setError(null);
    try {
      setPrintOutcome(await printCommentsCommand(selected.id));
    } catch (cause: unknown) {
      setError(toAppError(cause));
    }
  }, [selected]);

  return (
    <div className="app">
      {settingsOpen ? <SettingsDialog onClose={() => setSettingsOpen(false)} /> : null}
      {pdfaOpen && selected ? (
        <PdfaDialog documentId={selected.id} onClose={() => setPdfaOpen(false)} />
      ) : null}
      {printOutcome ? (
        <PrintCommentsDialog
          outcome={printOutcome}
          onClose={() => setPrintOutcome(null)}
        />
      ) : null}
      <Toolbar
        busy={busy}
        onOpen={handleOpen}
        entry={selected}
        isFullscreen={isFullscreen}
        chromeHidden={chromeHidden}
        onToggleFullscreen={toggleFullscreen}
        onToggleChrome={toggleChrome}
        annotationsVisible={annotationsVisible}
        onToggleAnnotations={() => setAnnotationsVisible((visible) => !visible)}
        onNavigate={handleNavigate}
        onOpenBookmark={handleOpenBookmark}
        getCurrentPage={getCurrentPage}
        commentsOpen={commentsOpen}
        onToggleComments={toggleComments}
        libraryOpen={libraryOpen}
        onToggleLibrary={() => setLibraryOpen((open) => !open)}
        onFindText={openSearch}
        thumbnailsOpen={thumbnailsOpen}
        onToggleThumbnails={toggleThumbnails}
        onOpenTools={openToolsPanel}
        getLayout={getLayout}
        onSetLayout={setLayout}
        getFit={getFit}
        onSetFit={setFit}
        getAutoscroll={getAutoscroll}
        onToggleAutoscroll={toggleAutoscroll}
        getReflow={getReflow}
        onToggleReflow={toggleReflow}
        getReadAloud={getReadAloud}
        onToggleReadAloud={toggleReadAloud}
        onOpenSettings={() => setSettingsOpen(true)}
        onOpenPdfa={() => setPdfaOpen(true)}
        onPrintComments={() => void runPrintComments()}
      />
      <ErrorBanner error={error ?? fullscreenError} />
      {passwordAsk ? (
        <PasswordPrompt
          // Keyed by path so switching files starts from an empty field, while a refusal on the
          // same file keeps what was typed for a quick correction.
          key={passwordAsk.path}
          ask={passwordAsk}
          busy={busy}
          onSubmit={(password) => void openPath(passwordAsk.path, password)}
          onCancel={() => setPasswordAsk(null)}
        />
      ) : null}
      <TabStrip
        active={active}
        allToolsOpen={allToolsOpen}
        toolsPanelOpen={toolsPanelOpen}
        documents={openDocuments}
        favourites={favourites}
        onToggleFavourite={toggleFavourite}
        onSelectHome={() => setActive({ kind: "home" })}
        onSelectAllTools={openToolsPanel}
        onSelectDocument={(entry) => {
          setJump(null);
          setSelected(entry);
          setActive({ kind: "document", id: entry.id });
        }}
        onCloseAllTools={closeAllToolsTab}
        onCloseDocument={closeDocumentTab}
      />
      <main className={`workspace${chromeHidden ? " chrome-hidden" : ""}`}>
        {libraryOpen ? (
          <aside className="sidebar" aria-label="Library">
            {/* P3.18.1 D5: the Library is closable like every other pane; the View menu brings
                it back. Its label names the pane, not a row, so there is one control. */}
            <div className="sidebar-head">
              <button
                type="button"
                className="sidebar-close"
                aria-label="Close Library"
                title="Close Library"
                onClick={() => setLibraryOpen(false)}
              >
                <IconX size={14} />
              </button>
            </div>
            <LibraryPane
              entries={entries}
              selectedId={selected?.id ?? null}
              onSelect={handleSelect}
              onForget={handleForget}
            />
          </aside>
        ) : null}
        {/* P3.10.5: the thumbnails navigation pane, beside the Library (design D5, §5). A
            sibling of the Library in the workspace row, so it sits beside it rather than
            replacing the page; toggled from the View menu. */}
        {thumbnailsOpen && selected ? (
          <ThumbnailsPane
            entry={selected}
            currentPage={visiblePage}
            onSelectPage={handleOpenHitPage}
            onClose={() => setThumbnailsOpen(false)}
          />
        ) : null}
        {/* The search column (P1.7; closable and launched by the `Find text` card since P3.7d
            D-3). It is a reading surface beside the page, so it stays visible by default; its own
            close control hides it, and the catalogue card opens it again. Rendered conditionally
            so "the card opens it" is a real assertion rather than an always-mounted column the
            click cannot be proved to affect. */}
        {searchOpen ? (
          <aside className="search-sidebar" aria-label="Search">
            <button
              type="button"
              className="search-sidebar-close"
              aria-label="Close Search"
              onClick={() => setSearchOpen(false)}
            >
              <IconX size={14} />
            </button>
            <SearchPane
              entries={entries}
              onOpenHit={handleOpenHit}
              docId={selected?.id ?? null}
              focusNonce={searchFocusNonce}
            />
          </aside>
        ) : null}
        {/* The tool panel the `All tools` tab opens (P3.6 S1.2). It is a sibling of the content,
            not a child of the tab, so its lifetime is its own: closing the tab leaves it mounted,
            and closing it leaves the tab alone (Q2a). Rendered only when a tool panel is wanted;
            whether it survives is `toolsPanelOpen`, which tab closure never writes. */}
        {toolsPanelOpen ? (
          <AllToolsPanel
            onClose={() => setToolsPanelOpen(false)}
            hasDocument={selected !== null}
            onChoose={(chosen) => chooseCatalogueTool(chosen)}
          />
        ) : null}
        <section className="content">
          {active.kind === "document" ? (
            <>
              <IndexingIndicator docId={selected?.id ?? null} />
              {/* The provider sits above both the palette and the viewer: the palette sets
                  the tool, the viewer's overlay draws with it, and the provider needs the
                  page the viewer is on. */}
              <EditorProvider
                documentId={selected?.id ?? null}
                page={visiblePage}
                selectRequest={selectRequest}
                onNavigateToPage={handleNavigateToPage}
              >
                <EditorPane
                  entry={selected}
                  currentPage={visiblePage}
                  panelTool={panelTool}
                  libraryEntries={entries}
                  onNavigateToPage={handleNavigateToPage}
                  signedTick={signedTick}
                  // Re-read the badge after signing: the file is now signed, so leaving the old
                  // verdict on screen would show `unsigned` for a document the user just signed.
                  onSigned={() => setSignedTick((tick) => tick + 1)}
                />
                {/* The document area (P3.6 S3.1, design §2): the page column and the browsing
                    pane are **members of one row**, so an open pane narrows the page rather than
                    landing below it in the scrolling .content column. The pane *resizes* the page;
                    it does not overlay it (that is S3.2) and does not replace it. The flex
                    declarations that make the row narrow the page are guarded in
                    `tests/app_css_chrome.rs`; the sibling relationship here is guarded in
                    `src/App.document-view.test.tsx`. */}
                <div className="document-view">
                  <div className="page-column">
                    {/* The mode surface (P3.6 S2.1) sits beside the page it acts on, not in the
                        scrolling properties column: a mode is chosen by the rail and the panel
                        configures it (design §1). The rail is inside the provider because it reads
                        and writes the active tool the overlay draws with. */}
                    <div className="viewer-with-rail">
                      <ToolRail
                        onChoose={() => setPanelTool(null)}
                        organizeActive={panelTool === "organize"}
                        onOrganize={() =>
                          setPanelTool((current) =>
                            current === "organize" ? null : "organize",
                          )
                        }
                        onRedact={() => setPanelTool("redact")}
                      />
                      <ViewerPane
                        ref={viewerRef}
                        entry={selected}
                        jump={jump}
                        annotationsVisible={annotationsVisible}
                        onPageChange={setVisiblePage}
                      />
                    </div>
                  </div>
                  {/* Inside the provider because the pane reads and edits annotations through it:
                      the same `refresh()` that feeds the overlay feeds this list, so the two
                      cannot disagree about which rows exist (D-A11). */}
                  {commentsOpen ? (
                    <CommentPane
                      onJumpToPage={(page) => handleOpenHitPage(page)}
                      onClose={closeComments}
                      documentId={selected?.id ?? null}
                    />
                  ) : null}
                </div>
                {/* P3.7.4: redact and Fill & Sign no longer mount unconditionally here. Their
                    settings are the `redact` and `fillsign` tools' panels, opened beside the page by
                    their catalogue cards and (for redact) the rail icon. Mounted in the document
                    column they displaced the page for a user who had chosen neither tool -- the
                    always-on column P3.7 deletes. The Fill & Sign placement surface stays in the
                    provider (it is mode state), reached through the panel's toggle. */}
                {/* P3.7.7: the OCR surface (`OcrPanel`) no longer mounts for every open document.
                    It was the last tool rendering itself outside the panel host — a catalogue card
                    that promised a `panel` but reached a surface already on screen. It is now the
                    `ocr` arm of the host, opened by its card. Automatic recognition at import
                    (P3.5 Q5) is untouched; this row moves a surface, it does not remove the pass. */}
                {/* D-SG7 requires the badge to be *rendered*, not merely computed. Mounted here rather
                    than inside a pane so it is never conditional on which pane is open: a signature
                    the user cannot see is a check they cannot benefit from. */}
                {selected && (
                  <SignatureBadgeChip documentId={selected.id} signedTick={signedTick} />
                )}
                {/* P3.7d D-4: Protect and Sign are no longer mounted here. They were the last two
                    actions rendered unconditionally in the document row, so they appeared for every
                    open document whether or not the user had chosen anything -- the always-on
                    surface P3.7 exists to delete. They are now the `protect` and `certificate` arms
                    of the panel host in `EditorPane`, summoned by their catalogue cards (`Protect a
                    PDF`, `Use a certificate`), which already declared `surface: "dialog"`. The
                    badge above stays: it is a *report*, not an action, and D-SG7 requires it to be
                    rendered, not merely computed. */}
              </EditorProvider>
            </>
          ) : (
            <HomeSurface
              entries={entries}
              onOpen={handleOpen}
              onOpenDocument={handleSelect}
              onOpenTools={openToolsPanel}
            />
          )}
        </section>
      </main>
    </div>
  );
}

/**
 * What a search hit asks the editor to select (P3.1 D-A12).
 *
 * Pulled out of the click handler so the branch is testable without rendering `App`, which
 * needs a viewer and a PDF backend. A document hit must clear any pending selection rather
 * than leave the previous one standing: otherwise clicking the book's text after a note
 * would still highlight the note, and the two would disagree about what the hit meant.
 */
export function nextSelectRequest(
  annotationId: string | null,
  previous: { id: string; nonce: number } | null,
): { id: string; nonce: number } | null {
  if (annotationId === null) return null;
  return { id: annotationId, nonce: (previous?.nonce ?? 0) + 1 };
}

export default function App() {
  return (
    <ThemeProvider>
      <ReadingModeProvider>
        <Workspace />
      </ReadingModeProvider>
    </ThemeProvider>
  );
}
