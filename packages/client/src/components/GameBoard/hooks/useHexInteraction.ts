/**
 * Hex interaction hook for PixiJS hex grid
 *
 * Manages movement highlights and click handlers for hex interactions.
 * Uses Rust engine LegalAction dispatch exclusively.
 */

import { useCallback } from "react";
import { hexKey, type HexCoord, type MoveTarget, type ReachableHex } from "@mage-knight/shared";
import type { MoveHighlight, ExploreTarget } from "../pixi/rendering";
import { findPath } from "../pixi/pathfinding";
import type { LegalAction } from "../../../rust/types";

interface UseHexInteractionParams {
  validMoveTargets: readonly MoveTarget[];
  reachableHexes: readonly ReachableHex[];
  challengeTargetHexes: readonly HexCoord[];
  hexCostReductionTargets: readonly HexCoord[];
  pursuitMoveTargets?: readonly HexCoord[];
  undergroundTravelTargets?: readonly MoveTarget[];
  secretSiteHexTargets?: readonly HexCoord[];
  pvpRetreatTargets?: readonly MoveTarget[];
  playerPosition: HexCoord | null;
  sendAction: (action: LegalAction, actionEpoch?: number) => boolean | void;
  epoch?: number;
  isMyTurn: boolean;
  rustMoveActions?: Map<string, LegalAction>;
  rustExploreActions?: Map<string, LegalAction>;
  rustChallengeActions?: Map<string, LegalAction>;
  rustHexCostReductionActions?: Map<string, LegalAction>;
  rustPursuitMoveActions?: Map<string, LegalAction>;
  rustUndergroundTravelActions?: Map<string, LegalAction>;
  rustSecretSiteHexActions?: Map<string, LegalAction>;
  rustPvpRetreatActions?: Map<string, LegalAction>;
  isInteractionBlocked?: boolean;
}

interface UseHexInteractionReturn {
  getMoveHighlight: (coord: HexCoord) => MoveHighlight;
  handleHexClick: (coord: HexCoord) => void;
  handleExploreClick: (target: ExploreTarget) => void;
}

export function useHexInteraction({
  validMoveTargets,
  reachableHexes,
  challengeTargetHexes,
  hexCostReductionTargets,
  pursuitMoveTargets = [],
  undergroundTravelTargets = [],
  secretSiteHexTargets = [],
  pvpRetreatTargets = [],
  playerPosition,
  sendAction,
  epoch,
  isMyTurn,
  rustMoveActions,
  rustExploreActions,
  rustChallengeActions,
  rustHexCostReductionActions,
  rustPursuitMoveActions,
  rustUndergroundTravelActions,
  rustSecretSiteHexActions,
  rustPvpRetreatActions,
  isInteractionBlocked = false,
}: UseHexInteractionParams): UseHexInteractionReturn {
  // Movement highlight getter
  const getMoveHighlight = useCallback(
    (coord: HexCoord): MoveHighlight => {
      // Check PvP forced retreat targets first
      const pvpRetreatTarget = pvpRetreatTargets.find(
        (t) => t.hex.q === coord.q && t.hex.r === coord.r
      );
      if (pvpRetreatTarget) {
        return { type: "pvp_retreat", cost: pvpRetreatTarget.cost };
      }

      // Check Pursuit tie-break targets first
      const isPursuitMoveTarget = pursuitMoveTargets.some(
        (t) => t.q === coord.q && t.r === coord.r
      );
      if (isPursuitMoveTarget) {
        return { type: "pursuit_move" };
      }

      // Check Secret Dungeon/Tomb placement targets
      const isSecretSiteTarget = secretSiteHexTargets.some(
        (t) => t.q === coord.q && t.r === coord.r
      );
      if (isSecretSiteTarget) {
        return { type: "secret_site" };
      }

      // Check Underground Travel targets (prefer normal Move when strictly cheaper)
      const undergroundTarget = undergroundTravelTargets.find(
        (t) => t.hex.q === coord.q && t.hex.r === coord.r
      );
      const adjacentTarget = validMoveTargets.find(
        (t) => t.hex.q === coord.q && t.hex.r === coord.r
      );

      // Check hex cost reduction targets first (takes precedence when in that mode)
      const isCostReductionTarget = hexCostReductionTargets.some(
        (t) => t.q === coord.q && t.r === coord.r
      );
      if (isCostReductionTarget) {
        return { type: "cost_reduction" };
      }

      // Check challenge targets first (takes precedence over movement)
      const isChallengeTarget = challengeTargetHexes.some(
        (t) => t.q === coord.q && t.r === coord.r
      );
      if (isChallengeTarget) {
        return { type: "challenge" };
      }

      if (
        undergroundTarget &&
        (!adjacentTarget || undergroundTarget.cost <= adjacentTarget.cost)
      ) {
        return { type: "underground_travel", cost: undergroundTarget.cost };
      }

      if (adjacentTarget) {
        if (adjacentTarget.isTerminal) {
          return { type: "terminal", cost: adjacentTarget.cost };
        }
        return { type: "adjacent", cost: adjacentTarget.cost };
      }

      const reachable = reachableHexes.find(
        (r) => r.hex.q === coord.q && r.hex.r === coord.r
      );
      if (reachable) {
        if (reachable.isTerminal) {
          return { type: "terminal", cost: reachable.totalCost };
        }
        return { type: "reachable", cost: reachable.totalCost };
      }

      return { type: "none" };
    },
    [validMoveTargets, reachableHexes, challengeTargetHexes, hexCostReductionTargets, pursuitMoveTargets, undergroundTravelTargets, secretSiteHexTargets, pvpRetreatTargets]
  );

  // Handle hex click for hex cost reduction, challenge, or movement
  const handleHexClick = useCallback(
    (coord: HexCoord) => {
      if (isInteractionBlocked) return;

      // Check for PvP forced retreat target (legal for the current PvP attacker)
      const pvpRetreatAction = rustPvpRetreatActions?.get(hexKey(coord));
      if (pvpRetreatAction) {
        sendAction(pvpRetreatAction, epoch);
        return;
      }

      // Check for Secret Dungeon/Tomb placement target before turn check so the
      // legal chooser can always place during TacticsSelection setup.
      const secretSiteAction = rustSecretSiteHexActions?.get(hexKey(coord));
      if (secretSiteAction) {
        sendAction(secretSiteAction, epoch);
        return;
      }

      // Block interaction if not player's turn
      if (!isMyTurn) return;

      // Check for Pursuit tie-break move target first
      const pursuitMoveAction = rustPursuitMoveActions?.get(hexKey(coord));
      if (pursuitMoveAction) {
        sendAction(pursuitMoveAction, epoch);
        return;
      }

      // Check for hex cost reduction target first (does not require playerPosition)
      const costReductionAction = rustHexCostReductionActions?.get(hexKey(coord));
      if (costReductionAction) {
        sendAction(costReductionAction, epoch);
        return;
      }

      if (!playerPosition) return;

      // Check for challenge action first
      const isChallengeTarget = challengeTargetHexes.some(
        (t) => t.q === coord.q && t.r === coord.r
      );

      if (isChallengeTarget) {
        const action = rustChallengeActions?.get(hexKey(coord));
        if (action) sendAction(action, epoch);
        return;
      }

      // Check for Underground Travel target (prefer normal Move when strictly cheaper)
      const undergroundAction = rustUndergroundTravelActions?.get(hexKey(coord));
      const undergroundTarget = undergroundTravelTargets.find(
        (t) => t.hex.q === coord.q && t.hex.r === coord.r
      );
      const adjacentTarget = validMoveTargets.find(
        (t) => t.hex.q === coord.q && t.hex.r === coord.r
      );
      if (
        undergroundAction &&
        undergroundTarget &&
        (!adjacentTarget || undergroundTarget.cost <= adjacentTarget.cost)
      ) {
        sendAction(undergroundAction, epoch);
        return;
      }

      const isAdjacentTarget = validMoveTargets.some(
        (t) => t.hex.q === coord.q && t.hex.r === coord.r
      );

      if (isAdjacentTarget) {
        const action = rustMoveActions?.get(hexKey(coord));
        if (action) sendAction(action, epoch);
        return;
      }

      const isReachableTarget = reachableHexes.some(
        (r) => r.hex.q === coord.q && r.hex.r === coord.r
      );

      if (isReachableTarget) {
        const path = findPath(playerPosition, coord, reachableHexes, validMoveTargets);
        if (path.length > 1 && path[1]) {
          const action = rustMoveActions?.get(hexKey(path[1]));
          if (action) sendAction(action, epoch);
        }
      }
    },
    [
      isInteractionBlocked,
      isMyTurn,
      playerPosition,
      validMoveTargets,
      reachableHexes,
      challengeTargetHexes,
      sendAction,
      epoch,
      rustMoveActions,
      rustChallengeActions,
      rustHexCostReductionActions,
      rustPursuitMoveActions,
      rustUndergroundTravelActions,
      rustSecretSiteHexActions,
      rustPvpRetreatActions,
      undergroundTravelTargets,
    ]
  );

  // Handle explore click
  const handleExploreClick = useCallback(
    (target: ExploreTarget) => {
      if (isInteractionBlocked) return;

      // Block interaction if not player's turn
      if (!isMyTurn) return;

      const action = rustExploreActions?.get(hexKey(target.coord));
      if (action) sendAction(action, epoch);
    },
    [isInteractionBlocked, isMyTurn, sendAction, epoch, rustExploreActions]
  );

  return {
    getMoveHighlight,
    handleHexClick,
    handleExploreClick,
  };
}
