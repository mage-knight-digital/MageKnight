/**
 * PvpAttendanceModal - prompts the PvP defender to choose Full or Partial
 * Attendance while displaying fortified-site and outcome consequences.
 */

import { useMemo } from "react";
import { hexKey } from "@mage-knight/shared";
import { useGame } from "../../hooks/useGame";
import { useMyPlayer } from "../../hooks/useMyPlayer";
import { extractPvpAttendanceActions } from "../../rust/legalActionUtils";
import {
  PENDING_KIND_PLUNDER,
  PVP_ATTENDANCE_FULL,
  PVP_PHASE_DEFENDER_ATTENDANCE,
  SITE_TYPE_KEEP,
} from "../../rust/types";
import { ChoicePlates, type ChoicePlate } from "../ChoicePlates";
import { TableQuestion } from "../TableQuestion";
import { formatFortifiedSiteLabel, formatPlayerHeroName } from "./pvpDisplayUtils";

export function PvpAttendanceModal() {
  const { state, legalActions, sendAction, epoch } = useGame();
  const myPlayer = useMyPlayer();

  const attendanceOptions = useMemo(
    () => extractPvpAttendanceActions(legalActions),
    [legalActions],
  );

  const pvp = state?.pvpCombat;
  if (
    !state ||
    !pvp ||
    pvp.phase !== PVP_PHASE_DEFENDER_ATTENDANCE ||
    pvp.defenderAttendance != null ||
    attendanceOptions.length === 0 ||
    myPlayer?.pending?.kind === PENDING_KIND_PLUNDER
  ) {
    return null;
  }

  const aggressorName = formatPlayerHeroName(state.players, pvp.aggressorId);
  const hasFullOption = attendanceOptions.some((opt) => opt.attendance === PVP_ATTENDANCE_FULL);
  const combatHex = state.map.hexes[hexKey(pvp.combatHexCoord)];
  const isOwnedKeep =
    combatHex?.site?.siteType === SITE_TYPE_KEEP &&
    combatHex.site.isConquered &&
    combatHex.site.owner === pvp.defenderId;

  const consequences: string[] = [];
  if (pvp.isAtFortifiedSite) {
    consequences.push(
      `${formatFortifiedSiteLabel(state, pvp)}: ${aggressorName} can only use Siege attacks during Ranged & Siege.`,
    );
  }
  if (isOwnedKeep) {
    consequences.push("If you are forced to retreat, ownership of this Keep transfers to the aggressor.");
  }
  consequences.push(
    "Double pass in Melee ends in a draw (aggressor withdraws). Forced retreat grants Fame if the victor is lower level or tied level with lower Fame.",
  );
  if (!hasFullOption) {
    consequences.push("Full Attendance is unavailable because you have no non-Wound cards in hand.");
  }

  const plates: ChoicePlate[] = attendanceOptions.map(({ attendance }) => ({
    id: attendance,
    text: attendance === PVP_ATTENDANCE_FULL ? "Full Attendance" : "Partial Attendance",
    detail:
      attendance === PVP_ATTENDANCE_FULL
        ? "Take your next turn now: refresh hand, flip your round order token, and gain full turn benefits."
        : "Defend with your current hand without starting your next turn; turn-start tactic prompts wait until PvP ends.",
    testId:
      attendance === PVP_ATTENDANCE_FULL ? "pvp-attendance-full" : "pvp-attendance-partial",
  }));

  return (
    <TableQuestion testId="pvp-attendance-modal">
      <ChoicePlates
        question={`${aggressorName} attacks you! Choose Defender Attendance.`}
        note={consequences.join(" ")}
        plates={plates}
        onSelect={(id) => {
          const picked = attendanceOptions.find((opt) => opt.attendance === id);
          if (picked) sendAction(picked.action, epoch);
        }}
      />
    </TableQuestion>
  );
}
