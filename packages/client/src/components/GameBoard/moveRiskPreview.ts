/**
 * Pure pre-move risk classification and canonical Day/Night terrain movement costs.
 *
 * Single source of truth shared by:
 * - `useGameBoardSelectors` (populates `MoveTarget.isTerminal` for Pixi risk styling)
 * - `HexTooltip` / `PixiHexGrid` (surfaces terrain costs + provocation / assault warnings)
 * - `HotkeyHelp` (displays the canonical Day / Night Terrain Cost Key)
 */

import {
  ENEMIES,
  formatEntityName,
  getAllNeighbors,
  hexKey,
  RECRUIT_SITE_CITY,
  RECRUIT_SITE_KEEP,
  RECRUIT_SITE_MAGE_TOWER,
  TERRAIN_DESERT,
  TERRAIN_FOREST,
  TERRAIN_HILLS,
  TERRAIN_LAKE,
  TERRAIN_MOUNTAIN,
  TERRAIN_OCEAN,
  TERRAIN_PLAINS,
  TERRAIN_SWAMP,
  TERRAIN_WASTELAND,
  TIME_OF_DAY_NIGHT,
  type EnemyId,
  type HexCoord,
  type Terrain,
} from "@mage-knight/shared";
import type { ClientGameState, ClientHexEnemy, ClientHexState } from "../../rust/types";
import { tokenIdToEnemyId } from "../../assets/assetPaths";
import { resolveMegapolisAnchorHex } from "../SitePanel/sitePresentation";
import { hasWallBetween } from "./pixi/rendering/walls";

export interface TerrainMoveCostInfo {
  readonly terrain: Terrain;
  readonly label: string;
  readonly dayCost: number | null;
  readonly nightCost: number | null;
  readonly isImpassable: boolean;
  readonly differsByTimeOfDay: boolean;
}

const TERRAIN_COSTS: Readonly<Record<Terrain, TerrainMoveCostInfo>> = {
  [TERRAIN_PLAINS]: {
    terrain: TERRAIN_PLAINS,
    label: "Plains",
    dayCost: 2,
    nightCost: 2,
    isImpassable: false,
    differsByTimeOfDay: false,
  },
  [TERRAIN_HILLS]: {
    terrain: TERRAIN_HILLS,
    label: "Hills",
    dayCost: 3,
    nightCost: 3,
    isImpassable: false,
    differsByTimeOfDay: false,
  },
  [TERRAIN_FOREST]: {
    terrain: TERRAIN_FOREST,
    label: "Forest",
    dayCost: 3,
    nightCost: 5,
    isImpassable: false,
    differsByTimeOfDay: true,
  },
  [TERRAIN_WASTELAND]: {
    terrain: TERRAIN_WASTELAND,
    label: "Wasteland",
    dayCost: 4,
    nightCost: 4,
    isImpassable: false,
    differsByTimeOfDay: false,
  },
  [TERRAIN_DESERT]: {
    terrain: TERRAIN_DESERT,
    label: "Desert",
    dayCost: 5,
    nightCost: 3,
    isImpassable: false,
    differsByTimeOfDay: true,
  },
  [TERRAIN_SWAMP]: {
    terrain: TERRAIN_SWAMP,
    label: "Swamp",
    dayCost: 5,
    nightCost: 5,
    isImpassable: false,
    differsByTimeOfDay: false,
  },
  [TERRAIN_LAKE]: {
    terrain: TERRAIN_LAKE,
    label: "Lake",
    dayCost: null,
    nightCost: null,
    isImpassable: true,
    differsByTimeOfDay: false,
  },
  [TERRAIN_MOUNTAIN]: {
    terrain: TERRAIN_MOUNTAIN,
    label: "Mountain",
    dayCost: null,
    nightCost: null,
    isImpassable: true,
    differsByTimeOfDay: false,
  },
  [TERRAIN_OCEAN]: {
    terrain: TERRAIN_OCEAN,
    label: "Ocean",
    dayCost: null,
    nightCost: null,
    isImpassable: true,
    differsByTimeOfDay: false,
  },
};

/** Ordered canonical list of playable tabletop terrain costs for the Terrain & Keys dialog. */
export const TERRAIN_COST_TABLE: readonly TerrainMoveCostInfo[] = [
  TERRAIN_COSTS[TERRAIN_PLAINS],
  TERRAIN_COSTS[TERRAIN_HILLS],
  TERRAIN_COSTS[TERRAIN_FOREST],
  TERRAIN_COSTS[TERRAIN_WASTELAND],
  TERRAIN_COSTS[TERRAIN_DESERT],
  TERRAIN_COSTS[TERRAIN_SWAMP],
  TERRAIN_COSTS[TERRAIN_LAKE],
  TERRAIN_COSTS[TERRAIN_MOUNTAIN],
];

export function getBaseTerrainCosts(terrain: Terrain): TerrainMoveCostInfo {
  return TERRAIN_COSTS[terrain];
}

export interface ProvokedRampagingGroup {
  readonly hex: HexCoord;
  readonly enemyNames: readonly string[];
  readonly hasUnrevealed: boolean;
}

export interface MoveRiskPreview {
  /** True when entering `toCoord` triggers forced combat (rampaging provocation or fortified assault). */
  readonly isTerminal: boolean;
  readonly provokedEnemies: readonly ProvokedRampagingGroup[];
  readonly isFortifiedAssault: boolean;
  readonly assaultSiteLabel: string | null;
  readonly reputationLoss: number;
  readonly revealsAtNight: boolean;
  readonly crossesWall: boolean;
  /** Concise primary alert headline for HexTooltip (null when no forced combat risk). */
  readonly headline: string | null;
  /** Optional secondary detail line (e.g., Night reveal or combined provocation). */
  readonly detail: string | null;
}

const EMPTY_MOVE_RISK: MoveRiskPreview = {
  isTerminal: false,
  provokedEnemies: [],
  isFortifiedAssault: false,
  assaultSiteLabel: null,
  reputationLoss: 0,
  revealsAtNight: false,
  crossesWall: false,
  headline: null,
  detail: null,
};

function formatEnemyLabel(enemy: ClientHexEnemy): string {
  if (!enemy.isRevealed || !enemy.tokenId) return "Unrevealed enemy";
  const enemyId = tokenIdToEnemyId(enemy.tokenId);
  const def = ENEMIES[enemyId as EnemyId];
  return def?.name ?? formatEntityName(enemyId);
}

function getAssaultSiteLabel(hex: ClientHexState): string | null {
  const site = hex.site;
  if (!site) return null;
  if (site.siteType === RECRUIT_SITE_KEEP) return "Keep";
  if (site.siteType === RECRUIT_SITE_MAGE_TOWER) return "Mage Tower";
  if (site.siteType === RECRUIT_SITE_CITY) return "City";
  return null;
}

function formatNameList(names: readonly string[]): string {
  if (names.length === 0) return "Rampaging enemies";
  if (names.length === 1) return names[0] ?? "Rampaging enemy";
  if (names.length === 2) return `${names[0]} and ${names[1]}`;
  return `${names.slice(0, -1).join(", ")}, and ${names[names.length - 1]}`;
}

/**
 * Classify pre-move combat & reputation risks when moving from `fromCoord` to `toCoord`.
 *
 * Covers:
 * 1. Rampaging enemy provocation: moving between two hexes that are BOTH adjacent (distance 1)
 *    to any revealed hex containing active rampaging enemies (`rampagingEnemies.length > 0 && enemies.length > 0`).
 * 2. Fortified site assault: moving into an unconquered, non-destroyed Keep, Mage Tower, or City
 *    (or an opponent-owned Keep), costing -1 Reputation and initiating fortified combat.
 * 3. Wall crossing between `fromCoord` and `toCoord` (Lost Legion).
 */
export function classifyMoveRisk(
  state: Pick<ClientGameState, "map" | "timeOfDay">,
  fromCoord: HexCoord,
  toCoord: HexCoord,
  localPlayerId?: string | null,
): MoveRiskPreview {
  const fromKey = hexKey(fromCoord);
  const toKey = hexKey(toCoord);
  if (fromKey === toKey) return EMPTY_MOVE_RISK;

  const fromNeighbors = getAllNeighbors(fromCoord);
  const fromNeighborKeys = new Set(fromNeighbors.map((n) => hexKey(n)));
  const isAdjacentStep = fromNeighborKeys.has(toKey);

  // 1. Rampaging provocation: any hex adjacent to BOTH fromCoord and toCoord with live rampaging enemies
  const provokedEnemies: ProvokedRampagingGroup[] = [];
  if (isAdjacentStep) {
    for (const neighbor of getAllNeighbors(toCoord)) {
      const nKey = hexKey(neighbor);
      if (!fromNeighborKeys.has(nKey)) continue;
      const candidate = state.map.hexes[nKey];
      if (!candidate) continue;
      if (candidate.rampagingEnemies.length === 0 || candidate.enemies.length === 0) continue;
      provokedEnemies.push({
        hex: candidate.coord,
        enemyNames: candidate.enemies.map(formatEnemyLabel),
        hasUnrevealed: candidate.enemies.some((enemy) => !enemy.isRevealed),
      });
    }
  }

  // 2. Fortified site assault (resolving Megapolis secondary hexes to their anchor city hex)
  const rawToHex = state.map.hexes[toKey] ?? null;
  const resolvedToHex = rawToHex ? resolveMegapolisAnchorHex(rawToHex, state.map.hexes) : null;
  const site = resolvedToHex?.site ?? null;
  const assaultSiteLabel = resolvedToHex ? getAssaultSiteLabel(resolvedToHex) : null;
  const isHostileOwnedKeep =
    site?.siteType === RECRUIT_SITE_KEEP &&
    site.isConquered &&
    !site.isDestroyed &&
    site.owner != null &&
    localPlayerId != null &&
    site.owner !== localPlayerId;
  const isUnconqueredFortifiedSite =
    assaultSiteLabel !== null && site !== null && !site.isConquered && !site.isDestroyed;
  const isFortifiedAssault = isUnconqueredFortifiedSite || isHostileOwnedKeep;
  const reputationLoss = isFortifiedAssault ? 1 : 0;
  const revealsAtNight =
    isFortifiedAssault &&
    state.timeOfDay === TIME_OF_DAY_NIGHT &&
    Boolean(resolvedToHex?.enemies.some((enemy) => !enemy.isRevealed));

  // 3. Wall crossing
  const crossesWall = hasWallBetween(state.map.walls, fromCoord, toCoord);

  const isTerminal = provokedEnemies.length > 0 || isFortifiedAssault;
  if (!isTerminal) {
    return {
      ...EMPTY_MOVE_RISK,
      crossesWall,
    };
  }

  const allProvokedNames = provokedEnemies.flatMap((group) => group.enemyNames);
  let headline: string;
  const details: string[] = [];

  if (isFortifiedAssault) {
    headline = `Assault ${assaultSiteLabel ?? "site"}: costs 1 Reputation and starts fortified combat`;
    if (provokedEnemies.length > 0) {
      details.push(`Also provokes ${formatNameList(allProvokedNames)} into combat.`);
    }
    if (revealsAtNight) {
      details.push("Unrevealed garrison reveals when you enter at Night.");
    }
  } else {
    headline = `Provokes ${formatNameList(allProvokedNames)} into combat`;
  }

  if (crossesWall) {
    details.push("Crossing this wall fortifies defending enemies.");
  }

  return {
    isTerminal,
    provokedEnemies,
    isFortifiedAssault,
    assaultSiteLabel,
    reputationLoss,
    revealsAtNight,
    crossesWall,
    headline,
    detail: details.length > 0 ? details.join(" ") : null,
  };
}
