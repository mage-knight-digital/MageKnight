import { HERO_NAMES, formatEntityName, getUnit, hexKey } from "@mage-knight/shared";
import { formatUnitDisplayName } from "../../rust/legalActionUtils";
import {
  CARD_BANNER_OF_FORTITUDE,
  PVP_PHASE_MELEE,
  PVP_PHASE_RANGED_SIEGE,
  PVP_SUB_PHASE_ASSIGN_DAMAGE,
  PVP_SUB_PHASE_BLOCK,
  SITE_TYPE_KEEP,
  SITE_TYPE_MAGE_TOWER,
  type ClientGameState,
  type ClientPlayer,
  type ClientPlayerUnit,
  type ClientPvpCombatState,
  type ClientPvpUnitStats,
  type ElementalValues,
  type PvpCombatPhase,
  type PvpSubPhase,
} from "../../rust/types";

export const ELEMENT_LABELS: readonly (readonly [keyof ElementalValues, string])[] = [
  ["physical", "Physical"],
  ["fire", "Fire"],
  ["ice", "Ice"],
  ["coldFire", "Cold Fire"],
];

export function formatPlayerHeroName(
  players: readonly ClientPlayer[],
  playerId: string | undefined,
): string {
  if (!playerId) return "Unknown Hero";
  const player = players.find((p) => p.id === playerId);
  if (!player) return formatEntityName(playerId);
  return HERO_NAMES[player.hero] ?? formatEntityName(player.hero);
}

export function getPvpRoles(pvp: ClientPvpCombatState): {
  readonly attackerId: string;
  readonly blockerId: string;
} {
  const attackerId = pvp.currentAttackerId ?? pvp.aggressorId;
  const blockerId = attackerId === pvp.aggressorId ? pvp.defenderId : pvp.aggressorId;
  return { attackerId, blockerId };
}

export function getPvpOpponent(
  state: ClientGameState | null,
  pvp: ClientPvpCombatState,
  myPlayerId: string | undefined,
): ClientPlayer | undefined {
  if (!state) return undefined;
  const oppId = myPlayerId === pvp.aggressorId ? pvp.defenderId : pvp.aggressorId;
  return state.players.find((p) => p.id === oppId);
}

export function formatPvpPhaseLabel(phase: PvpCombatPhase): string {
  if (phase === PVP_PHASE_RANGED_SIEGE) return "Ranged & Siege";
  if (phase === PVP_PHASE_MELEE) return "Melee";
  return "Defender Attendance";
}

export function formatPvpSubPhaseLabel(subPhase: PvpSubPhase): string {
  if (subPhase === PVP_SUB_PHASE_BLOCK) return "Block";
  if (subPhase === PVP_SUB_PHASE_ASSIGN_DAMAGE) return "Assign Damage";
  return "Attack";
}

export function formatElementalParts(elements: ElementalValues): readonly {
  readonly key: keyof ElementalValues;
  readonly label: string;
  readonly value: number;
}[] {
  return ELEMENT_LABELS.flatMap(([key, label]) =>
    elements[key] > 0 ? [{ key, label, value: elements[key] }] : [],
  );
}

export function getUnitDisplayInfo(
  unit: ClientPlayerUnit,
  stats: ClientPvpUnitStats | undefined,
): {
  readonly name: string;
  readonly printedArmor: number;
  readonly effectiveArmor: number;
  readonly isArmorModified: boolean;
  readonly resistances: readonly string[];
  readonly damageCost: number | undefined;
} {
  const def = getUnit(unit.unitId);
  const printedArmor = def?.armor ?? 0;
  const effectiveArmor = stats?.effectiveArmor ?? printedArmor;
  const resistances = stats?.effectiveResistances ?? def?.resistances ?? [];
  return {
    name: formatUnitDisplayName(unit.unitId),
    printedArmor,
    effectiveArmor,
    isArmorModified: effectiveArmor !== printedArmor,
    resistances,
    damageCost: stats?.damageCost,
  };
}

export function formatResistanceList(resistances: readonly string[]): string {
  return resistances.map((r) => formatEntityName(r)).join(", ");
}

export function formatFortifiedSiteLabel(state: ClientGameState | null, pvp: ClientPvpCombatState): string {
  const hex = state?.map.hexes[hexKey(pvp.combatHexCoord)];
  const siteType = hex?.site?.siteType;
  if (siteType === SITE_TYPE_MAGE_TOWER) return "Mage Tower (Fortified)";
  if (siteType === SITE_TYPE_KEEP) return "Keep (Fortified)";
  return "Fortified Site";
}

export function hasBannerOfFortitude(
  player: ClientPlayer | undefined,
  unitInstanceId: string,
): boolean {
  if (!player) return false;
  return player.attachedBanners.some(
    (b) =>
      b.unitInstanceId === unitInstanceId &&
      b.bannerId === CARD_BANNER_OF_FORTITUDE &&
      !b.isUsedThisRound,
  );
}
