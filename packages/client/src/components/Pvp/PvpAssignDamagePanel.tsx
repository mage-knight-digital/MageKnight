/**
 * PvpAssignDamagePanel - non-blocking interactive allocation panel for PvP
 * `AssignDamage` (hero wounds, unit wounds with Taunt redirect, Artifact
 * stealing, and Forced Retreat destinations).
 *
 * Intentionally omits `useRegisterOverlay` so highlighted `ForcePvpRetreat`
 * hexes on `PixiHexGrid` remain directly clickable.
 */

import { useMemo } from "react";
import { formatEntityName, hexKey } from "@mage-knight/shared";
import { useGame } from "../../hooks/useGame";
import {
  extractForcePvpRetreatActions,
  extractPvpDamageToHeroAction,
  extractPvpDamageToUnitActions,
  extractStealPvpArtifactActions,
  extractTurnOptions,
} from "../../rust/legalActionUtils";
import {
  PVP_ARTIFACT_LOCATION_PLAY_AREA,
  PVP_ARTIFACT_LOCATION_WOUNDED_UNIT,
  PVP_SUB_PHASE_ASSIGN_DAMAGE,
} from "../../rust/types";
import { TableGlyph, TABLE_GLYPH_UNDO } from "../TableGlyph";
import {
  formatPlayerHeroName,
  formatResistanceList,
  getPvpRoles,
  getUnitDisplayInfo,
  hasBannerOfFortitude,
} from "./pvpDisplayUtils";
import "./PvpCombat.css";

const ARTIFACT_STEAL_COST = 5;

export function PvpAssignDamagePanel() {
  const { state, legalActions, sendAction, epoch } = useGame();

  const heroDamageAction = useMemo(
    () => extractPvpDamageToHeroAction(legalActions),
    [legalActions],
  );
  const unitDamageOptions = useMemo(
    () => extractPvpDamageToUnitActions(legalActions),
    [legalActions],
  );
  const stealArtifactOptions = useMemo(
    () => extractStealPvpArtifactActions(legalActions),
    [legalActions],
  );
  const forceRetreatOptions = useMemo(
    () => extractForcePvpRetreatActions(legalActions),
    [legalActions],
  );
  const turnOptions = useMemo(
    () => extractTurnOptions(legalActions),
    [legalActions],
  );

  const pvp = state?.pvpCombat;
  const pending = pvp?.pendingAttack;
  const hasAnyAction =
    heroDamageAction != null ||
    unitDamageOptions.length > 0 ||
    stealArtifactOptions.length > 0 ||
    forceRetreatOptions.length > 0 ||
    turnOptions.canEndCombatPhase;

  if (
    !state ||
    !pvp ||
    pvp.subPhase !== PVP_SUB_PHASE_ASSIGN_DAMAGE ||
    !pending ||
    !hasAnyAction
  ) {
    return null;
  }

  const { blockerId } = getPvpRoles(pvp);
  const blocker = state.players.find((p) => p.id === blockerId);
  const blockerName = formatPlayerHeroName(state.players, blockerId);
  const tauntUnitId = pending.tauntRedirectUnitId;
  const isTauntMandatoryActive =
    tauntUnitId != null &&
    unitDamageOptions.some((opt) => opt.unitInstanceId === tauntUnitId);
  const tauntUnit = isTauntMandatoryActive
    ? blocker?.units.find((u) => u.instanceId === tauntUnitId)
    : undefined;
  const tauntUnitName = tauntUnit
    ? getUnitDisplayInfo(tauntUnit, pvp.unitStats?.[tauntUnit.instanceId]).name
    : tauntUnitId;

  return (
    <div className="pvp-damage-shell" data-testid="pvp-assign-damage-panel">
      <section className="pvp-damage-panel" aria-label="Assign PvP damage">
        <header className="pvp-damage-panel__header">
          <h2 className="pvp-damage-panel__title">Assign Damage</h2>
          <span className="pvp-damage-panel__remaining" data-testid="pvp-remaining-damage">
            {pending.remainingDamage} left
          </span>
        </header>

        {isTauntMandatoryActive && (
          <p className="pvp-damage-panel__banner" data-testid="pvp-taunt-redirect-banner">
            Taunt active: you must assign damage to <strong>{tauntUnitName}</strong> first.
          </p>
        )}

        {(heroDamageAction || unitDamageOptions.length > 0) && (
          <div className="pvp-damage-panel__group">
            <h3 className="pvp-damage-panel__group-title">Wound Opponent</h3>
            {heroDamageAction && blocker && (
              <button
                type="button"
                className="pvp-btn pvp-btn--danger pvp-damage-panel__choice"
                data-testid="pvp-assign-hero-btn"
                onClick={() => sendAction(heroDamageAction, epoch)}
              >
                <strong>Wound {blockerName} (Hero)</strong>
                <span className="pvp-damage-panel__detail">
                  Costs {blocker.armor} damage (1 Wound before wound prevention)
                </span>
              </button>
            )}

            {unitDamageOptions.map(({ unitInstanceId, action }) => {
              const unit = blocker?.units.find((u) => u.instanceId === unitInstanceId);
              const stats = pvp.unitStats?.[unitInstanceId];
              const info = unit ? getUnitDisplayInfo(unit, stats) : undefined;
              const isTauntTarget = isTauntMandatoryActive && tauntUnitId === unitInstanceId;
              const costLabel =
                info?.damageCost != null
                  ? `Cost ${info.damageCost} damage`
                  : "Cost varies by resistance";
              const isResistedCost =
                info != null &&
                info.damageCost != null &&
                info.damageCost > info.effectiveArmor;
              const hasFortitude = hasBannerOfFortitude(blocker, unitInstanceId);

              return (
                <button
                  key={unitInstanceId}
                  type="button"
                  className={`pvp-btn pvp-btn--danger pvp-damage-panel__choice ${isTauntTarget ? "pvp-btn--taunt" : ""}`}
                  data-testid={`pvp-assign-unit-${unitInstanceId}`}
                  data-taunt-mandatory={isTauntTarget ? "true" : undefined}
                  onClick={() => sendAction(action, epoch)}
                >
                  <strong>
                    {info?.name ?? unitInstanceId}
                    {isTauntTarget ? " (Taunt — Mandatory)" : ""}
                  </strong>
                  <span className="pvp-damage-panel__detail">
                    {costLabel} · Armor{" "}
                    {info
                      ? info.isArmorModified
                        ? `${info.effectiveArmor} (printed ${info.printedArmor})`
                        : info.effectiveArmor
                      : "?"}
                    {info && info.resistances.length > 0
                      ? ` · Resists ${formatResistanceList(info.resistances)}`
                      : ""}
                    {isResistedCost ? " (2× resisted)" : ""}
                    {hasFortitude ? " · Banner of Fortitude (negates wound)" : ""}
                  </span>
                </button>
              );
            })}
          </div>
        )}

        {stealArtifactOptions.length > 0 && (
          <div className="pvp-damage-panel__group">
            <h3 className="pvp-damage-panel__group-title">
              Steal Artifact ({ARTIFACT_STEAL_COST} damage)
            </h3>
            {stealArtifactOptions.map(({ cardId, location, unitInstanceId, action }) => {
              const unit = unitInstanceId
                ? blocker?.units.find((u) => u.instanceId === unitInstanceId)
                : undefined;
              const unitLabel = unit
                ? getUnitDisplayInfo(unit, pvp.unitStats?.[unit.instanceId]).name
                : unitInstanceId;
              const zoneLabel =
                location === PVP_ARTIFACT_LOCATION_PLAY_AREA
                  ? "Play Area"
                  : location === PVP_ARTIFACT_LOCATION_WOUNDED_UNIT
                    ? `Wounded Unit: ${unitLabel ?? "Unit"}`
                    : "Discard Pile";
              const testId = unitInstanceId
                ? `pvp-steal-artifact-${location}-${cardId}-${unitInstanceId}`
                : `pvp-steal-artifact-${location}-${cardId}`;
              return (
                <button
                  key={`${location}-${cardId}-${unitInstanceId ?? ""}`}
                  type="button"
                  className="pvp-btn pvp-btn--accent pvp-damage-panel__choice"
                  data-testid={testId}
                  onClick={() => sendAction(action, epoch)}
                >
                  <strong>Steal {formatEntityName(cardId)}</strong>
                  <span className="pvp-damage-panel__detail">
                    From {zoneLabel} · Costs {ARTIFACT_STEAL_COST} damage
                  </span>
                </button>
              );
            })}
          </div>
        )}

        {forceRetreatOptions.length > 0 && (
          <div className="pvp-damage-panel__group">
            <h3 className="pvp-damage-panel__group-title">Force Retreat (Ends Combat)</h3>
            <p className="pvp-damage-panel__detail">
              Click a highlighted hex on the map or choose below:
            </p>
            {forceRetreatOptions.map(({ destination, cost, action }) => {
              const hex = state.map.hexes[hexKey(destination)];
              const placeLabel = hex?.site
                ? `${formatEntityName(hex.site.siteType)} (${formatEntityName(hex.terrain)})`
                : hex
                  ? formatEntityName(hex.terrain)
                  : "Hex";
              return (
                <button
                  key={`${destination.q},${destination.r}`}
                  type="button"
                  className="pvp-btn pvp-btn--accent pvp-damage-panel__choice"
                  data-testid={`pvp-force-retreat-${destination.q}-${destination.r}`}
                  onClick={() => sendAction(action, epoch)}
                >
                  <strong>
                    Retreat to {placeLabel} ({destination.q}, {destination.r})
                  </strong>
                  <span className="pvp-damage-panel__detail">Costs {cost} damage</span>
                </button>
              );
            })}
          </div>
        )}

        <footer className="pvp-damage-panel__footer">
          {turnOptions.canUndo && turnOptions.undoAction && (
            <button
              type="button"
              className="pvp-btn pvp-btn--sm"
              data-testid="pvp-assign-undo-btn"
              onClick={() => sendAction(turnOptions.undoAction!, epoch)}
            >
              <TableGlyph name={TABLE_GLYPH_UNDO} />
              Undo
            </button>
          )}
          {turnOptions.canEndCombatPhase && turnOptions.endCombatPhaseAction && (
            <button
              type="button"
              className="pvp-btn pvp-btn--accent"
              data-testid="pvp-assign-done-btn"
              onClick={() => sendAction(turnOptions.endCombatPhaseAction!, epoch)}
            >
              Done Assigning Damage
            </button>
          )}
        </footer>
      </section>
    </div>
  );
}
