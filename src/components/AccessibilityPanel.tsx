import { useEffect, useMemo, useState } from "react";
import { getAccessibilityTree, getPageTextRuns, toAppError } from "../api/invoke";
import type { AccessibilityTree, AccessibilityTreeNode } from "../api/types";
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
  const { setAccessibilityHighlight } = useEditor();
  const [tree, setTree] = useState<AccessibilityTree | null>(null);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [selectedId, setSelectedId] = useState<number | null>(null);
  const [collapsed, setCollapsed] = useState<Set<number>>(new Set());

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

  useEffect(() => () => setAccessibilityHighlight(null), [setAccessibilityHighlight]);

  const selected = useMemo(
    () => (selectedId === null ? null : findNode(tree?.root ?? null, selectedId)),
    [tree, selectedId],
  );

  useEffect(() => {
    if (!documentId || !selected) {
      setAccessibilityHighlight(null);
      return;
    }
    const mcids = new Set(
      selected.content.filter((item) => item.page === page).map((item) => item.mcid),
    );
    if (mcids.size === 0) {
      setAccessibilityHighlight(null);
      return;
    }
    let cancelled = false;
    getPageTextRuns(documentId, page)
      .then((runs) => {
        if (cancelled) return;
        const matched = runs.filter((run) =>
          (run.mcids ?? []).some((mcid) => mcids.has(mcid)),
        );
        setAccessibilityHighlight({ page, runs: matched });
      })
      .catch(() => {
        if (!cancelled) setAccessibilityHighlight(null);
      });
    return () => {
      cancelled = true;
    };
  }, [documentId, page, selected, setAccessibilityHighlight]);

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
            </div>
          ) : (
            <p className="muted">Select a node to see its details.</p>
          )}
        </>
      ) : null}
    </section>
  );
}
