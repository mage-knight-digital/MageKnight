/**
 * Game board selectors hook
 *
 * Memoized selectors for move targets, reachable hexes, explore targets, and path preview.
 * Derives all data from Rust engine legalActions.
 */

import { useMemo } from "react";
import { hexKey, type HexCoord, type MoveTarget, type ReachableHex } from "@mage-knight/shared";
import type { ExploreTarget } from "../pixi/rendering";
import { findPath } from "../pixi/pathfinding";
import { classifyMoveRisk } from "../moveRiskPreview";
import { PENDING_KIND_FREE_EXPLORE, type ClientGameState, type LegalAction } from "../../../rust/types";
import {
  extractMoveTargets,
  extractExploreTargets,
  extractChallengeTargets,
  extractHexCostReductionTargets,
  extractPursuitMoveTargets,
  extractSecretSiteHexTargets,
  extractUndergroundTravelTargets,
  extractForcePvpRetreatActions,
} from "../../../rust/legalActionUtils";

const DEFAULT_EXPLORE_COST = 2;
const SKILL_BRAEVALAR_FERAL_ALLIES = "braevalar_feral_allies" as const;

interface UseGameBoardSelectorsParams {
  state: ClientGameState | null;
  hoveredHex: HexCoord | null;
  playerPosition: HexCoord | null;
  legalActions?: LegalAction[];
}

interface UseGameBoardSelectorsReturn {
  validMoveTargets: readonly MoveTarget[];
  reachableHexes: readonly ReachableHex[];
  challengeTargetHexes: readonly HexCoord[];
  hexCostReductionTargets: readonly HexCoord[];
  pursuitMoveTargets: readonly HexCoord[];
  undergroundTravelTargets: readonly MoveTarget[];
  secretSiteHexTargets: readonly HexCoord[];
  pvpRetreatTargets: readonly MoveTarget[];
  exploreTargets: ExploreTarget[];
  pathPreview: HexCoord[];
  isPathTerminal: boolean;
  /** Maps hex key "q,r" to the LegalAction for that move. */
  rustMoveActions: Map<string, LegalAction>;
  /** Maps hex key "q,r" to the LegalAction for that explore. */
  rustExploreActions: Map<string, LegalAction>;
  /** Maps hex key "q,r" to the LegalAction for that challenge. */
  rustChallengeActions: Map<string, LegalAction>;
  /** Maps hex key "q,r" to the LegalAction for that hex cost reduction. */
  rustHexCostReductionActions: Map<string, LegalAction>;
  /** Maps hex key "q,r" to the LegalAction for that Pursuit tie-break move. */
  rustPursuitMoveActions: Map<string, LegalAction>;
  /** Maps hex key "q,r" to the LegalAction for that Underground Travel move. */
  rustUndergroundTravelActions: Map<string, LegalAction>;
  /** Maps hex key "q,r" to the LegalAction for that Secret Dungeon/Tomb placement. */
  rustSecretSiteHexActions: Map<string, LegalAction>;
  /** Maps hex key "q,r" to the LegalAction for that PvP forced retreat destination. */
  rustPvpRetreatActions: Map<string, LegalAction>;
}

export interface HexPathPreview {
  readonly path: HexCoord[];
  readonly isTerminal: boolean;
}

/** Pure path preview calculation shared by imperative hover updates and selector callers. */
export function computeHexPathPreview(
  hoveredHex: HexCoord | null,
  playerPosition: HexCoord | null,
  validMoveTargets: readonly MoveTarget[],
  reachableHexes: readonly ReachableHex[],
): HexPathPreview {
  if (!hoveredHex || !playerPosition) {
    return { path: [], isTerminal: false };
  }
  const isAdjacent = validMoveTargets.some(
    (t) => t.hex.q === hoveredHex.q && t.hex.r === hoveredHex.r,
  );
  const isReachable = reachableHexes.some(
    (r) => r.hex.q === hoveredHex.q && r.hex.r === hoveredHex.r,
  );
  if (!isAdjacent && !isReachable) {
    return { path: [], isTerminal: false };
  }
  const path = findPath(playerPosition, hoveredHex, reachableHexes, validMoveTargets);
  if (path.length === 0) {
    return { path, isTerminal: false };
  }
  const endHex = path[path.length - 1];
  if (!endHex) {
    return { path, isTerminal: false };
  }
  const reachable = reachableHexes.find((r) => r.hex.q === endHex.q && r.hex.r === endHex.r);
  const adjacent = validMoveTargets.find((t) => t.hex.q === endHex.q && t.hex.r === endHex.r);
  return { path, isTerminal: Boolean(reachable?.isTerminal || adjacent?.isTerminal) };
}

export function useGameBoardSelectors({
  state,
  hoveredHex,
  playerPosition,
  legalActions = [],
}: UseGameBoardSelectorsParams): UseGameBoardSelectorsReturn {
  // Derive move targets from legalActions
  const moveOptions = useMemo(
    () => extractMoveTargets(legalActions),
    [legalActions]
  );

  const exploreOptions = useMemo(
    () => extractExploreTargets(legalActions),
    [legalActions]
  );

  const challengeOptions = useMemo(
    () => extractChallengeTargets(legalActions),
    [legalActions]
  );

  const hexCostReductionOptions = useMemo(
    () => extractHexCostReductionTargets(legalActions),
    [legalActions]
  );

  const pursuitMoveOptions = useMemo(
    () => extractPursuitMoveTargets(legalActions),
    [legalActions]
  );

  const undergroundTravelOptions = useMemo(
    () => extractUndergroundTravelTargets(legalActions),
    [legalActions]
  );

  const secretSiteHexOptions = useMemo(
    () => extractSecretSiteHexTargets(legalActions),
    [legalActions]
  );

  const pvpRetreatOptions = useMemo(
    () => extractForcePvpRetreatActions(legalActions),
    [legalActions]
  );

  const activePlayer =
    state?.players.find((player) => player.id === state.currentPlayerId) ?? null;

  // Memoized valid move targets (annotated with terminal combat risk so Pixi highlights risky hexes)
  const validMoveTargets = useMemo<readonly MoveTarget[]>(() => {
    return moveOptions.map((opt) => ({
      hex: opt.hex,
      cost: opt.cost,
      isTerminal:
        state && playerPosition
          ? classifyMoveRisk(state, playerPosition, opt.hex, activePlayer?.id ?? null).isTerminal
          : false,
    }));
  }, [moveOptions, state, playerPosition, activePlayer?.id]);

  // TODO: Phase 2 — Rust doesn't provide multi-hop reachability yet
  const reachableHexes = useMemo<readonly ReachableHex[]>(() => {
    return [];
  }, []);

  // Challenge target hexes
  const challengeTargetHexes = useMemo<readonly HexCoord[]>(() => {
    return challengeOptions.map(opt => opt.hex);
  }, [challengeOptions]);

  // Hex cost reduction targets
  const hexCostReductionTargets = useMemo<readonly HexCoord[]>(() => {
    return hexCostReductionOptions.map(opt => opt.coordinate);
  }, [hexCostReductionOptions]);

  // Pursuit tie-break move targets
  const pursuitMoveTargets = useMemo<readonly HexCoord[]>(() => {
    return pursuitMoveOptions.map(opt => opt.target);
  }, [pursuitMoveOptions]);

  const undergroundTravelTargets = useMemo<readonly MoveTarget[]>(() => {
    return undergroundTravelOptions.map(opt => ({
      hex: opt.hex,
      cost: opt.cost,
    }));
  }, [undergroundTravelOptions]);

  const secretSiteHexTargets = useMemo<readonly HexCoord[]>(() => {
    return secretSiteHexOptions.map(opt => opt.coord);
  }, [secretSiteHexOptions]);

  const pvpRetreatTargets = useMemo<readonly MoveTarget[]>(() => {
    return pvpRetreatOptions.map(opt => ({
      hex: opt.destination,
      cost: opt.cost,
    }));
  }, [pvpRetreatOptions]);

  const exploreCost = useMemo(() => {
    if (activePlayer?.pending?.kind === PENDING_KIND_FREE_EXPLORE) {
      return 0;
    }
    if (activePlayer?.skills.includes(SKILL_BRAEVALAR_FERAL_ALLIES)) {
      return 1;
    }
    if (activePlayer && activePlayer.movePoints < DEFAULT_EXPLORE_COST) {
      return Math.max(0, activePlayer.movePoints);
    }
    return DEFAULT_EXPLORE_COST;
  }, [activePlayer]);

  const exploreTargets = useMemo<ExploreTarget[]>(() => {
    return exploreOptions.map((opt) => ({
      coord: opt.targetCenter,
      cost: exploreCost,
    }));
  }, [exploreOptions, exploreCost]);

  // Maps for action dispatch
  const rustMoveActions = useMemo(() => {
    const map = new Map<string, LegalAction>();
    for (const opt of moveOptions) {
      map.set(hexKey(opt.hex), opt.action);
    }
    return map;
  }, [moveOptions]);

  const rustExploreActions = useMemo(() => {
    const map = new Map<string, LegalAction>();
    for (const opt of exploreOptions) {
      map.set(hexKey(opt.targetCenter), opt.action);
    }
    return map;
  }, [exploreOptions]);

  const rustChallengeActions = useMemo(() => {
    const map = new Map<string, LegalAction>();
    for (const opt of challengeOptions) {
      map.set(hexKey(opt.hex), opt.action);
    }
    return map;
  }, [challengeOptions]);

  const rustHexCostReductionActions = useMemo(() => {
    const map = new Map<string, LegalAction>();
    for (const opt of hexCostReductionOptions) {
      map.set(hexKey(opt.coordinate), opt.action);
    }
    return map;
  }, [hexCostReductionOptions]);

  const rustPursuitMoveActions = useMemo(() => {
    const map = new Map<string, LegalAction>();
    for (const opt of pursuitMoveOptions) {
      map.set(hexKey(opt.target), opt.action);
    }
    return map;
  }, [pursuitMoveOptions]);

  const rustUndergroundTravelActions = useMemo(() => {
    const map = new Map<string, LegalAction>();
    for (const opt of undergroundTravelOptions) {
      map.set(hexKey(opt.hex), opt.action);
    }
    return map;
  }, [undergroundTravelOptions]);

  const rustSecretSiteHexActions = useMemo(() => {
    const map = new Map<string, LegalAction>();
    for (const opt of secretSiteHexOptions) {
      map.set(hexKey(opt.coord), opt.action);
    }
    return map;
  }, [secretSiteHexOptions]);

  const rustPvpRetreatActions = useMemo(() => {
    const map = new Map<string, LegalAction>();
    for (const opt of pvpRetreatOptions) {
      map.set(hexKey(opt.destination), opt.action);
    }
    return map;
  }, [pvpRetreatOptions]);

  // Path preview computation
  const pathPreview = useMemo<HexCoord[]>(() => {
    if (!hoveredHex || !playerPosition) return [];

    const isAdjacent = validMoveTargets.some(
      (t) => t.hex.q === hoveredHex.q && t.hex.r === hoveredHex.r
    );
    const isReachable = reachableHexes.some(
      (r) => r.hex.q === hoveredHex.q && r.hex.r === hoveredHex.r
    );

    if (!isAdjacent && !isReachable) return [];

    return findPath(playerPosition, hoveredHex, reachableHexes, validMoveTargets);
  }, [hoveredHex, playerPosition, reachableHexes, validMoveTargets]);

  const isPathTerminal = useMemo(() => {
    if (pathPreview.length === 0) return false;
    const endHex = pathPreview[pathPreview.length - 1];
    if (!endHex) return false;
    const reachable = reachableHexes.find(
      (r) => r.hex.q === endHex.q && r.hex.r === endHex.r
    );
    const adjacent = validMoveTargets.find(
      (t) => t.hex.q === endHex.q && t.hex.r === endHex.r
    );
    return reachable?.isTerminal || adjacent?.isTerminal || false;
  }, [pathPreview, reachableHexes, validMoveTargets]);

  return {
    validMoveTargets,
    reachableHexes,
    challengeTargetHexes,
    hexCostReductionTargets,
    pursuitMoveTargets,
    undergroundTravelTargets,
    secretSiteHexTargets,
    pvpRetreatTargets,
    exploreTargets,
    pathPreview,
    isPathTerminal,
    rustMoveActions,
    rustExploreActions,
    rustChallengeActions,
    rustHexCostReductionActions,
    rustPursuitMoveActions,
    rustUndergroundTravelActions,
    rustSecretSiteHexActions,
    rustPvpRetreatActions,
  };
}
