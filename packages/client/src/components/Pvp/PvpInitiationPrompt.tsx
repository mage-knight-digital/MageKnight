/**
 * PvpInitiationPrompt - non-blocking top banner offering InitiatePvp when
 * sharing an eligible non-exempt hex with one or more rivals.
 *
 * Intentionally omits `useRegisterOverlay` and uses `pointer-events: none` on
 * the outer wrapper so the player can still move away on the Pixi map.
 */

import { memo, useMemo } from "react";
import { hexKey } from "@mage-knight/shared";
import { useGame } from "../../hooks/useGame";
import { useIsMyTurn } from "../../hooks/useIsMyTurn";
import { useMyPlayer } from "../../hooks/useMyPlayer";
import { useTopHudGap } from "../../hooks/useTopHudGap";
import { extractInitiatePvpActions, extractMoveTargets } from "../../rust/legalActionUtils";
import { SITE_TYPE_KEEP, SITE_TYPE_MAGE_TOWER } from "../../rust/types";
import { getTopHudGapBannerStyle } from "../../utils/topGapLayout";
import { formatPlayerHeroName } from "./pvpDisplayUtils";
import "../Overlays/HexCostReductionOverlay.css";
import "./PvpCombat.css";

export const PvpInitiationPrompt = memo(function PvpInitiationPrompt() {
  const { state, legalActions, sendAction, epoch } = useGame();
  const isMyTurn = useIsMyTurn();
  const myPlayer = useMyPlayer();

  const initiateOptions = useMemo(
    () => extractInitiatePvpActions(legalActions),
    [legalActions],
  );
  const canKeepMoving = useMemo(
    () => extractMoveTargets(legalActions).length > 0,
    [legalActions],
  );

  const isVisible = Boolean(state && !state.pvpCombat && isMyTurn && initiateOptions.length > 0);
  const hud = useTopHudGap(isVisible);

  if (!state || !isVisible) {
    return null;
  }

  const hex = myPlayer?.position ? state.map.hexes[hexKey(myPlayer.position)] : undefined;
  const siteType = hex?.site?.siteType;
  const isFortifiedSite =
    siteType === SITE_TYPE_MAGE_TOWER ||
    (siteType === SITE_TYPE_KEEP && hex?.site?.owner !== myPlayer?.id);

  return (
    <div className="pvp-shell" data-testid="pvp-initiation-prompt">
      <div
        className="map-prompt pvp-initiation-banner"
        style={getTopHudGapBannerStyle(hud)}
        role="region"
        aria-label="Player vs Player initiation"
      >
        <h2 className="map-prompt__title">Rival on your space</h2>
        <p className="map-prompt__note">
          {isFortifiedSite
            ? "Fortified site: attacking limits your Ranged phase to Siege attacks."
            : "You may initiate Player vs. Player combat as your turn action"}
          {canKeepMoving ? " or move off this hex to avoid fighting." : "."}
        </p>
        <div className="pvp-initiation__targets">
          {initiateOptions.map(({ targetPlayerId, action }) => {
            const heroName = formatPlayerHeroName(state.players, targetPlayerId);
            return (
              <button
                key={targetPlayerId}
                type="button"
                className="pvp-btn pvp-btn--accent"
                data-testid={`pvp-initiate-${targetPlayerId}`}
                onClick={() => sendAction(action, epoch)}
              >
                Attack {heroName}
              </button>
            );
          })}
        </div>
      </div>
    </div>
  );
});
