/**
 * PvpCombatHud - non-blocking top HUD displaying PvP combat phase, roles,
 * Swiftness status, consecutive passes, committed attack breakdown,
 * Cold Toughness manaSpent badge, and per-unit active/prevented contributions.
 */

import { useMemo } from "react";
import { useGame } from "../../hooks/useGame";
import { useMyPlayer } from "../../hooks/useMyPlayer";
import { useTopHudGap } from "../../hooks/useTopHudGap";
import { extractBannerFearActions } from "../../rust/legalActionUtils";
import { getTopHudGapBannerStyle } from "../../utils/topGapLayout";
import {
  PVP_ATTENDANCE_FULL,
  PVP_PHASE_DEFENDER_ATTENDANCE,
  PVP_PHASE_MELEE,
  PVP_PHASE_RANGED_SIEGE,
  PVP_SUB_PHASE_ASSIGN_DAMAGE,
  PVP_SUB_PHASE_ATTACK,
  PVP_SUB_PHASE_BLOCK,
} from "../../rust/types";
import {
  formatElementalParts,
  formatFortifiedSiteLabel,
  formatPlayerHeroName,
  formatPvpSubPhaseLabel,
  getPvpRoles,
  getUnitDisplayInfo,
} from "./pvpDisplayUtils";
import "./PvpCombat.css";

export function PvpCombatHud() {
  const { state, legalActions, sendAction, epoch } = useGame();
  const myPlayer = useMyPlayer();

  const bannerFearActions = useMemo(
    () => extractBannerFearActions(legalActions),
    [legalActions],
  );

  const pvp = state?.pvpCombat;
  const isVisible = Boolean(state && pvp && pvp.phase !== PVP_PHASE_DEFENDER_ATTENDANCE);
  const hud = useTopHudGap(isVisible);
  if (!state || !pvp || !isVisible) {
    return null;
  }

  const { attackerId, blockerId } = getPvpRoles(pvp);
  const attacker = state.players.find((p) => p.id === attackerId);
  const attackerName = formatPlayerHeroName(state.players, attackerId);
  const blockerName = formatPlayerHeroName(state.players, blockerId);
  const myId = myPlayer?.id;

  const isViewerAttacker = myId === attackerId;
  const isViewerBlocker = myId === blockerId;

  const roleText =
    pvp.subPhase === PVP_SUB_PHASE_ATTACK
      ? isViewerAttacker
        ? "You are Attacking"
        : `${attackerName} is Attacking`
      : pvp.subPhase === PVP_SUB_PHASE_BLOCK
        ? isViewerBlocker
          ? "You are Blocking"
          : `${blockerName} is Blocking`
        : isViewerAttacker
          ? "You are Assigning Damage"
          : `${attackerName} is Assigning Damage`;

  const passConsequence =
    pvp.consecutivePasses === 0
      ? pvp.phase === PVP_PHASE_RANGED_SIEGE
        ? "2 consecutive passes advance to Melee"
        : "2 consecutive passes end in a Draw"
      : pvp.phase === PVP_PHASE_RANGED_SIEGE
        ? "next pass advances to Melee"
        : "next pass ends in a Draw";

  const pending = pvp.pendingAttack;
  const elementParts = pending ? formatElementalParts(pending.elements) : [];
  const isSwiftActive =
    pvp.phase === PVP_PHASE_RANGED_SIEGE &&
    pvp.subPhase === PVP_SUB_PHASE_BLOCK &&
    !pvp.swiftnessRemoved;
  const showSwiftnessBadge = pvp.swiftnessRemoved || isSwiftActive;

  const tauntUnit = pending?.tauntRedirectUnitId
    ? state.players
        .find((p) => p.id === blockerId)
        ?.units.find((u) => u.instanceId === pending.tauntRedirectUnitId)
    : undefined;

  return (
    <div className="pvp-shell pvp-shell--hud">
      <section
        className="pvp-hud"
        style={getTopHudGapBannerStyle(hud)}
        aria-label="PvP combat status"
        data-testid="pvp-phase-banner"
      >
        <ol className="pvp-hud__phases">
          <li
            className={`pvp-hud__phase ${pvp.phase === PVP_PHASE_RANGED_SIEGE ? "pvp-hud__phase--now" : ""}`}
            aria-current={pvp.phase === PVP_PHASE_RANGED_SIEGE ? "step" : undefined}
          >
            Ranged &amp; Siege
          </li>
          <li
            className={`pvp-hud__phase ${pvp.phase === PVP_PHASE_MELEE ? "pvp-hud__phase--now" : ""}`}
            aria-current={pvp.phase === PVP_PHASE_MELEE ? "step" : undefined}
          >
            Melee
          </li>
          <li className="pvp-hud__subphase">{formatPvpSubPhaseLabel(pvp.subPhase)}</li>
        </ol>

        <div className="pvp-hud__meta">
          <span className="pvp-badge pvp-badge--role" data-testid="pvp-role-badge">
            {roleText} ({attackerName} vs {blockerName})
          </span>
          {pvp.defenderAttendance && (
            <span className="pvp-badge" data-testid="pvp-attendance-badge">
              Attendance: {pvp.defenderAttendance === PVP_ATTENDANCE_FULL ? "Full" : "Partial"}
            </span>
          )}
          {pvp.isAtFortifiedSite && (
            <span className="pvp-badge pvp-badge--accent" data-testid="pvp-fortified-badge">
              {formatFortifiedSiteLabel(state, pvp)}
            </span>
          )}
          {showSwiftnessBadge && (
            <span
              className={`pvp-badge ${pvp.swiftnessRemoved ? "pvp-badge--accent" : "pvp-badge--warn"}`}
              data-testid="pvp-swiftness-badge"
            >
              {pvp.swiftnessRemoved ? "Swiftness Removed (1:1 Block)" : "Swift-like (2:1 Block)"}
            </span>
          )}
          <span className="pvp-badge" data-testid="pvp-pass-counter">
            Passes: {pvp.consecutivePasses}/2 ({passConsequence})
          </span>
        </div>

        {pending && (
          <div className="pvp-attack-box" data-testid="pvp-pending-attack">
            <div className="pvp-attack-box__summary">
              <strong>Attack {pending.totalAttack}</strong>
              {pending.blockApplied > 0 && <span>Blocked {pending.blockApplied}</span>}
              {pvp.subPhase === PVP_SUB_PHASE_ASSIGN_DAMAGE && (
                <span>Remaining {pending.remainingDamage}</span>
              )}
              <div className="pvp-elements" data-testid="pvp-attack-elements">
                {elementParts.map((part) => (
                  <span
                    key={part.key}
                    className={`pvp-element-chip pvp-element-chip--${part.key}`}
                  >
                    {part.value} {part.label}
                  </span>
                ))}
              </div>
              {pending.manaSpent > 0 && (
                <span
                  className="pvp-badge pvp-badge--accent"
                  data-testid="pvp-mana-spent-badge"
                  title="Mana spent on this attack (scales Cold Toughness)"
                >
                  Mana spent: {pending.manaSpent} (scales Cold Toughness)
                </span>
              )}
              {pending.heroContributed && (
                <span className="pvp-badge" data-testid="pvp-hero-contributed-badge">
                  Hero Attack
                </span>
              )}
              {pending.tauntRedirectUnitId && (
                <span className="pvp-badge pvp-badge--warn" data-testid="pvp-taunt-badge">
                  Taunt: {tauntUnit ? getUnitDisplayInfo(tauntUnit, undefined).name : pending.tauntRedirectUnitId}
                </span>
              )}
            </div>

            {pending.contributions && pending.contributions.length > 0 && (
              <div className="pvp-contributions" data-testid="pvp-unit-contributions">
                {pending.contributions.map((contrib) => {
                  const unit = attacker?.units.find(
                    (u) => u.instanceId === contrib.unitInstanceId,
                  );
                  const unitName = unit
                    ? getUnitDisplayInfo(unit, pvp.unitStats?.[unit.instanceId]).name
                    : contrib.unitInstanceId;
                  const contribParts = formatElementalParts(contrib.elements)
                    .map((p) => `${p.value} ${p.label}`)
                    .join(", ");
                  const fearOptions =
                    pvp.subPhase === PVP_SUB_PHASE_BLOCK && !contrib.prevented
                      ? bannerFearActions.filter(
                          (opt) => opt.enemyInstanceId === contrib.unitInstanceId,
                        )
                      : [];

                  return (
                    <div
                      key={contrib.unitInstanceId}
                      className={`pvp-contribution ${contrib.prevented ? "pvp-contribution--prevented" : ""}`}
                      data-testid={`pvp-contribution-${contrib.unitInstanceId}`}
                      data-prevented={contrib.prevented ? "true" : "false"}
                    >
                      <span>
                        <strong>{unitName}</strong>
                        {contribParts ? `: ${contribParts}` : ""}
                      </span>
                      <span className="pvp-badge">
                        {contrib.prevented ? "Prevented" : "Active"}
                      </span>
                      {fearOptions.map((fear) => {
                        const sourceUnit = myPlayer?.units.find(
                          (u) => u.instanceId === fear.unitInstanceId,
                        );
                        const sourceName = sourceUnit
                          ? getUnitDisplayInfo(sourceUnit, pvp.unitStats?.[sourceUnit.instanceId]).name
                          : fear.unitInstanceId;
                        const testId =
                          fearOptions.length > 1
                            ? `pvp-banner-fear-${fear.unitInstanceId}-${contrib.unitInstanceId}`
                            : `pvp-banner-fear-${contrib.unitInstanceId}`;
                        return (
                          <button
                            key={`${fear.unitInstanceId}-${fear.enemyInstanceId}`}
                            type="button"
                            className="pvp-btn pvp-btn--sm pvp-btn--accent"
                            data-testid={testId}
                            onClick={() => sendAction(fear.action, epoch)}
                          >
                            {fearOptions.length > 1
                              ? `Banner of Fear: ${sourceName} (Cancel)`
                              : "Banner of Fear (Cancel)"}
                          </button>
                        );
                      })}
                    </div>
                  );
                })}
              </div>
            )}
          </div>
        )}
      </section>
    </div>
  );
}
