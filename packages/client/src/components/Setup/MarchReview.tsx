/**
 * Beat III — March Out.
 *
 * The party and active rules recall on the left, the land they are heading into
 * on the right, and one button to begin.
 */

import { useEffect, useMemo, useRef, useState } from "react";
import type {
  CustomMapConfig,
  DayNightSequenceConfig,
  EnvyAndPityVariant,
  ExpansionId,
  FriendlyGameVariants,
  HeroId,
  MagicalSealsVariant,
  MegapolisConfig,
  RampageVariant,
  TeamId,
  VolkareCampVariantMode,
  VolkareCombatLevel,
  VolkareRaceLevel,
} from "@mage-knight/shared";
import {
  DEFAULT_HIGHER_LEVEL_INFLUENCE_PER_LEVEL,
  EXPANSION_DISPLAY_NAMES,
  RAMPAGE_VARIANT_DISPLAY_NAMES,
  RAMPAGE_VARIANT_NONE,
  TEAM_LABELS,
  VARIANT_INTERACTIVE_COMBAT_LABEL,
  VARIANT_LABEL_ACTION_UPGRADES,
  VARIANT_LABEL_AMBUSH_FULL,
  VARIANT_LABEL_AUCTION_HEROES,
  VARIANT_LABEL_CONTROL_OVER_OFFERS,
  VARIANT_LABEL_DRAFT_AT_START,
  VARIANT_LABEL_ENVY_AND_PITY,
  VARIANT_LABEL_GHOSTLY_ATTACKS,
  VARIANT_LABEL_HIGHER_LEVEL_START,
  VARIANT_LABEL_MAGICAL_SEALS,
  VARIANT_LABEL_MEGAPOLIS,
  VARIANT_LABEL_RANDOM_CITIES,
  VARIANT_LABEL_RANDOM_TILE_ORIENTATION,
  VARIANT_PURSUIT_LABEL,
  VARIANT_VOLKARE_CAMP_LABEL,
  VARIANT_VOLKARE_CAMP_OPTIONS,
  VOLKARE_CAMP_TILE_EXCLUDED,
  formatCustomMapSummary,
  formatDayNightSequenceSummary,
  formatEnvyAndPityLabel,
  formatFriendlyVariantLabels,
  formatMagicalSealsLabel,
  formatScenarioRounds,
  getLevelStats,
  getNonStandardDayNightSequence,
  hasCustomMapOverride,
} from "@mage-knight/shared";
import type { MapShape } from "../../rust/generated/MapShape";
import type { ScenarioMapTile } from "../../rust/generated/scenarioMaps";
import { observeElementsResize } from "../../utils/observeResize";
import { HeroHexFace, HeroTile } from "./HeroTile";
import { HERO_STARTING_DECK_SIZE, MANA_LABEL, metaFor } from "./heroMeta";
import { ScenarioMapPreview } from "./ScenarioMapPreview";
import type { SetupScenarioOption } from "./SetupScreen";
import { seatName } from "./seats";
import {
  VARIANT_KEY_ACTION_UPGRADES,
  VARIANT_KEY_AMBUSH,
  VARIANT_KEY_AUCTION_HEROES,
  VARIANT_KEY_BALANCED_DEVELOPMENT,
  VARIANT_KEY_COMPETITIVE_GLADES,
  VARIANT_KEY_CONTROL_OVER_OFFERS,
  VARIANT_KEY_DRAFT_AT_START,
  VARIANT_KEY_EPIC_DRUID_NIGHTS,
  VARIANT_KEY_FRIENDLY_MANA,
  VARIANT_KEY_GHOSTLY_ATTACKS,
  VARIANT_KEY_INTERACTIVE_COMBAT,
  VARIANT_KEY_JUST_FAME,
  VARIANT_KEY_NO_INTERACTIVE_SKILLS,
  VARIANT_KEY_NO_INTERACTIVE_SPELLS,
  VARIANT_KEY_NO_PVP_COMBAT,
  VARIANT_KEY_PURSUIT,
  VARIANT_KEY_RANDOM_CITIES,
  VARIANT_KEY_RANDOM_TILE_ORIENTATION,
  VARIANT_KEY_REVEALED_MAP,
  formatVolkareDifficultyLabel,
  getEnvyAndPityMarchRecall,
  getHigherLevelMarchRecall,
  getMagicalSealsMarchRecall,
  getMegapolisMarchRecall,
  getRampageMarchRecall,
  getVariantCatalogEntry,
  getVolkareCampMarchRecall,
} from "./variantCatalog";

const COMPACT_RULES_THRESHOLD = 4;

interface MarchActiveRule {
  readonly id: string;
  readonly label: string;
  readonly recall: string;
}

interface MarchReviewProps {
  readonly scenario: SetupScenarioOption;
  readonly seats: readonly (HeroId | null)[];
  readonly teams?: readonly TeamId[];
  readonly mapTiles: readonly ScenarioMapTile[] | undefined;
  readonly mapShape?: MapShape;
  readonly enabledExpansions?: readonly ExpansionId[];
  readonly dayNightSequence?: DayNightSequenceConfig;
  readonly balancedDevelopment?: boolean;
  readonly revealedMap?: boolean;
  readonly competitiveGlades?: boolean;
  readonly epicDruidNights?: boolean;
  readonly justFameVariant?: boolean;
  readonly randomCities?: boolean;
  readonly randomTileOrientation?: boolean;
  readonly ambushVariant?: boolean;
  readonly pursuitVariant?: boolean;
  readonly actionUpgrades?: boolean;
  readonly interactiveCombatEnabled?: boolean;
  readonly rampageVariant?: RampageVariant;
  readonly volkareCampTile?: VolkareCampVariantMode;
  readonly volkareCombatLevel?: VolkareCombatLevel;
  readonly volkareRaceLevel?: VolkareRaceLevel;
  readonly controlOverOffers?: boolean;
  readonly higherLevelStart?: {
    readonly startingLevel: number;
    readonly influencePerLevel?: number;
  };
  readonly draftAtStart?: boolean;
  readonly magicalSeals?: MagicalSealsVariant;
  readonly ghostlyAttacks?: boolean;
  readonly envyAndPity?: EnvyAndPityVariant;
  readonly auctionHeroes?: boolean;
  readonly friendlyVariants?: FriendlyGameVariants;
  readonly megapolis?: MegapolisConfig;
  readonly cityLevel?: number;
  readonly customMap?: CustomMapConfig;
  readonly isLaunchable: boolean;
  readonly stepDir?: "forward" | "back" | null;
  readonly onBack: () => void;
  readonly onLaunch: () => void;
}

export function MarchReview({
  scenario,
  seats,
  teams,
  mapTiles,
  mapShape,
  enabledExpansions = [],
  dayNightSequence,
  balancedDevelopment = false,
  revealedMap = false,
  competitiveGlades = false,
  epicDruidNights = false,
  justFameVariant = false,
  randomCities = false,
  randomTileOrientation = false,
  ambushVariant = false,
  pursuitVariant = false,
  actionUpgrades = false,
  interactiveCombatEnabled = false,
  rampageVariant = RAMPAGE_VARIANT_NONE,
  volkareCampTile = VOLKARE_CAMP_TILE_EXCLUDED,
  volkareCombatLevel,
  volkareRaceLevel,
  controlOverOffers = false,
  higherLevelStart,
  draftAtStart = false,
  magicalSeals,
  ghostlyAttacks = false,
  envyAndPity,
  auctionHeroes = false,
  friendlyVariants,
  megapolis,
  cityLevel,
  customMap,
  isLaunchable,
  stepDir = null,
  onBack,
  onLaunch,
}: MarchReviewProps) {
  const [showAllRuleNotes, setShowAllRuleNotes] = useState(false);
  const [inspectedRuleId, setInspectedRuleId] = useState<string | null>(null);
  const bodyRef = useRef<HTMLDivElement | null>(null);
  const [canScrollDown, setCanScrollDown] = useState(false);

  const party = seats.filter((seat): seat is HeroId => seat !== null);
  const nonStandardDayNight = getNonStandardDayNightSequence(dayNightSequence);
  const friendlyLabels = formatFriendlyVariantLabels(friendlyVariants);
  const soloHeroMeta = party.length === 1 && !auctionHeroes ? metaFor(party[0]!) : null;
  const startingLevel = higherLevelStart?.startingLevel ?? 1;
  const startingStats = getLevelStats(startingLevel);
  const mapTileCount = mapTiles?.length ?? 0;

  const activeRules = useMemo<readonly MarchActiveRule[]>(() => {
    const rules: MarchActiveRule[] = [];
    if (balancedDevelopment) {
      const entry = getVariantCatalogEntry(VARIANT_KEY_BALANCED_DEVELOPMENT);
      rules.push({ id: entry.id, label: entry.title, recall: entry.marchRecall });
    }
    if (revealedMap) {
      const entry = getVariantCatalogEntry(VARIANT_KEY_REVEALED_MAP);
      rules.push({ id: entry.id, label: entry.title, recall: entry.marchRecall });
    }
    if (competitiveGlades) {
      const entry = getVariantCatalogEntry(VARIANT_KEY_COMPETITIVE_GLADES);
      rules.push({ id: entry.id, label: entry.title, recall: entry.marchRecall });
    }
    if (epicDruidNights) {
      const entry = getVariantCatalogEntry(VARIANT_KEY_EPIC_DRUID_NIGHTS);
      rules.push({ id: entry.id, label: entry.title, recall: entry.marchRecall });
    }
    if (justFameVariant) {
      const entry = getVariantCatalogEntry(VARIANT_KEY_JUST_FAME);
      rules.push({ id: entry.id, label: entry.title, recall: entry.marchRecall });
    }
    if (rampageVariant !== RAMPAGE_VARIANT_NONE) {
      rules.push({
        id: "rampageVariant",
        label: RAMPAGE_VARIANT_DISPLAY_NAMES[rampageVariant],
        recall: getRampageMarchRecall(rampageVariant),
      });
    }
    if (ambushVariant) {
      rules.push({
        id: VARIANT_KEY_AMBUSH,
        label: VARIANT_LABEL_AMBUSH_FULL,
        recall: getVariantCatalogEntry(VARIANT_KEY_AMBUSH).marchRecall,
      });
    }
    if (pursuitVariant) {
      rules.push({
        id: VARIANT_KEY_PURSUIT,
        label: VARIANT_PURSUIT_LABEL,
        recall: getVariantCatalogEntry(VARIANT_KEY_PURSUIT).marchRecall,
      });
    }
    if (interactiveCombatEnabled) {
      rules.push({
        id: VARIANT_KEY_INTERACTIVE_COMBAT,
        label: VARIANT_INTERACTIVE_COMBAT_LABEL,
        recall: getVariantCatalogEntry(VARIANT_KEY_INTERACTIVE_COMBAT).marchRecall,
      });
    }
    if (magicalSeals) {
      rules.push({
        id: "magicalSeals",
        label: `${VARIANT_LABEL_MAGICAL_SEALS} (${formatMagicalSealsLabel(magicalSeals)})`,
        recall: getMagicalSealsMarchRecall(magicalSeals),
      });
    }
    if (ghostlyAttacks) {
      rules.push({
        id: VARIANT_KEY_GHOSTLY_ATTACKS,
        label: VARIANT_LABEL_GHOSTLY_ATTACKS,
        recall: getVariantCatalogEntry(VARIANT_KEY_GHOSTLY_ATTACKS).marchRecall,
      });
    }
    if (envyAndPity) {
      rules.push({
        id: "envyAndPity",
        label: `${VARIANT_LABEL_ENVY_AND_PITY} (${formatEnvyAndPityLabel(envyAndPity)})`,
        recall: getEnvyAndPityMarchRecall(envyAndPity),
      });
    }
    if (higherLevelStart) {
      const influencePerLevel =
        higherLevelStart.influencePerLevel ?? DEFAULT_HIGHER_LEVEL_INFLUENCE_PER_LEVEL;
      rules.push({
        id: "higherLevelStart",
        label: `${VARIANT_LABEL_HIGHER_LEVEL_START} (Level ${higherLevelStart.startingLevel}, ${influencePerLevel} Inf/lvl)`,
        recall: getHigherLevelMarchRecall(higherLevelStart.startingLevel, influencePerLevel),
      });
    }
    if (draftAtStart) {
      rules.push({
        id: VARIANT_KEY_DRAFT_AT_START,
        label: VARIANT_LABEL_DRAFT_AT_START,
        recall: getVariantCatalogEntry(VARIANT_KEY_DRAFT_AT_START).marchRecall,
      });
    }
    if (actionUpgrades) {
      rules.push({
        id: VARIANT_KEY_ACTION_UPGRADES,
        label: VARIANT_LABEL_ACTION_UPGRADES,
        recall: getVariantCatalogEntry(VARIANT_KEY_ACTION_UPGRADES).marchRecall,
      });
    }
    if (auctionHeroes) {
      rules.push({
        id: VARIANT_KEY_AUCTION_HEROES,
        label: VARIANT_LABEL_AUCTION_HEROES,
        recall: getVariantCatalogEntry(VARIANT_KEY_AUCTION_HEROES).marchRecall,
      });
    }
    if (controlOverOffers) {
      rules.push({
        id: VARIANT_KEY_CONTROL_OVER_OFFERS,
        label: VARIANT_LABEL_CONTROL_OVER_OFFERS,
        recall: getVariantCatalogEntry(VARIANT_KEY_CONTROL_OVER_OFFERS).marchRecall,
      });
    }
    if (megapolis) {
      const countText = megapolis.count === 2 ? "Two Megapolises" : "1 Megapolis";
      const secondLevelText =
        megapolis.count === 2 && megapolis.secondLevel !== undefined
          ? ` and Level ${megapolis.secondLevel}`
          : "";
      rules.push({
        id: "megapolis",
        label: `${VARIANT_LABEL_MEGAPOLIS} (${countText}, Level ${megapolis.level}${secondLevelText})`,
        recall: getMegapolisMarchRecall(megapolis),
      });
    }
    if (volkareCampTile !== VOLKARE_CAMP_TILE_EXCLUDED) {
      const optionLabel =
        VARIANT_VOLKARE_CAMP_OPTIONS.find((opt) => opt.value === volkareCampTile)?.label ??
        volkareCampTile;
      rules.push({
        id: "volkareCampTile",
        label: `${VARIANT_VOLKARE_CAMP_LABEL} (${optionLabel})`,
        recall: getVolkareCampMarchRecall(volkareCampTile),
      });
    }
    if (randomCities) {
      rules.push({
        id: VARIANT_KEY_RANDOM_CITIES,
        label: VARIANT_LABEL_RANDOM_CITIES,
        recall: getVariantCatalogEntry(VARIANT_KEY_RANDOM_CITIES).marchRecall,
      });
    }
    if (randomTileOrientation) {
      rules.push({
        id: VARIANT_KEY_RANDOM_TILE_ORIENTATION,
        label: VARIANT_LABEL_RANDOM_TILE_ORIENTATION,
        recall: getVariantCatalogEntry(VARIANT_KEY_RANDOM_TILE_ORIENTATION).marchRecall,
      });
    }
    if (friendlyLabels.length > 0 && friendlyVariants) {
      const recalls: string[] = [];
      if (friendlyVariants.friendlyMana) {
        recalls.push(getVariantCatalogEntry(VARIANT_KEY_FRIENDLY_MANA).marchRecall);
      }
      if (friendlyVariants.noInteractiveSpells) {
        recalls.push(getVariantCatalogEntry(VARIANT_KEY_NO_INTERACTIVE_SPELLS).marchRecall);
      }
      if (friendlyVariants.noInteractiveSkills) {
        recalls.push(getVariantCatalogEntry(VARIANT_KEY_NO_INTERACTIVE_SKILLS).marchRecall);
      }
      if (friendlyVariants.noPvpCombat) {
        recalls.push(getVariantCatalogEntry(VARIANT_KEY_NO_PVP_COMBAT).marchRecall);
      }
      rules.push({
        id: "friendlyVariants",
        label: `Friendly Rules (${friendlyLabels.join(", ")})`,
        recall: recalls.join(" "),
      });
    }
    return rules;
  }, [
    actionUpgrades,
    ambushVariant,
    auctionHeroes,
    balancedDevelopment,
    competitiveGlades,
    controlOverOffers,
    draftAtStart,
    envyAndPity,
    epicDruidNights,
    friendlyLabels,
    friendlyVariants,
    ghostlyAttacks,
    higherLevelStart,
    interactiveCombatEnabled,
    justFameVariant,
    magicalSeals,
    megapolis,
    pursuitVariant,
    rampageVariant,
    randomCities,
    randomTileOrientation,
    revealedMap,
    volkareCampTile,
  ]);

  const useCompactChips = activeRules.length >= COMPACT_RULES_THRESHOLD && !showAllRuleNotes;
  const inspectedRule = useMemo(
    () => activeRules.find((rule) => rule.id === inspectedRuleId) ?? activeRules[0] ?? null,
    [activeRules, inspectedRuleId]
  );

  useEffect(() => {
    const el = bodyRef.current;
    if (!el) return;
    const syncScroll = () => {
      const hasMore = el.scrollHeight - el.clientHeight - el.scrollTop > 8;
      setCanScrollDown((prev) => (prev === hasMore ? prev : hasMore));
    };
    syncScroll();
    el.addEventListener("scroll", syncScroll, { passive: true });
    const stopObserving = observeElementsResize([el], syncScroll);
    return () => {
      el.removeEventListener("scroll", syncScroll);
      stopObserving();
    };
  }, [activeRules.length, showAllRuleNotes, party.length, auctionHeroes]);

  return (
    <div
      className="setup-beat setup-beat--enter setup-march"
      data-step-dir={stepDir ?? undefined}
    >
      <div
        className="setup-march__body"
        ref={bodyRef}
        data-can-scroll-down={canScrollDown ? "true" : undefined}
        data-testid="march-scroll-body"
      >
      <section className="setup-march__brief">
        <h1 className="setup-feature__title">{scenario.title}</h1>
        <dl className="setup-feature__facts">
          <div>
            <dt>Goal</dt>
            <dd>{scenario.objective}</dd>
          </div>
          <div>
            <dt>Length</dt>
            <dd>{formatScenarioRounds(scenario.rounds)}</dd>
          </div>
          {enabledExpansions.length > 0 && (
            <div>
              <dt>With</dt>
              <dd>{enabledExpansions.map((id) => EXPANSION_DISPLAY_NAMES[id]).join(", ")}</dd>
            </div>
          )}
          {volkareCombatLevel && volkareRaceLevel && (
            <div data-testid="march-volkare-difficulty">
              <dt>Volkare</dt>
              <dd>
                Combat {formatVolkareDifficultyLabel(volkareCombatLevel)}, Race{" "}
                {formatVolkareDifficultyLabel(volkareRaceLevel)}
              </dd>
            </div>
          )}
          {nonStandardDayNight && (
            <div>
              <dt>Cycle</dt>
              <dd>{formatDayNightSequenceSummary(nonStandardDayNight)}</dd>
            </div>
          )}
          {cityLevel !== undefined && (
            <div>
              <dt>Cities</dt>
              <dd>Level {cityLevel}</dd>
            </div>
          )}
          {hasCustomMapOverride(customMap) && (
            <div>
              <dt>Map</dt>
              <dd>{formatCustomMapSummary(customMap)}</dd>
            </div>
          )}
        </dl>

        {activeRules.length > 0 && (
          <section
            className="setup-march__rules"
            aria-label="Active rules"
            data-testid="march-active-rules"
          >
            <div className="setup-march__rules-head">
              <h2 className="setup-march__rules-title">
                Active rules
                {activeRules.length >= COMPACT_RULES_THRESHOLD && (
                  <span className="setup-march__rules-count">{activeRules.length}</span>
                )}
              </h2>
              {activeRules.length >= COMPACT_RULES_THRESHOLD && (
                <button
                  type="button"
                  className="setup-march__rules-toggle"
                  aria-expanded={showAllRuleNotes}
                  data-testid="march-rules-toggle"
                  onClick={() => setShowAllRuleNotes((prev) => !prev)}
                >
                  {showAllRuleNotes ? "Hide rule notes" : "Show rule notes"}
                </button>
              )}
            </div>

            {useCompactChips ? (
              <div className="setup-march__rules-compact">
                <div className="setup-march__rule-chips" role="list">
                  {activeRules.map((rule) => {
                    const isSelected = inspectedRule?.id === rule.id;
                    return (
                      <button
                        key={rule.id}
                        type="button"
                        role="listitem"
                        className={`setup-march__rule-chip ${isSelected ? "is-selected" : ""}`}
                        onMouseEnter={() => setInspectedRuleId(rule.id)}
                        onFocus={() => setInspectedRuleId(rule.id)}
                        onClick={() => setInspectedRuleId(rule.id)}
                      >
                        {rule.label}
                      </button>
                    );
                  })}
                </div>
                {inspectedRule && (
                  <p className="setup-march__rule-preview" data-testid="march-rule-preview">
                    <strong>{inspectedRule.label}:</strong> {inspectedRule.recall}
                  </p>
                )}
              </div>
            ) : (
              <ul className="setup-march__rules-list">
                {activeRules.map((rule) => (
                  <li key={rule.id} className="setup-march__rule-item">
                    <strong className="setup-march__rule-name">{rule.label}</strong>
                    <span className="setup-march__rule-recall">{rule.recall}</span>
                  </li>
                ))}
              </ul>
            )}
          </section>
        )}
      </section>

      {auctionHeroes ? (
        <section className="setup-feature">
          <h2 className="setup-feature__title">{VARIANT_LABEL_AUCTION_HEROES}</h2>
          <p className="setup-feature__premise">
            Heroes will be selected and auctioned for Fame in random order after launch.
          </p>
        </section>
      ) : (
        <div className="setup-march__party">
          <HeroTile
            heroes={party}
            label="Your party"
            renderHero={(heroId, index, style) => (
              <div key={heroId} className="setup-hex is-seated" style={style}>
                <HeroHexFace
                  heroId={heroId}
                  note={
                    party.length > 1
                      ? teams?.[index]
                        ? `${seatName(index)}, ${TEAM_LABELS[teams[index]!]}`
                        : seatName(index)
                      : null
                  }
                />
              </div>
            )}
          />

          <section
            className="setup-march__expedition"
            aria-label="Expedition summary"
            data-testid="march-expedition-summary"
          >
            <h2 className="setup-march__expedition-title">Expedition summary</h2>
            <dl className="setup-march__expedition-grid">
              <div>
                <dt>{soloHeroMeta ? "Knight" : "Party"}</dt>
                <dd>
                  {soloHeroMeta
                    ? `${soloHeroMeta.name}, ${MANA_LABEL[soloHeroMeta.mana]}`
                    : `${party.length} Mage Knights`}
                </dd>
              </div>
              <div>
                <dt>Starting kit</dt>
                <dd>
                  {`Level ${startingLevel}, Armor ${startingStats.armor}, Hand limit ${startingStats.handLimit}, ${HERO_STARTING_DECK_SIZE} cards`}
                </dd>
              </div>
              {soloHeroMeta && (
                <div>
                  <dt>Signatures</dt>
                  <dd>{soloHeroMeta.signatureCards.map((c) => c.name).join(", ")}</dd>
                </div>
              )}
              {mapTileCount > 0 && (
                <div>
                  <dt>Map preview</dt>
                  <dd>{`${mapTileCount} tiles`}</dd>
                </div>
              )}
            </dl>
          </section>
        </div>
      )}
      </div>

      <div className="setup-march__actions">
        {canScrollDown && (
          <span className="setup-march__scroll-cue" aria-hidden="true" data-testid="march-scroll-cue">
            Scroll details above
          </span>
        )}
        <button
          type="button"
          className="setup-button setup-button--primary"
          disabled={!isLaunchable}
          onClick={onLaunch}
        >
          March out
        </button>
        <button type="button" className="setup-button setup-button--ghost" onClick={onBack}>
          {auctionHeroes ? "Change adventure" : "Change the party"}
        </button>
      </div>

      {mapTiles && <ScenarioMapPreview tiles={mapTiles} mapShape={mapShape} />}
    </div>
  );
}
