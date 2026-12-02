/**
 * Pre-game setup — "The Muster".
 *
 * Supports local flows (Solo / Hotseat: I. Adventure → II. Party → III. March)
 * and Online Room Creation (I. Adventure & player count → II. Your Hero → Lobby).
 *
 * IMPORTANT (do not change without updating tests):
 *   The exported pure helpers `createGameConfigForSetup` and
 *   `getSetupScenarioLaunchConfig`, the `SetupScenarioKey` union, and every
 *   entry in `SETUP_SCENARIOS` (keys, categories, min/max players,
 *   launchConfig / launchVariants → engine scenario ids) are load-bearing.
 *   `__tests__/hotseatSetup.test.tsx` imports them.
 */

import { useCallback, useMemo, useState } from "react";
import type { ExpansionId, GameConfig, HeroId } from "@mage-knight/shared";
import {
  ALL_EXPANSIONS,
  GAME_LAUNCH_MODE_HOTSEAT,
  GAME_LAUNCH_MODE_SOLO,
  GAME_SEAT_CONTROLLER_LOCAL,
  SCENARIO_BLITZ_CONQUEST_2P,
  SCENARIO_BLITZ_CONQUEST_3P,
  SCENARIO_BLITZ_CONQUEST_4P,
  SCENARIO_DISPLAY_NAMES,
  SCENARIO_FIRST_RECONNAISSANCE,
  SCENARIO_FULL_CONQUEST_2P,
  SCENARIO_FULL_CONQUEST_3P,
  SCENARIO_FULL_CONQUEST_4P,
  SCENARIO_SOLO_CONQUEST,
  getAvailableHeroes,
  isHeroAvailable,
} from "@mage-knight/shared";
import {
  SETUP_STEP_ADVENTURE,
  SETUP_STEP_MARCH,
  SETUP_STEP_PARTY,
  SetupSpine,
  type SetupSpineStep,
  type SetupStepKey,
} from "./SetupSpine";
import { AdventureStep } from "./AdventureStep";
import { MusterStep } from "./MusterStep";
import { MarchReview } from "./MarchReview";
import "./SetupScreen.css";

const SETUP_MAX_PLAYERS = 4;
const SETUP_PLAYER_ID_PREFIX = "player_" as const;
const SETUP_SCENARIO_STANDARD = "standard" as const;
const SETUP_SCENARIO_SOLO_CONQUEST = "solo_conquest" as const;
const SETUP_SCENARIO_FULL_CONQUEST = "full_conquest" as const;
const SETUP_SCENARIO_BLITZ_CONQUEST = "blitz_conquest" as const;
const SETUP_SCENARIO_RECON_EXPLORE = "recon_explore" as const;
const SETUP_SCENARIO_EXPLORATION = "exploration" as const;
const SETUP_SCENARIO_EXPLORATION_TINY = "exploration_tiny" as const;
const SETUP_CATEGORY_LEARNING = "learning" as const;
const SETUP_CATEGORY_CONQUEST = "conquest" as const;
const SETUP_CATEGORY_DRILLS = "drills" as const;

export const SETUP_MODE_LOCAL = "local" as const;
export const SETUP_MODE_CREATE_ONLINE = "create-online" as const;
export type SetupMode = typeof SETUP_MODE_LOCAL | typeof SETUP_MODE_CREATE_ONLINE;

export const SETUP_FILTER_ALL = "all" as const;
export const SETUP_FILTER_SOLO = "solo" as const;
export const SETUP_FILTER_HOTSEAT = "hotseat" as const;
export type SetupScenarioFilter =
  | typeof SETUP_FILTER_ALL
  | typeof SETUP_FILTER_SOLO
  | typeof SETUP_FILTER_HOTSEAT;

export type SetupScenarioKey =
  | typeof SETUP_SCENARIO_STANDARD
  | typeof SETUP_SCENARIO_SOLO_CONQUEST
  | typeof SETUP_SCENARIO_FULL_CONQUEST
  | typeof SETUP_SCENARIO_BLITZ_CONQUEST
  | typeof SETUP_SCENARIO_RECON_EXPLORE
  | typeof SETUP_SCENARIO_EXPLORATION
  | typeof SETUP_SCENARIO_EXPLORATION_TINY;

type SetupScenarioCategory =
  | typeof SETUP_CATEGORY_LEARNING
  | typeof SETUP_CATEGORY_CONQUEST
  | typeof SETUP_CATEGORY_DRILLS;

type SetupPlayerCount = 1 | 2 | 3 | 4;

export interface SetupScenarioLaunchConfig {
  readonly scenarioId: GameConfig["scenarioId"];
  readonly serverScenario?: string;
}

/** Player-facing grouping label for each category, shown in the adventure rail. */
export const SETUP_CATEGORY_LABELS: Record<SetupScenarioCategory, string> = {
  [SETUP_CATEGORY_LEARNING]: "Learning the Land",
  [SETUP_CATEGORY_CONQUEST]: "Conquest",
  [SETUP_CATEGORY_DRILLS]: "Training Grounds",
};

export interface SetupScenarioOption {
  readonly key: SetupScenarioKey;
  readonly category: SetupScenarioCategory;
  readonly title: string;
  /** One-line objective + length, shown in the rail list. */
  readonly tagline: string;
  /** Player-facing premise paragraph, shown in the featured panel. */
  readonly premise: string;
  readonly launchConfig?: SetupScenarioLaunchConfig;
  readonly launchVariants?: Partial<Record<SetupPlayerCount, SetupScenarioLaunchConfig>>;
  readonly minPlayers: number;
  readonly maxPlayers: number;
  readonly rounds: string;
  readonly tableLength: string;
  readonly objective: string;
}

/**
 * Scenario catalog. Keys, categories, player bounds, and launch mappings are
 * the engine contract — copy (title/tagline/premise/length) is free to edit.
 */
export const SETUP_SCENARIOS: readonly SetupScenarioOption[] = [
  {
    key: SETUP_SCENARIO_STANDARD,
    category: SETUP_CATEGORY_LEARNING,
    title: SCENARIO_DISPLAY_NAMES[SCENARIO_FIRST_RECONNAISSANCE],
    tagline: "Reveal a city · 4 rounds",
    premise:
      "A lone scout slips into the wild fringe of the realm. Learn the rhythm of day and night, master your deck, and uncover the first great city before the rounds run out.",
    launchConfig: { scenarioId: SCENARIO_FIRST_RECONNAISSANCE },
    minPlayers: 1,
    maxPlayers: 1,
    rounds: "4 rounds",
    tableLength: "~45 min",
    objective: "Reveal a city",
  },
  {
    key: SETUP_SCENARIO_SOLO_CONQUEST,
    category: SETUP_CATEGORY_CONQUEST,
    title: SCENARIO_DISPLAY_NAMES[SCENARIO_SOLO_CONQUEST],
    tagline: "Conquer two cities · 6 rounds",
    premise:
      "You ride alone, but the Council still needs its cities taken. Race the Dummy player's clock across three days and nights, then storm a level 5 and a level 8 city. Finish early for a hefty bonus.",
    launchConfig: { scenarioId: SCENARIO_SOLO_CONQUEST },
    minPlayers: 1,
    maxPlayers: 1,
    rounds: "6 rounds",
    tableLength: "~2 hrs",
    objective: "Conquer every city",
  },
  {
    key: SETUP_SCENARIO_FULL_CONQUEST,
    category: SETUP_CATEGORY_CONQUEST,
    title: "Full Conquest",
    tagline: "Conquer every city · 6 rounds",
    premise:
      "The Council's full campaign. Two to four Mage Knights race across a sprawling map, building strength to storm and hold every city on the board before their rivals do.",
    launchVariants: {
      2: { scenarioId: SCENARIO_FULL_CONQUEST_2P },
      3: { scenarioId: SCENARIO_FULL_CONQUEST_3P },
      4: { scenarioId: SCENARIO_FULL_CONQUEST_4P },
    },
    minPlayers: 2,
    maxPlayers: 4,
    rounds: "6 rounds",
    tableLength: "2–3 hrs",
    objective: "Conquer every city",
  },
  {
    key: SETUP_SCENARIO_BLITZ_CONQUEST,
    category: SETUP_CATEGORY_CONQUEST,
    title: "Blitz Conquest",
    tagline: "First to conquer · 4 rounds",
    premise:
      "A shorter, hotter war. Fame and the source of mana run faster here — strike early, strike hard, and seize the cities before anyone else can muster their strength.",
    launchVariants: {
      2: { scenarioId: SCENARIO_BLITZ_CONQUEST_2P },
      3: { scenarioId: SCENARIO_BLITZ_CONQUEST_3P },
      4: { scenarioId: SCENARIO_BLITZ_CONQUEST_4P },
    },
    minPlayers: 2,
    maxPlayers: 4,
    rounds: "4 rounds",
    tableLength: "60–90 min",
    objective: "First to conquer",
  },
  {
    key: SETUP_SCENARIO_RECON_EXPLORE,
    category: SETUP_CATEGORY_DRILLS,
    title: "Wedge of Exploration",
    tagline: "Chart the wilds · no enemies",
    premise:
      "No enemies, no clock pressure — just you, the map, and your movement deck. A calm trial for learning how tiles reveal and how to read the terrain.",
    launchConfig: {
      scenarioId: SCENARIO_FIRST_RECONNAISSANCE,
      serverScenario: SETUP_SCENARIO_RECON_EXPLORE,
    },
    minPlayers: 1,
    maxPlayers: 1,
    rounds: "Open drill",
    tableLength: "~20 min",
    objective: "Reach the city",
  },
  {
    key: SETUP_SCENARIO_EXPLORATION,
    category: SETUP_CATEGORY_DRILLS,
    title: "Countryside Drill",
    tagline: "Reveal a city · compact route",
    premise:
      "A compact countryside route for fast map and movement checks — a short, enemy-free drill that still exercises every reveal decision.",
    launchConfig: {
      scenarioId: SCENARIO_FIRST_RECONNAISSANCE,
      serverScenario: SETUP_SCENARIO_EXPLORATION,
    },
    minPlayers: 1,
    maxPlayers: 1,
    rounds: "Short drill",
    tableLength: "~12 min",
    objective: "Reveal a city",
  },
  {
    key: SETUP_SCENARIO_EXPLORATION_TINY,
    category: SETUP_CATEGORY_DRILLS,
    title: "Tiny Exploration",
    tagline: "Smoke test · smallest map",
    premise:
      "The smallest supported setup — the fastest way from the muster to live board interaction. Handy for a quick smoke test.",
    launchConfig: {
      scenarioId: SCENARIO_FIRST_RECONNAISSANCE,
      serverScenario: SETUP_SCENARIO_EXPLORATION_TINY,
    },
    minPlayers: 1,
    maxPlayers: 1,
    rounds: "Tiny drill",
    tableLength: "~5 min",
    objective: "Reveal a city",
  },
] as const;

function getSetupScenario(key: SetupScenarioKey): SetupScenarioOption {
  return SETUP_SCENARIOS.find((scenario) => scenario.key === key) ?? SETUP_SCENARIOS[0]!;
}

function clampPlayerCount(count: number, scenario: SetupScenarioOption): number {
  return Math.min(Math.max(count, scenario.minPlayers), scenario.maxPlayers);
}

function toSetupPlayerCount(count: number): SetupPlayerCount {
  return Math.min(Math.max(count, 1), SETUP_MAX_PLAYERS) as SetupPlayerCount;
}

export function getSetupScenarioLaunchConfig(
  scenarioKey: SetupScenarioKey,
  playerCount: number
): SetupScenarioLaunchConfig | undefined {
  return getLaunchConfig(getSetupScenario(scenarioKey), playerCount);
}

function getLaunchConfig(
  scenario: SetupScenarioOption,
  playerCount: number
): SetupScenarioLaunchConfig | undefined {
  return scenario.launchVariants?.[toSetupPlayerCount(playerCount)] ?? scenario.launchConfig;
}

export function createGameConfigForSetup(
  playerCount: number,
  selectedHeroes: readonly (HeroId | null)[],
  launchConfig: SetupScenarioLaunchConfig,
  enabledExpansions: readonly ExpansionId[] = []
): GameConfig | null {
  const heroIds = selectedHeroes.slice(0, playerCount);
  if (
    heroIds.length !== playerCount ||
    heroIds.some((hero) => hero == null || !isHeroAvailable(hero, enabledExpansions))
  ) {
    return null;
  }

  const playerIds = Array.from(
    { length: playerCount },
    (_, i) => `${SETUP_PLAYER_ID_PREFIX}${i}`
  );
  const seats = heroIds.map((heroId, index) => ({
    playerId: playerIds[index]!,
    heroId: heroId!,
    controller: GAME_SEAT_CONTROLLER_LOCAL,
  }));

  return {
    launchMode: playerCount > 1 ? GAME_LAUNCH_MODE_HOTSEAT : GAME_LAUNCH_MODE_SOLO,
    playerIds,
    heroIds: heroIds as HeroId[],
    seats,
    scenarioId: launchConfig.scenarioId,
    ...(launchConfig.serverScenario ? { serverScenario: launchConfig.serverScenario } : {}),
    ...(enabledExpansions.length > 0 ? { enabledExpansions } : {}),
  };
}

export interface CreateOnlineRoomParams {
  readonly playerCount: number;
  readonly scenarioId: GameConfig["scenarioId"];
  readonly heroId: HeroId;
}

interface SetupScreenProps {
  /** Callback when local setup is complete and game should start. */
  readonly onComplete?: (config: GameConfig) => void;
  /** Local (solo/hotseat) or online room creation flow. */
  readonly mode?: SetupMode;
  /** Filter available scenarios for Solo vs Hotseat flows. */
  readonly scenarioFilter?: SetupScenarioFilter;
  /** Optional callback to return to Main Menu. */
  readonly onBackToMenu?: () => void;
  /** Callback when online room creation is confirmed. */
  readonly onCreateOnlineRoom?: (params: CreateOnlineRoomParams) => void | Promise<void>;
  /** Whether an online room creation request is currently in flight. */
  readonly isCreatingRoom?: boolean;
  /** Inline error from online room creation. */
  readonly createError?: string | null;
}

const STEP_ORDER: readonly SetupStepKey[] = [
  SETUP_STEP_ADVENTURE,
  SETUP_STEP_PARTY,
  SETUP_STEP_MARCH,
];

const CREATE_ONLINE_STEPS: readonly SetupSpineStep[] = [
  { key: SETUP_STEP_ADVENTURE, numeral: "I", label: "Adventure" },
  { key: SETUP_STEP_PARTY, numeral: "II", label: "Your Hero" },
];

export function filterScenariosForSetup(
  mode: SetupMode,
  scenarioFilter: SetupScenarioFilter
): readonly SetupScenarioOption[] {
  if (mode === SETUP_MODE_CREATE_ONLINE || scenarioFilter === SETUP_FILTER_HOTSEAT) {
    return SETUP_SCENARIOS.filter((scenario) => scenario.maxPlayers > 1);
  }
  if (scenarioFilter === SETUP_FILTER_SOLO) {
    return SETUP_SCENARIOS.filter((scenario) => scenario.minPlayers === 1);
  }
  return SETUP_SCENARIOS;
}

export function SetupScreen({
  onComplete,
  mode = SETUP_MODE_LOCAL,
  scenarioFilter = SETUP_FILTER_ALL,
  onBackToMenu,
  onCreateOnlineRoom,
  isCreatingRoom = false,
  createError = null,
}: SetupScreenProps) {
  const isOnlineCreate = mode === SETUP_MODE_CREATE_ONLINE;
  const availableScenarios = useMemo(
    () => filterScenariosForSetup(mode, scenarioFilter),
    [mode, scenarioFilter]
  );
  const initialScenario = availableScenarios[0] ?? SETUP_SCENARIOS[0]!;
  const initialCount = initialScenario.minPlayers;
  const initialSeatCount = isOnlineCreate ? 1 : initialCount;

  const [step, setStep] = useState<SetupStepKey>(SETUP_STEP_ADVENTURE);
  /** Highest step the player has unlocked — gates spine navigation. */
  const [maxStep, setMaxStep] = useState(0);
  const [selectedScenarioKey, setSelectedScenarioKey] = useState<SetupScenarioKey>(
    initialScenario.key
  );
  const [playerCount, setPlayerCount] = useState(initialCount);
  const [selectedHeroes, setSelectedHeroes] = useState<(HeroId | null)[]>(() =>
    Array.from({ length: initialSeatCount }, () => null)
  );
  const [enabledExpansions, setEnabledExpansions] = useState<ExpansionId[]>([]);
  /** Which seat the roster is currently filling (-1 = none / all full). */
  const [activeSeatIndex, setActiveSeatIndex] = useState(0);

  const effectiveExpansions = useMemo(
    () => (isOnlineCreate ? [] : enabledExpansions),
    [isOnlineCreate, enabledExpansions]
  );
  const availableHeroes = useMemo(
    () => getAvailableHeroes(effectiveExpansions),
    [effectiveExpansions]
  );

  const scenario = getSetupScenario(selectedScenarioKey);
  const requiredSeatCount = isOnlineCreate ? 1 : playerCount;
  const stepOrder = isOnlineCreate ? CREATE_ONLINE_STEPS : undefined;
  const stepIndex = STEP_ORDER.indexOf(step);

  const allSelected = useMemo(
    () =>
      selectedHeroes.length === requiredSeatCount &&
      selectedHeroes.every((h) => h !== null),
    [selectedHeroes, requiredSeatCount]
  );
  const filledCount = selectedHeroes.filter((h) => h !== null).length;
  const launchConfig = getLaunchConfig(scenario, playerCount);
  const isLaunchable = Boolean(launchConfig);

  const resizeSeats = useCallback(
    (count: number) => {
      const targetLength = isOnlineCreate ? 1 : count;
      setSelectedHeroes((prev) =>
        Array.from({ length: targetLength }, (_, index) => prev[index] ?? null)
      );
    },
    [isOnlineCreate]
  );

  const handleScenarioChange = useCallback(
    (key: SetupScenarioKey) => {
      const next = getSetupScenario(key);
      setSelectedScenarioKey(key);
      setPlayerCount((current) => {
        const nextCount = clampPlayerCount(current, next);
        resizeSeats(nextCount);
        return nextCount;
      });
    },
    [resizeSeats]
  );

  const handlePlayerCountChange = useCallback(
    (count: number) => {
      const nextCount = clampPlayerCount(count, scenario);
      setPlayerCount(nextCount);
      resizeSeats(nextCount);
    },
    [scenario, resizeSeats]
  );

  /** Advance from Adventure → Party / Your Hero, focusing the first open seat. */
  const enterParty = useCallback(() => {
    resizeSeats(playerCount);
    setSelectedHeroes((seats) => {
      const firstFree = seats.findIndex((s) => s == null);
      setActiveSeatIndex(firstFree >= 0 ? firstFree : isOnlineCreate ? -1 : 0);
      return seats;
    });
    setStep(SETUP_STEP_PARTY);
    setMaxStep((m) => Math.max(m, 1));
  }, [isOnlineCreate, playerCount, resizeSeats]);

  const assignHero = useCallback(
    (hero: HeroId) => {
      setSelectedHeroes((prev) => {
        if (activeSeatIndex < 0) return prev;
        const next = [...prev];
        next[activeSeatIndex] = hero;
        const firstFree = next.findIndex((s) => s == null);
        setActiveSeatIndex(firstFree);
        return next;
      });
    },
    [activeSeatIndex]
  );

  const clearSeat = useCallback((index: number) => {
    setSelectedHeroes((prev) => {
      const next = [...prev];
      next[index] = null;
      return next;
    });
    setActiveSeatIndex(index);
  }, []);

  const enterMarchOrCreate = useCallback(() => {
    if (isOnlineCreate) {
      const heroId = selectedHeroes[0];
      if (!heroId || !launchConfig || !onCreateOnlineRoom) return;
      void onCreateOnlineRoom({
        playerCount,
        scenarioId: launchConfig.scenarioId,
        heroId,
      });
      return;
    }

    setStep(SETUP_STEP_MARCH);
    setMaxStep((m) => Math.max(m, 2));
  }, [isOnlineCreate, launchConfig, onCreateOnlineRoom, playerCount, selectedHeroes]);

  const goToStep = useCallback(
    (index: number) => {
      if (index <= maxStep && (!isOnlineCreate || index < CREATE_ONLINE_STEPS.length)) {
        if (STEP_ORDER[index] === SETUP_STEP_PARTY && activeSeatIndex < 0) {
          const firstFree = selectedHeroes.findIndex((s) => s === null);
          if (firstFree >= 0) setActiveSeatIndex(firstFree);
        }
        setStep(STEP_ORDER[index]!);
      }
    },
    [activeSeatIndex, isOnlineCreate, maxStep, selectedHeroes]
  );

  const toggleExpansion = useCallback(
    (expansionId: ExpansionId) => {
      const nextSet = new Set(enabledExpansions);
      if (nextSet.has(expansionId)) {
        nextSet.delete(expansionId);
      } else {
        nextSet.add(expansionId);
      }
      const nextExpansions = ALL_EXPANSIONS.filter((exp) => nextSet.has(exp));
      const nextAvailable = getAvailableHeroes(nextExpansions);
      const hasDisallowed = selectedHeroes.some(
        (hero) => hero !== null && !nextAvailable.includes(hero)
      );
      setEnabledExpansions(nextExpansions);
      if (hasDisallowed) {
        const nextSeats = selectedHeroes.map((hero) =>
          hero && !nextAvailable.includes(hero) ? null : hero
        );
        setSelectedHeroes(nextSeats);
        setActiveSeatIndex(nextSeats.findIndex((s) => s === null));
        setMaxStep((m) => Math.min(m, 1));
      }
    },
    [enabledExpansions, selectedHeroes]
  );

  const handleLaunch = useCallback(() => {
    if (!allSelected || !launchConfig || !onComplete) return;
    const config = createGameConfigForSetup(
      playerCount,
      selectedHeroes,
      launchConfig,
      enabledExpansions
    );
    if (config) onComplete(config);
  }, [allSelected, enabledExpansions, launchConfig, playerCount, selectedHeroes, onComplete]);

  return (
    <div className="setup-screen">
      <SetupSpine
        stepIndex={stepIndex}
        maxStep={maxStep}
        scenarioTitle={scenario.title}
        playerCount={requiredSeatCount}
        filledCount={filledCount}
        activeSeatIndex={activeSeatIndex}
        steps={stepOrder}
        subtitle={isOnlineCreate ? "Create Online Game" : "The Muster"}
        disableBackToMenu={isCreatingRoom}
        onGoToStep={goToStep}
        onBackToMenu={onBackToMenu}
      />

      {step === SETUP_STEP_ADVENTURE && (
        <AdventureStep
          scenarios={availableScenarios}
          categoryLabels={SETUP_CATEGORY_LABELS}
          selectedScenarioKey={selectedScenarioKey}
          scenario={scenario}
          playerCount={playerCount}
          maxPlayers={SETUP_MAX_PLAYERS}
          isLaunchable={isLaunchable}
          nextLabel={isOnlineCreate ? "Choose your hero →" : undefined}
          enabledExpansions={!isOnlineCreate ? enabledExpansions : undefined}
          onToggleExpansion={!isOnlineCreate ? toggleExpansion : undefined}
          onSelectScenario={handleScenarioChange}
          onPlayerCountChange={handlePlayerCountChange}
          onNext={enterParty}
        />
      )}

      {step === SETUP_STEP_PARTY && (
        <MusterStep
          availableHeroes={availableHeroes}
          seats={selectedHeroes}
          playerCount={requiredSeatCount}
          activeSeatIndex={activeSeatIndex}
          allSelected={allSelected}
          onlineRoomSize={isOnlineCreate ? playerCount : undefined}
          isSubmitting={isCreatingRoom}
          errorMessage={createError}
          onSelectSeat={setActiveSeatIndex}
          onAssignHero={assignHero}
          onClearSeat={clearSeat}
          onNext={enterMarchOrCreate}
        />
      )}

      {step === SETUP_STEP_MARCH && !isOnlineCreate && (
        <MarchReview
          scenario={scenario}
          seats={selectedHeroes}
          enabledExpansions={enabledExpansions}
          isLaunchable={isLaunchable}
          onBack={() => setStep(SETUP_STEP_PARTY)}
          onLaunch={handleLaunch}
        />
      )}
    </div>
  );
}
