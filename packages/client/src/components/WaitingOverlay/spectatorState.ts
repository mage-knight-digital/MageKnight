import {
  HERO_NAMES,
  ROUND_PHASE_TACTICS_SELECTION,
  type HeroId,
} from "@mage-knight/shared";
import {
  extractInteractiveCombatColorActions,
  isCooperativeAssaultResponder,
  isVolkareCoopActiveParticipant,
} from "../../rust/legalActionUtils";
import {
  PVP_PHASE_DEFENDER_ATTENDANCE,
  PVP_SUB_PHASE_ASSIGN_DAMAGE,
  PVP_SUB_PHASE_BLOCK,
  VOLKARE_COOP_PHASE_AWAITING_RESPONSES,
  VOLKARE_COOP_PHASE_PROPOSING,
  type ClientGameState,
  type ClientPlayer,
  type LegalAction,
} from "../../rust/types";
import { HERO_COLOR_PALETTE } from "../Setup/heroMeta";

export const SPECTATOR_VIEW_WATCHING = "watching" as const;
export const SPECTATOR_VIEW_MY_HAND = "my-hand" as const;
export type SpectatorViewMode =
  | typeof SPECTATOR_VIEW_WATCHING
  | typeof SPECTATOR_VIEW_MY_HAND;

export interface SpectatorContext {
  readonly isWaiting: boolean;
  readonly isWaitingForOverseer: boolean;
  readonly canSpectateOpponent: boolean;
  readonly activePlayer: ClientPlayer | null;
  readonly heroDisplayName: string;
  readonly heroAccentColor: string | null;
  readonly statusBadge: string | null;
  readonly waitingMessage: string;
  readonly inlineTally: readonly string[];
}

function formatHeroDisplayName(heroId: string | undefined): string {
  if (!heroId) return "Another Player";
  if (heroId in HERO_NAMES) {
    return HERO_NAMES[heroId as HeroId];
  }
  return heroId.charAt(0).toUpperCase() + heroId.slice(1);
}

function buildInlineTally(player: ClientPlayer | null): readonly string[] {
  if (!player) return [];
  const pills: string[] = [];
  if (player.movePoints > 0) pills.push(`Move ${player.movePoints}`);
  if (player.influencePoints > 0) pills.push(`Infl ${player.influencePoints}`);
  if (player.healingPoints > 0) pills.push(`Heal ${player.healingPoints}`);
  const totalAttack =
    player.combatAccumulator.attack.normal +
    player.combatAccumulator.attack.ranged +
    player.combatAccumulator.attack.siege;
  if (totalAttack > 0) pills.push(`Atk ${totalAttack}`);
  if (player.combatAccumulator.block > 0) pills.push(`Blk ${player.combatAccumulator.block}`);
  return pills;
}

/**
 * Derive non-blocking spectator dock status and read-only target player
 * while waiting on another player (or interactive combat overseer).
 */
export function resolveSpectatorContext(
  state: ClientGameState | null,
  myPlayer: ClientPlayer | null,
  isMyTurn: boolean,
  legalActions: LegalAction[],
): SpectatorContext {
  const empty: SpectatorContext = {
    isWaiting: false,
    isWaitingForOverseer: false,
    canSpectateOpponent: false,
    activePlayer: null,
    heroDisplayName: "Another Player",
    heroAccentColor: null,
    statusBadge: null,
    waitingMessage: "",
    inlineTally: [],
  };
  if (!state || state.gameEnded) return empty;

  const interactiveCombat = state.combat?.interactiveCombat;
  const isInteractiveOverseer = extractInteractiveCombatColorActions(legalActions).length > 0;
  const isWaitingForOverseer =
    interactiveCombat?.revealStatus === "awaiting_selection" &&
    legalActions.length === 0;

  const isCoopResponder =
    isCooperativeAssaultResponder(state, myPlayer?.id, legalActions) ||
    isVolkareCoopActiveParticipant(state, myPlayer?.id, legalActions);
  const hasOwnPending =
    (myPlayer?.pending != null && legalActions.length > 0) ||
    isCoopResponder ||
    isInteractiveOverseer;

  const isWaiting = (!isMyTurn || isWaitingForOverseer) && !hasOwnPending;
  if (!isWaiting) return empty;

  const activePlayer =
    state.players.find((player) => player.id === state.currentPlayerId) ?? null;
  const rawHero = activePlayer?.hero ?? "another player";
  const heroDisplayName = formatHeroDisplayName(activePlayer?.hero);
  const heroAccentColor =
    activePlayer && activePlayer.hero in HERO_COLOR_PALETTE
      ? HERO_COLOR_PALETTE[activePlayer.hero as HeroId].shieldHex
      : null;

  const overseerPlayer = interactiveCombat
    ? state.players.find((player) => player.id === interactiveCombat.overseerId)
    : undefined;
  const overseerName = overseerPlayer?.hero ?? "the overseer";

  const pvp = state.pvpCombat;
  const pvpMessage = pvp
    ? pvp.phase === PVP_PHASE_DEFENDER_ATTENDANCE
      ? `Waiting for ${rawHero} to choose Defender Attendance...`
      : pvp.subPhase === PVP_SUB_PHASE_BLOCK
        ? `Waiting for ${rawHero} to block in PvP combat...`
        : pvp.subPhase === PVP_SUB_PHASE_ASSIGN_DAMAGE
          ? `Waiting for ${rawHero} to assign PvP damage...`
          : `Waiting for ${rawHero} to declare a PvP attack...`
    : null;

  const waitingMessage = isWaitingForOverseer
    ? `Waiting for ${overseerName} to select interactive combat die...`
    : pvpMessage
      ? pvpMessage
      : state.pendingCooperativeAssault
        ? "Waiting for cooperative assault responses..."
        : state.pendingVolkareCoop
          ? state.pendingVolkareCoop.phase === VOLKARE_COOP_PHASE_PROPOSING
            ? "Waiting for Volkare defense split proposal..."
            : state.pendingVolkareCoop.phase === VOLKARE_COOP_PHASE_AWAITING_RESPONSES
              ? "Waiting for Volkare cooperative responses..."
              : `Waiting for ${rawHero}'s Volkare cooperative battle...`
          : state.cooperativeAssault
            ? `Waiting for ${rawHero}'s cooperative city assault...`
            : `Waiting for ${rawHero}'s turn...`;

  const statusBadge = isWaitingForOverseer
    ? "Overseer Die"
    : pvp
      ? "PvP"
      : state.pendingCooperativeAssault || state.cooperativeAssault
        ? "Co-op Assault"
        : state.pendingVolkareCoop
          ? "Volkare Co-op"
          : state.combat
            ? "Combat"
            : state.roundPhase === ROUND_PHASE_TACTICS_SELECTION
              ? "Choosing Tactic"
              : null;

  const canSpectateOpponent =
    activePlayer !== null && activePlayer.id !== myPlayer?.id;

  return {
    isWaiting: true,
    isWaitingForOverseer,
    canSpectateOpponent,
    activePlayer,
    heroDisplayName,
    heroAccentColor,
    statusBadge,
    waitingMessage,
    inlineTally: buildInlineTally(activePlayer),
  };
}
