/**
 * ReplayHudOverlays - lazy-loaded replay-only HUD controls mounted exclusively
 * when `sessionMode === SESSION_MODE_REPLAY`.
 */

import { PolicyInfoPanel } from "./PolicyInfoPanel";
import { ReplayControls } from "./ReplayControls";

export function ReplayHudOverlays() {
  return (
    <>
      <PolicyInfoPanel />
      <ReplayControls />
    </>
  );
}

export default ReplayHudOverlays;
