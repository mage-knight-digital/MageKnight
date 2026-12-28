/**
 * Beat I — Choose the Adventure.
 *
 * Scenarios on the left, the selected one's details beside them, and an example
 * of its map filling the rest. The player chooser lives HERE, bound to the
 * selected scenario's min/max, so picking the adventure and sizing the table
 * are one logical moment that flows into taking seats.
 */

import { useEffect, useRef, useState } from "react";
import type {
  DayNightMode,
  DayNightSequenceConfig,
  EnvyAndPityVariant,
  ExpansionId,
  FriendlyGameVariantKey,
  FriendlyGameVariants,
  MagicalSealsVariant,
  RampageVariant,
  TimeOfDay,
  VolkareCampVariantMode,
  VolkareCombatLevel,
  VolkareRaceLevel,
} from "@mage-knight/shared";
import {
  ALL_EXPANSIONS,
  ALL_RAMPAGE_VARIANTS,
  CUSTOM_MAP_SHAPES,
  VOLKARE_COMBAT_LEVELS,
  VOLKARE_RACE_LEVELS,
  isVolkareScenario,
  DAY_NIGHT_MODE_ALL_DAY,
  DAY_NIGHT_MODE_ALL_NIGHT,
  DAY_NIGHT_MODE_CUSTOM,
  DAY_NIGHT_MODE_DARKNESS_IS_COMING,
  DAY_NIGHT_MODE_NIGHT_ARRIVAL,
  DAY_NIGHT_MODE_STANDARD,
  DEFAULT_CUSTOM_DAY_NIGHT_PATTERN,
  EXPANSION_DISPLAY_NAMES,
  EXPANSION_SHADES_OF_TEZLA,
  ENVY_AND_PITY_INTENSE,
  ENVY_AND_PITY_NORMAL,
  MAGICAL_SEALS_HEAVY,
  MAGICAL_SEALS_MILD,
  MAX_CITY_LEVEL,
  MAX_HIGHER_LEVEL,
  MAX_HIGHER_LEVEL_INFLUENCE_PER_LEVEL,
  MAX_MEGAPOLIS_LEVEL,
  MIN_CITY_LEVEL,
  MIN_HIGHER_LEVEL,
  MIN_MEGAPOLIS_LEVEL,
  RAMPAGE_VARIANT_DESCRIPTION,
  RAMPAGE_VARIANT_DISPLAY_NAMES,
  RAMPAGE_VARIANT_LABEL,
  TIME_OF_DAY_DAY,
  TIME_OF_DAY_NIGHT,
  VARIANT_ACTION_UPGRADES_HINT,
  VARIANT_LABEL_ACTION_UPGRADES,
  VARIANT_LABEL_AMBUSH,
  VARIANT_LABEL_AUCTION_HEROES,
  VARIANT_LABEL_CONTROL_OVER_OFFERS,
  VARIANT_LABEL_FRIENDLY_MANA,
  VARIANT_LABEL_GHOSTLY_ATTACKS,
  VARIANT_LABEL_ENVY_AND_PITY,
  VARIANT_LABEL_MAGICAL_SEALS,
  VARIANT_LABEL_HIGHER_LEVEL_START,
  VARIANT_LABEL_DRAFT_AT_START,
  VARIANT_LABEL_MEGAPOLIS,
  VARIANT_LABEL_NO_INTERACTIVE_SKILLS,
  VARIANT_LABEL_NO_INTERACTIVE_SPELLS,
  VARIANT_LABEL_NO_PVP_COMBAT,
  VARIANT_LABEL_RANDOM_CITIES,
  VARIANT_LABEL_RANDOM_TILE_ORIENTATION,
  VARIANT_INTERACTIVE_COMBAT_DESCRIPTION,
  VARIANT_INTERACTIVE_COMBAT_LABEL,
  VARIANT_PURSUIT_DESCRIPTION,
  VARIANT_PURSUIT_LABEL,
  VARIANT_VOLKARE_CAMP_LABEL,
  VARIANT_VOLKARE_CAMP_OPTIONS,
  expandDayNightSequencePreview,
  formatScenarioRounds,
  formatTimeOfDay,
  formatTimeOfDayGlyph,
} from "@mage-knight/shared";
import { MAX_CUSTOM_DAY_NIGHT_PATTERN_LEN } from "../../rust";
import type { ScenarioMapDefaults, ScenarioMapTile } from "../../rust/generated/scenarioMaps";
import {
  CUSTOM_MAP_SHAPE_BUTTON_LABELS,
  minCountrysideForShape,
  type ResolvedMapSettings,
} from "./customMapPreview";
import { ScenarioMapPreview } from "./ScenarioMapPreview";
import type { SetupCityLevelInfo, SetupScenarioKey, SetupScenarioOption } from "./SetupScreen";

const DEFAULT_PREVIEW_ROUNDS = 6;

const DAY_NIGHT_MODE_OPTIONS: readonly { readonly mode: DayNightMode; readonly label: string }[] = [
  { mode: DAY_NIGHT_MODE_STANDARD, label: "Standard" },
  { mode: DAY_NIGHT_MODE_ALL_DAY, label: "All Day" },
  { mode: DAY_NIGHT_MODE_ALL_NIGHT, label: "All Night" },
  { mode: DAY_NIGHT_MODE_NIGHT_ARRIVAL, label: "Night Arrival" },
  { mode: DAY_NIGHT_MODE_DARKNESS_IS_COMING, label: "Darkness is Coming" },
  { mode: DAY_NIGHT_MODE_CUSTOM, label: "Custom" },
];

interface AdventureStepProps {
  readonly scenarios: readonly SetupScenarioOption[];
  readonly categoryLabels: Record<string, string>;
  readonly selectedScenarioKey: SetupScenarioKey;
  readonly scenario: SetupScenarioOption;
  readonly playerCount: number;
  readonly mapTiles?: readonly ScenarioMapTile[];
  readonly isLaunchable: boolean;
  readonly nextLabel?: string;
  readonly enabledExpansions?: readonly ExpansionId[];
  readonly requiredExpansions?: readonly ExpansionId[];
  readonly onToggleExpansion?: (expansionId: ExpansionId) => void;
  readonly dayNightSequence?: DayNightSequenceConfig;
  readonly savedCustomPattern?: readonly TimeOfDay[];
  readonly onDayNightSequenceChange?: (sequence: DayNightSequenceConfig) => void;
  readonly balancedDevelopment?: boolean;
  readonly onToggleBalancedDevelopment?: () => void;
  readonly revealedMap?: boolean;
  readonly onToggleRevealedMap?: () => void;
  readonly competitiveGlades?: boolean;
  readonly onToggleCompetitiveGlades?: () => void;
  readonly epicDruidNights?: boolean;
  readonly onToggleEpicDruidNights?: () => void;
  readonly justFameVariant?: boolean;
  readonly onToggleJustFameVariant?: () => void;
  readonly randomCities?: boolean;
  readonly onToggleRandomCities?: () => void;
  readonly randomTileOrientation?: boolean;
  readonly onToggleRandomTileOrientation?: () => void;
  readonly ambushVariant?: boolean;
  readonly onToggleAmbushVariant?: () => void;
  readonly pursuitVariant?: boolean;
  readonly onTogglePursuitVariant?: () => void;
  readonly actionUpgrades?: boolean;
  readonly onToggleActionUpgrades?: () => void;
  readonly interactiveCombatEnabled?: boolean;
  readonly onToggleInteractiveCombat?: () => void;
  readonly rampageVariant?: RampageVariant;
  readonly onRampageVariantChange?: (variant: RampageVariant) => void;
  readonly volkareCampTile?: VolkareCampVariantMode;
  readonly onVolkareCampTileChange?: (mode: VolkareCampVariantMode) => void;
  /** Solo-only Lost Legion variant toggle (omitted for multiplayer/online). */
  readonly controlOverOffers?: boolean;
  readonly onToggleControlOverOffers?: () => void;
  readonly higherLevelStartEnabled?: boolean;
  readonly higherLevelStartingLevel?: number;
  readonly higherLevelInfluencePerLevel?: number;
  readonly onToggleHigherLevelStart?: () => void;
  readonly onHigherLevelStartingLevelChange?: (level: number) => void;
  readonly onHigherLevelInfluencePerLevelChange?: (value: number) => void;
  readonly draftAtStart?: boolean;
  readonly onToggleDraftAtStart?: () => void;
  readonly volkareCombatLevel?: VolkareCombatLevel;
  readonly volkareRaceLevel?: VolkareRaceLevel;
  readonly onVolkareCombatLevelChange?: (level: VolkareCombatLevel) => void;
  readonly onVolkareRaceLevelChange?: (level: VolkareRaceLevel) => void;
  readonly magicalSeals?: MagicalSealsVariant;
  readonly onMagicalSealsChange?: (variant: MagicalSealsVariant | undefined) => void;
  readonly ghostlyAttacks?: boolean;
  readonly onGhostlyAttacksChange?: (enabled: boolean) => void;
  readonly envyAndPity?: EnvyAndPityVariant;
  readonly onEnvyAndPityChange?: (variant: EnvyAndPityVariant | undefined) => void;
  readonly auctionHeroes?: boolean;
  readonly onToggleAuctionHeroes?: () => void;
  readonly friendlyVariants?: FriendlyGameVariants;
  readonly onToggleFriendlyVariant?: (key: FriendlyGameVariantKey) => void;
  readonly megapolisCityCount?: 1 | 2 | 3;
  readonly megapolisMode?: 0 | 1 | 2;
  readonly megapolisLevel?: number;
  readonly onMegapolisModeChange?: (mode: 0 | 1 | 2) => void;
  readonly onMegapolisLevelChange?: (level: number) => void;
  readonly cityLevelInfo?: SetupCityLevelInfo;
  readonly cityLevel?: number;
  readonly onCityLevelChange?: (level: number | undefined) => void;
  readonly customMapDefaults?: ScenarioMapDefaults;
  readonly customMapSettings?: ResolvedMapSettings;
  readonly customMapModified?: boolean;
  readonly customMapError?: string | null;
  readonly onCustomMapChange?: (next: ResolvedMapSettings) => void;
  readonly onResetCustomMap?: () => void;
  readonly onSelectScenario: (key: SetupScenarioKey) => void;
  readonly onPlayerCountChange: (count: number) => void;
  readonly isSubmitting?: boolean;
  readonly errorMessage?: string | null;
  readonly onNext: () => void;
}

export function AdventureStep({
  scenarios,
  categoryLabels,
  selectedScenarioKey,
  scenario,
  playerCount,
  mapTiles,
  isLaunchable,
  nextLabel = "Take your seats",
  enabledExpansions,
  requiredExpansions,
  onToggleExpansion,
  dayNightSequence,
  savedCustomPattern = DEFAULT_CUSTOM_DAY_NIGHT_PATTERN,
  onDayNightSequenceChange,
  balancedDevelopment,
  onToggleBalancedDevelopment,
  revealedMap,
  onToggleRevealedMap,
  competitiveGlades,
  onToggleCompetitiveGlades,
  epicDruidNights,
  onToggleEpicDruidNights,
  justFameVariant,
  onToggleJustFameVariant,
  randomCities,
  onToggleRandomCities,
  randomTileOrientation,
  onToggleRandomTileOrientation,
  ambushVariant,
  onToggleAmbushVariant,
  pursuitVariant,
  onTogglePursuitVariant,
  actionUpgrades,
  onToggleActionUpgrades,
  interactiveCombatEnabled,
  onToggleInteractiveCombat,
  rampageVariant,
  onRampageVariantChange,
  volkareCampTile,
  onVolkareCampTileChange,
  controlOverOffers,
  onToggleControlOverOffers,
  higherLevelStartEnabled,
  higherLevelStartingLevel,
  higherLevelInfluencePerLevel,
  onToggleHigherLevelStart,
  onHigherLevelStartingLevelChange,
  onHigherLevelInfluencePerLevelChange,
  draftAtStart,
  onToggleDraftAtStart,
  volkareCombatLevel,
  volkareRaceLevel,
  onVolkareCombatLevelChange,
  onVolkareRaceLevelChange,
  magicalSeals,
  onMagicalSealsChange,
  ghostlyAttacks = false,
  onGhostlyAttacksChange,
  envyAndPity,
  onEnvyAndPityChange,
  auctionHeroes,
  onToggleAuctionHeroes,
  friendlyVariants,
  onToggleFriendlyVariant,
  megapolisCityCount,
  megapolisMode,
  megapolisLevel,
  onMegapolisModeChange,
  onMegapolisLevelChange,
  cityLevelInfo,
  cityLevel,
  onCityLevelChange,
  customMapDefaults,
  customMapSettings,
  customMapModified = false,
  customMapError = null,
  onCustomMapChange,
  onResetCustomMap,
  onSelectScenario,
  onPlayerCountChange,
  isSubmitting = false,
  errorMessage = null,
  onNext,
}: AdventureStepProps) {
  const listRef = useRef<HTMLElement | null>(null);
  const featureRef = useRef<HTMLElement | null>(null);
  const [canScrollListDown, setCanScrollListDown] = useState(false);
  const [canScrollOptionsDown, setCanScrollOptionsDown] = useState(false);

  useEffect(() => {
    const el = listRef.current;
    if (!el) return;
    const update = () => {
      const scrollable = el.scrollHeight - el.clientHeight - el.scrollTop > 8;
      setCanScrollListDown((prev) => (prev === scrollable ? prev : scrollable));
    };
    update();
    el.addEventListener("scroll", update, { passive: true });
    let observer: ResizeObserver | null = null;
    if (typeof ResizeObserver !== "undefined") {
      observer = new ResizeObserver(update);
      observer.observe(el);
    }
    return () => {
      el.removeEventListener("scroll", update);
      observer?.disconnect();
    };
  }, [scenarios.length]);

  useEffect(() => {
    const el = featureRef.current;
    if (!el) return;
    const update = () => {
      const scrollable = el.scrollHeight - el.clientHeight - el.scrollTop > 8;
      setCanScrollOptionsDown((prev) => (prev === scrollable ? prev : scrollable));
    };
    update();
    el.addEventListener("scroll", update, { passive: true });
    let observer: ResizeObserver | null = null;
    if (typeof ResizeObserver !== "undefined") {
      observer = new ResizeObserver(update);
      observer.observe(el);
    }
    return () => {
      el.removeEventListener("scroll", update);
      observer?.disconnect();
    };
  }, [selectedScenarioKey, playerCount, enabledExpansions?.length, higherLevelStartEnabled, dayNightSequence?.mode]);

  const handleSelectDayNightMode = (mode: DayNightMode) => {
    if (!onDayNightSequenceChange) return;
    if (mode === DAY_NIGHT_MODE_CUSTOM) {
      const pattern =
        dayNightSequence?.mode === DAY_NIGHT_MODE_CUSTOM && dayNightSequence.pattern.length > 0
          ? dayNightSequence.pattern
          : savedCustomPattern;
      onDayNightSequenceChange({ mode: DAY_NIGHT_MODE_CUSTOM, pattern });
      return;
    }
    if (mode === DAY_NIGHT_MODE_NIGHT_ARRIVAL) {
      if (dayNightSequence?.mode === DAY_NIGHT_MODE_NIGHT_ARRIVAL) return;
      onDayNightSequenceChange({
        mode: DAY_NIGHT_MODE_NIGHT_ARRIVAL,
        rerollInitialMana: true,
      });
      return;
    }
    onDayNightSequenceChange({ mode });
  };

  const toggleNightArrivalReroll = () => {
    if (dayNightSequence?.mode !== DAY_NIGHT_MODE_NIGHT_ARRIVAL) return;
    onDayNightSequenceChange?.({
      mode: DAY_NIGHT_MODE_NIGHT_ARRIVAL,
      rerollInitialMana: !dayNightSequence.rerollInitialMana,
    });
  };

  const updateCustomPattern = (nextPattern: readonly TimeOfDay[]) => {
    onDayNightSequenceChange?.({ mode: DAY_NIGHT_MODE_CUSTOM, pattern: nextPattern });
  };

  const togglePatternSlot = (index: number) => {
    if (dayNightSequence?.mode !== DAY_NIGHT_MODE_CUSTOM) return;
    const next = dayNightSequence.pattern.map((slot, i) =>
      i === index ? (slot === TIME_OF_DAY_DAY ? TIME_OF_DAY_NIGHT : TIME_OF_DAY_DAY) : slot
    );
    updateCustomPattern(next);
  };

  const addPatternSlot = () => {
    if (
      dayNightSequence?.mode !== DAY_NIGHT_MODE_CUSTOM ||
      dayNightSequence.pattern.length >= MAX_CUSTOM_DAY_NIGHT_PATTERN_LEN
    ) {
      return;
    }
    const last = dayNightSequence.pattern[dayNightSequence.pattern.length - 1];
    const nextSlot = last === TIME_OF_DAY_DAY ? TIME_OF_DAY_NIGHT : TIME_OF_DAY_DAY;
    updateCustomPattern([...dayNightSequence.pattern, nextSlot]);
  };

  const removePatternSlot = () => {
    if (
      dayNightSequence?.mode !== DAY_NIGHT_MODE_CUSTOM ||
      dayNightSequence.pattern.length <= 1
    ) {
      return;
    }
    updateCustomPattern(dayNightSequence.pattern.slice(0, -1));
  };

  const previewLength =
    typeof scenario.rounds === "number" ? scenario.rounds : DEFAULT_PREVIEW_ROUNDS;
  const previewRounds = dayNightSequence
    ? expandDayNightSequencePreview(dayNightSequence, previewLength)
    : [];
  // Preserve catalog order while grouping by category.
  const groups: { category: string; items: SetupScenarioOption[] }[] = [];
  for (const option of scenarios) {
    let group = groups.find((g) => g.category === option.category);
    if (!group) {
      group = { category: option.category, items: [] };
      groups.push(group);
    }
    group.items.push(option);
  }

  const playerCounts = Array.from(
    { length: scenario.maxPlayers - scenario.minPlayers + 1 },
    (_, index) => scenario.minPlayers + index
  );
  const facts = [
    { term: "Goal", value: scenario.objective },
    { term: "Length", value: formatScenarioRounds(scenario.rounds) },
    { term: "Time", value: scenario.tableLength },
  ];

  return (
    <main className="setup-beat setup-adventure">
      {mapTiles && <ScenarioMapPreview tiles={mapTiles} />}

      <nav
        ref={listRef}
        className="setup-adventure__list"
        aria-label="Scenarios"
        data-can-scroll-down={canScrollListDown ? "true" : undefined}
      >
        {groups.map((group) => {
          const label = categoryLabels[group.category] ?? group.category;
          return (
            <div key={group.category} role="group" aria-label={label}>
              {groups.length > 1 && <p className="setup-adventure__group-label">{label}</p>}
              {group.items.map((option) => {
                const isSelected = option.key === selectedScenarioKey;
                return (
                  <button
                    key={option.key}
                    type="button"
                    className={`setup-choice ${isSelected ? "is-selected" : ""}`}
                    onClick={() => onSelectScenario(option.key)}
                    aria-pressed={isSelected}
                  >
                    <span className="setup-choice__name">{option.title}</span>
                    <span className="setup-choice__note">{option.tagline}</span>
                  </button>
                );
              })}
            </div>
          );
        })}
      </nav>

      <div className="setup-feature-wrap" data-can-scroll-down={canScrollOptionsDown ? "true" : undefined}>
      <section
        className="setup-feature"
        ref={featureRef}
        aria-label="Scenario detail"
        data-can-scroll-down={canScrollOptionsDown ? "true" : undefined}
      >
        <h1 className="setup-feature__title">{scenario.title}</h1>
        <p className="setup-feature__premise">{scenario.premise}</p>

        <dl className="setup-feature__facts">
          {facts.map(({ term, value }) => (
            <div key={term}>
              <dt>{term}</dt>
              <dd>{value}</dd>
            </div>
          ))}
        </dl>

        {playerCounts.length > 1 && (
          <div className="setup-feature__option" role="group" aria-label="Number of players">
            <span className="setup-feature__option-label">Players</span>
            {playerCounts.map((count) => (
              <button
                key={`count-${count}`}
                type="button"
                className={`setup-toggle setup-toggle--count ${playerCount === count ? "is-on" : ""}`}
                onClick={() => onPlayerCountChange(count)}
                aria-pressed={playerCount === count}
                aria-label={`${count} players`}
              >
                {count}
              </button>
            ))}
          </div>
        )}

        {enabledExpansions && onToggleExpansion && (
          <div className="setup-feature__option" role="group" aria-label="Expansions">
            <span className="setup-feature__option-label">Expansions</span>
            {ALL_EXPANSIONS.map((expansionId) => {
              const enabled = enabledExpansions.includes(expansionId);
              const required = requiredExpansions?.includes(expansionId);
              return (
                <button
                  key={expansionId}
                  type="button"
                  className={`setup-toggle ${enabled ? "is-on" : ""}`}
                  onClick={() => onToggleExpansion(expansionId)}
                  aria-pressed={enabled}
                  disabled={required}
                >
                  {EXPANSION_DISPLAY_NAMES[expansionId]}{required && " (required)"}
                </button>
              );
            })}
          </div>
        )}

        {enabledExpansions?.includes(EXPANSION_SHADES_OF_TEZLA) &&
          justFameVariant !== undefined &&
          onToggleJustFameVariant && (
            <div className="setup-feature__option" role="group" aria-label="Shades of Tezla Variant">
              <span className="setup-feature__option-label">Variant</span>
              <button
                type="button"
                className={`setup-toggle ${justFameVariant ? "is-on" : ""}`}
                onClick={onToggleJustFameVariant}
                aria-pressed={justFameVariant}
              >
                Just Fame (no faction tokens)
              </button>
            </div>
          )}

        {balancedDevelopment !== undefined && onToggleBalancedDevelopment && (
          <div className="setup-feature__option" role="group" aria-label="Scoring Variant">
            <span className="setup-feature__option-label">Scoring Variant</span>
            <button
              type="button"
              className={`setup-toggle ${balancedDevelopment ? "is-on" : ""}`}
              onClick={onToggleBalancedDevelopment}
              aria-pressed={balancedDevelopment}
            >
              Balanced Development
            </button>
          </div>
        )}

        {revealedMap !== undefined && onToggleRevealedMap && (
          <div className="setup-feature__option" role="group" aria-label="Map Variant">
            <span className="setup-feature__option-label">Map Variant</span>
            <button
              type="button"
              className={`setup-toggle ${revealedMap ? "is-on" : ""}`}
              onClick={onToggleRevealedMap}
              aria-pressed={revealedMap}
            >
              Revealed Map
            </button>
          </div>
        )}

        {((competitiveGlades !== undefined && onToggleCompetitiveGlades) ||
          (epicDruidNights !== undefined && onToggleEpicDruidNights)) && (
          <div className="setup-feature__option" role="group" aria-label="Druid Nights Variants">
            <span className="setup-feature__option-label">Scenario Variants</span>
            {competitiveGlades !== undefined && onToggleCompetitiveGlades && (
              <button
                type="button"
                className={`setup-toggle ${competitiveGlades ? "is-on" : ""}`}
                onClick={onToggleCompetitiveGlades}
                aria-pressed={competitiveGlades}
              >
                Competitive (glade token limit)
              </button>
            )}
            {epicDruidNights !== undefined && onToggleEpicDruidNights && (
              <button
                type="button"
                className={`setup-toggle ${epicDruidNights ? "is-on" : ""}`}
                onClick={onToggleEpicDruidNights}
                aria-pressed={epicDruidNights}
              >
                Epic (3 days / 3 nights)
              </button>
            )}
          </div>
        )}

        {((randomCities !== undefined && onToggleRandomCities) ||
          (randomTileOrientation !== undefined && onToggleRandomTileOrientation) ||
          (ambushVariant !== undefined && onToggleAmbushVariant) ||
          (pursuitVariant !== undefined && onTogglePursuitVariant) ||
          (actionUpgrades !== undefined && onToggleActionUpgrades) ||
          (interactiveCombatEnabled !== undefined && onToggleInteractiveCombat) ||
          (volkareCampTile !== undefined && onVolkareCampTileChange) ||
          (controlOverOffers !== undefined && onToggleControlOverOffers) ||
          (higherLevelStartEnabled !== undefined && onToggleHigherLevelStart) ||
          (draftAtStart !== undefined && onToggleDraftAtStart) ||
          (auctionHeroes !== undefined && onToggleAuctionHeroes)) && (
          <div className="setup-feature__option" role="group" aria-label="Variants">
            <span className="setup-feature__option-label">Variants</span>
            {randomCities !== undefined && onToggleRandomCities && (
              <button
                type="button"
                className={`setup-toggle ${randomCities ? "is-on" : ""}`}
                onClick={onToggleRandomCities}
                aria-pressed={randomCities}
              >
                {VARIANT_LABEL_RANDOM_CITIES}
              </button>
            )}
            {randomTileOrientation !== undefined && onToggleRandomTileOrientation && (
              <button
                type="button"
                className={`setup-toggle ${randomTileOrientation ? "is-on" : ""}`}
                onClick={onToggleRandomTileOrientation}
                aria-pressed={randomTileOrientation}
              >
                {VARIANT_LABEL_RANDOM_TILE_ORIENTATION}
              </button>
            )}
            {ambushVariant !== undefined && onToggleAmbushVariant && (
              <button
                type="button"
                className={`setup-toggle ${ambushVariant ? "is-on" : ""}`}
                onClick={onToggleAmbushVariant}
                aria-pressed={ambushVariant}
              >
                {VARIANT_LABEL_AMBUSH}
              </button>
            )}
            {pursuitVariant !== undefined && onTogglePursuitVariant && (
              <button
                type="button"
                className={`setup-toggle ${pursuitVariant ? "is-on" : ""}`}
                onClick={onTogglePursuitVariant}
                aria-pressed={pursuitVariant}
                title={VARIANT_PURSUIT_DESCRIPTION}
              >
                {VARIANT_PURSUIT_LABEL}
              </button>
            )}
            {actionUpgrades !== undefined && onToggleActionUpgrades && (
              <button
                type="button"
                className={`setup-toggle ${actionUpgrades ? "is-on" : ""}`}
                onClick={onToggleActionUpgrades}
                aria-pressed={actionUpgrades}
                title={VARIANT_ACTION_UPGRADES_HINT}
              >
                {VARIANT_LABEL_ACTION_UPGRADES}
              </button>
            )}
            {interactiveCombatEnabled !== undefined && onToggleInteractiveCombat && (
              <button
                type="button"
                className={`setup-toggle ${interactiveCombatEnabled ? "is-on" : ""}`}
                onClick={onToggleInteractiveCombat}
                aria-pressed={interactiveCombatEnabled}
                title={VARIANT_INTERACTIVE_COMBAT_DESCRIPTION}
              >
                {VARIANT_INTERACTIVE_COMBAT_LABEL}
              </button>
            )}
            {volkareCampTile !== undefined && onVolkareCampTileChange && (
              <div className="setup-feature__option" role="group" aria-label={VARIANT_VOLKARE_CAMP_LABEL}>
                <span className="setup-feature__option-label">{VARIANT_VOLKARE_CAMP_LABEL}</span>
                {VARIANT_VOLKARE_CAMP_OPTIONS.map((option) => (
                  <button
                    key={option.value}
                    type="button"
                    className={`setup-toggle ${volkareCampTile === option.value ? "is-on" : ""}`}
                    onClick={() => onVolkareCampTileChange(option.value)}
                    aria-pressed={volkareCampTile === option.value}
                    data-testid={`volkare-camp-mode-${option.value}`}
                  >
                    {option.label}
                  </button>
                ))}
              </div>
            )}
            {controlOverOffers !== undefined && onToggleControlOverOffers && (
              <button
                type="button"
                className={`setup-toggle ${controlOverOffers ? "is-on" : ""}`}
                onClick={onToggleControlOverOffers}
                aria-pressed={controlOverOffers}
              >
                {VARIANT_LABEL_CONTROL_OVER_OFFERS}
              </button>
            )}
            {higherLevelStartEnabled !== undefined && onToggleHigherLevelStart && (
              <button
                type="button"
                className={`setup-toggle ${higherLevelStartEnabled ? "is-on" : ""}`}
                onClick={onToggleHigherLevelStart}
                aria-pressed={higherLevelStartEnabled}
              >
                {VARIANT_LABEL_HIGHER_LEVEL_START}
              </button>
            )}
            {draftAtStart !== undefined && onToggleDraftAtStart && (
              <button
                type="button"
                className={`setup-toggle ${draftAtStart ? "is-on" : ""}`}
                onClick={onToggleDraftAtStart}
                aria-pressed={draftAtStart}
              >
                {VARIANT_LABEL_DRAFT_AT_START}
              </button>
            )}
            {auctionHeroes !== undefined && onToggleAuctionHeroes && (
              <button
                type="button"
                className={`setup-toggle ${auctionHeroes ? "is-on" : ""}`}
                data-testid="toggle-auction-heroes"
                onClick={onToggleAuctionHeroes}
                aria-pressed={auctionHeroes}
              >
                {VARIANT_LABEL_AUCTION_HEROES}
              </button>
            )}
          </div>
        )}
        {actionUpgrades && (
          <p className="setup-feature__premise" role="note" data-testid="action-upgrades-hint">
            {VARIANT_ACTION_UPGRADES_HINT}
          </p>
        )}

        {draftAtStart && (
          <p className="setup-hint" data-testid="draft-at-start-difficulty-note">
            Heroes grow stronger faster with Drafting at the Start — consider increasing the city
            level or choosing a harder scenario.
          </p>
        )}

        {isVolkareScenario(selectedScenarioKey) &&
          volkareCombatLevel &&
          volkareRaceLevel &&
          onVolkareCombatLevelChange &&
          onVolkareRaceLevelChange && (
            <div className="setup-feature__option" role="group" aria-label="Volkare difficulty">
              <span className="setup-feature__option-label">Combat Level</span>
              {VOLKARE_COMBAT_LEVELS.map((level) => (
                <button
                  key={level}
                  type="button"
                  className={`setup-toggle ${volkareCombatLevel === level ? "is-on" : ""}`}
                  onClick={() => onVolkareCombatLevelChange(level)}
                  aria-pressed={volkareCombatLevel === level}
                >
                  {level.charAt(0).toUpperCase() + level.slice(1)}
                </button>
              ))}
              <span className="setup-feature__option-label">Race Level</span>
              {VOLKARE_RACE_LEVELS.map((level) => (
                <button
                  key={level}
                  type="button"
                  className={`setup-toggle ${volkareRaceLevel === level ? "is-on" : ""}`}
                  onClick={() => onVolkareRaceLevelChange(level)}
                  aria-pressed={volkareRaceLevel === level}
                >
                  {level.charAt(0).toUpperCase() + level.slice(1)}
                </button>
              ))}
            </div>
          )}

        {friendlyVariants !== undefined && onToggleFriendlyVariant && (
          <div className="setup-feature__option" role="group" aria-label="Friendly Rules">
            <span className="setup-feature__option-label">Friendly Rules</span>
            {playerCount > 1 && (
              <>
                <button
                  type="button"
                  className={`setup-toggle ${friendlyVariants.noInteractiveSpells ? "is-on" : ""}`}
                  onClick={() => onToggleFriendlyVariant("noInteractiveSpells")}
                  aria-pressed={friendlyVariants.noInteractiveSpells}
                >
                  {VARIANT_LABEL_NO_INTERACTIVE_SPELLS}
                </button>
                <button
                  type="button"
                  className={`setup-toggle ${friendlyVariants.noInteractiveSkills ? "is-on" : ""}`}
                  onClick={() => onToggleFriendlyVariant("noInteractiveSkills")}
                  aria-pressed={friendlyVariants.noInteractiveSkills}
                >
                  {VARIANT_LABEL_NO_INTERACTIVE_SKILLS}
                </button>
                <button
                  type="button"
                  className={`setup-toggle ${friendlyVariants.noPvpCombat ? "is-on" : ""}`}
                  onClick={() => onToggleFriendlyVariant("noPvpCombat")}
                  aria-pressed={friendlyVariants.noPvpCombat}
                >
                  {VARIANT_LABEL_NO_PVP_COMBAT}
                </button>
              </>
            )}
            <button
              type="button"
              className={`setup-toggle ${friendlyVariants.friendlyMana ? "is-on" : ""}`}
              onClick={() => onToggleFriendlyVariant("friendlyMana")}
              aria-pressed={friendlyVariants.friendlyMana}
            >
              {VARIANT_LABEL_FRIENDLY_MANA}
            </button>
          </div>
        )}

        {rampageVariant !== undefined && onRampageVariantChange && (
          <div
            className="setup-feature__option"
            role="group"
            aria-label={RAMPAGE_VARIANT_LABEL}
            title={RAMPAGE_VARIANT_DESCRIPTION}
          >
            <span className="setup-feature__option-label">{RAMPAGE_VARIANT_LABEL}</span>
            {ALL_RAMPAGE_VARIANTS.map((variant) => (
              <button
                key={variant}
                type="button"
                className={`setup-toggle ${rampageVariant === variant ? "is-on" : ""}`}
                onClick={() => onRampageVariantChange(variant)}
                aria-pressed={rampageVariant === variant}
              >
                {RAMPAGE_VARIANT_DISPLAY_NAMES[variant]}
              </button>
            ))}
          </div>
        )}

        {higherLevelStartEnabled &&
          higherLevelStartingLevel !== undefined &&
          higherLevelInfluencePerLevel !== undefined &&
          onHigherLevelStartingLevelChange &&
          onHigherLevelInfluencePerLevelChange && (
            <div className="setup-feature__option" role="group" aria-label="Higher-Level Start options">
              <span className="setup-feature__option-label">Starting level</span>
              <button
                type="button"
                className="setup-toggle setup-day-night__step"
                onClick={() =>
                  onHigherLevelStartingLevelChange(
                    Math.max(MIN_HIGHER_LEVEL, higherLevelStartingLevel - 1)
                  )
                }
                disabled={higherLevelStartingLevel <= MIN_HIGHER_LEVEL}
                aria-label="Decrease starting level"
              >
                −
              </button>
              <span className="setup-city-level__value is-custom" aria-live="polite">
                Level {higherLevelStartingLevel}
              </span>
              <button
                type="button"
                className="setup-toggle setup-day-night__step"
                onClick={() =>
                  onHigherLevelStartingLevelChange(
                    Math.min(MAX_HIGHER_LEVEL, higherLevelStartingLevel + 1)
                  )
                }
                disabled={higherLevelStartingLevel >= MAX_HIGHER_LEVEL}
                aria-label="Increase starting level"
              >
                +
              </button>

              <span className="setup-feature__option-label">Influence / level</span>
              {([4, 6, 8] as const).map((preset) => (
                <button
                  key={preset}
                  type="button"
                  className={`setup-toggle ${higherLevelInfluencePerLevel === preset ? "is-on" : ""}`}
                  onClick={() => onHigherLevelInfluencePerLevelChange(preset)}
                  aria-pressed={higherLevelInfluencePerLevel === preset}
                >
                  {preset}
                </button>
              ))}
              <input
                type="number"
                min={0}
                max={MAX_HIGHER_LEVEL_INFLUENCE_PER_LEVEL}
                value={higherLevelInfluencePerLevel}
                aria-label="Custom influence per level"
                className="setup-city-level__input"
                onChange={(event) => {
                  const parsed = Number.parseInt(event.target.value, 10);
                  if (!Number.isNaN(parsed)) {
                    onHigherLevelInfluencePerLevelChange(
                      Math.max(0, Math.min(MAX_HIGHER_LEVEL_INFLUENCE_PER_LEVEL, parsed))
                    );
                  }
                }}
              />
            </div>
          )}

        {onMagicalSealsChange && (
          <div className="setup-feature__option" role="group" aria-label={VARIANT_LABEL_MAGICAL_SEALS}>
            <span className="setup-feature__option-label">{VARIANT_LABEL_MAGICAL_SEALS}</span>
            {(
              [
                { value: undefined, label: "Off" },
                { value: MAGICAL_SEALS_MILD, label: "Mild" },
                { value: MAGICAL_SEALS_HEAVY, label: "Heavy" },
              ] as const
            ).map(({ value, label }) => {
              const active = magicalSeals === value;
              return (
                <button
                  key={label}
                  type="button"
                  className={`setup-toggle ${active ? "is-on" : ""}`}
                  aria-pressed={active}
                  data-testid={`magical-seals-option-${label.toLowerCase()}`}
                  onClick={() => onMagicalSealsChange(value)}
                >
                  {label}
                </button>
              );
            })}
          </div>
        )}

        {onGhostlyAttacksChange && (
          <div className="setup-feature__option" role="group" aria-label={VARIANT_LABEL_GHOSTLY_ATTACKS}>
            <span className="setup-feature__option-label">{VARIANT_LABEL_GHOSTLY_ATTACKS}</span>
            <button
              type="button"
              className={`setup-toggle ${ghostlyAttacks ? "is-on" : ""}`}
              aria-pressed={ghostlyAttacks}
              data-testid="ghostly-attacks-toggle"
              onClick={() => onGhostlyAttacksChange(!ghostlyAttacks)}
            >
              {ghostlyAttacks ? "On" : "Off"}
            </button>
          </div>
        )}

        {onEnvyAndPityChange && (
          <div className="setup-feature__option" role="group" aria-label={VARIANT_LABEL_ENVY_AND_PITY}>
            <span className="setup-feature__option-label">{VARIANT_LABEL_ENVY_AND_PITY}</span>
            {(
              [
                { value: undefined, label: "Off" },
                { value: ENVY_AND_PITY_NORMAL, label: "Normal" },
                { value: ENVY_AND_PITY_INTENSE, label: "Intense" },
              ] as const
            ).map(({ value, label }) => {
              const active = envyAndPity === value;
              return (
                <button
                  key={label}
                  type="button"
                  className={`setup-toggle ${active ? "is-on" : ""}`}
                  aria-pressed={active}
                  data-testid={`envy-and-pity-option-${label.toLowerCase()}`}
                  onClick={() => onEnvyAndPityChange(value)}
                >
                  {label}
                </button>
              );
            })}
          </div>
        )}

        {megapolisCityCount !== undefined &&
          megapolisMode !== undefined &&
          megapolisLevel !== undefined &&
          onMegapolisModeChange &&
          onMegapolisLevelChange && (
            <div className="setup-feature__option" role="group" aria-label={VARIANT_LABEL_MEGAPOLIS}>
              <span className="setup-feature__option-label">{VARIANT_LABEL_MEGAPOLIS}</span>
              <button
                type="button"
                className={`setup-toggle ${megapolisMode === 0 ? "is-on" : ""}`}
                onClick={() => onMegapolisModeChange(0)}
                aria-pressed={megapolisMode === 0}
              >
                Off
              </button>
              <button
                type="button"
                className={`setup-toggle ${megapolisMode === 1 ? "is-on" : ""}`}
                onClick={() => onMegapolisModeChange(1)}
                aria-pressed={megapolisMode === 1}
              >
                1 Megapolis
              </button>
              {megapolisCityCount === 2 && (
                <button
                  type="button"
                  className={`setup-toggle ${megapolisMode === 2 ? "is-on" : ""}`}
                  onClick={() => onMegapolisModeChange(2)}
                  aria-pressed={megapolisMode === 2}
                >
                  2 Megapolises
                </button>
              )}
              {megapolisMode > 0 && (
                <>
                  <button
                    type="button"
                    className="setup-toggle setup-day-night__step"
                    onClick={() =>
                      onMegapolisLevelChange(Math.max(MIN_MEGAPOLIS_LEVEL, megapolisLevel - 1))
                    }
                    disabled={megapolisLevel <= MIN_MEGAPOLIS_LEVEL}
                    aria-label="Decrease Megapolis level"
                  >
                    −
                  </button>
                  <span className="setup-city-level__value is-custom" aria-live="polite">
                    Level {megapolisLevel} ({Math.ceil(megapolisLevel / 2)}+{Math.floor(megapolisLevel / 2)})
                  </span>
                  <button
                    type="button"
                    className="setup-toggle setup-day-night__step"
                    onClick={() =>
                      onMegapolisLevelChange(Math.min(MAX_MEGAPOLIS_LEVEL, megapolisLevel + 1))
                    }
                    disabled={megapolisLevel >= MAX_MEGAPOLIS_LEVEL}
                    aria-label="Increase Megapolis level"
                  >
                    +
                  </button>
                </>
              )}
            </div>
          )}

        {cityLevelInfo && onCityLevelChange && (() => {
          const effectiveLevel = cityLevel ?? cityLevelInfo.defaultLevel;
          return (
            <div className="setup-feature__option" role="group" aria-label="City level">
              <span className="setup-feature__option-label">City level</span>
              <button
                type="button"
                className={`setup-toggle ${cityLevel === undefined ? "is-on" : ""}`}
                onClick={() => onCityLevelChange(undefined)}
                aria-pressed={cityLevel === undefined}
              >
                Default ({cityLevelInfo.defaultLabel})
              </button>
              <button
                type="button"
                className="setup-toggle setup-day-night__step"
                onClick={() => onCityLevelChange(Math.max(MIN_CITY_LEVEL, effectiveLevel - 1))}
                disabled={effectiveLevel <= MIN_CITY_LEVEL}
                aria-label="Decrease city level"
              >
                −
              </button>
              <span
                className={`setup-city-level__value ${cityLevel !== undefined ? "is-custom" : ""}`}
                aria-live="polite"
              >
                Level {effectiveLevel}
              </span>
              <button
                type="button"
                className="setup-toggle setup-day-night__step"
                onClick={() => onCityLevelChange(Math.min(MAX_CITY_LEVEL, effectiveLevel + 1))}
                disabled={effectiveLevel >= MAX_CITY_LEVEL}
                aria-label="Increase city level"
              >
                +
              </button>
              <p className="setup-city-level__note">
                Higher levels add tougher garrison defenders ({MIN_CITY_LEVEL}–{MAX_CITY_LEVEL}; higher levels suit cooperative assaults).
              </p>
            </div>
          );
        })()}

        {customMapDefaults &&
          customMapSettings &&
          onCustomMapChange &&
          onResetCustomMap && (() => {
            const minCs = minCountrysideForShape(customMapSettings.mapShape);
            const tileCountsEditable = customMapDefaults.allowsTileCounts;
            const steppers: readonly {
              readonly label: string;
              readonly value: number;
              readonly min: number;
              readonly max: number;
              readonly disabled: boolean;
              readonly onChange: (value: number) => void;
            }[] = [
              {
                label: "Countryside",
                value: customMapSettings.countrysideTileCount,
                min: minCs,
                max: customMapDefaults.maxCountrysideTileCount,
                disabled: !tileCountsEditable,
                onChange: (value) =>
                  onCustomMapChange({ ...customMapSettings, countrysideTileCount: value }),
              },
              {
                label: "Core",
                value: customMapSettings.coreTileCount,
                min: customMapDefaults.minCoreTileCount,
                max: customMapDefaults.maxCoreTileCount,
                disabled: !tileCountsEditable,
                onChange: (value) =>
                  onCustomMapChange({ ...customMapSettings, coreTileCount: value }),
              },
              {
                label: "City",
                value: customMapSettings.cityTileCount,
                min: 0,
                max: customMapDefaults.maxCityTileCount,
                disabled: !tileCountsEditable,
                onChange: (value) =>
                  onCustomMapChange({ ...customMapSettings, cityTileCount: value }),
              },
            ];
            return (
              <div className="setup-feature__option" role="group" aria-label="Map & Tiles">
                <span className="setup-feature__option-label">Map & Tiles</span>
                {CUSTOM_MAP_SHAPES.map((shape) => {
                  const isSelected = customMapSettings.mapShape === shape;
                  return (
                    <button
                      key={shape}
                      type="button"
                      className={`setup-toggle ${isSelected ? "is-on" : ""}`}
                      onClick={() => onCustomMapChange({ ...customMapSettings, mapShape: shape })}
                      aria-pressed={isSelected}
                    >
                      {CUSTOM_MAP_SHAPE_BUTTON_LABELS[shape]}
                    </button>
                  );
                })}
                <div className="setup-day-night__editor">
                  {steppers.map(({ label, value, min, max, disabled, onChange }) => (
                    <div key={label} className="setup-map-stepper">
                      <span className="setup-map-stepper__label">{label}</span>
                      <button
                        type="button"
                        className="setup-toggle setup-day-night__step"
                        disabled={disabled || value <= min}
                        aria-label={`Decrease ${label.toLowerCase()} tiles`}
                        onClick={() => onChange(Math.max(min, value - 1))}
                      >
                        −
                      </button>
                      <span
                        className={`setup-city-level__value ${customMapModified ? "is-custom" : ""}`}
                        aria-live="polite"
                      >
                        {value}
                      </span>
                      <button
                        type="button"
                        className="setup-toggle setup-day-night__step"
                        disabled={disabled || value >= max}
                        aria-label={`Increase ${label.toLowerCase()} tiles`}
                        onClick={() => onChange(Math.min(max, value + 1))}
                      >
                        +
                      </button>
                    </div>
                  ))}
                  {!tileCountsEditable && (
                    <p className="setup-day-night__note">
                      This scenario uses all available tiles; only the map shape can be changed.
                    </p>
                  )}
                  {customMapError && (
                    <p className="setup-alert" role="alert">
                      {customMapError}
                    </p>
                  )}
                  {(customMapModified || customMapError) && (
                    <button
                      type="button"
                      className="setup-toggle"
                      onClick={onResetCustomMap}
                    >
                      Reset to scenario defaults
                    </button>
                  )}
                </div>
              </div>
            );
          })()}

        {dayNightSequence && onDayNightSequenceChange && (
          <div className="setup-feature__option" role="group" aria-label="Day / Night">
            <span className="setup-feature__option-label">Day / Night</span>
            {DAY_NIGHT_MODE_OPTIONS.map(({ mode, label }) => {
              const selected = dayNightSequence.mode === mode;
              return (
                <button
                  key={mode}
                  type="button"
                  className={`setup-toggle ${selected ? "is-on" : ""}`}
                  onClick={() => handleSelectDayNightMode(mode)}
                  aria-pressed={selected}
                >
                  {label}
                </button>
              );
            })}

            {dayNightSequence.mode === DAY_NIGHT_MODE_DARKNESS_IS_COMING && (
              <div className="setup-day-night__editor">
                <p className="setup-day-night__note">
                  Starts at Day. Roll 2 mana dice after each Day round; any black die brings Eternal
                  Night.
                </p>
              </div>
            )}

            {(dayNightSequence.mode === DAY_NIGHT_MODE_NIGHT_ARRIVAL ||
              dayNightSequence.mode === DAY_NIGHT_MODE_CUSTOM) && (
              <div className="setup-day-night__editor">
                {dayNightSequence.mode === DAY_NIGHT_MODE_NIGHT_ARRIVAL && (
                  <div className="setup-day-night__slots">
                    <button
                      type="button"
                      className={`setup-toggle ${dayNightSequence.rerollInitialMana ? "is-on" : ""}`}
                      onClick={toggleNightArrivalReroll}
                      aria-pressed={dayNightSequence.rerollInitialMana}
                    >
                      Reroll starting Gold / Black dice
                    </button>
                  </div>
                )}

                {dayNightSequence.mode === DAY_NIGHT_MODE_CUSTOM && (
                  <div
                    className="setup-day-night__slots"
                    role="group"
                    aria-label="Custom Day / Night pattern"
                  >
                    {dayNightSequence.pattern.map((slot, index) => {
                      const isNight = slot === TIME_OF_DAY_NIGHT;
                      const slotLabel = formatTimeOfDay(slot);
                      return (
                        <button
                          key={`slot-${index}`}
                          type="button"
                          className={`setup-toggle setup-day-night__slot ${isNight ? "is-night" : "is-day"}`}
                          onClick={() => togglePatternSlot(index)}
                          aria-label={`Pattern slot ${index + 1}: ${slotLabel}`}
                          title={`Slot ${index + 1}: ${slotLabel} (click to toggle)`}
                        >
                          {formatTimeOfDayGlyph(slot)}
                        </button>
                      );
                    })}
                    <button
                      type="button"
                      className="setup-toggle setup-day-night__step"
                      onClick={removePatternSlot}
                      disabled={dayNightSequence.pattern.length <= 1}
                      aria-label="Remove pattern slot"
                      title="Remove last pattern slot"
                    >
                      −
                    </button>
                    <button
                      type="button"
                      className="setup-toggle setup-day-night__step"
                      onClick={addPatternSlot}
                      disabled={dayNightSequence.pattern.length >= MAX_CUSTOM_DAY_NIGHT_PATTERN_LEN}
                      aria-label="Add pattern slot"
                      title="Add pattern slot"
                    >
                      +
                    </button>
                  </div>
                )}

                <div
                  className="setup-day-night__preview"
                  role="img"
                  aria-label={`Round preview: ${previewRounds.map(formatTimeOfDay).join(", ")}`}
                >
                  <span className="setup-day-night__preview-label">Rounds</span>
                  <span className="setup-day-night__preview-pips" aria-hidden="true">
                    {previewRounds.map((time, index) => (
                      <span
                        key={`preview-${index}`}
                        className={`setup-day-night__pip ${time === TIME_OF_DAY_NIGHT ? "is-night" : "is-day"}`}
                        title={`Round ${index + 1}: ${formatTimeOfDay(time)}`}
                      >
                        {formatTimeOfDayGlyph(time)}
                      </span>
                    ))}
                  </span>
                </div>
              </div>
            )}
          </div>
        )}
      </section>
      {canScrollOptionsDown && (
        <div className="setup-feature__scroll-cue" aria-hidden="true">
          <span>More options below</span>
        </div>
      )}
      </div>

      {errorMessage && (
        <div className="setup-alert" role="alert">
          {errorMessage}
        </div>
      )}

      <button
        type="button"
        className="setup-button setup-button--primary setup-adventure__next"
        disabled={!isLaunchable || isSubmitting}
        onClick={onNext}
      >
        {nextLabel}
      </button>
    </main>
  );
}
