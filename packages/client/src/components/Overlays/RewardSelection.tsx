/**
 * RewardSelection - Displays pending site conquest rewards for selection.
 *
 * Handles Rust engine reward pending states:
 * - "artifact_selection": draw N+1 artifacts, choose which to keep (SelectArtifact)
 * - "crystal_roll_color": choose basic crystal color after a gold crystal roll (ResolveCrystalRollColor)
 * - "site_reward_choice": choose a spell, advanced action, or unit reward (SelectReward / DisbandUnitForReward / ForfeitUnitReward)
 */

import { UNITS, type UnitId } from "@mage-knight/shared";
import { useCallback, useMemo, useState } from "react";
import { useRegisterOverlay } from "../../contexts/OverlayContext";
import { useGame } from "../../hooks/useGame";
import { useMyPlayer } from "../../hooks/useMyPlayer";
import {
  extractArtifactSelectionOptions,
  extractCrystalRollColorOptions,
  extractRewardSelectionActions,
} from "../../rust/legalActionUtils";
import type { CardId } from "../../rust/types";
import { CardSelectionOverlay } from "./CardSelectionOverlay";
import "./RewardSelection.css";

const PENDING_KIND_ARTIFACT_SELECTION = "artifact_selection";
const PENDING_KIND_CRYSTAL_ROLL_COLOR = "crystal_roll_color";
const PENDING_KIND_SITE_REWARD_CHOICE = "site_reward_choice";

const CRYSTAL_COLOR_LABELS: Record<string, string> = {
  red: "Red Crystal",
  blue: "Blue Crystal",
  green: "Green Crystal",
  white: "White Crystal",
};

function formatCardName(cardId: string): string {
  return cardId
    .split("_")
    .map((word) => word.charAt(0).toUpperCase() + word.slice(1))
    .join(" ");
}

function getUnitDisplayName(unitId: string): string {
  return UNITS[unitId as UnitId]?.name ?? formatCardName(unitId);
}

export function RewardSelection() {
  const { sendAction, legalActions } = useGame();
  const player = useMyPlayer();
  const [selectedDisbandUnitId, setSelectedDisbandUnitId] = useState<string | null>(null);

  const pendingKind = player?.pending?.kind ?? null;
  const pendingLabel = player?.pending?.label ?? "Select Your Reward";

  const artifactOptions = useMemo(
    () => (pendingKind === PENDING_KIND_ARTIFACT_SELECTION ? extractArtifactSelectionOptions(legalActions) : []),
    [pendingKind, legalActions]
  );

  const crystalColorOptions = useMemo(
    () => (pendingKind === PENDING_KIND_CRYSTAL_ROLL_COLOR ? extractCrystalRollColorOptions(legalActions) : []),
    [pendingKind, legalActions]
  );

  const rewardActions = useMemo(
    () =>
      pendingKind === PENDING_KIND_SITE_REWARD_CHOICE
        ? extractRewardSelectionActions(legalActions)
        : { cardOptions: [], disbandUnitOptions: [] },
    [pendingKind, legalActions]
  );

  const artifactCardIds = useMemo(
    () => artifactOptions.map((opt) => opt.cardId),
    [artifactOptions]
  );

  const spellOrAaOptions = useMemo(
    () => rewardActions.cardOptions.filter((opt) => opt.unitId === null),
    [rewardActions.cardOptions]
  );

  const spellOrAaCardIds = useMemo(
    () => spellOrAaOptions.map((opt) => opt.cardId),
    [spellOrAaOptions]
  );

  const directUnitOptions = useMemo(
    () => rewardActions.cardOptions.filter((opt) => opt.unitId !== null),
    [rewardActions.cardOptions]
  );

  const isUnitReward =
    pendingKind === PENDING_KIND_SITE_REWARD_CHOICE &&
    (directUnitOptions.length > 0 ||
      rewardActions.disbandUnitOptions.length > 0 ||
      rewardActions.forfeitUnitAction !== undefined);

  const isCrystalColorReward =
    pendingKind === PENDING_KIND_CRYSTAL_ROLL_COLOR && crystalColorOptions.length > 0;

  // CardSelectionOverlay registers itself with OverlayContext; register here for HTML modals.
  useRegisterOverlay(isCrystalColorReward || isUnitReward);

  const handleSelectArtifact = useCallback(
    (selectedCards: readonly CardId[]) => {
      const chosen = selectedCards[0];
      if (!chosen) return;
      const option = artifactOptions.find((opt) => opt.cardId === chosen);
      if (option) {
        sendAction(option.action);
      }
    },
    [artifactOptions, sendAction]
  );

  const handleSelectOfferRewardCard = useCallback(
    (selectedCards: readonly CardId[]) => {
      const chosen = selectedCards[0];
      if (!chosen) return;
      const option = spellOrAaOptions.find((opt) => opt.cardId === chosen);
      if (option) {
        sendAction(option.action);
      }
    },
    [spellOrAaOptions, sendAction]
  );

  if (!player || !pendingKind) {
    return null;
  }

  // 1. Artifact reward selection (Spawning Grounds, Tomb, Dungeon, Burn Monastery, Red City, Ruins)
  if (pendingKind === PENDING_KIND_ARTIFACT_SELECTION && artifactCardIds.length > 0) {
    return (
      <CardSelectionOverlay
        cards={artifactCardIds}
        instruction={pendingLabel}
        minSelect={1}
        maxSelect={1}
        onSelect={handleSelectArtifact}
      />
    );
  }

  // 2. Gold crystal roll color choice (Spawning Grounds, Monster Den, Ruins)
  if (isCrystalColorReward) {
    return (
      <div className="overlay">
        <div className="overlay__content reward-selection">
          <h2 className="reward-selection__title">{pendingLabel}</h2>
          <p className="reward-selection__description">
            Gold die rolled — choose which crystal color to gain
          </p>
          <div className="reward-selection__cards">
            {crystalColorOptions.map((opt) => (
              <button
                key={opt.color}
                className={`reward-selection__card reward-selection__card--crystal-${opt.color}`}
                onClick={() => sendAction(opt.action)}
                type="button"
              >
                <span className="reward-selection__card-name">
                  {CRYSTAL_COLOR_LABELS[opt.color] ?? formatCardName(opt.color)}
                </span>
              </button>
            ))}
          </div>
        </div>
      </div>
    );
  }

  // 3. Spell / Advanced Action offer reward selection
  if (pendingKind === PENDING_KIND_SITE_REWARD_CHOICE && spellOrAaCardIds.length > 0) {
    return (
      <CardSelectionOverlay
        cards={spellOrAaCardIds}
        instruction={pendingLabel}
        minSelect={1}
        maxSelect={1}
        onSelect={handleSelectOfferRewardCard}
      />
    );
  }

  // 4. Unit reward selection (direct recruit, disband-and-recruit, or forfeit)
  if (isUnitReward) {
    const requiresDisband = directUnitOptions.length === 0 && rewardActions.disbandUnitOptions.length > 0;
    const disbandableInstanceIds = new Set(
      rewardActions.disbandUnitOptions.map((opt) => opt.unitInstanceId)
    );
    const disbandableUnits = player.units.filter((u) => disbandableInstanceIds.has(u.instanceId));
    const effectiveDisbandUnitId =
      requiresDisband &&
      selectedDisbandUnitId !== null &&
      disbandableInstanceIds.has(selectedDisbandUnitId)
        ? selectedDisbandUnitId
        : null;

    const rewardUnitIds = requiresDisband
      ? Array.from(new Set(rewardActions.disbandUnitOptions.map((opt) => opt.rewardUnitId)))
      : directUnitOptions.map((opt) => opt.unitId ?? opt.cardId);

    const handleSelectUnitReward = (rewardUnitId: string) => {
      if (requiresDisband) {
        if (!effectiveDisbandUnitId) return;
        const match = rewardActions.disbandUnitOptions.find(
          (opt) =>
            opt.unitInstanceId === effectiveDisbandUnitId && opt.rewardUnitId === rewardUnitId
        );
        if (match) {
          sendAction(match.action);
        }
        return;
      }

      const match = directUnitOptions.find(
        (opt) => (opt.unitId ?? opt.cardId) === rewardUnitId
      );
      if (match) {
        sendAction(match.action);
      }
    };

    return (
      <div className="overlay">
        <div className="overlay__content reward-selection">
          <h2 className="reward-selection__title">Select Unit Reward</h2>
          <p className="reward-selection__description">
            Recruit 1 unit from the offer for free
          </p>

          {requiresDisband && (
            <div className="reward-selection__disband">
              <p className="reward-selection__disband-title">
                Command limit full — choose a unit to disband first
              </p>
              <div className="reward-selection__cards">
                {disbandableUnits.map((unit) => (
                  <button
                    key={unit.instanceId}
                    className={`reward-selection__card ${
                      effectiveDisbandUnitId === unit.instanceId
                        ? "reward-selection__card--selected"
                        : ""
                    }`}
                    onClick={() => setSelectedDisbandUnitId(unit.instanceId)}
                    type="button"
                  >
                    <span className="reward-selection__card-name">
                      {getUnitDisplayName(unit.unitId)}
                    </span>
                  </button>
                ))}
              </div>
            </div>
          )}

          {rewardUnitIds.length > 0 && (
            <div className="reward-selection__disband">
              <p className="reward-selection__disband-title">Select a unit to recruit</p>
              <div className="reward-selection__cards">
                {rewardUnitIds.map((unitId) => (
                  <button
                    key={unitId}
                    className="reward-selection__card"
                    onClick={() => handleSelectUnitReward(unitId)}
                    type="button"
                    disabled={requiresDisband && effectiveDisbandUnitId === null}
                  >
                    <span className="reward-selection__card-name">
                      {getUnitDisplayName(unitId)}
                    </span>
                  </button>
                ))}
              </div>
            </div>
          )}

          {rewardActions.forfeitUnitAction && (
            <div className="reward-selection__actions">
              <button
                className="reward-selection__forfeit"
                onClick={() => sendAction(rewardActions.forfeitUnitAction!)}
                type="button"
              >
                Forfeit Unit Reward
              </button>
            </div>
          )}
        </div>
      </div>
    );
  }

  return null;
}
