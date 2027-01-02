import { useEffect, useState } from "react";
import {
  getDocumentPageCount,
  getDocumentPageRender,
  pageImageSrc,
  toAppError,
} from "../api/invoke";
import type { AppError, LibraryEntry, RenderedPage } from "../api/types";
import { IconX } from "./icons";

/** Small-scale render for the navigation thumbnails (P3.10.5, design D5). */
export const THUMBNAIL_SCALE = 0.25;

interface Props {
  entry: LibraryEntry;
  currentPage: number;
  onSelectPage: (page: number) => void;
  onClose: () => void;
}

/**
 * P3.10.5: the thumbnails navigation pane.
 *
 * A reading sidebar beside the Library (design D5, §5): it renders every page small through the
 * existing page-render command and clicking a thumbnail jumps the viewer to that page. It is a
 * navigation surface, not a tool panel, so it lives beside the Library rather than on the rail.
 */
export function ThumbnailsPane({ entry, currentPage, onSelectPage, onClose }: Props) {
  const [pageCount, setPageCount] = useState<number | null>(entry.pages);

  useEffect(() => {
    setPageCount(entry.pages);
    let cancelled = false;
    getDocumentPageCount(entry.id)
      .then((count) => {
        if (!cancelled) setPageCount(count);
      })
      .catch((e) => {
        // Keep the import-time count when the authoritative one cannot be read.
        console.warn("could not read the document's page count for thumbnails", toAppError(e));
      });
    return () => {
      cancelled = true;
    };
  }, [entry.id, entry.pages]);

  return (
    <aside className="thumbnails-sidebar" aria-label="Thumbnails">
      <header className="thumbnails-header">
        <span>Pages</span>
        <button
          type="button"
          className="thumbnails-close"
          aria-label="Close Thumbnails"
          onClick={onClose}
        >
          <IconX size={14} />
        </button>
      </header>
      {pageCount === null ? (
        <p className="muted">Reading page count…</p>
      ) : (
        <ol className="thumbnail-list">
          {Array.from({ length: pageCount }, (_, page) => (
            <li key={page}>
              <button
                type="button"
                className={`thumbnail-item${page === currentPage ? " current" : ""}`}
                aria-label={`Go to page ${page + 1}`}
                aria-current={page === currentPage ? "page" : undefined}
                onClick={() => onSelectPage(page)}
              >
                <ThumbnailImage docId={entry.id} page={page} />
                <span className="thumbnail-number">{page + 1}</span>
              </button>
            </li>
          ))}
        </ol>
      )}
    </aside>
  );
}

function ThumbnailImage({ docId, page }: { docId: string; page: number }) {
  const [rendered, setRendered] = useState<RenderedPage | null>(null);
  const [error, setError] = useState<AppError | null>(null);

  useEffect(() => {
    let cancelled = false;
    setRendered(null);
    setError(null);
    getDocumentPageRender(docId, page, THUMBNAIL_SCALE, false)
      .then((result) => {
        if (!cancelled) setRendered(result);
      })
      .catch((e) => {
        if (!cancelled) setError(toAppError(e));
      });
    return () => {
      cancelled = true;
    };
  }, [docId, page]);

  if (error) {
    return <span className="thumbnail-error">{error.code}</span>;
  }
  if (!rendered) {
    return <span className="thumbnail-placeholder" aria-hidden="true" />;
  }
  return (
    <img
      className="thumbnail-image"
      alt={`Page ${page + 1} thumbnail`}
      src={pageImageSrc(rendered)}
    />
  );
}
