/**
 * RampagingChallengeOverlay - non-blocking top banner for selecting additional
 * adjacent rampaging enemy groups to join the current combat.
 *
 * Intentionally omits `useRegisterOverlay` and uses `pointer-events: none` on
 * the outer wrapper so highlighted adjacent rampaging hexes on `PixiHexGrid`
 * remain directly clickable alongside the banner buttons.
 */

import { memo, useCallback, useMemo } from "react";
import { formatEntityName, hexKey, type HexCoord } from "@mage-knight/shared";
import { useOverlayFlags } from "../../contexts/OverlayContext";
import { useEscapeKey } from "../../hooks/useEscapeKey";
import { useGame } from "../../hooks/useGame";
import { useMyPlayer } from "../../hooks/useMyPlayer";
import { useTopHudGap } from "../../hooks/useTopHudGap";
import { getTopHudGapBannerStyle } from "../../utils/topGapLayout";
import {
  extractAddRampagingHexTargets,
  extractConfirmRampagingChallenge,
  findAction,
  type ChallengeOption,
} from "../../rust/legalActionUtils";
import {
  ACTION_UNDO,
  PENDING_KIND_CHALLENGE_RAMPAGING_SELECTION,
  type ClientGameState,
  type ClientPlayer,
  type LegalAction,
} from "../../rust/types";
import { TableGlyph, TABLE_GLYPH_UNDO } from "../TableGlyph";
import "./RampagingChallengeOverlay.css";

export interface RampagingHexTargetViewModel {
  readonly hex: HexCoord;
  readonly key: string;
  readonly enemySummary: string;
  readonly action: LegalAction;
}

export interface RampagingChallengeViewModel {
  readonly isActive: boolean;
  readonly title: string;
  readonly addTargets: readonly RampagingHexTargetViewModel[];
  readonly confirmAction?: LegalAction;
  readonly undoAction?: LegalAction;
}

function formatHexEnemySummary(state: ClientGameState | null, hex: HexCoord): string {
  const hexState = state?.map.hexes[hexKey(hex)];
  if (!hexState) {
    return "Rampaging enemy";
  }
  const names = hexState.enemies
    .map((enemy) => {
      if (enemy.tokenId) {
        const baseId = enemy.tokenId.replace(/_\d+$/, "");
        return formatEntityName(baseId);
      }
      return `${formatEntityName(enemy.color)} enemy`;
    });
  if (names.length > 0) {
    return names.join(", ");
  }
  if (hexState.rampagingEnemies.length > 0) {
    return hexState.rampagingEnemies.map((t) => formatEntityName(t)).join(", ");
  }
  return "Rampaging enemy";
}

export function buildRampagingChallengeModel(
  state: ClientGameState | null,
  player: ClientPlayer | null,
  legalActions: readonly LegalAction[],
): RampagingChallengeViewModel {
  const addOptions: ChallengeOption[] = extractAddRampagingHexTargets(legalActions);
  const confirmAction = extractConfirmRampagingChallenge(legalActions);
  const isActive =
    player?.pending?.kind === PENDING_KIND_CHALLENGE_RAMPAGING_SELECTION ||
    addOptions.length > 0 ||
    confirmAction !== undefined;

  if (!isActive) {
    return {
      isActive: false,
      title: "",
      addTargets: [],
    };
  }

  return {
    isActive: true,
    title: player?.pending?.label || "Select additional rampaging enemies",
    addTargets: addOptions.map((option) => ({
      hex: option.hex,
      key: hexKey(option.hex),
      enemySummary: formatHexEnemySummary(state, option.hex),
      action: option.action,
    })),
    confirmAction,
    undoAction: findAction(legalActions, ACTION_UNDO),
  };
}

export const RampagingChallengeOverlay = memo(function RampagingChallengeOverlay() {
  const { state, sendAction, legalActions, epoch } = useGame();
  const player = useMyPlayer();
  const { isOverlayActive, hasDismissiblePanel } = useOverlayFlags();

  const model = useMemo(
    () => buildRampagingChallengeModel(state, player, legalActions),
    [state, player, legalActions],
  );
  const hud = useTopHudGap(model.isActive);

  const handleUndo = useCallback(() => {
    if (model.undoAction) sendAction(model.undoAction, epoch);
  }, [sendAction, model.undoAction, epoch]);

  const handleConfirm = useCallback(() => {
    if (model.confirmAction) sendAction(model.confirmAction, epoch);
  }, [sendAction, model.confirmAction, epoch]);

  useEscapeKey(
    model.isActive && Boolean(model.undoAction) && !isOverlayActive && !hasDismissiblePanel,
    handleUndo,
  );

  if (!model.isActive) return null;

  return (
    <div
      className="rampaging-challenge-shell"
      data-testid="rampaging-challenge-overlay"
    >
      <div
        className="map-prompt rampaging-challenge-banner"
        style={getTopHudGapBannerStyle(hud)}
        role="status"
      >
        <h2 className="map-prompt__title">{model.title}</h2>
        <p className="map-prompt__note">
          Click highlighted rampaging hexes on the map or choose below to add them to combat.
        </p>

        {model.addTargets.length > 0 && (
          <div className="rampaging-challenge__targets">
            {model.addTargets.map((target) => (
              <button
                key={target.key}
                type="button"
                className="rampaging-challenge__target-btn"
                onClick={() => sendAction(target.action, epoch)}
                data-testid={`rampaging-add-${target.hex.q}-${target.hex.r}`}
              >
                <span>{target.enemySummary}</span>
                <span className="rampaging-challenge__coord">
                  ({target.hex.q}, {target.hex.r})
                </span>
              </button>
            ))}
          </div>
        )}

        <div className="rampaging-challenge__actions">
          {model.confirmAction && (
            <button
              type="button"
              className="rampaging-challenge__confirm-btn"
              onClick={handleConfirm}
              data-testid="rampaging-confirm-btn"
            >
              Enter Combat
            </button>
          )}
          {model.undoAction && (
            <button
              type="button"
              className="map-prompt__undo rampaging-challenge__undo-btn"
              onClick={handleUndo}
              data-testid="rampaging-undo-btn"
            >
              <TableGlyph name={TABLE_GLYPH_UNDO} />
              Undo (Esc)
            </button>
          )}
        </div>
      </div>
    </div>
  );
});
