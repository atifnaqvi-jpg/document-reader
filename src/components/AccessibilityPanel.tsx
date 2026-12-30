import { useCallback, useEffect, useMemo, useState } from "react";
import {
  autotagDocument,
  getAccessibilityTree,
  getPageTextRuns,
  moveReadingOrderNode,
  toAppError,
} from "../api/invoke";
import type {
  AccessibilityTree,
  AccessibilityTreeNode,
  AutotagOutcome,
  PageTextRun,
  ReadingOrderDirection,
  ReadingOrderMarker,
} from "../api/types";
import { useEditor } from "../state/EditorProvider";

/**
 * The Accessibility panel (P3.15.1, design D3/D4).
 *
 * Reads the document's `/StructTreeRoot` as a tree (role + preview), shows the selected
 * node's role, /Alt and reading position in a details strip, and highlights the node's
 * content on the current page through the page's text runs (the same run boxes the text
 * picker draws). A document with no structure tree says so rather than inventing one.
 */

function findNode(
  node: AccessibilityTreeNode | null,
  id: number,
): AccessibilityTreeNode | null {
  if (!node) return null;
  if (node.id === id) return node;
  for (const child of node.children) {
    const found = findNode(child, id);
    if (found) return found;
  }
  return null;
}

/** The node in a re-read tree that is the same element the move selected (ids are reassigned). */
function findSameNode(
  node: AccessibilityTreeNode | null,
  wanted: AccessibilityTreeNode,
): AccessibilityTreeNode | null {
  if (!node) return null;
  const sameContent =
    node.content.length === wanted.content.length &&
    node.content.every(
      (item, index) =>
        item.page === wanted.content[index].page &&
        item.mcid === wanted.content[index].mcid,
    );
  if (node.role === wanted.role && node.preview === wanted.preview && sameContent) {
    return node;
  }
  for (const child of node.children) {
    const found = findSameNode(child, wanted);
    if (found) return found;
  }
  return null;
}

function TreeNodeView({
  node,
  depth,
  collapsed,
  selectedId,
  onToggle,
  onSelect,
}: {
  node: AccessibilityTreeNode;
  depth: number;
  collapsed: Set<number>;
  selectedId: number | null;
  onToggle: (id: number) => void;
  onSelect: (id: number) => void;
}) {
  const hasChildren = node.children.length > 0;
  const isCollapsed = collapsed.has(node.id);
  const selected = selectedId === node.id;
  return (
    <li
      role="treeitem"
      aria-selected={selected}
      aria-expanded={hasChildren ? !isCollapsed : undefined}
    >
      <div className="a11y-row" style={{ paddingLeft: depth * 12 }}>
        {hasChildren ? (
          <button
            type="button"
            className="a11y-toggle"
            aria-label={isCollapsed ? `Expand ${node.role}` : `Collapse ${node.role}`}
            onClick={() => onToggle(node.id)}
          >
            {isCollapsed ? "▸" : "▾"}
          </button>
        ) : (
          <span className="a11y-leaf" aria-hidden="true">
            •
          </span>
        )}
        <button
          type="button"
          className={`a11y-node${selected ? " selected" : ""}`}
          aria-label={`${node.role}: ${node.preview}`}
          aria-pressed={selected}
          onClick={() => onSelect(node.id)}
        >
          <span className="a11y-role">{node.role}</span>
          <span className="a11y-preview">{node.preview}</span>
        </button>
      </div>
      {hasChildren && !isCollapsed ? (
        <ul role="group">
          {node.children.map((child) => (
            <TreeNodeView
              key={child.id}
              node={child}
              depth={depth + 1}
              collapsed={collapsed}
              selectedId={selectedId}
              onToggle={onToggle}
              onSelect={onSelect}
            />
          ))}
        </ul>
      ) : null}
    </li>
  );
}

export function AccessibilityPanel({
  documentId,
  page,
}: {
  documentId: string | null;
  page: number;
}) {
  const { setAccessibilityHighlight, setAccessibilityReadingOrder } = useEditor();
  const [tree, setTree] = useState<AccessibilityTree | null>(null);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [selectedId, setSelectedId] = useState<number | null>(null);
  const [collapsed, setCollapsed] = useState<Set<number>>(new Set());
  const [pageRuns, setPageRuns] = useState<PageTextRun[]>([]);
  const [moving, setMoving] = useState(false);
  const [moveMessage, setMoveMessage] = useState<string | null>(null);
  const [moveError, setMoveError] = useState<string | null>(null);
  const [autotagRunning, setAutotagRunning] = useState(false);
  const [autotagOutcome, setAutotagOutcome] = useState<AutotagOutcome | null>(null);
  const [autotagError, setAutotagError] = useState<string | null>(null);

  useEffect(() => {
    if (!documentId) {
      setTree(null);
      return;
    }
    let cancelled = false;
    setLoading(true);
    setError(null);
    setTree(null);
    setSelectedId(null);
    setCollapsed(new Set());
    getAccessibilityTree(documentId)
      .then((next) => {
        if (!cancelled) setTree(next);
      })
      .catch((e: unknown) => {
        if (!cancelled) setError(toAppError(e).message);
      })
      .finally(() => {
        if (!cancelled) setLoading(false);
      });
    return () => {
      cancelled = true;
    };
  }, [documentId]);

  useEffect(
    () => () => {
      setAccessibilityHighlight(null);
      setAccessibilityReadingOrder(null);
    },
    [setAccessibilityHighlight, setAccessibilityReadingOrder],
  );

  const selected = useMemo(
    () => (selectedId === null ? null : findNode(tree?.root ?? null, selectedId)),
    [tree, selectedId],
  );

  // The page's runs carry the boxes the highlight and the reading-order markers sit on.
  useEffect(() => {
    if (!documentId) {
      setPageRuns([]);
      return;
    }
    let cancelled = false;
    getPageTextRuns(documentId, page)
      .then((runs) => {
        if (!cancelled) setPageRuns(runs);
      })
      .catch(() => {
        if (!cancelled) setPageRuns([]);
      });
    return () => {
      cancelled = true;
    };
  }, [documentId, page, tree]);

  useEffect(() => {
    if (!selected) {
      setAccessibilityHighlight(null);
      return;
    }
    const mcids = new Set(
      selected.content.filter((item) => item.page === page).map((item) => item.mcid),
    );
    const matched = pageRuns.filter((run) =>
      (run.mcids ?? []).some((mcid) => mcids.has(mcid)),
    );
    setAccessibilityHighlight(matched.length > 0 ? { page, runs: matched } : null);
  }, [selected, page, pageRuns, setAccessibilityHighlight]);

  // P3.15.2: number the leaf text-bearing nodes on this page at the run that carries each.
  useEffect(() => {
    const root = tree?.root ?? null;
    if (!tree?.hasTree || !root) {
      setAccessibilityReadingOrder(null);
      return;
    }
    const items: ReadingOrderMarker[] = [];
    const visit = (node: AccessibilityTreeNode) => {
      if (node.readingPosition !== undefined) {
        const mcids = new Set(
          node.content.filter((item) => item.page === page).map((item) => item.mcid),
        );
        const run = pageRuns.find(
          (candidate) =>
            candidate.rect !== null &&
            (candidate.mcids ?? []).some((mcid) => mcids.has(mcid)),
        );
        if (run?.rect) items.push({ position: node.readingPosition, rect: run.rect });
      }
      for (const child of node.children) visit(child);
    };
    visit(root);
    items.sort((a, b) => a.position - b.position);
    setAccessibilityReadingOrder(items.length > 0 ? { page, items } : null);
  }, [tree, page, pageRuns, setAccessibilityReadingOrder]);

  const moveSelected = useCallback(
    async (direction: ReadingOrderDirection) => {
      if (!documentId || !selected) return;
      setMoving(true);
      setMoveError(null);
      setMoveMessage(null);
      try {
        const outcome = await moveReadingOrderNode(documentId, selected.id, direction);
        setTree(outcome.tree);
        const moved = findSameNode(outcome.tree.root, selected);
        setSelectedId(moved ? moved.id : null);
        setMoveMessage(`Written to ${outcome.path}`);
      } catch (caught) {
        setMoveError(toAppError(caught).message);
      } finally {
        setMoving(false);
      }
    },
    [documentId, selected],
  );

  const runAutotag = useCallback(async () => {
    if (!documentId) return;
    setAutotagRunning(true);
    setAutotagError(null);
    try {
      const outcome = await autotagDocument(documentId);
      setAutotagOutcome(outcome);
      setTree(outcome.tree);
      setSelectedId(null);
      setCollapsed(new Set());
    } catch (caught) {
      setAutotagError(toAppError(caught).message);
    } finally {
      setAutotagRunning(false);
    }
  }, [documentId]);

  // Alt+Up / Alt+Down moves the selected node, the keyboard form of the panel's buttons.
  useEffect(() => {
    if (!selected) return;
    const onKey = (event: KeyboardEvent) => {
      if (!event.altKey) return;
      if (event.key === "ArrowUp") {
        event.preventDefault();
        void moveSelected("up");
      } else if (event.key === "ArrowDown") {
        event.preventDefault();
        void moveSelected("down");
      }
    };
    document.addEventListener("keydown", onKey);
    return () => document.removeEventListener("keydown", onKey);
  }, [selected, moveSelected]);

  const toggle = (id: number) =>
    setCollapsed((current) => {
      const next = new Set(current);
      if (next.has(id)) next.delete(id);
      else next.add(id);
      return next;
    });

  return (
    <section
      className="accessibility-panel"
      role="region"
      aria-label="Accessibility check and tags"
    >
      <p className="accessibility-hint muted">
        The document&apos;s tag tree, read from its structure tree. Select a node to see its
        details and highlight its content on the page.
      </p>
      <div className="a11y-autotag">
        <button
          type="button"
          disabled={!documentId || autotagRunning}
          onClick={() => void runAutotag()}
        >
          Autotag
        </button>
        {autotagError ? (
          <p className="accessibility-error" role="alert">
            Could not autotag: {autotagError}
          </p>
        ) : null}
        {autotagOutcome ? (
          <div className="a11y-autotag-summary" data-testid="a11y-autotag-summary">
            <p>
              Tagged {autotagOutcome.summary.headings} heading(s),{" "}
              {autotagOutcome.summary.paragraphs} paragraph(s),{" "}
              {autotagOutcome.summary.listItems} list item(s),{" "}
              {autotagOutcome.summary.figures} figure(s).
            </p>
            <p>Written to {autotagOutcome.path}</p>
            {autotagOutcome.summary.leftUntagged.length > 0 ? (
              <ul data-testid="a11y-autotag-left">
                {autotagOutcome.summary.leftUntagged.map((item, index) => (
                  <li key={index}>{item}</li>
                ))}
              </ul>
            ) : (
              <p>Nothing was left untagged.</p>
            )}
            <p className="muted">
              Autotag proposes structure; it does not certify this document as accessible.
            </p>
          </div>
        ) : null}
      </div>
      {error ? (
        <p className="accessibility-error muted" role="alert">
          Could not read the tag tree: {error}
        </p>
      ) : null}
      {loading ? <p className="muted">Reading the tag tree…</p> : null}
      {!loading && tree && !tree.hasTree ? (
        <p className="accessibility-no-tree muted" data-testid="a11y-no-tree">
          This document has no tag tree. It carries no /StructTreeRoot.
        </p>
      ) : null}
      {tree && tree.hasTree && tree.root ? (
        <>
          <ul className="a11y-tree" role="tree" aria-label="Tags tree">
            <TreeNodeView
              node={tree.root}
              depth={0}
              collapsed={collapsed}
              selectedId={selectedId}
              onToggle={toggle}
              onSelect={setSelectedId}
            />
          </ul>
          {selected ? (
            <div className="a11y-details" data-testid="a11y-details">
              <p>Role: {selected.role}</p>
              <p>Alternate text: {selected.alt ?? "(none)"}</p>
              <p>Reading position: {selected.readingPosition ?? "—"}</p>
              <div className="a11y-order-controls">
                <button
                  type="button"
                  disabled={moving}
                  aria-label={`Move ${selected.role}: ${selected.preview} up`}
                  onClick={() => void moveSelected("up")}
                >
                  Move up
                </button>
                <button
                  type="button"
                  disabled={moving}
                  aria-label={`Move ${selected.role}: ${selected.preview} down`}
                  onClick={() => void moveSelected("down")}
                >
                  Move down
                </button>
              </div>
              <p className="muted">Alt+↑ / Alt+↓ also moves the selected node.</p>
              {moveMessage ? (
                <p className="a11y-reorder-message" data-testid="a11y-reorder-message">
                  {moveMessage}
                </p>
              ) : null}
              {moveError ? (
                <p className="accessibility-error" role="alert">
                  Could not move the node: {moveError}
                </p>
              ) : null}
            </div>
          ) : (
            <p className="muted">Select a node to see its details.</p>
          )}
        </>
      ) : null}
    </section>
  );
}
