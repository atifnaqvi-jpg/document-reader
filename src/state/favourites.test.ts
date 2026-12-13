/**
 * The pure half of the tab favourite (P3.6 S1.3).
 *
 * The mounted suite (`App.favourites.test.tsx`) proves the toggle is reachable and persists; this
 * file proves the two helpers it rests on are total. Both are fed the *defect* shapes as well as
 * the good ones, because a parser that returns "nothing found" on malformed input would pass a
 * test that only ever hands it a well-formed array -- the vacuous-guard shape recorded in the
 * repo's agent notes.
 */

import { describe, expect, it } from "vitest";
import { parseFavourites, serialiseFavourites, toggleFavouriteIn } from "./favourites";

describe("parseFavourites", () => {
  it("returns an empty set when nothing was ever stored", () => {
    expect(parseFavourites(null).size).toBe(0);
    expect(parseFavourites("").size).toBe(0);
  });

  it("reads a JSON array of ids", () => {
    expect([...parseFavourites('["lea","maastricht"]')]).toEqual(["lea", "maastricht"]);
  });

  it("returns an empty set for text that is not JSON", () => {
    // The defect shape: a truncated or corrupt row must not throw on mount, where no `.catch`
    // can save the render.
    expect(parseFavourites("[\"lea\"").size).toBe(0);
    expect(parseFavourites("not json").size).toBe(0);
  });

  it("returns an empty set for a JSON value that is not an array", () => {
    expect(parseFavourites('{"lea":true}').size).toBe(0);
    expect(parseFavourites("42").size).toBe(0);
  });

  it("keeps the string ids and drops the junk and the duplicates", () => {
    // A stored row from an older shape must degrade to the ids it can still trust, not to all or
    // nothing: `typeof` is the filter, and the set collapses the duplicate.
    expect([...parseFavourites('[1,"lea",null,"lea",true]')]).toEqual(["lea"]);
  });
});

describe("toggleFavouriteIn", () => {
  it("adds an absent id and removes a present one", () => {
    const once = toggleFavouriteIn(new Set<string>(), "lea");
    expect([...once]).toEqual(["lea"]);
    expect(toggleFavouriteIn(once, "lea").size).toBe(0);
  });

  it("does not mutate the set it was given", () => {
    // The caller hands this in from React state; mutating it in place would make the toggle
    // invisible to the next render.
    const current = new Set(["lea"]);
    toggleFavouriteIn(current, "maastricht");
    expect([...current]).toEqual(["lea"]);
  });
});

describe("serialiseFavourites", () => {
  it("round-trips through the parser", () => {
    const ids = new Set(["lea", "maastricht"]);
    expect([...parseFavourites(serialiseFavourites(ids))]).toEqual([...ids]);
  });
});
