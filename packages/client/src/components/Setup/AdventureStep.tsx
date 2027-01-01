/**
 * Beat I — Choose the Adventure.
 *
 * Scenarios on the left, the selected one's details and collapsible thematic
 * variant accordions in the center, and a full-brightness example map on the
 * right where the contextual parchment Rulebook Ledger anchors on inspect.
 */

import {
  useCallback,
  useEffect,
  useMemo,
  useRef,
  useState,
  type FocusEvent,
  type ReactNode,
} from "react";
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
  DAY_NIGHT_MODE_ALL_DAY,
  DAY_NIGHT_MODE_ALL_NIGHT,
  DAY_NIGHT_MODE_CUSTOM,
  DAY_NIGHT_MODE_DARKNESS_IS_COMING,
  DAY_NIGHT_MODE_NIGHT_ARRIVAL,
  DAY_NIGHT_MODE_STANDARD,
  DEFAULT_CUSTOM_DAY_NIGHT_PATTERN,
  ENVY_AND_PITY_INTENSE,
  ENVY_AND_PITY_NORMAL,
  EXPANSION_DISPLAY_NAMES,
  EXPANSION_SHADES_OF_TEZLA,
  MAGICAL_SEALS_HEAVY,
  MAGICAL_SEALS_MILD,
  MAX_CITY_LEVEL,
  MAX_HIGHER_LEVEL,
  MAX_HIGHER_LEVEL_INFLUENCE_PER_LEVEL,
  MAX_MEGAPOLIS_LEVEL,
  MIN_CITY_LEVEL,
  MIN_HIGHER_LEVEL,
  MIN_MEGAPOLIS_LEVEL,
  RAMPAGE_VARIANT_DISPLAY_NAMES,
  RAMPAGE_VARIANT_LABEL,
  RAMPAGE_VARIANT_NONE,
  TIME_OF_DAY_DAY,
  TIME_OF_DAY_NIGHT,
  VARIANT_ACTION_UPGRADES_HINT,
  VARIANT_INTERACTIVE_COMBAT_LABEL,
  VARIANT_LABEL_ACTION_UPGRADES,
  VARIANT_LABEL_AMBUSH,
  VARIANT_LABEL_AUCTION_HEROES,
  VARIANT_LABEL_CONTROL_OVER_OFFERS,
  VARIANT_LABEL_DRAFT_AT_START,
  VARIANT_LABEL_ENVY_AND_PITY,
  VARIANT_LABEL_FRIENDLY_MANA,
  VARIANT_LABEL_GHOSTLY_ATTACKS,
  VARIANT_LABEL_HIGHER_LEVEL_START,
  VARIANT_LABEL_MAGICAL_SEALS,
  VARIANT_LABEL_MEGAPOLIS,
  VARIANT_LABEL_NO_INTERACTIVE_SKILLS,
  VARIANT_LABEL_NO_INTERACTIVE_SPELLS,
  VARIANT_LABEL_NO_PVP_COMBAT,
  VARIANT_LABEL_RANDOM_CITIES,
  VARIANT_LABEL_RANDOM_TILE_ORIENTATION,
  VARIANT_PURSUIT_LABEL,
  VARIANT_VOLKARE_CAMP_LABEL,
  VARIANT_VOLKARE_CAMP_OPTIONS,
  VOLKARE_CAMP_TILE_EXCLUDED,
  VOLKARE_COMBAT_LEVELS,
  VOLKARE_RACE_LEVELS,
  expandDayNightSequencePreview,
  formatEnvyAndPityLabel,
  formatMagicalSealsLabel,
  formatScenarioRounds,
  formatTimeOfDay,
  formatTimeOfDayGlyph,
  isVolkareScenario,
} from "@mage-knight/shared";
import { MAX_CUSTOM_DAY_NIGHT_PATTERN_LEN } from "../../rust";
import type { MapShape } from "../../rust/generated/MapShape";
import type { ScenarioMapDefaults, ScenarioMapTile } from "../../rust/generated/scenarioMaps";
import { observeElementsResize } from "../../utils/observeResize";
import {
  CUSTOM_MAP_SHAPE_BUTTON_LABELS,
  minCountrysideForShape,
  type ResolvedMapSettings,
} from "./customMapPreview";
import { ScenarioMapPreview } from "./ScenarioMapPreview";
import type { SetupCityLevelInfo, SetupScenarioKey, SetupScenarioOption } from "./SetupScreen";
import {
  CATCHUP_GROUP_CAPTION,
  FRIENDLY_VARIANT_KEY_TO_CATALOG_KEY,
  HIGHER_LEVEL_CONFLICTS_WITH_SEALS_NOTE,
  REQUIRED_EXPANSION_REASON,
  SEALS_CONFLICTS_WITH_HIGHER_LEVEL_NOTE,
  VARIANT_ACCORDION_GROUP_TITLES,
  VARIANT_GROUP_COMBAT_THREATS,
  VARIANT_GROUP_MAP_CITIES,
  VARIANT_GROUP_PACING_TABLE,
  VARIANT_GROUP_START_DECKBUILDING,
  VARIANT_KEY_ACTION_UPGRADES,
  VARIANT_KEY_AMBUSH,
  VARIANT_KEY_AUCTION_HEROES,
  VARIANT_KEY_BALANCED_DEVELOPMENT,
  VARIANT_KEY_CITY_LEVEL,
  VARIANT_KEY_COMPETITIVE_GLADES,
  VARIANT_KEY_CONTROL_OVER_OFFERS,
  VARIANT_KEY_CUSTOM_MAP,
  VARIANT_KEY_DAY_NIGHT,
  VARIANT_KEY_DRAFT_AT_START,
  VARIANT_KEY_ENVY_AND_PITY,
  VARIANT_KEY_EPIC_DRUID_NIGHTS,
  VARIANT_KEY_FRIENDLY_MANA,
  VARIANT_KEY_GHOSTLY_ATTACKS,
  VARIANT_KEY_HIGHER_LEVEL_START,
  VARIANT_KEY_INTERACTIVE_COMBAT,
  VARIANT_KEY_JUST_FAME,
  VARIANT_KEY_MAGICAL_SEALS,
  VARIANT_KEY_MEGAPOLIS,
  VARIANT_KEY_NO_INTERACTIVE_SKILLS,
  VARIANT_KEY_NO_INTERACTIVE_SPELLS,
  VARIANT_KEY_NO_PVP_COMBAT,
  VARIANT_KEY_PURSUIT,
  VARIANT_KEY_RAMPAGE,
  VARIANT_KEY_RANDOM_CITIES,
  VARIANT_KEY_RANDOM_TILE_ORIENTATION,
  VARIANT_KEY_REVEALED_MAP,
  VARIANT_KEY_VOLKARE_CAMP,
  VARIANT_KEY_VOLKARE_COMBAT_LEVEL,
  VARIANT_KEY_VOLKARE_RACE_LEVEL,
  formatVolkareDifficultyLabel,
  getVariantCatalogEntry,
  type VariantAccordionGroupId,
  type VariantCatalogKey,
} from "./variantCatalog";
import { VariantDetailCard } from "./VariantDetailCard";

const DEFAULT_PREVIEW_ROUNDS = 6;
export const HOVER_ENTER_DELAY_MS = 140;
export const SCROLL_SUPPRESS_MS = 180;
const HOVER_LEAVE_GRACE_MS = 80;
const SCROLL_CUE_SHOW_THRESHOLD_PX = 36;
const SCROLL_CUE_HIDE_THRESHOLD_PX = 8;

const DAY_NIGHT_MODE_OPTIONS: readonly { readonly mode: DayNightMode; readonly label: string }[] = [
  { mode: DAY_NIGHT_MODE_STANDARD, label: "Standard" },
  { mode: DAY_NIGHT_MODE_ALL_DAY, label: "All Day" },
  { mode: DAY_NIGHT_MODE_ALL_NIGHT, label: "All Night" },
  { mode: DAY_NIGHT_MODE_NIGHT_ARRIVAL, label: "Night Arrival" },
  { mode: DAY_NIGHT_MODE_DARKNESS_IS_COMING, label: "Darkness is Coming" },
  { mode: DAY_NIGHT_MODE_CUSTOM, label: "Custom" },
];

const FRIENDLY_MULTIPLAYER_ROWS: readonly {
  readonly key: Exclude<FriendlyGameVariantKey, "friendlyMana">;
  readonly label: string;
}[] = [
  { key: "noInteractiveSpells", label: VARIANT_LABEL_NO_INTERACTIVE_SPELLS },
  { key: "noInteractiveSkills", label: VARIANT_LABEL_NO_INTERACTIVE_SKILLS },
  { key: "noPvpCombat", label: VARIANT_LABEL_NO_PVP_COMBAT },
];

function formatCollapsedGroupSummary(labels: readonly string[]): string {
  if (labels.length <= 2) {
    return labels.join(", ");
  }
  return `${labels[0]}, ${labels[1]} (+${labels.length - 2})`;
}

interface VariantRowProps {
  readonly variantKey: VariantCatalogKey;
  readonly isActive: boolean;
  readonly isDisabled?: boolean;
  readonly isInspected: boolean;
  readonly isPinned: boolean;
  readonly rowLabel?: string;
  readonly conflictNote?: string;
  readonly conflictTone?: "info" | "blocked";
  readonly conflictTestId?: string;
  readonly onMouseEnter: (key: VariantCatalogKey) => void;
  readonly onMouseLeave: () => void;
  readonly onFocus: (key: VariantCatalogKey) => void;
  readonly onBlur: (key: VariantCatalogKey, event: FocusEvent<HTMLDivElement>) => void;
  readonly onTogglePin: (key: VariantCatalogKey) => void;
  readonly children: ReactNode;
  readonly extraContent?: ReactNode;
}

function VariantRow({
  variantKey,
  isActive,
  isDisabled = false,
  isInspected,
  isPinned,
  rowLabel,
  conflictNote,
  conflictTone = "info",
  conflictTestId,
  onMouseEnter,
  onMouseLeave,
  onFocus,
  onBlur,
  onTogglePin,
  children,
  extraContent,
}: VariantRowProps) {
  const entry = getVariantCatalogEntry(variantKey);
  const hasSeparateHeaderLabel = rowLabel !== undefined;

  return (
    <div
      className={`setup-variant-row ${isActive ? "is-active" : ""} ${isDisabled ? "is-disabled" : ""} ${isInspected ? "is-inspected" : ""}`}
      data-variant-row={variantKey}
      onMouseEnter={() => onMouseEnter(variantKey)}
      onMouseLeave={onMouseLeave}
      onFocus={() => onFocus(variantKey)}
      onBlur={(event) => onBlur(variantKey, event)}
    >
      <div className="setup-variant-row__head">
        {hasSeparateHeaderLabel ? (
          <span className="setup-variant-row__label">{rowLabel}</span>
        ) : (
          <div className="setup-variant-row__controls">{children}</div>
        )}
        <div className="setup-variant-row__meta">
          <span className="setup-variant-row__impact">{entry.impactTag}</span>
          <button
            type="button"
            className={`setup-variant-row__rules-btn setup-variant-row__rules-btn--icon ${isPinned ? "is-pinned" : ""}`}
            aria-label={`Read rules for ${entry.title}`}
            aria-pressed={isPinned}
            title={`Read rules for ${entry.title}`}
            data-testid={`variant-rules-btn-${variantKey}`}
            onClick={() => onTogglePin(variantKey)}
          >
            ?
          </button>
        </div>
      </div>

      {hasSeparateHeaderLabel && <div className="setup-variant-row__controls">{children}</div>}

      <p className="setup-variant-row__subtitle">{entry.subtitle}</p>

      {conflictNote && (
        <p
          className={`setup-variant-row__conflict ${conflictTone === "blocked" ? "is-blocked" : ""}`}
          data-testid={conflictTestId}
        >
          {conflictNote}
        </p>
      )}

      {extraContent}
    </div>
  );
}

interface AdventureStepProps {
  readonly scenarios: readonly SetupScenarioOption[];
  readonly categoryLabels: Record<string, string>;
  readonly selectedScenarioKey: SetupScenarioKey;
  readonly scenario: SetupScenarioOption;
  readonly playerCount: number;
  readonly allowMultiplePlayers?: boolean;
  readonly mapTiles?: readonly ScenarioMapTile[];
  readonly mapShape?: MapShape;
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
  readonly megapolisBlockedReason?: string;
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
  readonly variantConflictNotice?: string | null;
  readonly onResetVariants?: () => void;
  readonly onSelectScenario: (key: SetupScenarioKey) => void;
  readonly onPlayerCountChange: (count: number) => void;
  readonly isSubmitting?: boolean;
  readonly errorMessage?: string | null;
  readonly stepDir?: "forward" | "back" | null;
  readonly onNext: () => void;
}

export function AdventureStep({
  scenarios,
  categoryLabels,
  selectedScenarioKey,
  scenario,
  playerCount,
  allowMultiplePlayers = true,
  mapTiles,
  mapShape,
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
  megapolisBlockedReason,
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
  variantConflictNotice = null,
  onResetVariants,
  onSelectScenario,
  onPlayerCountChange,
  isSubmitting = false,
  errorMessage = null,
  stepDir = null,
  onNext,
}: AdventureStepProps) {
  const listRef = useRef<HTMLElement | null>(null);
  const featureRef = useRef<HTMLElement | null>(null);
  const featureBodyRef = useRef<HTMLDivElement | null>(null);
  const [canScrollListDown, setCanScrollListDown] = useState(false);
  const [canScrollOptionsDown, setCanScrollOptionsDown] = useState(false);

  const [hoveredVariantKey, setHoveredVariantKey] = useState<VariantCatalogKey | null>(null);
  const [focusedVariantKey, setFocusedVariantKey] = useState<VariantCatalogKey | null>(null);
  const [pinnedVariantKey, setPinnedVariantKey] = useState<VariantCatalogKey | null>(null);
  const isScrollingRef = useRef(false);
  const lastEnteredKeyRef = useRef<VariantCatalogKey | null>(null);
  const scrollTimerRef = useRef<ReturnType<typeof setTimeout> | null>(null);
  const hoverEnterTimerRef = useRef<ReturnType<typeof setTimeout> | null>(null);
  const leaveTimerRef = useRef<ReturnType<typeof setTimeout> | null>(null);

  const clearHoverEnterTimer = useCallback(() => {
    if (hoverEnterTimerRef.current !== null) {
      clearTimeout(hoverEnterTimerRef.current);
      hoverEnterTimerRef.current = null;
    }
  }, []);

  const clearLeaveTimer = useCallback(() => {
    if (leaveTimerRef.current !== null) {
      clearTimeout(leaveTimerRef.current);
      leaveTimerRef.current = null;
    }
  }, []);

  const clearScrollTimer = useCallback(() => {
    if (scrollTimerRef.current !== null) {
      clearTimeout(scrollTimerRef.current);
      scrollTimerRef.current = null;
    }
  }, []);

  useEffect(() => {
    return () => {
      clearHoverEnterTimer();
      clearLeaveTimer();
      clearScrollTimer();
    };
  }, [clearHoverEnterTimer, clearLeaveTimer, clearScrollTimer]);

  const handleRowMouseEnter = useCallback(
    (key: VariantCatalogKey) => {
      clearLeaveTimer();
      lastEnteredKeyRef.current = key;
      if (isScrollingRef.current) return;
      clearHoverEnterTimer();
      hoverEnterTimerRef.current = setTimeout(() => {
        hoverEnterTimerRef.current = null;
        if (!isScrollingRef.current) {
          setHoveredVariantKey(key);
        }
      }, HOVER_ENTER_DELAY_MS);
    },
    [clearHoverEnterTimer, clearLeaveTimer]
  );

  const handleRowMouseLeave = useCallback(() => {
    clearHoverEnterTimer();
    clearLeaveTimer();
    lastEnteredKeyRef.current = null;
    leaveTimerRef.current = setTimeout(() => {
      setHoveredVariantKey(null);
      leaveTimerRef.current = null;
    }, HOVER_LEAVE_GRACE_MS);
  }, [clearHoverEnterTimer, clearLeaveTimer]);

  const handleRowFocus = useCallback(
    (key: VariantCatalogKey) => {
      clearHoverEnterTimer();
      clearLeaveTimer();
      setFocusedVariantKey(key);
    },
    [clearHoverEnterTimer, clearLeaveTimer]
  );

  const handleRowBlur = useCallback(
    (key: VariantCatalogKey, event: FocusEvent<HTMLElement>) => {
      const nextTarget = event.relatedTarget as Node | null;
      if (!nextTarget || !event.currentTarget.contains(nextTarget)) {
        setFocusedVariantKey((prev) => (prev === key ? null : prev));
      }
    },
    []
  );

  const handleTogglePin = useCallback(
    (key: VariantCatalogKey) => {
      clearHoverEnterTimer();
      clearLeaveTimer();
      setPinnedVariantKey((prev) => {
        if (prev === key) {
          setHoveredVariantKey(null);
          setFocusedVariantKey(null);
          return null;
        }
        return key;
      });
    },
    [clearHoverEnterTimer, clearLeaveTimer]
  );

  const handleCloseDetailCard = useCallback(() => {
    clearHoverEnterTimer();
    clearLeaveTimer();
    setPinnedVariantKey(null);
    setHoveredVariantKey(null);
    setFocusedVariantKey(null);
  }, [clearHoverEnterTimer, clearLeaveTimer]);

  const inspectedVariantKey = pinnedVariantKey ?? hoveredVariantKey ?? focusedVariantKey;

  useEffect(() => {
    if (!inspectedVariantKey) return;
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key === "Escape") {
        handleCloseDetailCard();
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [inspectedVariantKey, handleCloseDetailCard]);

  // Clear stale inspection cards when switching to another scenario.
  const prevScenarioKeyRef = useRef(selectedScenarioKey);
  useEffect(() => {
    if (prevScenarioKeyRef.current !== selectedScenarioKey) {
      prevScenarioKeyRef.current = selectedScenarioKey;
      handleCloseDetailCard();
    }
  }, [selectedScenarioKey, handleCloseDetailCard]);

  // Group capability flags
  const hasCatchupControls = Boolean(
    onMagicalSealsChange || onGhostlyAttacksChange || onEnvyAndPityChange
  );
  const hasCombatGroup = Boolean(
    (rampageVariant !== undefined && onRampageVariantChange) ||
      (ambushVariant !== undefined && onToggleAmbushVariant) ||
      (pursuitVariant !== undefined && onTogglePursuitVariant) ||
      (interactiveCombatEnabled !== undefined && onToggleInteractiveCombat) ||
      hasCatchupControls
  );
  const hasStartDeckbuildingGroup = Boolean(
    (higherLevelStartEnabled !== undefined && onToggleHigherLevelStart) ||
      (draftAtStart !== undefined && onToggleDraftAtStart) ||
      (actionUpgrades !== undefined && onToggleActionUpgrades) ||
      (auctionHeroes !== undefined && onToggleAuctionHeroes) ||
      (controlOverOffers !== undefined && onToggleControlOverOffers)
  );
  const hasMegapolisControl = Boolean(
    megapolisCityCount !== undefined &&
      megapolisMode !== undefined &&
      megapolisLevel !== undefined &&
      onMegapolisModeChange &&
      onMegapolisLevelChange
  );
  const hasMapCitiesGroup = Boolean(
    (cityLevelInfo && onCityLevelChange) ||
      hasMegapolisControl ||
      (volkareCampTile !== undefined && onVolkareCampTileChange) ||
      (randomCities !== undefined && onToggleRandomCities) ||
      (randomTileOrientation !== undefined && onToggleRandomTileOrientation) ||
      (customMapDefaults && customMapSettings && onCustomMapChange && onResetCustomMap)
  );
  const hasPacingTableGroup = Boolean(
    (dayNightSequence && onDayNightSequenceChange) ||
      (friendlyVariants !== undefined && onToggleFriendlyVariant)
  );
  const hasAnyVariantGroup =
    hasCombatGroup || hasStartDeckbuildingGroup || hasMapCitiesGroup || hasPacingTableGroup;

  // Active variant summary labels per group
  const activeLabelsByGroup = useMemo<Record<VariantAccordionGroupId, readonly string[]>>(() => {
    const combat: string[] = [];
    if (rampageVariant !== undefined && rampageVariant !== RAMPAGE_VARIANT_NONE) {
      combat.push(RAMPAGE_VARIANT_DISPLAY_NAMES[rampageVariant]);
    }
    if (ambushVariant) combat.push(VARIANT_LABEL_AMBUSH);
    if (pursuitVariant) combat.push(VARIANT_PURSUIT_LABEL);
    if (interactiveCombatEnabled) combat.push(VARIANT_INTERACTIVE_COMBAT_LABEL);
    if (magicalSeals) {
      combat.push(`${VARIANT_LABEL_MAGICAL_SEALS} (${formatMagicalSealsLabel(magicalSeals)})`);
    }
    if (ghostlyAttacks) combat.push(VARIANT_LABEL_GHOSTLY_ATTACKS);
    if (envyAndPity) {
      combat.push(`${VARIANT_LABEL_ENVY_AND_PITY} (${formatEnvyAndPityLabel(envyAndPity)})`);
    }

    const start: string[] = [];
    if (higherLevelStartEnabled) {
      start.push(`Level ${higherLevelStartingLevel ?? 3} start`);
    }
    if (draftAtStart) start.push(VARIANT_LABEL_DRAFT_AT_START);
    if (actionUpgrades) start.push(VARIANT_LABEL_ACTION_UPGRADES);
    if (auctionHeroes) start.push(VARIANT_LABEL_AUCTION_HEROES);
    if (controlOverOffers) start.push(VARIANT_LABEL_CONTROL_OVER_OFFERS);

    const mapCities: string[] = [];
    if (cityLevel !== undefined) mapCities.push(`City level ${cityLevel}`);
    if (!megapolisBlockedReason && megapolisMode && megapolisMode > 0 && megapolisLevel !== undefined) {
      mapCities.push(
        `${megapolisMode === 2 ? "2 Megapolises" : "1 Megapolis"} (L${megapolisLevel})`
      );
    }
    if (volkareCampTile && volkareCampTile !== VOLKARE_CAMP_TILE_EXCLUDED) {
      const optionLabel =
        VARIANT_VOLKARE_CAMP_OPTIONS.find((opt) => opt.value === volkareCampTile)?.label ??
        volkareCampTile;
      mapCities.push(`${VARIANT_VOLKARE_CAMP_LABEL} (${optionLabel})`);
    }
    if (randomCities) mapCities.push(VARIANT_LABEL_RANDOM_CITIES);
    if (randomTileOrientation) mapCities.push(VARIANT_LABEL_RANDOM_TILE_ORIENTATION);
    if (customMapModified) mapCities.push("Custom map");

    const pacing: string[] = [];
    if (dayNightSequence && dayNightSequence.mode !== DAY_NIGHT_MODE_STANDARD) {
      const modeLabel =
        DAY_NIGHT_MODE_OPTIONS.find((opt) => opt.mode === dayNightSequence.mode)?.label ??
        dayNightSequence.mode;
      pacing.push(modeLabel);
    }
    if (friendlyVariants) {
      if (friendlyVariants.friendlyMana) pacing.push(VARIANT_LABEL_FRIENDLY_MANA);
      if (playerCount > 1) {
        if (friendlyVariants.noInteractiveSpells) pacing.push(VARIANT_LABEL_NO_INTERACTIVE_SPELLS);
        if (friendlyVariants.noInteractiveSkills) pacing.push(VARIANT_LABEL_NO_INTERACTIVE_SKILLS);
        if (friendlyVariants.noPvpCombat) pacing.push(VARIANT_LABEL_NO_PVP_COMBAT);
      }
    }

    return {
      [VARIANT_GROUP_COMBAT_THREATS]: combat,
      [VARIANT_GROUP_START_DECKBUILDING]: start,
      [VARIANT_GROUP_MAP_CITIES]: mapCities,
      [VARIANT_GROUP_PACING_TABLE]: pacing,
    };
  }, [
    actionUpgrades,
    ambushVariant,
    auctionHeroes,
    cityLevel,
    controlOverOffers,
    customMapModified,
    dayNightSequence,
    draftAtStart,
    envyAndPity,
    friendlyVariants,
    ghostlyAttacks,
    higherLevelStartEnabled,
    higherLevelStartingLevel,
    interactiveCombatEnabled,
    magicalSeals,
    megapolisBlockedReason,
    megapolisLevel,
    megapolisMode,
    playerCount,
    pursuitVariant,
    rampageVariant,
    randomCities,
    randomTileOrientation,
    volkareCampTile,
  ]);

  const activeVariantChips = useMemo<
    readonly { readonly id: string; readonly label: string; readonly onRemove: () => void }[]
  >(() => {
    const chips: { readonly id: string; readonly label: string; readonly onRemove: () => void }[] =
      [];
    if (rampageVariant !== undefined && rampageVariant !== RAMPAGE_VARIANT_NONE && onRampageVariantChange) {
      chips.push({
        id: VARIANT_KEY_RAMPAGE,
        label: RAMPAGE_VARIANT_DISPLAY_NAMES[rampageVariant],
        onRemove: () => onRampageVariantChange(RAMPAGE_VARIANT_NONE),
      });
    }
    if (ambushVariant && onToggleAmbushVariant) {
      chips.push({
        id: VARIANT_KEY_AMBUSH,
        label: VARIANT_LABEL_AMBUSH,
        onRemove: onToggleAmbushVariant,
      });
    }
    if (pursuitVariant && onTogglePursuitVariant) {
      chips.push({
        id: VARIANT_KEY_PURSUIT,
        label: VARIANT_PURSUIT_LABEL,
        onRemove: onTogglePursuitVariant,
      });
    }
    if (interactiveCombatEnabled && onToggleInteractiveCombat) {
      chips.push({
        id: VARIANT_KEY_INTERACTIVE_COMBAT,
        label: VARIANT_INTERACTIVE_COMBAT_LABEL,
        onRemove: onToggleInteractiveCombat,
      });
    }
    if (magicalSeals && onMagicalSealsChange) {
      chips.push({
        id: VARIANT_KEY_MAGICAL_SEALS,
        label: `${VARIANT_LABEL_MAGICAL_SEALS} (${formatMagicalSealsLabel(magicalSeals)})`,
        onRemove: () => onMagicalSealsChange(undefined),
      });
    }
    if (ghostlyAttacks && onGhostlyAttacksChange) {
      chips.push({
        id: VARIANT_KEY_GHOSTLY_ATTACKS,
        label: VARIANT_LABEL_GHOSTLY_ATTACKS,
        onRemove: () => onGhostlyAttacksChange(false),
      });
    }
    if (envyAndPity && onEnvyAndPityChange) {
      chips.push({
        id: VARIANT_KEY_ENVY_AND_PITY,
        label: `${VARIANT_LABEL_ENVY_AND_PITY} (${formatEnvyAndPityLabel(envyAndPity)})`,
        onRemove: () => onEnvyAndPityChange(undefined),
      });
    }
    if (higherLevelStartEnabled && onToggleHigherLevelStart) {
      chips.push({
        id: VARIANT_KEY_HIGHER_LEVEL_START,
        label: `Level ${higherLevelStartingLevel ?? 3} start`,
        onRemove: onToggleHigherLevelStart,
      });
    }
    if (draftAtStart && onToggleDraftAtStart) {
      chips.push({
        id: VARIANT_KEY_DRAFT_AT_START,
        label: VARIANT_LABEL_DRAFT_AT_START,
        onRemove: onToggleDraftAtStart,
      });
    }
    if (actionUpgrades && onToggleActionUpgrades) {
      chips.push({
        id: VARIANT_KEY_ACTION_UPGRADES,
        label: VARIANT_LABEL_ACTION_UPGRADES,
        onRemove: onToggleActionUpgrades,
      });
    }
    if (auctionHeroes && onToggleAuctionHeroes) {
      chips.push({
        id: VARIANT_KEY_AUCTION_HEROES,
        label: VARIANT_LABEL_AUCTION_HEROES,
        onRemove: onToggleAuctionHeroes,
      });
    }
    if (controlOverOffers && onToggleControlOverOffers) {
      chips.push({
        id: VARIANT_KEY_CONTROL_OVER_OFFERS,
        label: VARIANT_LABEL_CONTROL_OVER_OFFERS,
        onRemove: onToggleControlOverOffers,
      });
    }
    if (cityLevel !== undefined && onCityLevelChange) {
      chips.push({
        id: VARIANT_KEY_CITY_LEVEL,
        label: `City level ${cityLevel}`,
        onRemove: () => onCityLevelChange(undefined),
      });
    }
    if (
      !megapolisBlockedReason &&
      megapolisMode &&
      megapolisMode > 0 &&
      megapolisLevel !== undefined &&
      onMegapolisModeChange
    ) {
      chips.push({
        id: VARIANT_KEY_MEGAPOLIS,
        label: `${megapolisMode === 2 ? "2 Megapolises" : "1 Megapolis"} (L${megapolisLevel})`,
        onRemove: () => onMegapolisModeChange(0),
      });
    }
    if (volkareCampTile && volkareCampTile !== VOLKARE_CAMP_TILE_EXCLUDED && onVolkareCampTileChange) {
      const optionLabel =
        VARIANT_VOLKARE_CAMP_OPTIONS.find((opt) => opt.value === volkareCampTile)?.label ??
        volkareCampTile;
      chips.push({
        id: VARIANT_KEY_VOLKARE_CAMP,
        label: `${VARIANT_VOLKARE_CAMP_LABEL} (${optionLabel})`,
        onRemove: () => onVolkareCampTileChange(VOLKARE_CAMP_TILE_EXCLUDED),
      });
    }
    if (randomCities && onToggleRandomCities) {
      chips.push({
        id: VARIANT_KEY_RANDOM_CITIES,
        label: VARIANT_LABEL_RANDOM_CITIES,
        onRemove: onToggleRandomCities,
      });
    }
    if (randomTileOrientation && onToggleRandomTileOrientation) {
      chips.push({
        id: VARIANT_KEY_RANDOM_TILE_ORIENTATION,
        label: VARIANT_LABEL_RANDOM_TILE_ORIENTATION,
        onRemove: onToggleRandomTileOrientation,
      });
    }
    if (customMapModified && onResetCustomMap) {
      chips.push({
        id: VARIANT_KEY_CUSTOM_MAP,
        label: "Custom map",
        onRemove: onResetCustomMap,
      });
    }
    if (dayNightSequence && dayNightSequence.mode !== DAY_NIGHT_MODE_STANDARD && onDayNightSequenceChange) {
      const modeLabel =
        DAY_NIGHT_MODE_OPTIONS.find((opt) => opt.mode === dayNightSequence.mode)?.label ??
        dayNightSequence.mode;
      chips.push({
        id: VARIANT_KEY_DAY_NIGHT,
        label: modeLabel,
        onRemove: () => onDayNightSequenceChange({ mode: DAY_NIGHT_MODE_STANDARD }),
      });
    }
    if (friendlyVariants && onToggleFriendlyVariant) {
      if (friendlyVariants.friendlyMana) {
        chips.push({
          id: VARIANT_KEY_FRIENDLY_MANA,
          label: VARIANT_LABEL_FRIENDLY_MANA,
          onRemove: () => onToggleFriendlyVariant(VARIANT_KEY_FRIENDLY_MANA),
        });
      }
      if (playerCount > 1) {
        if (friendlyVariants.noInteractiveSpells) {
          chips.push({
            id: VARIANT_KEY_NO_INTERACTIVE_SPELLS,
            label: VARIANT_LABEL_NO_INTERACTIVE_SPELLS,
            onRemove: () => onToggleFriendlyVariant(VARIANT_KEY_NO_INTERACTIVE_SPELLS),
          });
        }
        if (friendlyVariants.noInteractiveSkills) {
          chips.push({
            id: VARIANT_KEY_NO_INTERACTIVE_SKILLS,
            label: VARIANT_LABEL_NO_INTERACTIVE_SKILLS,
            onRemove: () => onToggleFriendlyVariant(VARIANT_KEY_NO_INTERACTIVE_SKILLS),
          });
        }
        if (friendlyVariants.noPvpCombat) {
          chips.push({
            id: VARIANT_KEY_NO_PVP_COMBAT,
            label: VARIANT_LABEL_NO_PVP_COMBAT,
            onRemove: () => onToggleFriendlyVariant(VARIANT_KEY_NO_PVP_COMBAT),
          });
        }
      }
    }
    return chips;
  }, [
    actionUpgrades,
    ambushVariant,
    auctionHeroes,
    cityLevel,
    controlOverOffers,
    customMapModified,
    dayNightSequence,
    draftAtStart,
    envyAndPity,
    friendlyVariants,
    ghostlyAttacks,
    higherLevelStartEnabled,
    higherLevelStartingLevel,
    interactiveCombatEnabled,
    magicalSeals,
    megapolisBlockedReason,
    megapolisLevel,
    megapolisMode,
    onCityLevelChange,
    onDayNightSequenceChange,
    onEnvyAndPityChange,
    onGhostlyAttacksChange,
    onMagicalSealsChange,
    onMegapolisModeChange,
    onRampageVariantChange,
    onResetCustomMap,
    onToggleActionUpgrades,
    onToggleAmbushVariant,
    onToggleAuctionHeroes,
    onToggleControlOverOffers,
    onToggleDraftAtStart,
    onToggleFriendlyVariant,
    onToggleHigherLevelStart,
    onToggleInteractiveCombat,
    onTogglePursuitVariant,
    onToggleRandomCities,
    onToggleRandomTileOrientation,
    onVolkareCampTileChange,
    playerCount,
    pursuitVariant,
    rampageVariant,
    randomCities,
    randomTileOrientation,
    volkareCampTile,
  ]);

  const activeVariantCount =
    activeLabelsByGroup[VARIANT_GROUP_COMBAT_THREATS].length +
    activeLabelsByGroup[VARIANT_GROUP_START_DECKBUILDING].length +
    activeLabelsByGroup[VARIANT_GROUP_MAP_CITIES].length +
    activeLabelsByGroup[VARIANT_GROUP_PACING_TABLE].length;

  const [openGroups, setOpenGroups] = useState<Record<VariantAccordionGroupId, boolean>>(() => ({
    [VARIANT_GROUP_COMBAT_THREATS]: activeLabelsByGroup[VARIANT_GROUP_COMBAT_THREATS].length > 0,
    [VARIANT_GROUP_START_DECKBUILDING]:
      activeLabelsByGroup[VARIANT_GROUP_START_DECKBUILDING].length > 0,
    [VARIANT_GROUP_MAP_CITIES]:
      activeLabelsByGroup[VARIANT_GROUP_MAP_CITIES].length > 0 || Boolean(customMapError),
    [VARIANT_GROUP_PACING_TABLE]: activeLabelsByGroup[VARIANT_GROUP_PACING_TABLE].length > 0,
  }));

  const prevCountsRef = useRef<Record<VariantAccordionGroupId, number>>({
    [VARIANT_GROUP_COMBAT_THREATS]: activeLabelsByGroup[VARIANT_GROUP_COMBAT_THREATS].length,
    [VARIANT_GROUP_START_DECKBUILDING]:
      activeLabelsByGroup[VARIANT_GROUP_START_DECKBUILDING].length,
    [VARIANT_GROUP_MAP_CITIES]: activeLabelsByGroup[VARIANT_GROUP_MAP_CITIES].length,
    [VARIANT_GROUP_PACING_TABLE]: activeLabelsByGroup[VARIANT_GROUP_PACING_TABLE].length,
  });

  useEffect(() => {
    const prev = prevCountsRef.current;
    const nextCounts: Record<VariantAccordionGroupId, number> = {
      [VARIANT_GROUP_COMBAT_THREATS]: activeLabelsByGroup[VARIANT_GROUP_COMBAT_THREATS].length,
      [VARIANT_GROUP_START_DECKBUILDING]:
        activeLabelsByGroup[VARIANT_GROUP_START_DECKBUILDING].length,
      [VARIANT_GROUP_MAP_CITIES]: activeLabelsByGroup[VARIANT_GROUP_MAP_CITIES].length,
      [VARIANT_GROUP_PACING_TABLE]: activeLabelsByGroup[VARIANT_GROUP_PACING_TABLE].length,
    };
    setOpenGroups((current) => {
      let changed = false;
      const updated = { ...current };
      for (const groupId of [
        VARIANT_GROUP_COMBAT_THREATS,
        VARIANT_GROUP_START_DECKBUILDING,
        VARIANT_GROUP_MAP_CITIES,
        VARIANT_GROUP_PACING_TABLE,
      ] as const) {
        if (prev[groupId] === 0 && nextCounts[groupId] > 0 && !current[groupId]) {
          updated[groupId] = true;
          changed = true;
        }
      }
      if (customMapError && !current[VARIANT_GROUP_MAP_CITIES]) {
        updated[VARIANT_GROUP_MAP_CITIES] = true;
        changed = true;
      }
      return changed ? updated : current;
    });
    prevCountsRef.current = nextCounts;
  }, [activeLabelsByGroup, customMapError]);

  const handleResetAllVariants = useCallback(() => {
    onResetVariants?.();
    setOpenGroups({
      [VARIANT_GROUP_COMBAT_THREATS]: false,
      [VARIANT_GROUP_START_DECKBUILDING]: false,
      [VARIANT_GROUP_MAP_CITIES]: false,
      [VARIANT_GROUP_PACING_TABLE]: false,
    });
  }, [onResetVariants]);

  useEffect(() => {
    const el = listRef.current;
    if (!el) return;
    const update = () => {
      const scrollable = el.scrollHeight - el.clientHeight - el.scrollTop > 8;
      setCanScrollListDown((prev) => (prev === scrollable ? prev : scrollable));
    };
    update();
    el.addEventListener("scroll", update, { passive: true });
    const stopObserving = observeElementsResize([el], update);
    return () => {
      el.removeEventListener("scroll", update);
      stopObserving();
    };
  }, [scenarios.length]);

  useEffect(() => {
    const el = featureRef.current;
    if (!el) return;
    const bodyEl = featureBodyRef.current;
    const update = () => {
      const remaining = el.scrollHeight - el.clientHeight - el.scrollTop;
      setCanScrollOptionsDown((prev) => {
        if (prev) {
          return remaining > SCROLL_CUE_HIDE_THRESHOLD_PX;
        }
        return remaining > SCROLL_CUE_SHOW_THRESHOLD_PX;
      });
    };
    const onScroll = () => {
      isScrollingRef.current = true;
      clearHoverEnterTimer();
      setHoveredVariantKey(null);
      clearScrollTimer();
      scrollTimerRef.current = setTimeout(() => {
        isScrollingRef.current = false;
        scrollTimerRef.current = null;
        const key = lastEnteredKeyRef.current;
        if (key !== null) {
          clearHoverEnterTimer();
          hoverEnterTimerRef.current = setTimeout(() => {
            hoverEnterTimerRef.current = null;
            if (!isScrollingRef.current) {
              setHoveredVariantKey(key);
            }
          }, HOVER_ENTER_DELAY_MS);
        }
      }, SCROLL_SUPPRESS_MS);
      update();
    };
    update();
    el.addEventListener("scroll", onScroll, { passive: true });
    const targets: Element[] = bodyEl ? [el, bodyEl] : [el];
    const stopObserving = observeElementsResize(targets, update);
    return () => {
      el.removeEventListener("scroll", onScroll);
      stopObserving();
    };
  }, [
    clearHoverEnterTimer,
    clearScrollTimer,
    selectedScenarioKey,
    playerCount,
    enabledExpansions?.length,
    higherLevelStartEnabled,
    dayNightSequence?.mode,
    openGroups,
    variantConflictNotice,
  ]);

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

  const inspectedEntry = inspectedVariantKey ? getVariantCatalogEntry(inspectedVariantKey) : null;
  const inspectedContextNote = useMemo(() => {
    if (!inspectedVariantKey) return undefined;
    if (
      (ALL_EXPANSIONS as readonly string[]).includes(inspectedVariantKey) &&
      requiredExpansions?.includes(inspectedVariantKey as ExpansionId)
    ) {
      return REQUIRED_EXPANSION_REASON;
    }
    if (inspectedVariantKey === VARIANT_KEY_MEGAPOLIS && megapolisBlockedReason) {
      return megapolisBlockedReason;
    }
    if (inspectedVariantKey === VARIANT_KEY_MAGICAL_SEALS && higherLevelStartEnabled) {
      return SEALS_CONFLICTS_WITH_HIGHER_LEVEL_NOTE;
    }
    if (inspectedVariantKey === VARIANT_KEY_HIGHER_LEVEL_START && magicalSeals !== undefined) {
      return HIGHER_LEVEL_CONFLICTS_WITH_SEALS_NOTE;
    }
    if (
      inspectedVariantKey === VARIANT_KEY_VOLKARE_CAMP &&
      !megapolisBlockedReason &&
      megapolisMode &&
      megapolisMode > 0
    ) {
      return "Selecting a Volkare's Camp mode turns Megapolis off.";
    }
    return undefined;
  }, [
    higherLevelStartEnabled,
    inspectedVariantKey,
    magicalSeals,
    megapolisBlockedReason,
    megapolisMode,
    requiredExpansions,
  ]);

  const detailCardNode = inspectedEntry ? (
    <VariantDetailCard
      entry={inspectedEntry}
      isPinned={pinnedVariantKey === inspectedEntry.id}
      contextNote={inspectedContextNote}
      onClose={handleCloseDetailCard}
      onMouseEnter={clearLeaveTimer}
      onMouseLeave={handleRowMouseLeave}
    />
  ) : null;

  const sharedRowHandlers = {
    onMouseEnter: handleRowMouseEnter,
    onMouseLeave: handleRowMouseLeave,
    onFocus: handleRowFocus,
    onBlur: handleRowBlur,
    onTogglePin: handleTogglePin,
  };

  const renderAccordionSummary = (groupId: VariantAccordionGroupId) => {
    const activeLabels = activeLabelsByGroup[groupId];
    const isOpen = openGroups[groupId];
    return (
      <summary className="setup-variant-group__summary">
        <span className="setup-variant-group__heading">
          <svg
            className="setup-variant-group__chevron"
            viewBox="0 0 12 12"
            width="12"
            height="12"
            aria-hidden="true"
            focusable="false"
          >
            <path
              d="M4.2 2.4 8.2 6l-4 3.6"
              fill="none"
              stroke="currentColor"
              strokeWidth="1.75"
              strokeLinecap="round"
              strokeLinejoin="round"
            />
          </svg>
          <span className="setup-variant-group__title">
            {VARIANT_ACCORDION_GROUP_TITLES[groupId]}
          </span>
        </span>
        {activeLabels.length > 0 && (
          <span
            className={`setup-variant-group__active-pill ${isOpen ? "is-open" : ""}`}
            data-testid={`variant-group-summary-${groupId}`}
          >
            {isOpen ? `${activeLabels.length} active` : formatCollapsedGroupSummary(activeLabels)}
          </span>
        )}
      </summary>
    );
  };

  const handleGroupToggle = (groupId: VariantAccordionGroupId, nextOpen: boolean) => {
    setOpenGroups((prev) => (prev[groupId] === nextOpen ? prev : { ...prev, [groupId]: nextOpen }));
  };

  const hasScenarioSpecificOptions = Boolean(
    (isVolkareScenario(selectedScenarioKey) &&
      volkareCombatLevel &&
      volkareRaceLevel &&
      onVolkareCombatLevelChange &&
      onVolkareRaceLevelChange) ||
      (enabledExpansions?.includes(EXPANSION_SHADES_OF_TEZLA) &&
        justFameVariant !== undefined &&
        onToggleJustFameVariant) ||
      (balancedDevelopment !== undefined && onToggleBalancedDevelopment) ||
      (revealedMap !== undefined && onToggleRevealedMap) ||
      (competitiveGlades !== undefined && onToggleCompetitiveGlades) ||
      (epicDruidNights !== undefined && onToggleEpicDruidNights)
  );

  return (
    <main
      className={`setup-beat setup-adventure${stepDir ? " setup-beat--enter" : ""}`}
      data-step-dir={stepDir ?? undefined}
    >
      {mapTiles ? (
        <ScenarioMapPreview tiles={mapTiles} mapShape={mapShape}>
          {detailCardNode}
        </ScenarioMapPreview>
      ) : detailCardNode ? (
        <div className="setup-adventure__map-frame">{detailCardNode}</div>
      ) : null}

      <div
        className="setup-adventure__list-wrap"
        data-can-scroll-down={canScrollListDown ? "true" : undefined}
      >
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
        {canScrollListDown && (
          <div className="setup-adventure__list-cue" aria-hidden="true">
            <span>
              More scenarios
              <svg viewBox="0 0 12 12" width="11" height="11" focusable="false">
                <path
                  d="M2.4 4.2 6 8.2l3.6-4"
                  fill="none"
                  stroke="currentColor"
                  strokeWidth="1.75"
                  strokeLinecap="round"
                  strokeLinejoin="round"
                />
              </svg>
            </span>
          </div>
        )}
      </div>

      <div
        className="setup-feature-wrap"
        data-can-scroll-down={canScrollOptionsDown ? "true" : undefined}
      >
        <section
          className="setup-feature"
          ref={featureRef}
          aria-label="Scenario detail"
          data-can-scroll-down={canScrollOptionsDown ? "true" : undefined}
        >
          <div className="setup-feature__body" ref={featureBodyRef}>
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

            {allowMultiplePlayers && playerCounts.length > 1 && (
              <div
                className="setup-feature__option setup-feature__option--inline"
                role="group"
                aria-label="Number of players"
              >
                <span className="setup-feature__option-label">Players</span>
                <div className="setup-feature__option-controls">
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
              </div>
            )}

            {enabledExpansions && onToggleExpansion && (
              <div className="setup-feature__option" role="group" aria-label="Expansions">
                <span className="setup-feature__option-label">Expansions</span>
                <div className="setup-expansions-row">
                  {ALL_EXPANSIONS.map((expansionId) => {
                    const enabled = enabledExpansions.includes(expansionId);
                    const required = requiredExpansions?.includes(expansionId);
                    const isPinned = pinnedVariantKey === expansionId;
                    const isInspected = inspectedVariantKey === expansionId;
                    return (
                      <div
                        key={expansionId}
                        className={`setup-expansion-chip ${isInspected ? "is-inspected" : ""}`}
                        data-variant-row={expansionId}
                        onMouseEnter={() => handleRowMouseEnter(expansionId)}
                        onMouseLeave={handleRowMouseLeave}
                        onFocus={() => handleRowFocus(expansionId)}
                        onBlur={(event) => handleRowBlur(expansionId, event)}
                      >
                        <button
                          type="button"
                          className={`setup-toggle ${enabled ? "is-on" : ""}`}
                          onClick={() => onToggleExpansion(expansionId)}
                          aria-pressed={enabled}
                          disabled={required}
                        >
                          {EXPANSION_DISPLAY_NAMES[expansionId]}
                          {required && " (required)"}
                        </button>
                        <button
                          type="button"
                          className={`setup-expansion-chip__rules ${isPinned ? "is-pinned" : ""}`}
                          aria-label={`Read rules for ${EXPANSION_DISPLAY_NAMES[expansionId]}`}
                          aria-pressed={isPinned}
                          data-testid={`variant-rules-btn-${expansionId}`}
                          onClick={() => handleTogglePin(expansionId)}
                        >
                          ?
                        </button>
                      </div>
                    );
                  })}
                </div>
              </div>
            )}

            {hasScenarioSpecificOptions && (
              <div
                className="setup-scenario-options"
                role="group"
                aria-label="Scenario options"
              >
                {isVolkareScenario(selectedScenarioKey) &&
                  volkareCombatLevel &&
                  volkareRaceLevel &&
                  onVolkareCombatLevelChange &&
                  onVolkareRaceLevelChange && (
                    <div
                      className="setup-volkare-difficulty"
                      role="group"
                      aria-label="Volkare difficulty"
                    >
                      <div
                        className={`setup-volkare-difficulty__row ${inspectedVariantKey === VARIANT_KEY_VOLKARE_COMBAT_LEVEL ? "is-inspected" : ""}`}
                        data-variant-row={VARIANT_KEY_VOLKARE_COMBAT_LEVEL}
                        onMouseEnter={() => handleRowMouseEnter(VARIANT_KEY_VOLKARE_COMBAT_LEVEL)}
                        onMouseLeave={handleRowMouseLeave}
                        onFocus={() => handleRowFocus(VARIANT_KEY_VOLKARE_COMBAT_LEVEL)}
                        onBlur={(event) => handleRowBlur(VARIANT_KEY_VOLKARE_COMBAT_LEVEL, event)}
                      >
                        <span className="setup-volkare-difficulty__label">Combat Level</span>
                        <div className="setup-volkare-difficulty__controls">
                          {VOLKARE_COMBAT_LEVELS.map((level) => (
                            <button
                              key={level}
                              type="button"
                              className={`setup-toggle setup-toggle--compact-option ${volkareCombatLevel === level ? "is-on" : ""}`}
                              onClick={() => onVolkareCombatLevelChange(level)}
                              aria-pressed={volkareCombatLevel === level}
                            >
                              {formatVolkareDifficultyLabel(level)}
                            </button>
                          ))}
                        </div>
                        <button
                          type="button"
                          className={`setup-variant-row__rules-btn setup-variant-row__rules-btn--icon ${pinnedVariantKey === VARIANT_KEY_VOLKARE_COMBAT_LEVEL ? "is-pinned" : ""}`}
                          aria-label="Read rules for Volkare Combat Level"
                          aria-pressed={pinnedVariantKey === VARIANT_KEY_VOLKARE_COMBAT_LEVEL}
                          data-testid={`variant-rules-btn-${VARIANT_KEY_VOLKARE_COMBAT_LEVEL}`}
                          onClick={() => handleTogglePin(VARIANT_KEY_VOLKARE_COMBAT_LEVEL)}
                        >
                          ?
                        </button>
                      </div>

                      <div
                        className={`setup-volkare-difficulty__row ${inspectedVariantKey === VARIANT_KEY_VOLKARE_RACE_LEVEL ? "is-inspected" : ""}`}
                        data-variant-row={VARIANT_KEY_VOLKARE_RACE_LEVEL}
                        onMouseEnter={() => handleRowMouseEnter(VARIANT_KEY_VOLKARE_RACE_LEVEL)}
                        onMouseLeave={handleRowMouseLeave}
                        onFocus={() => handleRowFocus(VARIANT_KEY_VOLKARE_RACE_LEVEL)}
                        onBlur={(event) => handleRowBlur(VARIANT_KEY_VOLKARE_RACE_LEVEL, event)}
                      >
                        <span className="setup-volkare-difficulty__label">Race Level</span>
                        <div className="setup-volkare-difficulty__controls">
                          {VOLKARE_RACE_LEVELS.map((level) => (
                            <button
                              key={level}
                              type="button"
                              className={`setup-toggle setup-toggle--compact-option ${volkareRaceLevel === level ? "is-on" : ""}`}
                              onClick={() => onVolkareRaceLevelChange(level)}
                              aria-pressed={volkareRaceLevel === level}
                            >
                              {formatVolkareDifficultyLabel(level)}
                            </button>
                          ))}
                        </div>
                        <button
                          type="button"
                          className={`setup-variant-row__rules-btn setup-variant-row__rules-btn--icon ${pinnedVariantKey === VARIANT_KEY_VOLKARE_RACE_LEVEL ? "is-pinned" : ""}`}
                          aria-label="Read rules for Volkare Race Level"
                          aria-pressed={pinnedVariantKey === VARIANT_KEY_VOLKARE_RACE_LEVEL}
                          data-testid={`variant-rules-btn-${VARIANT_KEY_VOLKARE_RACE_LEVEL}`}
                          onClick={() => handleTogglePin(VARIANT_KEY_VOLKARE_RACE_LEVEL)}
                        >
                          ?
                        </button>
                      </div>

                      <p className="setup-volkare-difficulty__subtitle">
                        Sets City and Volkare army strength, march pace, and final score multiplier.
                      </p>
                    </div>
                  )}

                {enabledExpansions?.includes(EXPANSION_SHADES_OF_TEZLA) &&
                  justFameVariant !== undefined &&
                  onToggleJustFameVariant && (
                    <VariantRow
                      variantKey={VARIANT_KEY_JUST_FAME}
                      isActive={justFameVariant}
                      isInspected={inspectedVariantKey === VARIANT_KEY_JUST_FAME}
                      isPinned={pinnedVariantKey === VARIANT_KEY_JUST_FAME}
                      {...sharedRowHandlers}
                    >
                      <button
                        type="button"
                        className={`setup-toggle ${justFameVariant ? "is-on" : ""}`}
                        onClick={onToggleJustFameVariant}
                        aria-pressed={justFameVariant}
                      >
                        Just Fame (no faction tokens)
                      </button>
                    </VariantRow>
                  )}

                {balancedDevelopment !== undefined && onToggleBalancedDevelopment && (
                  <VariantRow
                    variantKey={VARIANT_KEY_BALANCED_DEVELOPMENT}
                    isActive={balancedDevelopment}
                    isInspected={inspectedVariantKey === VARIANT_KEY_BALANCED_DEVELOPMENT}
                    isPinned={pinnedVariantKey === VARIANT_KEY_BALANCED_DEVELOPMENT}
                    {...sharedRowHandlers}
                  >
                    <button
                      type="button"
                      className={`setup-toggle ${balancedDevelopment ? "is-on" : ""}`}
                      onClick={onToggleBalancedDevelopment}
                      aria-pressed={balancedDevelopment}
                    >
                      Balanced Development
                    </button>
                  </VariantRow>
                )}

                {revealedMap !== undefined && onToggleRevealedMap && (
                  <VariantRow
                    variantKey={VARIANT_KEY_REVEALED_MAP}
                    isActive={revealedMap}
                    isInspected={inspectedVariantKey === VARIANT_KEY_REVEALED_MAP}
                    isPinned={pinnedVariantKey === VARIANT_KEY_REVEALED_MAP}
                    {...sharedRowHandlers}
                  >
                    <button
                      type="button"
                      className={`setup-toggle ${revealedMap ? "is-on" : ""}`}
                      onClick={onToggleRevealedMap}
                      aria-pressed={revealedMap}
                    >
                      Revealed Map
                    </button>
                  </VariantRow>
                )}

                {competitiveGlades !== undefined && onToggleCompetitiveGlades && (
                  <VariantRow
                    variantKey={VARIANT_KEY_COMPETITIVE_GLADES}
                    isActive={competitiveGlades}
                    isInspected={inspectedVariantKey === VARIANT_KEY_COMPETITIVE_GLADES}
                    isPinned={pinnedVariantKey === VARIANT_KEY_COMPETITIVE_GLADES}
                    {...sharedRowHandlers}
                  >
                    <button
                      type="button"
                      className={`setup-toggle ${competitiveGlades ? "is-on" : ""}`}
                      onClick={onToggleCompetitiveGlades}
                      aria-pressed={competitiveGlades}
                    >
                      Competitive (glade token limit)
                    </button>
                  </VariantRow>
                )}

                {epicDruidNights !== undefined && onToggleEpicDruidNights && (
                  <VariantRow
                    variantKey={VARIANT_KEY_EPIC_DRUID_NIGHTS}
                    isActive={epicDruidNights}
                    isInspected={inspectedVariantKey === VARIANT_KEY_EPIC_DRUID_NIGHTS}
                    isPinned={pinnedVariantKey === VARIANT_KEY_EPIC_DRUID_NIGHTS}
                    {...sharedRowHandlers}
                  >
                    <button
                      type="button"
                      className={`setup-toggle ${epicDruidNights ? "is-on" : ""}`}
                      onClick={onToggleEpicDruidNights}
                      aria-pressed={epicDruidNights}
                    >
                      Epic (3 days, 3 nights)
                    </button>
                  </VariantRow>
                )}
              </div>
            )}

            {hasAnyVariantGroup && (
              <div className="setup-variants-section" role="region" aria-label="Variants">
                <div className="setup-variants-header">
                  <div className="setup-variants-header__title-wrap">
                    <h2 className="setup-variants-header__title">Variants</h2>
                    {activeVariantCount > 0 && (
                      <span
                        className="setup-variants-header__count"
                        data-testid="variants-active-count"
                      >
                        {activeVariantCount} active
                      </span>
                    )}
                  </div>
                  {activeVariantCount > 0 && onResetVariants && (
                    <button
                      type="button"
                      className="setup-variants-header__reset"
                      data-testid="reset-variants-button"
                      onClick={handleResetAllVariants}
                    >
                      Reset variants
                    </button>
                  )}
                </div>

                {activeVariantChips.length > 0 && (
                  <div
                    className="setup-variants-ribbon"
                    data-testid="active-variants-ribbon"
                    role="list"
                    aria-label="Active variants"
                  >
                    {activeVariantChips.map((chip) => (
                      <span key={chip.id} role="listitem">
                        <button
                          type="button"
                          className="setup-variants-ribbon__chip"
                          data-testid={`active-variant-chip-${chip.id}`}
                          aria-label={`Remove ${chip.label}`}
                          onClick={chip.onRemove}
                        >
                          <span>{chip.label}</span>
                          <span className="setup-variants-ribbon__remove" aria-hidden="true">
                            ×
                          </span>
                        </button>
                      </span>
                    ))}
                  </div>
                )}

                {variantConflictNotice && (
                  <p
                    className="setup-variant-notice"
                    role="status"
                    aria-live="polite"
                    data-testid="variant-conflict-notice"
                  >
                    {variantConflictNotice}
                  </p>
                )}

                {hasCombatGroup && (
                  <details
                    className="setup-variant-group"
                    data-testid={`variant-group-${VARIANT_GROUP_COMBAT_THREATS}`}
                    open={openGroups[VARIANT_GROUP_COMBAT_THREATS]}
                    onToggle={(event) =>
                      handleGroupToggle(VARIANT_GROUP_COMBAT_THREATS, event.currentTarget.open)
                    }
                  >
                    {renderAccordionSummary(VARIANT_GROUP_COMBAT_THREATS)}
                    <div className="setup-variant-group__body">
                      {rampageVariant !== undefined && onRampageVariantChange && (
                        <VariantRow
                          variantKey={VARIANT_KEY_RAMPAGE}
                          rowLabel={RAMPAGE_VARIANT_LABEL}
                          isActive={rampageVariant !== RAMPAGE_VARIANT_NONE}
                          isInspected={inspectedVariantKey === VARIANT_KEY_RAMPAGE}
                          isPinned={pinnedVariantKey === VARIANT_KEY_RAMPAGE}
                          {...sharedRowHandlers}
                        >
                          <div
                            className="setup-variant-row__segment-group"
                            role="group"
                            aria-label={RAMPAGE_VARIANT_LABEL}
                          >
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
                        </VariantRow>
                      )}

                      {ambushVariant !== undefined && onToggleAmbushVariant && (
                        <VariantRow
                          variantKey={VARIANT_KEY_AMBUSH}
                          isActive={ambushVariant}
                          isInspected={inspectedVariantKey === VARIANT_KEY_AMBUSH}
                          isPinned={pinnedVariantKey === VARIANT_KEY_AMBUSH}
                          {...sharedRowHandlers}
                        >
                          <button
                            type="button"
                            className={`setup-toggle ${ambushVariant ? "is-on" : ""}`}
                            onClick={onToggleAmbushVariant}
                            aria-pressed={ambushVariant}
                          >
                            {VARIANT_LABEL_AMBUSH}
                          </button>
                        </VariantRow>
                      )}

                      {pursuitVariant !== undefined && onTogglePursuitVariant && (
                        <VariantRow
                          variantKey={VARIANT_KEY_PURSUIT}
                          isActive={pursuitVariant}
                          isInspected={inspectedVariantKey === VARIANT_KEY_PURSUIT}
                          isPinned={pinnedVariantKey === VARIANT_KEY_PURSUIT}
                          {...sharedRowHandlers}
                        >
                          <button
                            type="button"
                            className={`setup-toggle ${pursuitVariant ? "is-on" : ""}`}
                            onClick={onTogglePursuitVariant}
                            aria-pressed={pursuitVariant}
                          >
                            {VARIANT_PURSUIT_LABEL}
                          </button>
                        </VariantRow>
                      )}

                      {interactiveCombatEnabled !== undefined && onToggleInteractiveCombat && (
                        <VariantRow
                          variantKey={VARIANT_KEY_INTERACTIVE_COMBAT}
                          isActive={interactiveCombatEnabled}
                          isInspected={inspectedVariantKey === VARIANT_KEY_INTERACTIVE_COMBAT}
                          isPinned={pinnedVariantKey === VARIANT_KEY_INTERACTIVE_COMBAT}
                          {...sharedRowHandlers}
                        >
                          <button
                            type="button"
                            className={`setup-toggle ${interactiveCombatEnabled ? "is-on" : ""}`}
                            onClick={onToggleInteractiveCombat}
                            aria-pressed={interactiveCombatEnabled}
                          >
                            {VARIANT_INTERACTIVE_COMBAT_LABEL}
                          </button>
                        </VariantRow>
                      )}

                      {hasCatchupControls && (
                        <div
                          className="setup-catchup-ledger"
                          role="group"
                          aria-label="Catch-up rules"
                          data-testid="catch-up-rules-group"
                        >
                          <div className="setup-catchup-ledger__head">
                            <span className="setup-catchup-ledger__title">Catch-up rules</span>
                            <span className="setup-catchup-ledger__caption">
                              {CATCHUP_GROUP_CAPTION}
                            </span>
                          </div>

                          {onMagicalSealsChange && (
                            <VariantRow
                              variantKey={VARIANT_KEY_MAGICAL_SEALS}
                              rowLabel={VARIANT_LABEL_MAGICAL_SEALS}
                              isActive={magicalSeals !== undefined}
                              isInspected={inspectedVariantKey === VARIANT_KEY_MAGICAL_SEALS}
                              isPinned={pinnedVariantKey === VARIANT_KEY_MAGICAL_SEALS}
                              conflictNote={
                                higherLevelStartEnabled
                                  ? SEALS_CONFLICTS_WITH_HIGHER_LEVEL_NOTE
                                  : undefined
                              }
                              conflictTestId="magical-seals-conflict-note"
                              {...sharedRowHandlers}
                            >
                              <div
                                className="setup-variant-row__segment-group"
                                role="group"
                                aria-label={VARIANT_LABEL_MAGICAL_SEALS}
                              >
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
                            </VariantRow>
                          )}

                          {onGhostlyAttacksChange && (
                            <VariantRow
                              variantKey={VARIANT_KEY_GHOSTLY_ATTACKS}
                              rowLabel={VARIANT_LABEL_GHOSTLY_ATTACKS}
                              isActive={ghostlyAttacks}
                              isInspected={inspectedVariantKey === VARIANT_KEY_GHOSTLY_ATTACKS}
                              isPinned={pinnedVariantKey === VARIANT_KEY_GHOSTLY_ATTACKS}
                              {...sharedRowHandlers}
                            >
                              <div
                                className="setup-variant-row__segment-group"
                                role="group"
                                aria-label={VARIANT_LABEL_GHOSTLY_ATTACKS}
                                data-testid="ghostly-attacks-toggle"
                              >
                                <button
                                  type="button"
                                  className={`setup-toggle ${!ghostlyAttacks ? "is-on" : ""}`}
                                  aria-pressed={!ghostlyAttacks}
                                  data-testid="ghostly-attacks-option-off"
                                  onClick={() => onGhostlyAttacksChange(false)}
                                >
                                  Off
                                </button>
                                <button
                                  type="button"
                                  className={`setup-toggle ${ghostlyAttacks ? "is-on" : ""}`}
                                  aria-pressed={ghostlyAttacks}
                                  data-testid="ghostly-attacks-option-on"
                                  onClick={() => onGhostlyAttacksChange(true)}
                                >
                                  On
                                </button>
                              </div>
                            </VariantRow>
                          )}

                          {onEnvyAndPityChange && (
                            <VariantRow
                              variantKey={VARIANT_KEY_ENVY_AND_PITY}
                              rowLabel={VARIANT_LABEL_ENVY_AND_PITY}
                              isActive={envyAndPity !== undefined}
                              isInspected={inspectedVariantKey === VARIANT_KEY_ENVY_AND_PITY}
                              isPinned={pinnedVariantKey === VARIANT_KEY_ENVY_AND_PITY}
                              {...sharedRowHandlers}
                            >
                              <div
                                className="setup-variant-row__segment-group"
                                role="group"
                                aria-label={VARIANT_LABEL_ENVY_AND_PITY}
                              >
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
                            </VariantRow>
                          )}
                        </div>
                      )}
                    </div>
                  </details>
                )}

                {hasStartDeckbuildingGroup && (
                  <details
                    className="setup-variant-group"
                    data-testid={`variant-group-${VARIANT_GROUP_START_DECKBUILDING}`}
                    open={openGroups[VARIANT_GROUP_START_DECKBUILDING]}
                    onToggle={(event) =>
                      handleGroupToggle(VARIANT_GROUP_START_DECKBUILDING, event.currentTarget.open)
                    }
                  >
                    {renderAccordionSummary(VARIANT_GROUP_START_DECKBUILDING)}
                    <div className="setup-variant-group__body">
                      {higherLevelStartEnabled !== undefined && onToggleHigherLevelStart && (
                        <VariantRow
                          variantKey={VARIANT_KEY_HIGHER_LEVEL_START}
                          isActive={higherLevelStartEnabled}
                          isInspected={inspectedVariantKey === VARIANT_KEY_HIGHER_LEVEL_START}
                          isPinned={pinnedVariantKey === VARIANT_KEY_HIGHER_LEVEL_START}
                          conflictNote={
                            magicalSeals !== undefined
                              ? HIGHER_LEVEL_CONFLICTS_WITH_SEALS_NOTE
                              : undefined
                          }
                          conflictTestId="higher-level-conflict-note"
                          {...sharedRowHandlers}
                          extraContent={
                            higherLevelStartEnabled &&
                            higherLevelStartingLevel !== undefined &&
                            higherLevelInfluencePerLevel !== undefined &&
                            onHigherLevelStartingLevelChange &&
                            onHigherLevelInfluencePerLevelChange ? (
                              <div
                                className="setup-day-night__editor setup-higher-level__editor"
                                role="group"
                                aria-label="Higher-Level Start options"
                              >
                                <div className="setup-map-stepper">
                                  <span className="setup-map-stepper__label">Starting level</span>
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
                                  <span
                                    className="setup-city-level__value is-custom"
                                    aria-live="polite"
                                  >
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
                                </div>

                                <div className="setup-higher-level__influence">
                                  <span className="setup-map-stepper__label">
                                    Influence / level
                                  </span>
                                  {([4, 6, 8] as const).map((preset) => (
                                    <button
                                      key={preset}
                                      type="button"
                                      className={`setup-toggle setup-toggle--count ${higherLevelInfluencePerLevel === preset ? "is-on" : ""}`}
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
                                          Math.max(
                                            0,
                                            Math.min(
                                              MAX_HIGHER_LEVEL_INFLUENCE_PER_LEVEL,
                                              parsed
                                            )
                                          )
                                        );
                                      }
                                    }}
                                  />
                                </div>
                              </div>
                            ) : undefined
                          }
                        >
                          <button
                            type="button"
                            className={`setup-toggle ${higherLevelStartEnabled ? "is-on" : ""}`}
                            onClick={onToggleHigherLevelStart}
                            aria-pressed={higherLevelStartEnabled}
                          >
                            {VARIANT_LABEL_HIGHER_LEVEL_START}
                          </button>
                        </VariantRow>
                      )}

                      {draftAtStart !== undefined && onToggleDraftAtStart && (
                        <VariantRow
                          variantKey={VARIANT_KEY_DRAFT_AT_START}
                          isActive={draftAtStart}
                          isInspected={inspectedVariantKey === VARIANT_KEY_DRAFT_AT_START}
                          isPinned={pinnedVariantKey === VARIANT_KEY_DRAFT_AT_START}
                          {...sharedRowHandlers}
                          extraContent={
                            draftAtStart ? (
                              <p
                                className="setup-variant-row__hint"
                                data-testid="draft-at-start-difficulty-note"
                              >
                                Heroes grow stronger faster with Drafting at the Start. Consider
                                increasing the city level or choosing a harder scenario.
                              </p>
                            ) : undefined
                          }
                        >
                          <button
                            type="button"
                            className={`setup-toggle ${draftAtStart ? "is-on" : ""}`}
                            onClick={onToggleDraftAtStart}
                            aria-pressed={draftAtStart}
                          >
                            {VARIANT_LABEL_DRAFT_AT_START}
                          </button>
                        </VariantRow>
                      )}

                      {actionUpgrades !== undefined && onToggleActionUpgrades && (
                        <VariantRow
                          variantKey={VARIANT_KEY_ACTION_UPGRADES}
                          isActive={actionUpgrades}
                          isInspected={inspectedVariantKey === VARIANT_KEY_ACTION_UPGRADES}
                          isPinned={pinnedVariantKey === VARIANT_KEY_ACTION_UPGRADES}
                          {...sharedRowHandlers}
                          extraContent={
                            actionUpgrades ? (
                              <p
                                className="setup-variant-row__hint"
                                role="note"
                                data-testid="action-upgrades-hint"
                              >
                                {VARIANT_ACTION_UPGRADES_HINT}
                              </p>
                            ) : undefined
                          }
                        >
                          <button
                            type="button"
                            className={`setup-toggle ${actionUpgrades ? "is-on" : ""}`}
                            onClick={onToggleActionUpgrades}
                            aria-pressed={actionUpgrades}
                          >
                            {VARIANT_LABEL_ACTION_UPGRADES}
                          </button>
                        </VariantRow>
                      )}

                      {auctionHeroes !== undefined && onToggleAuctionHeroes && (
                        <VariantRow
                          variantKey={VARIANT_KEY_AUCTION_HEROES}
                          isActive={auctionHeroes}
                          isInspected={inspectedVariantKey === VARIANT_KEY_AUCTION_HEROES}
                          isPinned={pinnedVariantKey === VARIANT_KEY_AUCTION_HEROES}
                          {...sharedRowHandlers}
                        >
                          <button
                            type="button"
                            className={`setup-toggle ${auctionHeroes ? "is-on" : ""}`}
                            data-testid="toggle-auction-heroes"
                            onClick={onToggleAuctionHeroes}
                            aria-pressed={auctionHeroes}
                          >
                            {VARIANT_LABEL_AUCTION_HEROES}
                          </button>
                        </VariantRow>
                      )}

                      {controlOverOffers !== undefined && onToggleControlOverOffers && (
                        <VariantRow
                          variantKey={VARIANT_KEY_CONTROL_OVER_OFFERS}
                          isActive={controlOverOffers}
                          isInspected={inspectedVariantKey === VARIANT_KEY_CONTROL_OVER_OFFERS}
                          isPinned={pinnedVariantKey === VARIANT_KEY_CONTROL_OVER_OFFERS}
                          {...sharedRowHandlers}
                        >
                          <button
                            type="button"
                            className={`setup-toggle ${controlOverOffers ? "is-on" : ""}`}
                            onClick={onToggleControlOverOffers}
                            aria-pressed={controlOverOffers}
                          >
                            {VARIANT_LABEL_CONTROL_OVER_OFFERS}
                          </button>
                        </VariantRow>
                      )}
                    </div>
                  </details>
                )}

                {hasMapCitiesGroup && (
                  <details
                    className="setup-variant-group"
                    data-testid={`variant-group-${VARIANT_GROUP_MAP_CITIES}`}
                    open={openGroups[VARIANT_GROUP_MAP_CITIES]}
                    onToggle={(event) =>
                      handleGroupToggle(VARIANT_GROUP_MAP_CITIES, event.currentTarget.open)
                    }
                  >
                    {renderAccordionSummary(VARIANT_GROUP_MAP_CITIES)}
                    <div className="setup-variant-group__body">
                      {cityLevelInfo && onCityLevelChange && (() => {
                        const effectiveLevel = cityLevel ?? cityLevelInfo.defaultLevel;
                        return (
                          <VariantRow
                            variantKey={VARIANT_KEY_CITY_LEVEL}
                            rowLabel="City level"
                            isActive={cityLevel !== undefined}
                            isInspected={inspectedVariantKey === VARIANT_KEY_CITY_LEVEL}
                            isPinned={pinnedVariantKey === VARIANT_KEY_CITY_LEVEL}
                            {...sharedRowHandlers}
                          >
                            <div
                              className="setup-variant-row__segment-group"
                              role="group"
                              aria-label="City level"
                            >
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
                                onClick={() =>
                                  onCityLevelChange(Math.max(MIN_CITY_LEVEL, effectiveLevel - 1))
                                }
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
                                onClick={() =>
                                  onCityLevelChange(Math.min(MAX_CITY_LEVEL, effectiveLevel + 1))
                                }
                                disabled={effectiveLevel >= MAX_CITY_LEVEL}
                                aria-label="Increase city level"
                              >
                                +
                              </button>
                            </div>
                          </VariantRow>
                        );
                      })()}

                      {hasMegapolisControl &&
                        megapolisCityCount !== undefined &&
                        megapolisMode !== undefined &&
                        megapolisLevel !== undefined &&
                        onMegapolisModeChange &&
                        onMegapolisLevelChange && (() => {
                          const isBlocked = Boolean(megapolisBlockedReason);
                          const displayMode = isBlocked ? 0 : megapolisMode;
                          return (
                            <VariantRow
                              variantKey={VARIANT_KEY_MEGAPOLIS}
                              rowLabel={VARIANT_LABEL_MEGAPOLIS}
                              isActive={!isBlocked && megapolisMode > 0}
                              isDisabled={isBlocked}
                              isInspected={inspectedVariantKey === VARIANT_KEY_MEGAPOLIS}
                              isPinned={pinnedVariantKey === VARIANT_KEY_MEGAPOLIS}
                              conflictNote={megapolisBlockedReason}
                              conflictTone="blocked"
                              conflictTestId="megapolis-blocked-reason"
                              {...sharedRowHandlers}
                            >
                              <div
                                className="setup-variant-row__segment-group"
                                role="group"
                                aria-label={VARIANT_LABEL_MEGAPOLIS}
                              >
                                <button
                                  type="button"
                                  className={`setup-toggle ${displayMode === 0 ? "is-on" : ""}`}
                                  onClick={() => onMegapolisModeChange(0)}
                                  aria-pressed={displayMode === 0}
                                  disabled={isBlocked}
                                >
                                  Off
                                </button>
                                <button
                                  type="button"
                                  className={`setup-toggle ${displayMode === 1 ? "is-on" : ""}`}
                                  onClick={() => onMegapolisModeChange(1)}
                                  aria-pressed={displayMode === 1}
                                  disabled={isBlocked}
                                >
                                  1 Megapolis
                                </button>
                                {megapolisCityCount === 2 && (
                                  <button
                                    type="button"
                                    className={`setup-toggle ${displayMode === 2 ? "is-on" : ""}`}
                                    onClick={() => onMegapolisModeChange(2)}
                                    aria-pressed={displayMode === 2}
                                    disabled={isBlocked}
                                  >
                                    2 Megapolises
                                  </button>
                                )}
                                {!isBlocked && megapolisMode > 0 && (
                                  <>
                                    <button
                                      type="button"
                                      className="setup-toggle setup-day-night__step"
                                      onClick={() =>
                                        onMegapolisLevelChange(
                                          Math.max(MIN_MEGAPOLIS_LEVEL, megapolisLevel - 1)
                                        )
                                      }
                                      disabled={megapolisLevel <= MIN_MEGAPOLIS_LEVEL}
                                      aria-label="Decrease Megapolis level"
                                    >
                                      −
                                    </button>
                                    <span
                                      className="setup-city-level__value is-custom"
                                      aria-live="polite"
                                    >
                                      Level {megapolisLevel} ({Math.ceil(megapolisLevel / 2)}+
                                      {Math.floor(megapolisLevel / 2)})
                                    </span>
                                    <button
                                      type="button"
                                      className="setup-toggle setup-day-night__step"
                                      onClick={() =>
                                        onMegapolisLevelChange(
                                          Math.min(MAX_MEGAPOLIS_LEVEL, megapolisLevel + 1)
                                        )
                                      }
                                      disabled={megapolisLevel >= MAX_MEGAPOLIS_LEVEL}
                                      aria-label="Increase Megapolis level"
                                    >
                                      +
                                    </button>
                                  </>
                                )}
                              </div>
                            </VariantRow>
                          );
                        })()}

                      {volkareCampTile !== undefined && onVolkareCampTileChange && (
                        <VariantRow
                          variantKey={VARIANT_KEY_VOLKARE_CAMP}
                          rowLabel={VARIANT_VOLKARE_CAMP_LABEL}
                          isActive={volkareCampTile !== VOLKARE_CAMP_TILE_EXCLUDED}
                          isInspected={inspectedVariantKey === VARIANT_KEY_VOLKARE_CAMP}
                          isPinned={pinnedVariantKey === VARIANT_KEY_VOLKARE_CAMP}
                          conflictNote={
                            !megapolisBlockedReason && megapolisMode && megapolisMode > 0
                              ? "Selecting a camp mode disables Megapolis."
                              : undefined
                          }
                          {...sharedRowHandlers}
                        >
                          <div
                            className="setup-variant-row__segment-group"
                            role="group"
                            aria-label={VARIANT_VOLKARE_CAMP_LABEL}
                          >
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
                        </VariantRow>
                      )}

                      {randomCities !== undefined && onToggleRandomCities && (
                        <VariantRow
                          variantKey={VARIANT_KEY_RANDOM_CITIES}
                          isActive={randomCities}
                          isInspected={inspectedVariantKey === VARIANT_KEY_RANDOM_CITIES}
                          isPinned={pinnedVariantKey === VARIANT_KEY_RANDOM_CITIES}
                          {...sharedRowHandlers}
                        >
                          <button
                            type="button"
                            className={`setup-toggle ${randomCities ? "is-on" : ""}`}
                            onClick={onToggleRandomCities}
                            aria-pressed={randomCities}
                          >
                            {VARIANT_LABEL_RANDOM_CITIES}
                          </button>
                        </VariantRow>
                      )}

                      {randomTileOrientation !== undefined && onToggleRandomTileOrientation && (
                        <VariantRow
                          variantKey={VARIANT_KEY_RANDOM_TILE_ORIENTATION}
                          isActive={randomTileOrientation}
                          isInspected={inspectedVariantKey === VARIANT_KEY_RANDOM_TILE_ORIENTATION}
                          isPinned={pinnedVariantKey === VARIANT_KEY_RANDOM_TILE_ORIENTATION}
                          {...sharedRowHandlers}
                        >
                          <button
                            type="button"
                            className={`setup-toggle ${randomTileOrientation ? "is-on" : ""}`}
                            onClick={onToggleRandomTileOrientation}
                            aria-pressed={randomTileOrientation}
                          >
                            {VARIANT_LABEL_RANDOM_TILE_ORIENTATION}
                          </button>
                        </VariantRow>
                      )}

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
                                onCustomMapChange({
                                  ...customMapSettings,
                                  countrysideTileCount: value,
                                }),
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
                            <VariantRow
                              variantKey={VARIANT_KEY_CUSTOM_MAP}
                              rowLabel="Map & Tiles"
                              isActive={customMapModified}
                              isInspected={inspectedVariantKey === VARIANT_KEY_CUSTOM_MAP}
                              isPinned={pinnedVariantKey === VARIANT_KEY_CUSTOM_MAP}
                              {...sharedRowHandlers}
                              extraContent={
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
                                      This scenario uses all available tiles; only the map shape can
                                      be changed.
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
                                      className="setup-button setup-button--ghost setup-custom-map__reset"
                                      onClick={onResetCustomMap}
                                    >
                                      Reset to scenario defaults
                                    </button>
                                  )}
                                </div>
                              }
                            >
                              <div
                                className="setup-variant-row__segment-group"
                                role="group"
                                aria-label="Map & Tiles"
                              >
                                {CUSTOM_MAP_SHAPES.map((shape) => {
                                  const isSelected = customMapSettings.mapShape === shape;
                                  return (
                                    <button
                                      key={shape}
                                      type="button"
                                      className={`setup-toggle ${isSelected ? "is-on" : ""}`}
                                      onClick={() =>
                                        onCustomMapChange({ ...customMapSettings, mapShape: shape })
                                      }
                                      aria-pressed={isSelected}
                                    >
                                      {CUSTOM_MAP_SHAPE_BUTTON_LABELS[shape]}
                                    </button>
                                  );
                                })}
                              </div>
                            </VariantRow>
                          );
                        })()}
                    </div>
                  </details>
                )}

                {hasPacingTableGroup && (
                  <details
                    className="setup-variant-group"
                    data-testid={`variant-group-${VARIANT_GROUP_PACING_TABLE}`}
                    open={openGroups[VARIANT_GROUP_PACING_TABLE]}
                    onToggle={(event) =>
                      handleGroupToggle(VARIANT_GROUP_PACING_TABLE, event.currentTarget.open)
                    }
                  >
                    {renderAccordionSummary(VARIANT_GROUP_PACING_TABLE)}
                    <div className="setup-variant-group__body">
                      {dayNightSequence && onDayNightSequenceChange && (
                        <VariantRow
                          variantKey={VARIANT_KEY_DAY_NIGHT}
                          rowLabel="Day and Night"
                          isActive={dayNightSequence.mode !== DAY_NIGHT_MODE_STANDARD}
                          isInspected={inspectedVariantKey === VARIANT_KEY_DAY_NIGHT}
                          isPinned={pinnedVariantKey === VARIANT_KEY_DAY_NIGHT}
                          {...sharedRowHandlers}
                          extraContent={
                            <>
                              {dayNightSequence.mode === DAY_NIGHT_MODE_DARKNESS_IS_COMING && (
                                <div className="setup-day-night__editor">
                                  <p className="setup-day-night__note">
                                    Starts at Day. Roll 2 mana dice after each Day round; any black
                                    die brings Eternal Night.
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
                                        disabled={
                                          dayNightSequence.pattern.length >=
                                          MAX_CUSTOM_DAY_NIGHT_PATTERN_LEN
                                        }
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
                                    <span
                                      className="setup-day-night__preview-pips"
                                      aria-hidden="true"
                                    >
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
                            </>
                          }
                        >
                          <div
                            className="setup-variant-row__segment-group"
                            role="group"
                            aria-label="Day / Night"
                          >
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
                          </div>
                        </VariantRow>
                      )}

                      {friendlyVariants !== undefined && onToggleFriendlyVariant && (
                        <div
                          className="setup-friendly-ledger"
                          role="group"
                          aria-label="Friendly Rules"
                        >
                          <div className="setup-catchup-ledger__head">
                            <span className="setup-catchup-ledger__title">Friendly Rules</span>
                          </div>

                          <VariantRow
                            variantKey={VARIANT_KEY_FRIENDLY_MANA}
                            isActive={friendlyVariants.friendlyMana}
                            isInspected={inspectedVariantKey === VARIANT_KEY_FRIENDLY_MANA}
                            isPinned={pinnedVariantKey === VARIANT_KEY_FRIENDLY_MANA}
                            {...sharedRowHandlers}
                          >
                            <button
                              type="button"
                              className={`setup-toggle ${friendlyVariants.friendlyMana ? "is-on" : ""}`}
                              onClick={() => onToggleFriendlyVariant("friendlyMana")}
                              aria-pressed={friendlyVariants.friendlyMana}
                            >
                              {VARIANT_LABEL_FRIENDLY_MANA}
                            </button>
                          </VariantRow>

                          {playerCount > 1 &&
                            FRIENDLY_MULTIPLAYER_ROWS.map(({ key, label }) => {
                              const catalogKey = FRIENDLY_VARIANT_KEY_TO_CATALOG_KEY[key];
                              const active = friendlyVariants[key];
                              return (
                                <VariantRow
                                  key={key}
                                  variantKey={catalogKey}
                                  isActive={active}
                                  isInspected={inspectedVariantKey === catalogKey}
                                  isPinned={pinnedVariantKey === catalogKey}
                                  {...sharedRowHandlers}
                                >
                                  <button
                                    type="button"
                                    className={`setup-toggle ${active ? "is-on" : ""}`}
                                    onClick={() => onToggleFriendlyVariant(key)}
                                    aria-pressed={active}
                                  >
                                    {label}
                                  </button>
                                </VariantRow>
                              );
                            })}
                        </div>
                      )}
                    </div>
                  </details>
                )}
              </div>
            )}
          </div>
        </section>

        <div
          className="setup-feature__scroll-cue"
          data-visible={canScrollOptionsDown ? "true" : "false"}
          aria-hidden="true"
        >
          <span>More options below</span>
        </div>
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
