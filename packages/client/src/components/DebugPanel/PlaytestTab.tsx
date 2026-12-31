/**
 * PlaytestTab - Dev-local-only launcher for TrainingScenario fixtures.
 *
 * Routed through `GameContext.launchDevFixture` -> `RustGameConnection.sendDevFixture`
 * -> `ClientMessage::DevLaunchFixture`. Never mounted in online, replay, or production builds.
 */

import { useState } from "react";
import {
  ELEMENT_COLD_FIRE,
  ELEMENT_FIRE,
  ELEMENT_ICE,
  ELEMENT_PHYSICAL,
} from "@mage-knight/shared";
import { useGame } from "../../hooks/useGame";
import { IMPACT_ELEMENT_SIEGE } from "../Combat/combatVfx";
import {
  DEV_VFX_PREVIEW_BLOCK,
  DEV_VFX_PREVIEW_DEFEAT,
  DEV_VFX_PREVIEW_VICTORY,
  DEV_VFX_PREVIEW_WOUND,
  dispatchDevCombatVfxPreview,
  type DevCombatVfxPreviewKind,
} from "../Combat/useCombatEffects";
import {
  DEV_WORLD_VFX_CONQUEST_STAMP,
  DEV_WORLD_VFX_DAY_TO_NIGHT,
  DEV_WORLD_VFX_HERO_STEP,
  DEV_WORLD_VFX_LEVEL_UP,
  DEV_WORLD_VFX_NIGHT_TO_DAY,
  DEV_WORLD_VFX_ROUND_HERALD,
  DEV_WORLD_VFX_TILE_REVEAL,
  dispatchDevWorldVfxPreview,
  type DevWorldVfxPreviewKind,
} from "../../utils/devWorldVfxPreview";
import {
  DEV_COMBAT_TRANSITION_CLASH,
  DEV_COMBAT_TRANSITION_REPLAY_ENTRY,
  DEV_COMBAT_TRANSITION_VICTORY_EXIT,
  dispatchDevCombatTransitionPreview,
} from "../Combat/combatTransitions";
import { DebugFeedbackBanner } from "./DebugFeedbackBanner";
import type { DebugFeedbackState } from "./debugReport";

const WORLD_VFX_PREVIEW_BUTTONS: readonly {
  readonly kind: DevWorldVfxPreviewKind;
  readonly label: string;
}[] = [
  { kind: DEV_WORLD_VFX_DAY_TO_NIGHT, label: "Day → Night" },
  { kind: DEV_WORLD_VFX_NIGHT_TO_DAY, label: "Night → Day" },
  { kind: DEV_WORLD_VFX_CONQUEST_STAMP, label: "Conquest Shield" },
  { kind: DEV_WORLD_VFX_HERO_STEP, label: "Hero Step Dust" },
  { kind: DEV_WORLD_VFX_TILE_REVEAL, label: "Tile Reveal" },
  { kind: DEV_WORLD_VFX_LEVEL_UP, label: "Level Up" },
  { kind: DEV_WORLD_VFX_ROUND_HERALD, label: "Round Herald" },
];

const COMBAT_VFX_PREVIEW_BUTTONS: readonly {
  readonly kind: DevCombatVfxPreviewKind;
  readonly label: string;
}[] = [
  { kind: ELEMENT_PHYSICAL, label: "Physical" },
  { kind: ELEMENT_FIRE, label: "Fire" },
  { kind: ELEMENT_ICE, label: "Ice" },
  { kind: ELEMENT_COLD_FIRE, label: "Cold Fire" },
  { kind: IMPACT_ELEMENT_SIEGE, label: "Siege" },
  { kind: DEV_VFX_PREVIEW_BLOCK, label: "Block" },
  { kind: DEV_VFX_PREVIEW_WOUND, label: "Wound" },
  { kind: DEV_VFX_PREVIEW_DEFEAT, label: "Defeat (All)" },
  { kind: DEV_VFX_PREVIEW_VICTORY, label: "Victory Embers" },
];

const PRESET_EXPLORATION = "exploration" as const;
const PRESET_EXPLORATION_TINY = "exploration_tiny" as const;
const PRESET_RECON_EXPLORE = "recon_explore" as const;

const EXPLORATION_PRESETS = [
  { id: PRESET_EXPLORATION, label: "Exploration (4 countryside)" },
  { id: PRESET_EXPLORATION_TINY, label: "Exploration Tiny (2 countryside)" },
  { id: PRESET_RECON_EXPLORE, label: "Recon Explore (8 countryside + 2 core)" },
] as const;

const SCENARIO_TYPE_EXPLORATION_DRILL = "ExplorationDrill" as const;
const SCENARIO_TYPE_COMBAT_DRILL = "CombatDrill" as const;

const DEFAULT_ENEMY_TOKEN = "diggers_1" as const;

function parseOptionalSeed(raw: string): { readonly ok: true; readonly value?: number } | { readonly ok: false; readonly error: string } {
  const trimmed = raw.trim();
  if (!trimmed) {
    return { ok: true, value: undefined };
  }
  const parsed = Number(trimmed);
  if (!Number.isInteger(parsed) || parsed < 0 || parsed > 0xffffffff) {
    return { ok: false, error: "Seed must be a non-negative 32-bit integer." };
  }
  return { ok: true, value: parsed };
}

function parseOptionalNonNegInt(
  raw: string,
  label: string
): { readonly ok: true; readonly value?: number } | { readonly ok: false; readonly error: string } {
  const trimmed = raw.trim();
  if (!trimmed) {
    return { ok: true, value: undefined };
  }
  const parsed = Number(trimmed);
  if (!Number.isInteger(parsed) || parsed < 0) {
    return { ok: false, error: `${label} must be a non-negative integer.` };
  }
  return { ok: true, value: parsed };
}

function parseCsvList(raw: string): string[] {
  return raw
    .split(",")
    .map((item) => item.trim())
    .filter((item) => item.length > 0);
}

export function PlaytestTab() {
  const { state, seed: activeSeed, epoch, launchDevFixture, devFixtureError } = useGame();
  const isInCombat = Boolean(state?.combat);

  // Custom seed restart
  const [seedInput, setSeedInput] = useState("");

  // Exploration drill
  const [presetId, setPresetId] = useState<string>(PRESET_EXPLORATION);
  const [countrysideCount, setCountrysideCount] = useState("4");
  const [coreTileCount, setCoreTileCount] = useState("0");
  const [startingMovePoints, setStartingMovePoints] = useState("");

  // Combat drill
  const [enemyTokens, setEnemyTokens] = useState<string>(DEFAULT_ENEMY_TOKEN);
  const [isFortified, setIsFortified] = useState(false);
  const [handOverride, setHandOverride] = useState("");
  const [units, setUnits] = useState("");
  const [skills, setSkills] = useState("");
  const [crystalRed, setCrystalRed] = useState("0");
  const [crystalBlue, setCrystalBlue] = useState("0");
  const [crystalGreen, setCrystalGreen] = useState("0");
  const [crystalWhite, setCrystalWhite] = useState("0");

  const [localFeedback, setLocalFeedback] = useState<DebugFeedbackState | null>(null);
  const [preferLocalFeedback, setPreferLocalFeedback] = useState(false);
  const serverError = devFixtureError ?? null;
  const [prevServerError, setPrevServerError] = useState<string | null>(serverError);

  if (serverError !== prevServerError) {
    setPrevServerError(serverError);
    if (serverError !== null) {
      setPreferLocalFeedback(false);
    }
  }

  if (!launchDevFixture) {
    return null;
  }

  const feedback: DebugFeedbackState | null =
    preferLocalFeedback || !serverError
      ? localFeedback
      : { isError: true, message: serverError };

  const showLocalError = (message: string) => {
    setPreferLocalFeedback(true);
    setLocalFeedback({ isError: true, message });
  };

  const dispatchFixture = (label: string, scenario?: string, requireSeed = false) => {
    const seedResult = parseOptionalSeed(seedInput);
    if (!seedResult.ok) {
      showLocalError(seedResult.error);
      return;
    }
    if (requireSeed && seedResult.value === undefined) {
      showLocalError("Enter a seed to restart with.");
      return;
    }

    setPreferLocalFeedback(false);
    const ok = launchDevFixture({
      ...(seedResult.value !== undefined ? { seed: seedResult.value } : {}),
      ...(scenario !== undefined ? { scenario } : {}),
    });
    if (ok) {
      setLocalFeedback({ isError: false, message: `Launched ${label}.` });
    } else {
      setLocalFeedback(null);
    }
  };

  const handleRestartWithSeed = () => {
    dispatchFixture("custom-seed restart", undefined, true);
  };

  const handleLaunchPreset = () => {
    dispatchFixture(`preset "${presetId}"`, presetId);
  };

  const handleLaunchCustomExploration = () => {
    const countryside = parseOptionalNonNegInt(countrysideCount, "Countryside count");
    if (!countryside.ok) {
      showLocalError(countryside.error);
      return;
    }
    const core = parseOptionalNonNegInt(coreTileCount, "Core tile count");
    if (!core.ok) {
      showLocalError(core.error);
      return;
    }
    const movePoints = parseOptionalNonNegInt(startingMovePoints, "Starting move points");
    if (!movePoints.ok) {
      showLocalError(movePoints.error);
      return;
    }

    const payload = {
      type: SCENARIO_TYPE_EXPLORATION_DRILL,
      ...(countryside.value !== undefined ? { countryside_count: countryside.value } : {}),
      ...(core.value !== undefined ? { core_tile_count: core.value } : {}),
      ...(movePoints.value !== undefined ? { starting_move_points: movePoints.value } : {}),
    };
    dispatchFixture("ExplorationDrill", JSON.stringify(payload));
  };

  const handleLaunchCombatDrill = () => {
    const red = parseOptionalNonNegInt(crystalRed, "Red crystals");
    if (!red.ok) {
      showLocalError(red.error);
      return;
    }
    const blue = parseOptionalNonNegInt(crystalBlue, "Blue crystals");
    if (!blue.ok) {
      showLocalError(blue.error);
      return;
    }
    const green = parseOptionalNonNegInt(crystalGreen, "Green crystals");
    if (!green.ok) {
      showLocalError(green.error);
      return;
    }
    const white = parseOptionalNonNegInt(crystalWhite, "White crystals");
    if (!white.ok) {
      showLocalError(white.error);
      return;
    }

    const parsedHand = parseCsvList(handOverride);
    const parsedUnits = parseCsvList(units);
    const parsedSkills = parseCsvList(skills);
    const rVal = red.value ?? 0;
    const bVal = blue.value ?? 0;
    const gVal = green.value ?? 0;
    const wVal = white.value ?? 0;
    const hasCrystals = rVal > 0 || bVal > 0 || gVal > 0 || wVal > 0;

    const payload = {
      type: SCENARIO_TYPE_COMBAT_DRILL,
      enemy_tokens: parseCsvList(enemyTokens),
      is_fortified: isFortified,
      ...(parsedHand.length > 0 ? { hand_override: parsedHand } : {}),
      ...(parsedUnits.length > 0 ? { units: parsedUnits } : {}),
      ...(parsedSkills.length > 0 ? { skills: parsedSkills } : {}),
      ...(hasCrystals
        ? { crystals: { red: rVal, blue: bVal, green: gVal, white: wVal } }
        : {}),
    };
    dispatchFixture("CombatDrill", JSON.stringify(payload));
  };

  return (
    <div className="playtest-tab" data-testid="playtest-tab">
      <div className="debug-panel__section">
        <h4>Active Session</h4>
        <dl className="debug-panel__summary-grid">
          <dt>Seed</dt>
          <dd data-testid="playtest-active-seed">{activeSeed ?? "Unknown"}</dd>
          <dt>Epoch</dt>
          <dd data-testid="playtest-active-epoch">{epoch}</dd>
        </dl>
        <div className="debug-panel__row playtest-tab__field-row">
          <label className="playtest-tab__label" htmlFor="playtest-seed-input">
            Seed (optional for drills)
          </label>
          <input
            id="playtest-seed-input"
            type="text"
            inputMode="numeric"
            className="debug-panel__filter"
            placeholder="e.g. 42"
            value={seedInput}
            onChange={(e) => setSeedInput(e.target.value)}
            data-testid="playtest-seed-input"
          />
          <button
            type="button"
            onClick={handleRestartWithSeed}
            data-testid="playtest-restart-seed-btn"
          >
            Restart with Seed
          </button>
        </div>
        <DebugFeedbackBanner feedback={feedback} testId="playtest-feedback" />
      </div>

      <div className="debug-panel__section">
        <h4>Exploration Drill</h4>
        <div className="debug-panel__row">
          <select
            aria-label="Exploration preset"
            value={presetId}
            onChange={(e) => setPresetId(e.target.value)}
            data-testid="playtest-exploration-preset"
          >
            {EXPLORATION_PRESETS.map((preset) => (
              <option key={preset.id} value={preset.id}>
                {preset.label}
              </option>
            ))}
          </select>
          <button
            type="button"
            onClick={handleLaunchPreset}
            data-testid="playtest-launch-preset-btn"
          >
            Launch Preset
          </button>
        </div>

        <div className="playtest-tab__grid">
          <label className="playtest-tab__grid-field">
            <span>Countryside</span>
            <input
              type="text"
              inputMode="numeric"
              className="debug-panel__filter"
              value={countrysideCount}
              onChange={(e) => setCountrysideCount(e.target.value)}
              data-testid="playtest-exploration-countryside"
            />
          </label>
          <label className="playtest-tab__grid-field">
            <span>Core Tiles</span>
            <input
              type="text"
              inputMode="numeric"
              className="debug-panel__filter"
              value={coreTileCount}
              onChange={(e) => setCoreTileCount(e.target.value)}
              data-testid="playtest-exploration-core"
            />
          </label>
          <label className="playtest-tab__grid-field">
            <span>Start Move</span>
            <input
              type="text"
              inputMode="numeric"
              className="debug-panel__filter"
              placeholder="0"
              value={startingMovePoints}
              onChange={(e) => setStartingMovePoints(e.target.value)}
              data-testid="playtest-exploration-move"
            />
          </label>
        </div>
        <div className="debug-panel__row">
          <button
            type="button"
            onClick={handleLaunchCustomExploration}
            data-testid="playtest-launch-exploration-btn"
          >
            Launch Custom Exploration
          </button>
        </div>
      </div>

      <div className="debug-panel__section">
        <h4>Combat Drill</h4>
        <div className="playtest-tab__stack">
          <label className="playtest-tab__grid-field">
            <span>Enemy Tokens (comma-separated)</span>
            <input
              type="text"
              className="debug-panel__filter"
              placeholder="diggers_1"
              value={enemyTokens}
              onChange={(e) => setEnemyTokens(e.target.value)}
              data-testid="playtest-combat-enemies"
            />
          </label>
          <label className="debug-panel__checkbox-label">
            <input
              type="checkbox"
              checked={isFortified}
              onChange={(e) => setIsFortified(e.target.checked)}
              data-testid="playtest-combat-fortified"
            />
            Fortified site
          </label>
          <label className="playtest-tab__grid-field">
            <span>Hand Override (optional)</span>
            <input
              type="text"
              className="debug-panel__filter"
              placeholder="rage, determination"
              value={handOverride}
              onChange={(e) => setHandOverride(e.target.value)}
              data-testid="playtest-combat-hand"
            />
          </label>
          <label className="playtest-tab__grid-field">
            <span>Units (optional)</span>
            <input
              type="text"
              className="debug-panel__filter"
              placeholder="peasants, herbalist"
              value={units}
              onChange={(e) => setUnits(e.target.value)}
              data-testid="playtest-combat-units"
            />
          </label>
          <label className="playtest-tab__grid-field">
            <span>Skills (optional)</span>
            <input
              type="text"
              className="debug-panel__filter"
              placeholder="resistance"
              value={skills}
              onChange={(e) => setSkills(e.target.value)}
              data-testid="playtest-combat-skills"
            />
          </label>
          <div className="playtest-tab__crystals">
            <label className="playtest-tab__grid-field">
              <span>Red</span>
              <input
                type="text"
                inputMode="numeric"
                className="debug-panel__filter"
                value={crystalRed}
                onChange={(e) => setCrystalRed(e.target.value)}
                data-testid="playtest-crystal-red"
              />
            </label>
            <label className="playtest-tab__grid-field">
              <span>Blue</span>
              <input
                type="text"
                inputMode="numeric"
                className="debug-panel__filter"
                value={crystalBlue}
                onChange={(e) => setCrystalBlue(e.target.value)}
                data-testid="playtest-crystal-blue"
              />
            </label>
            <label className="playtest-tab__grid-field">
              <span>Green</span>
              <input
                type="text"
                inputMode="numeric"
                className="debug-panel__filter"
                value={crystalGreen}
                onChange={(e) => setCrystalGreen(e.target.value)}
                data-testid="playtest-crystal-green"
              />
            </label>
            <label className="playtest-tab__grid-field">
              <span>White</span>
              <input
                type="text"
                inputMode="numeric"
                className="debug-panel__filter"
                value={crystalWhite}
                onChange={(e) => setCrystalWhite(e.target.value)}
                data-testid="playtest-crystal-white"
              />
            </label>
          </div>
          <div className="debug-panel__row">
            <button
              type="button"
              onClick={handleLaunchCombatDrill}
              data-testid="playtest-launch-combat-btn"
            >
              Launch Combat Drill
            </button>
          </div>
        </div>
      </div>

      <div className="debug-panel__section" data-testid="playtest-combat-vfx-section">
        <h4>Combat VFX Preview</h4>
        {!isInCombat && (
          <p className="playtest-tab__hint">
            Launch a Combat Drill above to preview effects on live enemies.
          </p>
        )}
        <div className="playtest-tab__vfx-grid">
          {COMBAT_VFX_PREVIEW_BUTTONS.map(({ kind, label }) => (
            <button
              key={kind}
              type="button"
              disabled={!isInCombat}
              onClick={() => dispatchDevCombatVfxPreview(kind)}
              data-testid={`playtest-vfx-${kind}`}
            >
              {label}
            </button>
          ))}
          <button
            type="button"
            disabled={!isInCombat}
            onClick={() => dispatchDevCombatTransitionPreview(DEV_COMBAT_TRANSITION_CLASH)}
            data-testid="playtest-preview-clash-herald"
          >
            Clash Herald
          </button>
          <button
            type="button"
            disabled={!isInCombat}
            onClick={() => dispatchDevCombatTransitionPreview(DEV_COMBAT_TRANSITION_REPLAY_ENTRY)}
            data-testid="playtest-preview-replay-entry"
          >
            Replay Entry
          </button>
          <button
            type="button"
            disabled={!isInCombat}
            onClick={() => dispatchDevCombatTransitionPreview(DEV_COMBAT_TRANSITION_VICTORY_EXIT)}
            data-testid="playtest-preview-victory-exit"
          >
            Combat Exit (Victory)
          </button>
        </div>
      </div>

      <div className="debug-panel__section" data-testid="playtest-world-vfx-section">
        <h4>World &amp; Milestone VFX Preview</h4>
        {!state && (
          <p className="playtest-tab__hint">
            Start a local game or Exploration Drill to preview map &amp; milestone animations.
          </p>
        )}
        <div className="playtest-tab__vfx-grid">
          {WORLD_VFX_PREVIEW_BUTTONS.map(({ kind, label }) => (
            <button
              key={kind}
              type="button"
              disabled={!state}
              onClick={() => dispatchDevWorldVfxPreview(kind)}
              data-testid={`playtest-world-vfx-${kind}`}
            >
              {label}
            </button>
          ))}
        </div>
      </div>
    </div>
  );
}
