/**
 * PvpCombatOverlays - lazy-loaded PvP combat HUD & modals mounted only while
 * `state.pvpCombat != null`.
 */

import { PvpAssignDamagePanel } from "./PvpAssignDamagePanel";
import { PvpAttendanceModal } from "./PvpAttendanceModal";
import { PvpCombatHud } from "./PvpCombatHud";
import { PvpTargetPicker } from "./PvpTargetPicker";

export interface PvpCombatOverlaysProps {
  readonly isSuspended: boolean;
  readonly hasOtherPreAttendanceTactic: boolean;
  readonly preAttendanceTacticLabel?: string;
  readonly onOpenPreAttendanceTactic: () => void;
}

export function PvpCombatOverlays({
  isSuspended,
  hasOtherPreAttendanceTactic,
  preAttendanceTacticLabel,
  onOpenPreAttendanceTactic,
}: PvpCombatOverlaysProps) {
  return (
    <>
      <PvpAttendanceModal
        isSuspended={isSuspended}
        hasOtherPreAttendanceTactic={hasOtherPreAttendanceTactic}
        preAttendanceTacticLabel={preAttendanceTacticLabel}
        onOpenPreAttendanceTactic={onOpenPreAttendanceTactic}
      />
      <PvpCombatHud />
      <PvpAssignDamagePanel />
      <PvpTargetPicker />
    </>
  );
}

export default PvpCombatOverlays;
