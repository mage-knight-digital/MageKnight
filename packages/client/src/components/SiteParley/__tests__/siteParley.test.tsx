import { describe, expect, it, mock } from "bun:test";
import { act } from "react";
import {
  CARD_MARCH,
  CARD_WOUND,
  CITY_COLOR_BLUE,
  CITY_COLOR_GREEN,
  CITY_COLOR_RED,
  CITY_COLOR_WHITE,
  GAME_PHASE_ROUND,
  HERO_NOROWAS,
  MANA_BLUE,
  MANA_RED,
  PLAY_SIDEWAYS_AS_INFLUENCE,
  PLAY_SIDEWAYS_AS_MOVE,
  ROUND_PHASE_PLAYER_TURNS,
  SCENARIO_CONQUER_AND_HOLD,
  SITE_MAGICAL_GLADE,
  SITE_VOLKARES_CAMP,
  TACTIC_EARLY_BIRD,
  TERRAIN_PLAINS,
  UNIT_ALTEM_MAGES,
  UNIT_HERBALIST,
  UNIT_HEROES,
  UNIT_ILLUSIONISTS,
  UNIT_MAGIC_FAMILIARS,
  UNIT_PEASANTS,
  UNIT_SCOUTS,
  UNIT_STATE_READY,
  UNIT_THUGS,
  UNIT_UTEM_GUARDSMEN,
  hexKey,
  type HexCoord,
} from "@mage-knight/shared";
import { AnimationDispatcherProvider } from "../../../contexts/AnimationDispatcherContext";
import { GameContext } from "../../../contexts/GameContext";
import { GameIntroProvider } from "../../../contexts/GameIntroContext";
import { OverlayProvider } from "../../../contexts/OverlayContext";
import { X_SPACE_REPUTATION } from "../../../rust/generated/siteRules";
import { extractSiteActions, groupCardActions } from "../../../rust/legalActionUtils";
import {
  SKILL_NOROWAS_BONDS_OF_LOYALTY,
  type CardId,
  type ClientGameState,
  type ClientHexState,
  type ClientPlayer,
  type ClientSite,
  type LegalAction,
  type SiteType,
} from "../../../rust/types";
import {
  createMinimalPlayer,
  createMinimalState,
  createMockGameContext,
} from "../../../../__tests__/helpers/clientStateFixtures";
import { mountInDom } from "../../../../__tests__/helpers/domTestHarness";
import {
  CardInteractionProvider,
  UnifiedCardMenu,
  useCardInteraction,
  type CardInteractionAction,
} from "../../CardInteraction";
import { CardInteractionContext } from "../../CardInteraction/CardInteractionContext";
import {
  CARD_INTERACTION_OPEN_MENU,
  CARD_INTERACTION_STATE_ACTION_SELECT,
} from "../../CardInteraction/types";
import { getBasicDisabledReason } from "../../CardInteraction/UnifiedCardMenu";
import { SitePanel } from "../../SitePanel/SitePanel";
import { TurnActions } from "../../TurnActions";
import {
  buildSiteParleyModel,
  computeEffectiveParleyInfluence,
  describeSiteArrivalPreview,
  getParleyCardModes,
  hasUnspentParleyPurchases,
  PARLEY_OFFER_TAB_CITY_AA,
  PARLEY_OFFER_TAB_MONASTERY_AA,
  PARLEY_OFFER_TAB_SPELLS,
  PARLEY_OFFER_TAB_UNITS,
  PARLEY_SERVICE_ADD_ELITE,
  PARLEY_SERVICE_ADD_REGULAR,
  PARLEY_SERVICE_ARTIFACT,
  PARLEY_SERVICE_BLIND_AA,
  PARLEY_SERVICE_HEAL,
} from "../siteParleyModel";
import { SiteParleyBar } from "../SiteParleyBar";
import { SiteParleyTray } from "../SiteParleyTray";

const SITE_COORD: HexCoord = { q: 2, r: -1 };
const PARTNER_COORD: HexCoord = { q: 3, r: -1 };
const SITE_VILLAGE: SiteType = "village";
const SITE_MONASTERY: SiteType = "monastery";
const SITE_KEEP: SiteType = "keep";
const SITE_MAGE_TOWER: SiteType = "mage_tower";
const SITE_CITY: SiteType = "city";
const SITE_REFUGEE_CAMP: SiteType = "refugee_camp";

const SPELL_FIREBALL = "fireball" as CardId;
const AA_REFRESHING_WALK = "refreshing_walk" as CardId;
const AA_AMBUSH = "ambush" as CardId;
const CARD_PROMISE = "promise" as CardId;

function makeSite(siteType: SiteType, overrides: Partial<ClientSite> = {}): ClientSite {
  return {
    siteType,
    owner: null,
    isConquered: false,
    isBurned: false,
    cityColor: null,
    mineColor: null,
    ...overrides,
  };
}

function makeHex(
  site: ClientSite | null,
  coord: HexCoord = SITE_COORD,
  overrides: Partial<ClientHexState> = {},
): ClientHexState {
  return {
    coord,
    terrain: TERRAIN_PLAINS,
    tileId: "countryside_1",
    site,
    rampagingEnemies: [],
    enemies: [],
    ruinsToken: null,
    shieldTokens: [],
    ...overrides,
  };
}

function makeParleyState(
  site: ClientSite | null,
  playerOverrides: Partial<ClientPlayer> = {},
  stateOverrides: Partial<ClientGameState> = {},
  hexOverrides: Partial<ClientHexState> = {},
): { state: ClientGameState; player: ClientPlayer } {
  const player = createMinimalPlayer({
    hero: HERO_NOROWAS,
    position: SITE_COORD,
    selectedTactic: TACTIC_EARLY_BIRD,
    isInteracting: true,
    commandTokens: 2,
    ...playerOverrides,
  });
  const base = createMinimalState({
    phase: GAME_PHASE_ROUND,
    roundPhase: ROUND_PHASE_PLAYER_TURNS,
    players: [player],
    currentPlayerId: player.id,
    viewerPlayerId: player.id,
    map: {
      ...createMinimalState().map,
      hexes: {
        [hexKey(SITE_COORD)]: makeHex(site, SITE_COORD, hexOverrides),
      },
    },
    ...stateOverrides,
  });
  return { state: base, player };
}

describe("Site Parley view-model (Rust commerce.rs parity)", () => {
  it("computes effective Influence with Reputation & shields and never double-counts once applied", () => {
    // Positive reputation (+2 -> +1 bonus) before first purchase
    const positive = makeParleyState(makeSite(SITE_VILLAGE), {
      influencePoints: 2,
      reputation: 2,
      reputationBonusAppliedThisTurn: false,
    });
    const posSummary = computeEffectiveParleyInfluence(positive.state, positive.player);
    expect(posSummary.effectiveInfluence).toBe(3);
    expect(posSummary.pendingReputationBonus).toBe(1);
    expect(posSummary.breakdownText).toBe("(2 played, +1 reputation)");

    // Negative reputation (-4 -> -2 penalty) clamped at 0
    const negative = makeParleyState(makeSite(SITE_VILLAGE), {
      influencePoints: 1,
      reputation: -4,
      reputationBonusAppliedThisTurn: false,
    });
    const negSummary = computeEffectiveParleyInfluence(negative.state, negative.player);
    expect(negSummary.effectiveInfluence).toBe(0);
    expect(negSummary.pendingReputationBonus).toBe(-2);
    expect(negSummary.breakdownText).toBe("(1 played, −2 reputation)");

    // Conquered City shield tokens + Reputation combined
    const city = makeParleyState(
      makeSite(SITE_CITY, { isConquered: true, cityColor: CITY_COLOR_BLUE }),
      { influencePoints: 2, reputation: 2, reputationBonusAppliedThisTurn: false },
      {},
      { shieldTokens: ["player_0", "player_0"] },
    );
    const citySummary = computeEffectiveParleyInfluence(city.state, city.player);
    expect(citySummary.effectiveInfluence).toBe(5);
    expect(citySummary.pendingCityShieldBonus).toBe(2);
    expect(citySummary.breakdownText).toBe("(2 played, +1 rep, +2 shields)");

    // Once reputationBonusAppliedThisTurn flips true, never double-count!
    const applied = makeParleyState(
      makeSite(SITE_CITY, { isConquered: true, cityColor: CITY_COLOR_BLUE }),
      { influencePoints: 4, reputation: 7, reputationBonusAppliedThisTurn: true },
      {},
      { shieldTokens: ["player_0", "player_0"] },
    );
    const appliedSummary = computeEffectiveParleyInfluence(applied.state, applied.player);
    expect(appliedSummary.effectiveInfluence).toBe(4);
    expect(appliedSummary.pendingReputationBonus).toBe(0);
    expect(appliedSummary.pendingCityShieldBonus).toBe(0);
    expect(appliedSummary.breakdownText).toBe("(reputation applied)");

    // X-space (-7) with IgnoreReputation active (not blocked, isInteracting=true)
    const ignoredRep = makeParleyState(makeSite(SITE_VILLAGE), {
      influencePoints: 4,
      reputation: X_SPACE_REPUTATION,
      siteInteractionBlockedByReputation: false,
      reputationBonusAppliedThisTurn: false,
    });
    const ignoredSummary = computeEffectiveParleyInfluence(ignoredRep.state, ignoredRep.player);
    expect(ignoredSummary.effectiveInfluence).toBe(4);
    expect(ignoredSummary.pendingReputationBonus).toBe(0);
  });

  it("models Village healing, filtered Village units, shortfall math, and empty-offer note", () => {
    const { state, player } = makeParleyState(
      makeSite(SITE_VILLAGE),
      {
        influencePoints: 2,
        reputation: 2, // +1 rep -> 3 effective
        hand: [CARD_WOUND, CARD_MARCH],
      },
      {
        offers: {
          units: [UNIT_PEASANTS, UNIT_ILLUSIONISTS, UNIT_SCOUTS],
          spells: [],
          advancedActions: [],
          monasteryAdvancedActions: [],
        },
      },
    );
    const actions: LegalAction[] = [{ InteractSite: { healing: 1 } }];
    const model = buildSiteParleyModel(state, player, actions);

    expect(model.title).toBe("Village parley");
    expect(model.services).toHaveLength(1);
    expect(model.services[0]?.kind).toBe(PARLEY_SERVICE_HEAL);
    expect(model.services[0]?.isAvailable).toBe(true);
    expect(model.services[0]?.statusText).toContain("1 wound in hand");

    // Only Peasants and Scouts are Village-recruitable (Illusionists filtered out)
    const unitCategory = model.categories.find((c) => c.id === PARLEY_OFFER_TAB_UNITS);
    expect(unitCategory?.cards.map((c) => c.id)).toEqual([UNIT_PEASANTS, UNIT_SCOUTS]);
    // Peasants cost 4 -> 3 effective -> need 1 more Influence
    expect(unitCategory?.cards[0]?.caption).toBe("Need 1 more Influence");

    // Empty offer note when no Village units are in offer
    const emptyState: ClientGameState = {
      ...state,
      offers: { ...state.offers, units: [UNIT_ILLUSIONISTS] },
    };
    const emptyModel = buildSiteParleyModel(emptyState, player, []);
    expect(emptyModel.emptyOfferNote).toBe("No units in the current offer can be recruited here.");
  });

  it("models Monastery healing (2 Inf), Monastery units, and Monastery Advanced Actions", () => {
    const { state, player } = makeParleyState(
      makeSite(SITE_MONASTERY),
      { influencePoints: 6, hand: [CARD_WOUND] },
      {
        offers: {
          units: [UNIT_HERBALIST, UNIT_PEASANTS],
          spells: [],
          advancedActions: [],
          monasteryAdvancedActions: [AA_REFRESHING_WALK],
        },
      },
    );
    const learnAction: LegalAction = {
      LearnAdvancedAction: { card_id: AA_REFRESHING_WALK, offer_index: 0 },
    };
    const model = buildSiteParleyModel(state, player, [
      { InteractSite: { healing: 1 } },
      learnAction,
      "BurnMonastery",
      "PlunderSite",
    ]);

    expect(model.title).toBe("Monastery parley");
    expect(model.services).toHaveLength(1);
    expect(model.services[0]?.costText).toBe("2 Influence per Wound");
    expect(model.categories.map((c) => c.id)).toEqual([
      PARLEY_OFFER_TAB_UNITS,
      PARLEY_OFFER_TAB_MONASTERY_AA,
    ]);
    // Only Herbalist is Monastery-recruitable (not Peasants)
    expect(model.categories[0]?.cards.map((c) => c.id)).toEqual([UNIT_HERBALIST]);
    expect(model.categories[1]?.cards[0]?.canAcquire).toBe(true);
    expect(model.categories[1]?.cards[0]?.caption).toBe("Learn for 6 Influence");
  });

  it("models Keep & Mage Tower including Conquer and Hold cross-recruiting and Spell mana reasons", () => {
    // Keep in Conquer and Hold includes both Keep and Village units
    const keepSetup = makeParleyState(
      makeSite(SITE_KEEP, { isConquered: true, owner: "player_0" }),
      { influencePoints: 0 },
      {
        scenarioId: SCENARIO_CONQUER_AND_HOLD,
        offers: {
          units: [UNIT_UTEM_GUARDSMEN, UNIT_PEASANTS, UNIT_ILLUSIONISTS],
          spells: [],
          advancedActions: [],
          monasteryAdvancedActions: [],
        },
      },
    );
    const keepModel = buildSiteParleyModel(keepSetup.state, keepSetup.player, []);
    expect(keepModel.categories[0]?.cards.map((c) => c.id)).toEqual([
      UNIT_UTEM_GUARDSMEN,
      UNIT_PEASANTS,
    ]);

    // Conquered Mage Tower with >= 7 Influence but missing spell mana vs affordable spell
    const towerSetup = makeParleyState(
      makeSite(SITE_MAGE_TOWER, { isConquered: true, owner: "player_0" }),
      { influencePoints: 7 },
      {
        scenarioId: SCENARIO_CONQUER_AND_HOLD,
        offers: {
          units: [UNIT_ILLUSIONISTS, UNIT_HERBALIST],
          spells: [SPELL_FIREBALL],
          advancedActions: [],
          monasteryAdvancedActions: [],
        },
      },
    );
    const towerNoMana = buildSiteParleyModel(towerSetup.state, towerSetup.player, []);
    const spellCatNoMana = towerNoMana.categories.find((c) => c.id === PARLEY_OFFER_TAB_SPELLS);
    expect(spellCatNoMana?.cards[0]?.canAcquire).toBe(false);
    expect(spellCatNoMana?.cards[0]?.caption).toContain("Need");
    expect(spellCatNoMana?.cards[0]?.caption).toContain("mana");
    expect(spellCatNoMana?.cards[0]?.detail).toBe("7 Influence ready");

    const buySpell: LegalAction = {
      BuySpell: { card_id: SPELL_FIREBALL, offer_index: 0, mana_color: MANA_RED },
    };
    const towerWithMana = buildSiteParleyModel(towerSetup.state, towerSetup.player, [buySpell]);
    const spellCatReady = towerWithMana.categories.find((c) => c.id === PARLEY_OFFER_TAB_SPELLS);
    expect(spellCatReady?.cards[0]?.canAcquire).toBe(true);
    expect(spellCatReady?.cards[0]?.caption).toBe("Buy for 7 Influence and red mana");
  });

  it("models Blue, Green, Red, White Cities and dual-color Megapolis with anchor shields", () => {
    // Blue City
    const blue = makeParleyState(
      makeSite(SITE_CITY, { isConquered: true, cityColor: CITY_COLOR_BLUE }),
      { influencePoints: 3 },
      {
        offers: {
          units: [UNIT_ALTEM_MAGES, UNIT_PEASANTS],
          spells: [SPELL_FIREBALL],
          advancedActions: [],
          monasteryAdvancedActions: [],
        },
      },
    );
    const blueModel = buildSiteParleyModel(blue.state, blue.player, []);
    expect(blueModel.categories.map((c) => c.id)).toEqual([
      PARLEY_OFFER_TAB_UNITS,
      PARLEY_OFFER_TAB_SPELLS,
    ]);
    expect(blueModel.categories[0]?.cards.map((c) => c.id)).toEqual([UNIT_ALTEM_MAGES]);
    expect(blueModel.categories[1]?.cards[0]?.caption).toBe("Need 4 more Influence");

    // Green City (blind AA + AA offer)
    const green = makeParleyState(
      makeSite(SITE_CITY, { isConquered: true, cityColor: CITY_COLOR_GREEN }),
      { influencePoints: 6 },
      {
        deckCounts: { spells: 4, advancedActions: 4, artifacts: 4, units: 4 },
        offers: {
          units: [UNIT_ALTEM_MAGES],
          spells: [],
          advancedActions: [AA_AMBUSH],
          monasteryAdvancedActions: [],
        },
      },
    );
    const greenModel = buildSiteParleyModel(green.state, green.player, [
      "BuyCityAdvancedActionFromDeck",
      { BuyCityAdvancedAction: { card_id: AA_AMBUSH, offer_index: 0 } },
    ]);
    expect(greenModel.services[0]?.kind).toBe(PARLEY_SERVICE_BLIND_AA);
    expect(greenModel.services[0]?.isAvailable).toBe(true);
    expect(greenModel.categories.find((c) => c.id === PARLEY_OFFER_TAB_CITY_AA)?.cards[0]?.canAcquire).toBe(true);

    // Red City (Buy Artifact)
    const red = makeParleyState(
      makeSite(SITE_CITY, { isConquered: true, cityColor: CITY_COLOR_RED }),
      { influencePoints: 5 },
      { deckCounts: { spells: 4, advancedActions: 4, artifacts: 2, units: 4 } },
    );
    const redModel = buildSiteParleyModel(red.state, red.player, []);
    expect(redModel.services[0]?.kind).toBe(PARLEY_SERVICE_ARTIFACT);
    expect(redModel.services[0]?.statusText).toBe("Need 7 more Influence");

    // White City (Add Elite + ANY unit in offer)
    const white = makeParleyState(
      makeSite(SITE_CITY, { isConquered: true, cityColor: CITY_COLOR_WHITE }),
      { influencePoints: 2 },
      {
        offers: {
          units: [UNIT_PEASANTS, UNIT_ALTEM_MAGES],
          spells: [],
          advancedActions: [],
          monasteryAdvancedActions: [],
        },
      },
    );
    const whiteModel = buildSiteParleyModel(white.state, white.player, ["AddEliteToOffer"]);
    expect(whiteModel.services[0]?.kind).toBe(PARLEY_SERVICE_ADD_ELITE);
    expect(whiteModel.services[0]?.isAvailable).toBe(true);
    expect(whiteModel.categories[0]?.cards.map((c) => c.id)).toEqual([
      UNIT_PEASANTS,
      UNIT_ALTEM_MAGES,
    ]);

    // Megapolis (Blue + Red) on partner hex resolving anchor hex shields
    const megaPlayer = createMinimalPlayer({
      position: SITE_COORD,
      influencePoints: 10,
      isInteracting: true,
    });
    const megaState = createMinimalState({
      players: [megaPlayer],
      currentPlayerId: megaPlayer.id,
      viewerPlayerId: megaPlayer.id,
      offers: {
        units: [UNIT_ALTEM_MAGES],
        spells: [SPELL_FIREBALL],
        advancedActions: [],
        monasteryAdvancedActions: [],
      },
      map: {
        ...createMinimalState().map,
        hexes: {
          [hexKey(SITE_COORD)]: makeHex(
            makeSite(SITE_CITY, {
              isConquered: true,
              cityColor: CITY_COLOR_BLUE,
              partnerCityColor: CITY_COLOR_RED,
              partnerCoord: PARTNER_COORD,
            }),
            SITE_COORD,
            { shieldTokens: [] },
          ),
          [hexKey(PARTNER_COORD)]: makeHex(
            makeSite(SITE_CITY, {
              isConquered: true,
              cityColor: CITY_COLOR_RED,
              partnerCityColor: CITY_COLOR_BLUE,
              partnerCoord: SITE_COORD,
            }),
            PARTNER_COORD,
            { shieldTokens: ["player_0", "player_0"] },
          ),
        },
      },
    });
    const megaModel = buildSiteParleyModel(megaState, megaPlayer, ["BuyArtifact"]);
    expect(megaModel.title).toBe("Blue and Red Megapolis parley");
    expect(megaModel.influence.pendingCityShieldBonus).toBe(2);
    expect(megaModel.influence.effectiveInfluence).toBe(12);
    expect(megaModel.services.some((s) => s.kind === PARLEY_SERVICE_ARTIFACT && s.isAvailable)).toBe(true);
    expect(megaModel.categories.some((c) => c.id === PARLEY_OFFER_TAB_SPELLS)).toBe(true);
  });

  it("models Refugee Camp tiered cost modifiers, Magical Glade, and conquered Volkare's Camp", () => {
    // Refugee Camp: Peasants (+0 => 4), Illusionists (+1 => 8), Altem Mages (+3 => 15)
    const camp = makeParleyState(
      makeSite(SITE_REFUGEE_CAMP),
      { influencePoints: 0, reputation: 0 },
      {
        offers: {
          units: [UNIT_PEASANTS, UNIT_ILLUSIONISTS, UNIT_ALTEM_MAGES],
          spells: [],
          advancedActions: [],
          monasteryAdvancedActions: [],
        },
      },
    );
    const campModel = buildSiteParleyModel(camp.state, camp.player, []);
    expect(campModel.title).toBe("Refugee Camp parley");
    expect(campModel.categories[0]?.cards.map((c) => c.caption)).toEqual([
      "Need 4 more Influence",
      "Need 8 more Influence",
      "Need 15 more Influence",
    ]);

    // Magical Glade: no reputation bonus, only glade units
    const glade = makeParleyState(
      makeSite(SITE_MAGICAL_GLADE),
      { influencePoints: 3, reputation: 4 },
      {
        offers: {
          units: [UNIT_MAGIC_FAMILIARS, UNIT_PEASANTS],
          spells: [],
          advancedActions: [],
          monasteryAdvancedActions: [],
        },
      },
    );
    const gladeModel = buildSiteParleyModel(glade.state, glade.player, []);
    expect(gladeModel.influence.effectiveInfluence).toBe(3);
    expect(gladeModel.categories[0]?.cards.map((c) => c.id)).toEqual([UNIT_MAGIC_FAMILIARS]);

    // Adjacent to conquered Volkare's Camp (even on an empty hex)
    const volkarePlayer = createMinimalPlayer({
      position: SITE_COORD,
      influencePoints: 1,
      isInteracting: true,
    });
    const volkareState = createMinimalState({
      players: [volkarePlayer],
      currentPlayerId: volkarePlayer.id,
      viewerPlayerId: volkarePlayer.id,
      volkareCamp: { coord: PARTNER_COORD, level: 5, isConquered: true, pursuedHexes: {} },
      offers: {
        units: [UNIT_UTEM_GUARDSMEN, UNIT_PEASANTS, UNIT_ILLUSIONISTS],
        spells: [],
        advancedActions: [],
        monasteryAdvancedActions: [],
      },
      map: {
        ...createMinimalState().map,
        hexes: {
          [hexKey(SITE_COORD)]: makeHex(null, SITE_COORD),
          [hexKey(PARTNER_COORD)]: makeHex(
            makeSite(SITE_VOLKARES_CAMP, { isConquered: true }),
            PARTNER_COORD,
            { shieldTokens: ["player_0"] },
          ),
        },
      },
    });
    const volkareModel = buildSiteParleyModel(volkareState, volkarePlayer, ["AddRegularUnitToOffer"]);
    expect(volkareModel.title).toBe("Volkare's Camp parley");
    expect(volkareModel.influence.pendingCampShieldBonus).toBe(1);
    expect(volkareModel.influence.effectiveInfluence).toBe(2);
    expect(volkareModel.services[0]?.kind).toBe(PARLEY_SERVICE_ADD_REGULAR);
    expect(volkareModel.services[0]?.isAvailable).toBe(true);
    expect(volkareModel.categories[0]?.cards.map((c) => c.id)).toEqual([
      UNIT_UTEM_GUARDSMEN,
      UNIT_PEASANTS,
    ]);
  });

  it("models Thugs reversed Reputation, Command limit full, Heroes/Thugs exclusion, and Bonds of Loyalty", () => {
    // Thugs (base 5) with +4 Reputation (+2 rep bonus) -> costs 7 played Influence!
    const thugsPosRep = makeParleyState(
      makeSite(SITE_VILLAGE),
      { influencePoints: 0, reputation: 4, reputationBonusAppliedThisTurn: false },
      {
        offers: {
          units: [UNIT_THUGS],
          spells: [],
          advancedActions: [],
          monasteryAdvancedActions: [],
        },
      },
    );
    const thugsPosModel = buildSiteParleyModel(thugsPosRep.state, thugsPosRep.player, []);
    expect(thugsPosModel.influence.effectiveInfluence).toBe(2);
    expect(thugsPosModel.categories[0]?.cards[0]?.caption).toBe("Need 7 more Influence");
    expect(thugsPosModel.categories[0]?.cards[0]?.detail).toContain("reversed rep");

    // Thugs (base 5) with -4 Reputation (-2 rep penalty) -> only costs 3 played Influence!
    const thugsNegRep = makeParleyState(
      makeSite(SITE_VILLAGE),
      { influencePoints: 1, reputation: -4, reputationBonusAppliedThisTurn: false },
      {
        offers: {
          units: [UNIT_THUGS],
          spells: [],
          advancedActions: [],
          monasteryAdvancedActions: [],
        },
      },
    );
    const thugsNegModel = buildSiteParleyModel(thugsNegRep.state, thugsNegRep.player, []);
    expect(thugsNegModel.categories[0]?.cards[0]?.caption).toBe("Need 2 more Influence");

    // Command limit full
    const fullSlots = makeParleyState(
      makeSite(SITE_VILLAGE),
      {
        influencePoints: 10,
        commandTokens: 1,
        units: [
          {
            instanceId: "u1",
            unitId: UNIT_PEASANTS,
            level: 1,
            state: UNIT_STATE_READY,
            wounded: false,
            woundCount: 0,
          },
        ],
      },
      {
        offers: {
          units: [UNIT_SCOUTS],
          spells: [],
          advancedActions: [],
          monasteryAdvancedActions: [],
        },
      },
    );
    const fullModel = buildSiteParleyModel(fullSlots.state, fullSlots.player, []);
    expect(fullModel.categories[0]?.cards[0]?.caption).toBe("Command slots full (1 of 1)");

    // Heroes/Thugs exclusion when Thugs already recruited in this interaction
    const exclusion = makeParleyState(
      makeSite(SITE_VILLAGE),
      {
        influencePoints: 12,
        reputationBonusAppliedThisTurn: true,
        commandTokens: 2,
        units: [
          {
            instanceId: "u_thugs",
            unitId: UNIT_THUGS,
            level: 1,
            state: UNIT_STATE_READY,
            wounded: false,
            woundCount: 0,
          },
        ],
      },
      {
        offers: {
          units: [UNIT_HEROES],
          spells: [],
          advancedActions: [],
          monasteryAdvancedActions: [],
        },
      },
    );
    const exclusionModel = buildSiteParleyModel(exclusion.state, exclusion.player, []);
    expect(exclusionModel.categories[0]?.cards[0]?.caption).toBe("Cannot pair Heroes and Thugs");

    // Bonds of Loyalty dual slot options
    const bondsSetup = makeParleyState(
      makeSite(SITE_VILLAGE),
      {
        influencePoints: 8,
        skills: [SKILL_NOROWAS_BONDS_OF_LOYALTY],
      },
      {
        offers: {
          units: [UNIT_SCOUTS],
          spells: [],
          advancedActions: [],
          monasteryAdvancedActions: [],
        },
      },
    );
    const normalAction: LegalAction = {
      RecruitUnit: { unit_id: UNIT_SCOUTS, offer_index: 0, influence_cost: 4 },
    };
    const bondsAction: LegalAction = {
      RecruitUnit: {
        unit_id: UNIT_SCOUTS,
        offer_index: 0,
        influence_cost: 0,
        use_bonds_of_loyalty: true,
      },
    };
    const bondsModel = buildSiteParleyModel(bondsSetup.state, bondsSetup.player, [
      normalAction,
      bondsAction,
    ]);
    expect(bondsModel.categories[0]?.cards[0]?.caption).toBe("Recruit (0 Bonds or 4 Inf)");
    expect(bondsModel.categories[0]?.cards[0]?.recruitSlotOptions).toHaveLength(2);
  });

  it("exposes optional -1 Rep recruit discount alongside full-price option", () => {
    const setup = makeParleyState(
      makeSite(SITE_VILLAGE),
      { influencePoints: 5 },
      {
        offers: {
          units: [UNIT_SCOUTS],
          spells: [],
          advancedActions: [],
          monasteryAdvancedActions: [],
        },
      },
    );
    const fullScouts: LegalAction = {
      RecruitUnit: {
        unit_id: UNIT_SCOUTS,
        offer_index: 0,
        influence_cost: 5,
        use_bonds_of_loyalty: false,
      },
    };
    const discountedScouts: LegalAction = {
      RecruitUnit: {
        unit_id: UNIT_SCOUTS,
        offer_index: 0,
        influence_cost: 3,
        use_bonds_of_loyalty: false,
        discount_reputation_penalty: -1,
      },
    };
    const model = buildSiteParleyModel(setup.state, setup.player, [
      fullScouts,
      discountedScouts,
    ]);
    const card = model.categories[0]?.cards[0];
    expect(card?.canAcquire).toBe(true);
    expect(card?.caption).toBe("Recruit (5 Inf or 3 -1 Rep)");
    expect(card?.recruitSlotOptions).toHaveLength(2);
  });

  it("formats crisp arrival preview copy and classifies Parley card modes + unspent purchases", () => {
    const village = makeParleyState(
      makeSite(SITE_VILLAGE),
      { isInteracting: false, reputation: 2 },
      {
        offers: {
          units: [UNIT_PEASANTS, UNIT_SCOUTS, UNIT_ILLUSIONISTS],
          spells: [],
          advancedActions: [],
          monasteryAdvancedActions: [],
        },
      },
    );
    expect(describeSiteArrivalPreview(village.state, village.player)).toBe(
      "2 units to recruit, healing at 3 Influence, reputation adds 1",
    );

    const cardActions = groupCardActions([
      { PlayCardBasic: { hand_index: 0, card_id: CARD_PROMISE } },
      {
        PlayCardSideways: {
          hand_index: 1,
          card_id: CARD_MARCH,
          sideways_as: PLAY_SIDEWAYS_AS_INFLUENCE,
        },
      },
    ]);
    const modes = getParleyCardModes(cardActions);
    expect(modes.get(0)).toBe("direct");
    expect(modes.get(1)).toBe("sideways-influence");

    expect(
      hasUnspentParleyPurchases(
        { isInteracting: true },
        extractSiteActions([{ RecruitUnit: { unit_id: UNIT_PEASANTS, offer_index: 0, influence_cost: 4 } }]),
      ),
    ).toBe(true);
    expect(hasUnspentParleyPurchases({ isInteracting: true }, extractSiteActions(["EndTurn"]))).toBe(
      false,
    );
  });
});

describe("SiteParleyBar, SiteParleyTray, SitePanel, UnifiedCardMenu & TurnActions integration", () => {
  it("renders SiteParleyBar & SiteParleyTray with 1-click recruit, Bonds slot dialog, collapse toggle, and yielding state", () => {
    const recruitPeasants: LegalAction = {
      RecruitUnit: { unit_id: UNIT_PEASANTS, offer_index: 0, influence_cost: 4 },
    };
    const recruitScoutsNormal: LegalAction = {
      RecruitUnit: { unit_id: UNIT_SCOUTS, offer_index: 1, influence_cost: 4 },
    };
    const recruitScoutsBonds: LegalAction = {
      RecruitUnit: {
        unit_id: UNIT_SCOUTS,
        offer_index: 1,
        influence_cost: 0,
        use_bonds_of_loyalty: true,
      },
    };

    const { state, player } = makeParleyState(
      makeSite(SITE_VILLAGE),
      {
        influencePoints: 4,
        reputation: 2,
        hand: [CARD_WOUND],
        skills: [SKILL_NOROWAS_BONDS_OF_LOYALTY],
      },
      {
        offers: {
          units: [UNIT_PEASANTS, UNIT_SCOUTS],
          spells: [],
          advancedActions: [],
          monasteryAdvancedActions: [],
        },
      },
    );
    const legalActions: LegalAction[] = [
      { InteractSite: { healing: 1 } },
      recruitPeasants,
      recruitScoutsNormal,
      recruitScoutsBonds,
    ];
    const model = buildSiteParleyModel(state, player, legalActions);
    const onDispatch = mock(() => {});
    const onOpenHealing = mock(() => {});
    const onToggleTray = mock(() => {});
    const onOpenOffer = mock(() => {});

    const dom = mountInDom(
      <OverlayProvider>
        <GameContext.Provider value={createMockGameContext(state, legalActions)}>
          <SiteParleyBar
            model={model}
            isTrayCollapsed={false}
            onToggleTray={onToggleTray}
            onOpenOffer={onOpenOffer}
          />
          <SiteParleyTray
            model={model}
            epoch={7}
            isYielding={false}
            onDispatch={onDispatch}
            onOpenHealing={onOpenHealing}
          />
        </GameContext.Provider>
      </OverlayProvider>,
    );
    try {
      expect(dom.query('[data-testid="parley-effective-influence"]')?.textContent).toContain(
        "5 Influence",
      );
      expect(dom.query('[data-testid="parley-influence-breakdown"]')?.textContent).toBe(
        "(4 played, +1 reputation)",
      );

      // Buy healing click opens HealingAllocationOverlay
      act(() => {
        (dom.query('[data-testid="parley-service-heal"]') as HTMLButtonElement | null)?.click();
      });
      expect(onOpenHealing).toHaveBeenCalledTimes(1);

      // 1-click recruit for single-slot Peasants dispatches directly
      const peasantsBtn = dom.query('[data-testid="parley-offer-peasants"] button') as HTMLButtonElement | null;
      expect(peasantsBtn !== null).toBe(true);
      act(() => peasantsBtn?.click());
      expect(onDispatch).toHaveBeenCalledWith(recruitPeasants, 7);

      // Clicking dual-slot Scouts opens shared Bonds RecruitSlotDialog
      const scoutsBtn = dom.query('[data-testid="parley-offer-scouts"] button') as HTMLButtonElement | null;
      act(() => scoutsBtn?.click());
      expect(dom.query('[data-testid="bonds-recruit-slot-dialog"]') !== null).toBe(true);
      act(() => {
        (dom.query('[data-testid="recruit-slot-bonds"]') as HTMLButtonElement | null)?.click();
      });
      expect(onDispatch).toHaveBeenCalledWith(recruitScoutsBonds, 7);
      expect(dom.query('[data-testid="bonds-recruit-slot-dialog"]') === null).toBe(true);

      // Map view toggle & All offers button
      act(() => {
        (dom.query('[data-testid="parley-toggle-tray-btn"]') as HTMLButtonElement | null)?.click();
        (dom.query('[data-testid="parley-all-offers-btn"]') as HTMLButtonElement | null)?.click();
      });
      expect(onToggleTray).toHaveBeenCalledTimes(1);
      expect(onOpenOffer).toHaveBeenCalledTimes(1);

      // Unaffordable Thugs (without open Bonds) renders full-brightness <div className="piece"> and yields cleanly when card is staged
      const noBonds = makeParleyState(
        makeSite(SITE_VILLAGE),
        { influencePoints: 4, reputation: 2, skills: [] },
        {
          offers: {
            units: [UNIT_THUGS],
            spells: [],
            advancedActions: [],
            monasteryAdvancedActions: [],
          },
        },
      );
      const noBondsModel = buildSiteParleyModel(noBonds.state, noBonds.player, []);
      dom.render(
        <OverlayProvider>
          <GameContext.Provider value={createMockGameContext(noBonds.state, [])}>
            <SiteParleyTray
              model={noBondsModel}
              epoch={8}
              isYielding
              onDispatch={onDispatch}
              onOpenHealing={onOpenHealing}
            />
          </GameContext.Provider>
        </OverlayProvider>,
      );
      const tray = dom.query('[data-testid="site-parley-tray"]');
      expect(tray?.getAttribute("data-yielding")).toBe("true");
      expect(tray?.getAttribute("aria-hidden")).toBe("true");
      const thugsSlot = dom.query('[data-testid="parley-offer-thugs"]');
      expect(thugsSlot?.getAttribute("data-affordable")).toBe("false");
      expect(thugsSlot?.querySelector("button") === null).toBe(true);
      expect(thugsSlot?.textContent).toContain("Need 2 more Influence");

      // Multi-category Blue City tabs switch cleanly between Units and Spells
      const blueCity = makeParleyState(
        makeSite(SITE_CITY, { isConquered: true, cityColor: CITY_COLOR_BLUE }),
        { influencePoints: 2 },
        {
          offers: {
            units: [UNIT_ALTEM_MAGES],
            spells: [SPELL_FIREBALL],
            advancedActions: [],
            monasteryAdvancedActions: [],
          },
        },
      );
      const blueModel = buildSiteParleyModel(blueCity.state, blueCity.player, []);
      dom.render(
        <OverlayProvider>
          <GameContext.Provider value={createMockGameContext(blueCity.state, [])}>
            <SiteParleyTray
              model={blueModel}
              epoch={9}
              isYielding={false}
              onDispatch={onDispatch}
              onOpenHealing={onOpenHealing}
            />
          </GameContext.Provider>
        </OverlayProvider>,
      );
      expect(dom.query('[data-testid="parley-tab-units"]')?.getAttribute("aria-selected")).toBe("true");
      expect(dom.query('[data-testid="parley-offer-altem_mages"]') !== null).toBe(true);
      act(() => {
        (dom.query('[data-testid="parley-tab-spells"]') as HTMLButtonElement | null)?.click();
      });
      expect(dom.query('[data-testid="parley-tab-spells"]')?.getAttribute("aria-selected")).toBe("true");
      expect(dom.query('[data-testid="parley-offer-fireball"]') !== null).toBe(true);
    } finally {
      dom.unmount();
    }
  });

  it("shows arrival and parley footers plus unit effective costs in SitePanel", () => {
    const { state } = makeParleyState(
      makeSite(SITE_VILLAGE),
      { reputation: 2 },
      {
        offers: {
          units: [UNIT_PEASANTS],
          spells: [],
          advancedActions: [],
          monasteryAdvancedActions: [],
        },
      },
    );
    const hex = state.map.hexes[hexKey(SITE_COORD)]!;

    const renderPanel = (props: { isPlayerHere?: boolean; isInteractingHere?: boolean }) => (
      <OverlayProvider>
        <GameContext.Provider value={createMockGameContext(state, [])}>
          <SitePanel isOpen siteOptions={null} hex={hex} onClose={() => {}} {...props} />
        </GameContext.Provider>
      </OverlayProvider>
    );

    const dom = mountInDom(renderPanel({ isPlayerHere: true, isInteractingHere: true }));
    try {
      expect(dom.container.textContent).toContain("Parley in progress at this site");
      expect(dom.container.textContent).toContain("Peasants (3 Influence)");

      dom.render(renderPanel({ isPlayerHere: true, isInteractingHere: false }));
      expect(dom.container.textContent).toContain(
        "You are standing here. Use your turn plate or press Space to act.",
      );
      expect(dom.container.textContent).not.toContain("Scouting mode");

      dom.render(renderPanel({ isPlayerHere: false, isInteractingHere: false }));
      expect(dom.container.textContent).toContain("Scouting mode. Move here to interact.");
    } finally {
      dom.unmount();
    }
  });

  it("explains 'Not usable during parley' and highlights sideways Influence in UnifiedCardMenu", () => {
    const { state, player } = makeParleyState(makeSite(SITE_VILLAGE), {
      hand: [CARD_MARCH],
      isInteracting: true,
    });
    expect(getBasicDisabledReason(state, player)).toBe("Not usable during parley");

    const sidewaysInfluence: LegalAction = {
      PlayCardSideways: {
        hand_index: 0,
        card_id: CARD_MARCH,
        sideways_as: PLAY_SIDEWAYS_AS_INFLUENCE,
      },
    };
    const sidewaysMove: LegalAction = {
      PlayCardSideways: {
        hand_index: 0,
        card_id: CARD_MARCH,
        sideways_as: PLAY_SIDEWAYS_AS_MOVE,
      },
    };
    let dispatchRef: ((action: CardInteractionAction) => void) | null = null;
    function Probe() {
      dispatchRef = useCardInteraction().dispatch;
      return null;
    }

    const dom = mountInDom(
      <OverlayProvider>
        <GameContext.Provider value={createMockGameContext(state, [sidewaysInfluence, sidewaysMove])}>
          <CardInteractionProvider>
            <Probe />
            <UnifiedCardMenu />
          </CardInteractionProvider>
        </GameContext.Provider>
      </OverlayProvider>,
    );
    try {
      const cardActions = groupCardActions([sidewaysInfluence, sidewaysMove]).get(0)!;
      act(() => {
        dispatchRef?.({
          type: CARD_INTERACTION_OPEN_MENU,
          cardId: CARD_MARCH,
          cardIndex: 0,
          snapshotEpoch: 1,
          cardActions,
        });
      });
      expect(dom.container.textContent).toContain("Not usable during parley");
      const highlighted = dom.query('[data-parley-sideways="true"]');
      expect(highlighted !== null).toBe(true);
      expect(highlighted?.textContent).toContain("Influence");
    } finally {
      dom.unmount();
    }
  });

  it("cohesively updates TurnActions: arrival preview, hidden Move, Effective Influence, deduplicated FreeMoves, demoted End Turn, and disabled hint", () => {
    // 1. Pre-parley arrival preview under Talk to the locals
    const pre = makeParleyState(
      makeSite(SITE_VILLAGE),
      { isInteracting: false, movePoints: 3, influencePoints: 0, reputation: 2 },
      {
        offers: {
          units: [UNIT_PEASANTS],
          spells: [],
          advancedActions: [],
          monasteryAdvancedActions: [],
        },
      },
    );
    const renderTurn = (
      state: ClientGameState,
      actions: LegalAction[],
      isParleyTrayVisible: boolean,
    ) => (
      <AnimationDispatcherProvider>
        <GameIntroProvider initialComplete>
          <GameContext.Provider value={createMockGameContext(state, actions)}>
            <TurnActions isParleyTrayVisible={isParleyTrayVisible} onOpenOffer={() => {}} />
          </GameContext.Provider>
        </GameIntroProvider>
      </AnimationDispatcherProvider>
    );

    const dom = mountInDom(renderTurn(pre.state, ["BeginInteraction", "EndTurn"], false));
    try {
      expect(dom.query('[data-testid="move-detail-interact"]')?.textContent).toBe(
        "1 unit to recruit, healing at 3 Influence, reputation adds 1",
      );

      // 2. Active Parley before playing a card: Move hidden, Effective Influence shown, disabled End Turn explained
      const parleyBeforeCard = makeParleyState(makeSite(SITE_VILLAGE), {
        isInteracting: true,
        movePoints: 4,
        influencePoints: 0,
        reputation: 2, // +1 rep -> 1 effective
        playedCardFromHandThisTurn: false,
      });
      dom.render(renderTurn(parleyBeforeCard.state, ["Undo"], true));
      expect(dom.query(".turn-tally")?.textContent).not.toContain("Move");
      expect(dom.query(".turn-tally")?.textContent).toContain("1");
      expect(dom.query(".turn-tally")?.textContent).toContain("Influence");
      expect(dom.query('[data-testid="parley-end-turn-hint"]')?.textContent).toBe(
        "Play a card to finish, or Undo to leave parley.",
      );

      // 3. Active Parley with affordable recruit: End Turn demoted, FreeMoves omits duplicate Recruit when tray visible
      const parleyAffordable = makeParleyState(makeSite(SITE_VILLAGE), {
        isInteracting: true,
        influencePoints: 4,
        playedCardFromHandThisTurn: true,
      });
      const recruitActions: LegalAction[] = [
        { RecruitUnit: { unit_id: UNIT_PEASANTS, offer_index: 0, influence_cost: 4 } },
        "EndTurn",
      ];
      dom.render(renderTurn(parleyAffordable.state, recruitActions, true));
      expect(dom.query('[data-testid="end-turn-btn"]')?.getAttribute("data-demoted")).toBe("true");
      expect(dom.container.textContent).not.toContain("Recruit a Unit");
      expect(dom.query('[data-testid="parley-end-turn-hint"]') === null).toBe(true);

      // Collapsing tray to Map view restores Recruit button in FreeMoves
      dom.render(renderTurn(parleyAffordable.state, recruitActions, false));
      expect(dom.container.textContent).toContain("Recruit a Unit");

      // Wave 2 P2 polish: when nothing is Influence-gated (e.g. command slots full after recruiting),
      // avoid misleading "Play cards for Influence" guidance.
      const parleyAfterRecruit = makeParleyState(
        makeSite(SITE_VILLAGE),
        {
          isInteracting: true,
          influencePoints: 1,
          commandTokens: 1,
          playedCardFromHandThisTurn: true,
          units: [
            {
              instanceId: "unit_0",
              unitId: UNIT_PEASANTS,
              level: 1,
              state: UNIT_STATE_READY,
              wounded: false,
              woundCount: 0,
            },
          ],
        },
        {
          offers: {
            units: [UNIT_PEASANTS],
            spells: [],
            advancedActions: [],
            monasteryAdvancedActions: [],
          },
        },
      );
      const afterRecruitModel = buildSiteParleyModel(
        parleyAfterRecruit.state,
        parleyAfterRecruit.player,
        ["EndTurn"],
      );
      expect(afterRecruitModel?.instruction).toBe(
        "Nothing more available here. End your turn when ready.",
      );

      // Also verify Mana Blue constant is exercised cleanly for spell color checks
      expect(MANA_BLUE).toBe("blue");
    } finally {
      dom.unmount();
    }
  });

  it("SiteParleyTray marks data-yielding='true' when CardInteractionContext is non-idle even with isYielding={false}", () => {
    const village = makeParleyState(
      makeSite(SITE_VILLAGE),
      { isInteracting: true, influencePoints: 4 },
      {
        offers: {
          units: [UNIT_PEASANTS],
          spells: [],
          advancedActions: [],
          monasteryAdvancedActions: [],
        },
      },
    );
    const model = buildSiteParleyModel(village.state, village.player, [
      { RecruitUnit: { unit_id: UNIT_PEASANTS, offer_index: 0, influence_cost: 4 } },
    ]);
    expect(model).not.toBeNull();

    const dom = mountInDom(
      <OverlayProvider>
        <GameContext.Provider value={createMockGameContext(village.state, [])}>
          <CardInteractionContext.Provider
            value={{
              state: {
                type: CARD_INTERACTION_STATE_ACTION_SELECT,
                cardId: CARD_MARCH,
                cardIndex: 0,
                snapshotEpoch: 1,
                cardActions: {
                  cardId: CARD_MARCH,
                  handIndex: 0,
                  powered: [],
                  sideways: [],
                },
              },
              dispatch: () => {},
            }}
          >
            <SiteParleyTray
              model={model!}
              epoch={1}
              isYielding={false}
              onDispatch={() => {}}
              onOpenHealing={() => {}}
            />
          </CardInteractionContext.Provider>
        </GameContext.Provider>
      </OverlayProvider>,
    );

    try {
      const tray = dom.query('[data-testid="site-parley-tray"]');
      expect(tray).not.toBeNull();
      expect(tray?.getAttribute("data-yielding")).toBe("true");
    } finally {
      dom.unmount();
    }
  });

  it("mirrors commerce.rs RecruitDiscount modifiers in unaffordable unit shortfall and detail text", () => {
    // 1. Charm (-3, 0 Rep) on Peasants (base 4): 0 Inf -> need 1 more (display 1 Inf, base 4).
    const charmState = makeParleyState(
      makeSite(SITE_VILLAGE),
      {
        influencePoints: 0,
        reputation: 0,
        recruitDiscounts: [{ discount: 3, reputationChange: 0 }],
      },
      {
        offers: {
          units: [UNIT_PEASANTS],
          spells: [],
          advancedActions: [],
          monasteryAdvancedActions: [],
        },
      },
    );
    const charmModel = buildSiteParleyModel(charmState.state, charmState.player, []);
    const charmUnit = charmModel?.categories.find((c) => c.id === PARLEY_OFFER_TAB_UNITS)?.cards[0];
    expect(charmUnit?.caption).toBe("Need 1 more Influence");
    expect(charmUnit?.detail).toBe("1 Influence (base 4)");

    // 2. Ruthless Coercion (-2, -1 Rep) on Utem Guardsmen (base 5): 1 Inf -> need 2 more, notes -1 Rep.
    const coercionState = makeParleyState(
      makeSite(SITE_KEEP, { isConquered: true, owner: "player_0" }),
      {
        influencePoints: 1,
        reputation: 0,
        recruitDiscounts: [{ discount: 2, reputationChange: -1 }],
      },
      {
        offers: {
          units: [UNIT_UTEM_GUARDSMEN],
          spells: [],
          advancedActions: [],
          monasteryAdvancedActions: [],
        },
      },
    );
    const coercionModel = buildSiteParleyModel(coercionState.state, coercionState.player, []);
    const coercionUnit = coercionModel?.categories.find((c) => c.id === PARLEY_OFFER_TAB_UNITS)?.cards[0];
    expect(coercionUnit?.caption).toBe("Need 2 more Influence");
    expect(coercionUnit?.detail).toBe("3 Influence (-1 Rep, base 5)");

    // 3. When non-penalizing discount is >= penalizing discount, do not attach a Rep penalty.
    const bothCharmWins = makeParleyState(
      makeSite(SITE_KEEP, { isConquered: true, owner: "player_0" }),
      {
        influencePoints: 0,
        reputation: 0,
        recruitDiscounts: [
          { discount: 3, reputationChange: 0 },
          { discount: 2, reputationChange: -1 },
        ],
      },
      {
        offers: {
          units: [UNIT_UTEM_GUARDSMEN],
          spells: [],
          advancedActions: [],
          monasteryAdvancedActions: [],
        },
      },
    );
    const charmWinsCard = buildSiteParleyModel(bothCharmWins.state, bothCharmWins.player, [])
      ?.categories.find((c) => c.id === PARLEY_OFFER_TAB_UNITS)?.cards[0];
    expect(charmWinsCard?.caption).toBe("Need 2 more Influence");
    expect(charmWinsCard?.detail).toBe("2 Influence (base 5)");

    // 4. When penalizing discount is strictly stronger than non-penalizing discount, show its shortfall + Rep penalty.
    const bothPenalizingWins = makeParleyState(
      makeSite(SITE_KEEP, { isConquered: true, owner: "player_0" }),
      {
        influencePoints: 0,
        reputation: 0,
        recruitDiscounts: [
          { discount: 1, reputationChange: 0 },
          { discount: 3, reputationChange: -1 },
        ],
      },
      {
        offers: {
          units: [UNIT_UTEM_GUARDSMEN],
          spells: [],
          advancedActions: [],
          monasteryAdvancedActions: [],
        },
      },
    );
    const penalizingWinsCard = buildSiteParleyModel(
      bothPenalizingWins.state,
      bothPenalizingWins.player,
      [],
    )?.categories.find((c) => c.id === PARLEY_OFFER_TAB_UNITS)?.cards[0];
    expect(penalizingWinsCard?.caption).toBe("Need 2 more Influence");
    expect(penalizingWinsCard?.detail).toBe("2 Influence (-1 Rep, base 5)");

    // 5. Magical Glade respects RecruitDiscount too (Altem Mages base 8, Charm -3 -> 5 Inf).
    const gladeState = makeParleyState(
      makeSite(SITE_MAGICAL_GLADE),
      {
        influencePoints: 2,
        reputation: 0,
        recruitDiscounts: [{ discount: 3, reputationChange: 0 }],
      },
      {
        offers: {
          units: [UNIT_MAGIC_FAMILIARS],
          spells: [],
          advancedActions: [],
          monasteryAdvancedActions: [],
        },
      },
    );
    const gladeUnit = buildSiteParleyModel(gladeState.state, gladeState.player, [])
      ?.categories.find((c) => c.id === PARLEY_OFFER_TAB_UNITS)?.cards[0];
    const familiarBase = 6;
    expect(gladeUnit?.caption).toBe(`Need ${familiarBase - 3 - 2} more Influence`);
    expect(gladeUnit?.detail).toBe(`3 Influence (base ${familiarBase})`);

    // 6. Bonds of Loyalty reducing pre-discount cost to 0 (e.g. Peasants base 4 - 5 = 0) ignores penalizing discount (no Rep penalty / shortfall).
    const bondsZero = makeParleyState(
      makeSite(SITE_VILLAGE),
      {
        influencePoints: 0,
        reputation: 0,
        commandTokens: 1,
        skills: [SKILL_NOROWAS_BONDS_OF_LOYALTY],
        recruitDiscounts: [{ discount: 2, reputationChange: -1 }],
      },
      {
        offers: {
          units: [UNIT_PEASANTS],
          spells: [],
          advancedActions: [],
          monasteryAdvancedActions: [],
        },
      },
    );
    const bondsZeroCard = buildSiteParleyModel(bondsZero.state, bondsZero.player, [])
      ?.categories.find((c) => c.id === PARLEY_OFFER_TAB_UNITS)?.cards[0];
    expect(bondsZeroCard?.caption).toBe("Cannot recruit this turn");
    expect(bondsZeroCard?.detail).toBeUndefined();

    // 7. Reversed reputation (Thugs base 5, rep +2 -> +1) with Ruthless Coercion (-2, -1 Rep):
    //    netPrice = 5 + 1 = 6; with Coercion -> 4; played 0 -> shortfall 4, detail notes reversed rep + -1 Rep.
    const thugsCoercion = makeParleyState(
      makeSite(SITE_VILLAGE),
      {
        influencePoints: 0,
        reputation: 2,
        reputationBonusAppliedThisTurn: false,
        recruitDiscounts: [{ discount: 2, reputationChange: -1 }],
      },
      {
        offers: {
          units: [UNIT_THUGS],
          spells: [],
          advancedActions: [],
          monasteryAdvancedActions: [],
        },
      },
    );
    const thugsCard = buildSiteParleyModel(thugsCoercion.state, thugsCoercion.player, [])
      ?.categories.find((c) => c.id === PARLEY_OFFER_TAB_UNITS)?.cards[0];
    expect(thugsCard?.caption).toBe("Need 4 more Influence");
    expect(thugsCard?.detail).toBe("4 Influence, reversed rep, -1 Rep (base 5)");
  });

  it("explains missing basic mana for Magic Familiars and opens mana color picker when multiple colors are legal", () => {
    const noMana = makeParleyState(
      makeSite(SITE_MAGICAL_GLADE),
      {
        influencePoints: 6,
        crystals: { red: 0, blue: 0, green: 0, white: 0 },
        manaTokens: [],
        usedManaFromSource: true,
      },
      {
        offers: {
          units: [UNIT_MAGIC_FAMILIARS],
          spells: [],
          advancedActions: [],
          monasteryAdvancedActions: [],
        },
      },
    );
    const noManaCard = buildSiteParleyModel(noMana.state, noMana.player, [])
      ?.categories.find((c) => c.id === PARLEY_OFFER_TAB_UNITS)?.cards[0];
    expect(noManaCard?.canAcquire).toBe(false);
    expect(noManaCard?.caption).toBe("Need 1 basic mana");

    const recruitRed: LegalAction = {
      RecruitUnit: {
        unit_id: UNIT_MAGIC_FAMILIARS,
        offer_index: 0,
        influence_cost: 6,
        mana_color: "red",
      },
    };
    const recruitWhite: LegalAction = {
      RecruitUnit: {
        unit_id: UNIT_MAGIC_FAMILIARS,
        offer_index: 0,
        influence_cost: 6,
        mana_color: "white",
      },
    };
    const multiManaModel = buildSiteParleyModel(noMana.state, noMana.player, [
      recruitRed,
      recruitWhite,
    ]);
    const mfCard = multiManaModel?.categories
      .find((c) => c.id === PARLEY_OFFER_TAB_UNITS)
      ?.cards[0];
    expect(mfCard?.canAcquire).toBe(true);
    expect(mfCard?.caption).toBe("Recruit for 6 Influence + mana");
    expect(mfCard?.recruitSlotOptions).toHaveLength(2);

    const onDispatch = mock(() => {});
    const dom = mountInDom(
      <OverlayProvider>
        <GameContext.Provider value={createMockGameContext(noMana.state, [recruitRed, recruitWhite])}>
          <SiteParleyTray
            model={multiManaModel}
            epoch={9}
            isYielding={false}
            onDispatch={onDispatch}
            onOpenHealing={() => {}}
          />
        </GameContext.Provider>
      </OverlayProvider>,
    );
    try {
      const btn = dom.query('[data-testid="parley-offer-magic_familiars"] button') as HTMLButtonElement | null;
      expect(btn !== null).toBe(true);
      act(() => btn?.click());
      expect(dom.query('[data-testid="bonds-recruit-slot-dialog"]') !== null).toBe(true);
      act(() => {
        (dom.query('[data-testid="recruit-slot-normal-mana-white"]') as HTMLButtonElement | null)?.click();
      });
      expect(onDispatch).toHaveBeenCalledWith(recruitWhite, 9);
    } finally {
      dom.unmount();
    }
  });
});
