/**
 * Choosing a tool the way a user does after P3.6 S2.3.
 *
 * The rail is the only mode surface now (design §1), so tests that need a tool in force open
 * the owning mode's variant dropdown and click the variant -- the same path the rail's own
 * tests take. Selecting by label rather than by index means a reordered variant list cannot
 * quietly retarget a test to a different tool.
 */

import { fireEvent, screen } from "@testing-library/react";
import { RAIL_MODES } from "../components/ToolRail";

export function selectToolFromRail(label: string): void {
  const mode = RAIL_MODES.find((entry) =>
    entry.variants.some((variant) => variant.label === label),
  );
  if (!mode) throw new Error(`no rail mode offers "${label}"`);
  fireEvent.click(screen.getByRole("button", { name: `${mode.label} variants` }));
  fireEvent.click(screen.getByRole("menuitemradio", { name: label }));
}
