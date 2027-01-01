import {
  ALL_MANA_COLORS,
  CUSTOM_MAP_SHAPES,
  DAY_NIGHT_MODE_ALL_DAY,
  DAY_NIGHT_MODE_ALL_NIGHT,
  DAY_NIGHT_MODE_CUSTOM,
  DAY_NIGHT_MODE_DARKNESS_IS_COMING,
  DAY_NIGHT_MODE_NIGHT_ARRIVAL,
  DAY_NIGHT_MODE_STANDARD,
  ELEMENT_FIRE,
  ELEMENT_ICE,
  ELEMENT_PHYSICAL,
  MAP_SHAPE_OPEN,
  RAMPAGE_VARIANT_MORE_RAMPAGE,
  RAMPAGE_VARIANT_NONE,
  RAMPAGE_VARIANT_RAMPAGE,
  TEAM_A,
  TEAM_B,
  TIME_OF_DAY_DAY,
  TIME_OF_DAY_NIGHT,
  isValidCityLevel,
  isValidHigherLevel,
  isValidHigherLevelInfluencePerLevel,
  isEnvyAndPityVariant,
  isMagicalSealsVariant,
  isValidMegapolisConfig,
  type ManaColor,
  type MegapolisConfig,
} from "@mage-knight/shared";
import { LOBBY_STATUS_LOBBY, LOBBY_STATUS_STARTED } from "./onlineRoomApi";
import {
  ACTION_ASSIGN_PVP_DAMAGE_TO_UNIT,
  ACTION_BID_HERO_AUCTION,
  ACTION_CHOOSE_PVP_ATTENDANCE,
  ACTION_DISCARD_FACTION_TOKEN_FOR_BONUS,
  ACTION_FORCE_PVP_RETREAT,
  ACTION_INITIATE_PVP,
  ACTION_PICK_AUCTION_HERO,
  ACTION_PROPOSE_COOPERATIVE_ASSAULT,
  ACTION_PROPOSE_VOLKARE_COOP,
  ACTION_REMOVE_MAGICAL_SEAL,
  ACTION_RESOLVE_GHOSTLY_ATTACK,
  ACTION_RESOLVE_PITY_WOUND,
  ACTION_RESOLVE_VOLKARE_ATTACK,
  ACTION_RESPOND_TO_COOPERATIVE_PROPOSAL,
  ACTION_RESPOND_TO_VOLKARE_COOP,
  ACTION_SELECT_INTERACTIVE_COMBAT_COLOR,
  ACTION_STEAL_PVP_ARTIFACT,
  ACTION_USE_FACTION_TOKEN,
  FACTION_TOKEN_BONUS_FAME,
  FACTION_TOKEN_BONUS_INFLUENCE,
  PVP_ARTIFACT_LOCATION_DISCARD,
  PVP_ARTIFACT_LOCATION_PLAY_AREA,
  PVP_ARTIFACT_LOCATION_WOUNDED_UNIT,
  PVP_ATTENDANCE_FULL,
  PVP_ATTENDANCE_PARTIAL,
  PVP_PHASE_DEFENDER_ATTENDANCE,
  PVP_PHASE_MELEE,
  PVP_PHASE_RANGED_SIEGE,
  PVP_SUB_PHASE_ASSIGN_DAMAGE,
  PVP_SUB_PHASE_ATTACK,
  PVP_SUB_PHASE_BLOCK,
  GHOSTLY_ATTACK_FULL_TURN,
  GHOSTLY_ATTACK_LIMITED,
  VOLKARE_ATTACK_FLEE,
  VOLKARE_ATTACK_FULL_TURN,
  VOLKARE_ATTACK_LIMITED,
  MAX_CUSTOM_DAY_NIGHT_PATTERN_LEN,
  SERVER_MSG_ERROR,
  SERVER_MSG_GAME_STARTED,
  SERVER_MSG_HELLO,
  SERVER_MSG_LOBBY_UPDATE,
  SERVER_MSG_LOCAL_SESSION_CREATED,
  SERVER_MSG_PONG,
  SERVER_MSG_SESSION_JOINED,
  SERVER_MSG_STATE_UPDATE,
  type LegalAction,
  type ServerMessage,
} from "./types";

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

function isId(value: unknown): value is string {
  return typeof value === "string" && value.length > 0;
}

function isIdArray(value: unknown): boolean {
  return Array.isArray(value) && value.every(isId);
}

export function isClientOffers(value: unknown): boolean {
  return (
    isRecord(value) &&
    isIdArray(value["units"]) &&
    isIdArray(value["advancedActions"]) &&
    isIdArray(value["spells"]) &&
    isIdArray(value["monasteryAdvancedActions"])
  );
}

function isClientRuinsToken(value: unknown): boolean {
  if (value === null) return true;
  if (!isRecord(value) || typeof value["isRevealed"] !== "boolean") return false;
  return value["isRevealed"] ? isId(value["tokenId"]) : value["tokenId"] === null;
}

export function isClientMap(value: unknown): boolean {
  if (!isRecord(value) || !isRecord(value["hexes"]) || !Array.isArray(value["tiles"])) {
    return false;
  }
  return Object.values(value["hexes"]).every(
    (hex) => isRecord(hex) && isClientRuinsToken(hex["ruinsToken"])
  );
}

function isCounter(value: unknown): value is number {
  return typeof value === "number" && Number.isSafeInteger(value) && value >= 0;
}

function isHexCoord(value: unknown): boolean {
  return isRecord(value) &&
    typeof value["q"] === "number" && Number.isSafeInteger(value["q"]) &&
    typeof value["r"] === "number" && Number.isSafeInteger(value["r"]);
}

function isTimeOfDay(value: unknown): boolean {
  return value === TIME_OF_DAY_DAY || value === TIME_OF_DAY_NIGHT;
}

function isDayNightSequence(value: unknown): boolean {
  if (!isRecord(value)) return false;
  switch (value["mode"]) {
    case DAY_NIGHT_MODE_STANDARD:
    case DAY_NIGHT_MODE_ALL_DAY:
    case DAY_NIGHT_MODE_ALL_NIGHT:
    case DAY_NIGHT_MODE_DARKNESS_IS_COMING:
      return true;
    case DAY_NIGHT_MODE_NIGHT_ARRIVAL:
      return typeof value["rerollInitialMana"] === "boolean";
    case DAY_NIGHT_MODE_CUSTOM:
      return (
        Array.isArray(value["pattern"]) &&
        value["pattern"].length > 0 &&
        value["pattern"].length <= MAX_CUSTOM_DAY_NIGHT_PATTERN_LEN &&
        value["pattern"].every(isTimeOfDay)
      );
    default:
      return false;
  }
}

function isCompetitiveVariantsConfig(value: unknown): boolean {
  if (!isRecord(value)) return false;
  const seals = value["magicalSeals"];
  const ghostly = value["ghostlyAttacks"];
  const envyAndPity = value["envyAndPity"];
  return (
    (seals === undefined || seals === null || isMagicalSealsVariant(seals)) &&
    (ghostly === undefined || typeof ghostly === "boolean") &&
    (envyAndPity === undefined || envyAndPity === null || isEnvyAndPityVariant(envyAndPity))
  );
}

function isQueuedGhostlyAttack(entry: unknown): boolean {
  return (
    isRecord(entry) &&
    isId(entry["playerId"]) &&
    Array.isArray(entry["enemyIds"]) &&
    entry["enemyIds"].every(isId) &&
    Array.isArray(entry["tokenIds"]) &&
    entry["tokenIds"].every(isId)
  );
}

function isGhostlyAttacksState(value: unknown): boolean {
  if (!isRecord(value)) return false;
  const queued = value["queuedAttacks"];
  const pending = value["pendingAttack"];
  return (
    typeof value["hasBrownToken"] === "boolean" &&
    typeof value["hasRedToken"] === "boolean" &&
    Array.isArray(queued) &&
    queued.every(isQueuedGhostlyAttack) &&
    (pending === undefined || isQueuedGhostlyAttack(pending))
  );
}

function isHeroAuctionSubPhase(value: unknown): boolean {
  return value === "picking" || value === "challengeCheck" || value === "bidding";
}

function isHeroAuctionState(value: unknown): boolean {
  if (!isRecord(value)) return false;
  return (
    Array.isArray(value["selectionOrder"]) &&
    value["selectionOrder"].every(isId) &&
    Array.isArray(value["availableHeroes"]) &&
    value["availableHeroes"].every(isId) &&
    Array.isArray(value["assignments"]) &&
    value["assignments"].every(
      (entry) =>
        isRecord(entry) &&
        isId(entry["playerId"]) &&
        isId(entry["hero"]) &&
        isCounter(entry["famePaid"])
    ) &&
    isHeroAuctionSubPhase(value["subPhase"]) &&
    isId(value["pickerId"]) &&
    (value["nominatedHero"] === null || isId(value["nominatedHero"])) &&
    (value["highestBidder"] === null || isId(value["highestBidder"])) &&
    isCounter(value["highestBid"]) &&
    (value["currentActorId"] === null || isId(value["currentActorId"])) &&
    (value["minBid"] === null || isCounter(value["minBid"])) &&
    typeof value["canMatch"] === "boolean"
  );
}

function isManaColorValue(value: unknown): value is ManaColor {
  return typeof value === "string" && (ALL_MANA_COLORS as readonly string[]).includes(value);
}

function isMagicalSeal(value: unknown): boolean {
  return (
    isRecord(value) &&
    isCounter(value["row"]) &&
    value["row"] >= 1 &&
    isCounter(value["threshold"]) &&
    isManaColorValue(value["color"])
  );
}

function isClientFactionToken(value: unknown): boolean {
  return (
    isRecord(value) &&
    isId(value["tokenId"]) &&
    typeof value["acquiredThisTurn"] === "boolean"
  );
}

function isCustomMapConfig(value: unknown): boolean {
  if (!isRecord(value)) return false;
  const shape = value["mapShape"];
  if (
    shape !== undefined &&
    shape !== null &&
    !(
      typeof shape === "string" &&
      ((CUSTOM_MAP_SHAPES as readonly string[]).includes(shape) || shape === MAP_SHAPE_OPEN)
    )
  ) {
    return false;
  }
  for (const key of ["countrysideTileCount", "coreTileCount", "cityTileCount"] as const) {
    const count = value[key];
    if (count !== undefined && count !== null && !isCounter(count)) {
      return false;
    }
  }
  return true;
}

function isTeam(value: unknown): boolean {
  return value === TEAM_A || value === TEAM_B;
}

function isFriendlyGameVariants(value: unknown): boolean {
  return (
    isRecord(value) &&
    typeof value["noInteractiveSpells"] === "boolean" &&
    typeof value["noInteractiveSkills"] === "boolean" &&
    typeof value["noPvpCombat"] === "boolean" &&
    typeof value["friendlyMana"] === "boolean"
  );
}

function isRampageVariant(value: unknown): boolean {
  return (
    value === RAMPAGE_VARIANT_NONE ||
    value === RAMPAGE_VARIANT_RAMPAGE ||
    value === RAMPAGE_VARIANT_MORE_RAMPAGE
  );
}

function isClientActionUpgradesState(value: unknown): boolean {
  if (!isRecord(value)) return false;
  return (
    Array.isArray(value["displayedAas"]) &&
    value["displayedAas"].every(isId) &&
    Array.isArray(value["remainingPickOrder"]) &&
    value["remainingPickOrder"].every(isId) &&
    Array.isArray(value["scores"]) &&
    value["scores"].every(
      (row) =>
        isRecord(row) &&
        isId(row["playerId"]) &&
        typeof row["score"] === "number" &&
        typeof row["fame"] === "number" &&
        typeof row["level"] === "number" &&
        typeof row["levelBonus"] === "number"
    )
  );
}

function isLobby(value: unknown): boolean {
  return isRecord(value) &&
    isId(value["gameId"]) &&
    isId(value["scenarioId"]) &&
    (value["status"] === LOBBY_STATUS_LOBBY || value["status"] === LOBBY_STATUS_STARTED) &&
    Array.isArray(value["slots"]) &&
    value["playerCount"] === value["slots"].length &&
    (value["dayNightSequence"] === undefined || isDayNightSequence(value["dayNightSequence"])) &&
    (value["balancedDevelopment"] === undefined || typeof value["balancedDevelopment"] === "boolean") &&
    (value["randomCities"] === undefined || typeof value["randomCities"] === "boolean") &&
    (value["randomTileOrientation"] === undefined ||
      typeof value["randomTileOrientation"] === "boolean") &&
    (value["ambushVariant"] === undefined || typeof value["ambushVariant"] === "boolean") &&
    (value["pursuitVariant"] === undefined || typeof value["pursuitVariant"] === "boolean") &&
    (value["actionUpgrades"] === undefined || typeof value["actionUpgrades"] === "boolean") &&
    (value["rampageVariant"] === undefined || isRampageVariant(value["rampageVariant"])) &&
    (value["draftAtStart"] === undefined || typeof value["draftAtStart"] === "boolean") &&
    (value["interactiveCombatEnabled"] === undefined ||
      typeof value["interactiveCombatEnabled"] === "boolean") &&
    (value["cityLevel"] === undefined ||
      (typeof value["cityLevel"] === "number" && isValidCityLevel(value["cityLevel"]))) &&
    (value["startingLevel"] === undefined ||
      (typeof value["startingLevel"] === "number" && isValidHigherLevel(value["startingLevel"]))) &&
    (value["higherLevelInfluencePerLevel"] === undefined ||
      (typeof value["higherLevelInfluencePerLevel"] === "number" &&
        isValidHigherLevelInfluencePerLevel(value["higherLevelInfluencePerLevel"]))) &&
    (value["higherLevelInfluencePerLevel"] === undefined || value["startingLevel"] !== undefined) &&
    (value["volkareCombatLevel"] === undefined ||
      value["volkareCombatLevel"] === "daring" ||
      value["volkareCombatLevel"] === "heroic" ||
      value["volkareCombatLevel"] === "legendary") &&
    (value["volkareRaceLevel"] === undefined ||
      value["volkareRaceLevel"] === "fair" ||
      value["volkareRaceLevel"] === "tight" ||
      value["volkareRaceLevel"] === "thrilling") &&
    (value["variants"] === undefined || isCompetitiveVariantsConfig(value["variants"])) &&
    (value["auctionHeroes"] === undefined || typeof value["auctionHeroes"] === "boolean") &&
    (value["friendlyVariants"] === undefined ||
      isFriendlyGameVariants(value["friendlyVariants"])) &&
    (value["megapolis"] === undefined ||
      (isRecord(value["megapolis"]) &&
        typeof value["megapolis"]["count"] === "number" &&
        typeof value["megapolis"]["level"] === "number" &&
        (value["megapolis"]["secondLevel"] === undefined ||
          typeof value["megapolis"]["secondLevel"] === "number") &&
        isValidMegapolisConfig(value["megapolis"] as unknown as MegapolisConfig))) &&
    (value["customMap"] === undefined || isCustomMapConfig(value["customMap"])) &&
    value["slots"].every((slot: unknown) =>
      isRecord(slot) &&
      (slot["playerId"] === null || isId(slot["playerId"])) &&
      (slot["heroId"] === null || isId(slot["heroId"])) &&
      (slot["team"] === undefined || isTeam(slot["team"])) &&
      (slot["teamConfirmed"] === undefined || typeof slot["teamConfirmed"] === "boolean") &&
      typeof slot["ready"] === "boolean"
    );
}

export function isCooperativeProposal(value: unknown): boolean {
  if (!isRecord(value)) return false;
  const {
    initiatorId,
    initiatorIdx,
    hexCoord,
    cityColor,
    invitedPlayerIds,
    invitedPlayerIdxs,
    distribution,
    acceptedPlayerIds,
    acceptedPlayerIdxs,
  } = value;
  return isId(initiatorId) &&
    isCounter(initiatorIdx) &&
    isHexCoord(hexCoord) &&
    (cityColor === undefined || isId(cityColor)) &&
    Array.isArray(invitedPlayerIds) && invitedPlayerIds.every(isId) &&
    Array.isArray(invitedPlayerIdxs) && invitedPlayerIdxs.every(isCounter) &&
    Array.isArray(distribution) &&
    distribution.every((entry: unknown) =>
      isRecord(entry) &&
      isId(entry["playerId"]) &&
      isCounter(entry["playerIdx"]) &&
      isCounter(entry["enemyCount"])
    ) &&
    Array.isArray(acceptedPlayerIds) && acceptedPlayerIds.every(isId) &&
    Array.isArray(acceptedPlayerIdxs) && acceptedPlayerIdxs.every(isCounter);
}

export function isCooperativeAssaultState(value: unknown): boolean {
  if (!isRecord(value)) return false;
  const { cityCoord, participants, activeParticipantId, challengedRampagingHexes } = value;
  return isHexCoord(cityCoord) &&
    Array.isArray(participants) && participants.every(isId) &&
    (activeParticipantId === undefined || isId(activeParticipantId)) &&
    (challengedRampagingHexes === undefined ||
      (Array.isArray(challengedRampagingHexes) && challengedRampagingHexes.every(isHexCoord)));
}

export function isCombatUnitRestrictionFields(value: Record<string, unknown>): boolean {
  const { unitsAllowed, allowedUnitInstanceId, disallowedUnitInstanceIds } = value;
  if (unitsAllowed !== undefined && typeof unitsAllowed !== "boolean") {
    return false;
  }
  if (allowedUnitInstanceId !== undefined && !isId(allowedUnitInstanceId)) {
    return false;
  }
  if (
    disallowedUnitInstanceIds !== undefined &&
    !(Array.isArray(disallowedUnitInstanceIds) && disallowedUnitInstanceIds.every(isId))
  ) {
    return false;
  }
  return true;
}

export function isCombatCooperativeFields(value: Record<string, unknown>): boolean {
  const { cooperativeParticipants, activeCooperativeParticipantId, enemyAssignments } = value;
  if (
    cooperativeParticipants !== undefined &&
    !(Array.isArray(cooperativeParticipants) && cooperativeParticipants.every(isId))
  ) {
    return false;
  }
  if (activeCooperativeParticipantId !== undefined && !isId(activeCooperativeParticipantId)) {
    return false;
  }
  if (enemyAssignments !== undefined) {
    if (
      !isRecord(enemyAssignments) ||
      !Object.values(enemyAssignments).every((ids) => Array.isArray(ids) && ids.every(isId))
    ) {
      return false;
    }
  }
  return true;
}

const VALID_INTERACTIVE_COMBAT_REVEAL_STATUSES = new Set([
  "awaiting_selection",
  "ruled_out_white",
  "ruled_out_red",
  "revealed",
]);

function isInteractiveCombatState(value: unknown): boolean {
  if (!isRecord(value)) return false;
  const { overseerId, targetEnemyInstanceId, revealStatus, selectedColor } = value;
  return (
    isId(overseerId) &&
    isId(targetEnemyInstanceId) &&
    typeof revealStatus === "string" &&
    VALID_INTERACTIVE_COMBAT_REVEAL_STATUSES.has(revealStatus) &&
    (selectedColor === undefined ||
      (typeof selectedColor === "string" &&
        ALL_MANA_COLORS.includes(selectedColor as ManaColor)))
  );
}

function isElementalValues(value: unknown): boolean {
  if (!isRecord(value)) return false;
  return (
    isCounter(value["physical"]) &&
    isCounter(value["fire"]) &&
    isCounter(value["ice"]) &&
    isCounter(value["coldFire"])
  );
}

const VALID_PVP_RESISTANCE_ELEMENTS = new Set<string>([
  ELEMENT_PHYSICAL,
  ELEMENT_FIRE,
  ELEMENT_ICE,
]);

function isPvpUnitContribution(value: unknown): boolean {
  if (!isRecord(value)) return false;
  return (
    isId(value["unitInstanceId"]) &&
    isElementalValues(value["elements"]) &&
    typeof value["prevented"] === "boolean"
  );
}

function isPvpUnitStats(value: unknown): boolean {
  if (!isRecord(value)) return false;
  const { effectiveArmor, effectiveResistances, damageCost } = value;
  return (
    isCounter(effectiveArmor) &&
    (effectiveResistances === undefined ||
      (Array.isArray(effectiveResistances) &&
        effectiveResistances.every(
          (entry) => typeof entry === "string" && VALID_PVP_RESISTANCE_ELEMENTS.has(entry)
        ))) &&
    (damageCost === undefined || isCounter(damageCost))
  );
}

function isPvpPendingAttack(value: unknown): boolean {
  if (!isRecord(value)) return false;
  const {
    elements,
    totalAttack,
    remainingDamage,
    blockApplied,
    isMelee,
    attackingUnitIds,
    contributions,
    heroContributed,
    tauntRedirectUnitId,
    manaSpent,
  } = value;
  return (
    isElementalValues(elements) &&
    isCounter(totalAttack) &&
    isCounter(remainingDamage) &&
    isCounter(blockApplied) &&
    typeof isMelee === "boolean" &&
    (attackingUnitIds === undefined ||
      (Array.isArray(attackingUnitIds) && attackingUnitIds.every(isId))) &&
    (contributions === undefined ||
      (Array.isArray(contributions) && contributions.every(isPvpUnitContribution))) &&
    (heroContributed === undefined || typeof heroContributed === "boolean") &&
    (tauntRedirectUnitId === undefined || isId(tauntRedirectUnitId)) &&
    (manaSpent === undefined || isCounter(manaSpent))
  );
}

export function isClientPvpCombatState(value: unknown): boolean {
  if (!isRecord(value)) return false;
  const {
    aggressorId,
    defenderId,
    combatHexCoord,
    isAtFortifiedSite,
    phase,
    subPhase,
    currentAttackerId,
    defenderAttendance,
    pendingAttack,
    swiftnessRemoved,
    consecutivePasses,
    unitStats,
  } = value;
  const validPhase =
    phase === PVP_PHASE_DEFENDER_ATTENDANCE ||
    phase === PVP_PHASE_RANGED_SIEGE ||
    phase === PVP_PHASE_MELEE;
  const validSubPhase =
    subPhase === PVP_SUB_PHASE_ATTACK ||
    subPhase === PVP_SUB_PHASE_BLOCK ||
    subPhase === PVP_SUB_PHASE_ASSIGN_DAMAGE;
  return (
    isId(aggressorId) &&
    isId(defenderId) &&
    isHexCoord(combatHexCoord) &&
    typeof isAtFortifiedSite === "boolean" &&
    validPhase &&
    validSubPhase &&
    (currentAttackerId === undefined || isId(currentAttackerId)) &&
    (defenderAttendance === undefined ||
      defenderAttendance === PVP_ATTENDANCE_FULL ||
      defenderAttendance === PVP_ATTENDANCE_PARTIAL) &&
    (pendingAttack === undefined || isPvpPendingAttack(pendingAttack)) &&
    (swiftnessRemoved === undefined || typeof swiftnessRemoved === "boolean") &&
    (consecutivePasses === undefined || isCounter(consecutivePasses)) &&
    (unitStats === undefined ||
      (isRecord(unitStats) && Object.values(unitStats).every(isPvpUnitStats)))
  );
}

// Validate the snapshot containers the client needs to consume an update.
// The contents of the Rust game snapshot may grow independently of the envelope.
function isSnapshot(value: unknown): boolean {
  if (!isRecord(value)) return false;
  const {
    phase, roundPhase, timeOfDay, round, currentPlayerId, viewerPlayerId,
    turnOrder, players, map, source, offers, deckCounts, combat, pvpCombat,
    dayNightSequence, roundSchedule, darknessFallen, portalClosed, concedeAllowed, ambushVariant,
    higherLevelDraft, draftAtStart, magicalSeals, ghostlyAttacks, envyAndPity, heroAuction, rampageVariant, actionUpgrades,
    pendingCooperativeAssault, cooperativeAssault, pendingVolkareCoop,
  } = value;
  return isId(phase) &&
    isId(roundPhase) &&
    isId(timeOfDay) &&
    isCounter(round) &&
    typeof currentPlayerId === "string" &&
    (viewerPlayerId === undefined || isId(viewerPlayerId)) &&
    Array.isArray(turnOrder) && turnOrder.every(isId) &&
    Array.isArray(players) &&
    players.every(
      (player: unknown) =>
        isRecord(player) &&
        isId(player["id"]) &&
        (player["team"] === undefined || isTeam(player["team"])) &&
        (player["factionTokens"] === undefined ||
          (Array.isArray(player["factionTokens"]) &&
            player["factionTokens"].every(isClientFactionToken)))
    ) &&
    isClientMap(map) &&
    isRecord(source) && Array.isArray(source["dice"]) &&
    isClientOffers(offers) &&
    isRecord(deckCounts) &&
    (combat === null ||
      (isRecord(combat) &&
        isCombatCooperativeFields(combat) &&
        isCombatUnitRestrictionFields(combat) &&
        (combat["interactiveCombat"] === undefined ||
          isInteractiveCombatState(combat["interactiveCombat"])))) &&
    (pvpCombat === undefined || isClientPvpCombatState(pvpCombat)) &&
    (dayNightSequence === undefined || isDayNightSequence(dayNightSequence)) &&
    (roundSchedule === undefined || (Array.isArray(roundSchedule) && roundSchedule.every(isTimeOfDay))) &&
    (darknessFallen === undefined || typeof darknessFallen === "boolean") &&
    (portalClosed === undefined || typeof portalClosed === "boolean") &&
    (concedeAllowed === undefined || typeof concedeAllowed === "boolean") &&
    (ambushVariant === undefined || typeof ambushVariant === "boolean") &&
    (higherLevelDraft === undefined || typeof higherLevelDraft === "boolean") &&
    (draftAtStart === undefined || typeof draftAtStart === "boolean") &&
    (magicalSeals === undefined ||
      (Array.isArray(magicalSeals) && magicalSeals.every(isMagicalSeal))) &&
    (ghostlyAttacks === undefined || isGhostlyAttacksState(ghostlyAttacks)) &&
    (envyAndPity === undefined || isEnvyAndPityVariant(envyAndPity)) &&
    (heroAuction === undefined || isHeroAuctionState(heroAuction)) &&
    (rampageVariant === undefined || isRampageVariant(rampageVariant)) &&
    (actionUpgrades === undefined || isClientActionUpgradesState(actionUpgrades)) &&
    (pendingCooperativeAssault === undefined || isCooperativeProposal(pendingCooperativeAssault)) &&
    (cooperativeAssault === undefined || isCooperativeAssaultState(cooperativeAssault)) &&
    (pendingVolkareCoop === undefined || isVolkareCoopState(pendingVolkareCoop));
}

function isCooperativeProposePayload(payload: Record<string, unknown>): boolean {
  const invited = payload["invited_player_idxs"];
  const dist = payload["distribution"];
  return isHexCoord(payload["hex_coord"]) &&
    Array.isArray(invited) && invited.every(isCounter) &&
    Array.isArray(dist) &&
    dist.every((entry: unknown) =>
      Array.isArray(entry) &&
      entry.length === 2 &&
      isCounter(entry[0]) &&
      isCounter(entry[1])
    );
}

function isCooperativeRespondPayload(payload: Record<string, unknown>): boolean {
  return typeof payload["accept"] === "boolean";
}

function isVolkareCoopDistributionEntry(value: unknown): boolean {
  return isRecord(value) &&
    isCounter(value["playerIdx"]) &&
    isCounter(value["eliteCount"]) &&
    isCounter(value["commonCount"]);
}

function isVolkareCoopState(value: unknown): boolean {
  if (!isRecord(value)) return false;
  const { mode, phase, volkareCoord, proposerId, proposerIdx, distribution, participants } = value;
  return (mode === "assault" || mode === "defense") &&
    isId(phase) &&
    isHexCoord(volkareCoord) &&
    isId(proposerId) &&
    isCounter(proposerIdx) &&
    Array.isArray(distribution) && distribution.every(isVolkareCoopDistributionEntry) &&
    Array.isArray(participants);
}

function isVolkareCoopProposePayload(payload: Record<string, unknown>): boolean {
  const invited = payload["invited_player_idxs"];
  const dist = payload["distribution"];
  return Array.isArray(invited) && invited.every(isCounter) &&
    Array.isArray(dist) && dist.every(isVolkareCoopDistributionEntry);
}

// Action tokens stay opaque so the exact value can be sent back to Rust,
// while structured UI actions validate the payload fields consumed on render.
export function isActionToken(value: unknown): value is LegalAction {
  if (isId(value)) return true;
  if (!isRecord(value)) return false;
  const keys = Object.keys(value);
  const [variant] = keys;
  if (keys.length !== 1 || !isId(variant)) return false;
  const payload = value[variant];
  if (!isRecord(payload)) return false;
  if (variant === ACTION_RESOLVE_VOLKARE_ATTACK) {
    const decision = payload["decision"];
    return decision === VOLKARE_ATTACK_LIMITED || decision === VOLKARE_ATTACK_FULL_TURN || decision === VOLKARE_ATTACK_FLEE;
  }
  if (variant === ACTION_RESOLVE_GHOSTLY_ATTACK) {
    const decision = payload["decision"];
    return decision === GHOSTLY_ATTACK_FULL_TURN || decision === GHOSTLY_ATTACK_LIMITED;
  }
  if (variant === ACTION_PROPOSE_COOPERATIVE_ASSAULT) {
    return isCooperativeProposePayload(payload);
  }
  if (variant === ACTION_RESPOND_TO_COOPERATIVE_PROPOSAL) {
    return isCooperativeRespondPayload(payload);
  }
  if (variant === ACTION_PROPOSE_VOLKARE_COOP) {
    return isVolkareCoopProposePayload(payload);
  }
  if (variant === ACTION_RESPOND_TO_VOLKARE_COOP) {
    return isCooperativeRespondPayload(payload);
  }
  if (variant === ACTION_INITIATE_PVP) {
    return isId(payload["target_player_id"]);
  }
  if (variant === ACTION_SELECT_INTERACTIVE_COMBAT_COLOR) {
    const color = payload["color"];
    return typeof color === "string" && ALL_MANA_COLORS.includes(color as ManaColor);
  }
  if (variant === ACTION_CHOOSE_PVP_ATTENDANCE) {
    const attendance = payload["attendance"];
    return attendance === PVP_ATTENDANCE_FULL || attendance === PVP_ATTENDANCE_PARTIAL;
  }
  if (variant === ACTION_ASSIGN_PVP_DAMAGE_TO_UNIT) {
    return isId(payload["unit_instance_id"]);
  }
  if (variant === ACTION_STEAL_PVP_ARTIFACT) {
    const location = payload["location"];
    const validLoc =
      location === PVP_ARTIFACT_LOCATION_DISCARD ||
      location === PVP_ARTIFACT_LOCATION_PLAY_AREA ||
      location === PVP_ARTIFACT_LOCATION_WOUNDED_UNIT;
    const unitInst = payload["unit_instance_id"];
    return (
      isId(payload["card_id"]) &&
      validLoc &&
      (location === PVP_ARTIFACT_LOCATION_WOUNDED_UNIT
        ? isId(unitInst)
        : unitInst === undefined || unitInst === null)
    );
  }
  if (variant === ACTION_FORCE_PVP_RETREAT) {
    return isHexCoord(payload["destination"]) && isCounter(payload["cost"]);
  }
  if (variant === ACTION_REMOVE_MAGICAL_SEAL) {
    return isCounter(payload["row"]) && payload["row"] >= 1 && isManaColorValue(payload["mana_color"]);
  }
  if (variant === ACTION_USE_FACTION_TOKEN) {
    return isId(payload["token_id"]);
  }
  if (variant === ACTION_DISCARD_FACTION_TOKEN_FOR_BONUS) {
    const bonus = payload["bonus"];
    return (
      isId(payload["token_id"]) &&
      (bonus === FACTION_TOKEN_BONUS_FAME || bonus === FACTION_TOKEN_BONUS_INFLUENCE)
    );
  }
  if (variant === ACTION_RESOLVE_PITY_WOUND) {
    return typeof payload["remove_wound"] === "boolean";
  }
  if (variant === ACTION_PICK_AUCTION_HERO) {
    return isId(payload["hero"]);
  }
  if (variant === ACTION_BID_HERO_AUCTION) {
    return isCounter(payload["fame"]) && payload["fame"] >= 1;
  }
  return true;
}

function isServerMessage(value: unknown): value is ServerMessage {
  if (!isRecord(value)) return false;
  switch (value["type"]) {
    case SERVER_MSG_HELLO:
      return isCounter(value["protocolVersion"]);
    case SERVER_MSG_STATE_UPDATE:
      return isSnapshot(value["state"]) &&
        isCounter(value["epoch"]) &&
        Array.isArray(value["legal_actions"]) && value["legal_actions"].every(isActionToken) &&
        Array.isArray(value["events"]) &&
        value["events"].every((event: unknown) => isRecord(event) && isId(event["type"]));
    case SERVER_MSG_LOCAL_SESSION_CREATED:
      return isId(value["sessionId"]) && isId(value["sessionToken"]);
    case SERVER_MSG_SESSION_JOINED:
      return isId(value["gameId"]) && isId(value["playerId"]) && isId(value["sessionToken"]) &&
        isLobby(value["lobby"]);
    case SERVER_MSG_LOBBY_UPDATE:
      return isLobby(value["lobby"]);
    case SERVER_MSG_GAME_STARTED:
      return isId(value["gameId"]);
    case SERVER_MSG_ERROR:
      return typeof value["message"] === "string" &&
        (value["errorCode"] === undefined || isId(value["errorCode"]));
    case SERVER_MSG_PONG:
      return true;
    default:
      return false;
  }
}

export function decodeServerMessage(frame: unknown): ServerMessage | null {
  if (typeof frame !== "string") return null;
  let value: unknown;
  try {
    value = JSON.parse(frame);
  } catch {
    return null;
  }
  return isServerMessage(value) ? value : null;
}
