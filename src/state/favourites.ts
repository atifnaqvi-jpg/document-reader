/**
 * Favourite document tabs (P3.6 S1.3).
 *
 * A favourite is a property of a *document*, not of the strip: the set holds document ids, so an
 * id survives the tab being closed and reopened, and starring one tab cannot star another. The
 * pure helpers live here so the mounted suite can rely on them being total -- a corrupt stored row
 * must degrade to "nothing favourited" rather than throw during the render that reads it.
 */

/** AppState key. One row, a JSON array of document ids. */
export const FAVOURITES_KEY = "tabs.favourites";

/**
 * Reads the stored set. Anything that is not a JSON array of strings yields the empty set: a
 * truncated or legacy row is a first-run shape, not a reason to fail the mount. Non-string members
 * are dropped rather than coerced, so a stray `true` cannot become a document id.
 */
export function parseFavourites(raw: string | null): Set<string> {
  if (!raw) return new Set();
  try {
    const parsed: unknown = JSON.parse(raw);
    if (!Array.isArray(parsed)) return new Set();
    return new Set(parsed.filter((id): id is string => typeof id === "string"));
  } catch {
    return new Set();
  }
}

/** Writes the set as a JSON array. Sorted so a diff of the stored row is stable. */
export function serialiseFavourites(ids: Set<string>): string {
  return JSON.stringify([...ids].sort());
}

/** Returns a new set with `id` added or removed. Does not mutate the argument. */
export function toggleFavouriteIn(current: Set<string>, id: string): Set<string> {
  const next = new Set(current);
  if (next.has(id)) next.delete(id);
  else next.add(id);
  return next;
}
