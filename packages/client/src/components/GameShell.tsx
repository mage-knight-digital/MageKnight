/**
 * GameShell - active tabletop provider stack & view.
 *
 * Extracted from App.tsx so PixiJS, @pixi/layout, GameView, and all tabletop
 * subsystems split cleanly out of the initial landing/menu entry bundle and
 * prefetch politely during Setup.
 */

import { useState } from "react";
import { CardInteractionProvider } from "./CardInteraction";
import { GameIntroProvider } from "../contexts/GameIntroContext";
import { AnimationDispatcherProvider } from "../contexts/AnimationDispatcherContext";
import { CinematicProvider } from "../contexts/CinematicContext";
import { OverlayProvider } from "../contexts/OverlayContext";
import { DebugDisplayProvider } from "../contexts/DebugDisplayContext";
import { PixiAppProvider } from "../contexts/PixiAppContext";
import { TurnNotificationProvider } from "../contexts/TurnNotificationContext";
import { GameView } from "./GameView";
import { LazyDebugPanel } from "./DebugPanel/LazyDebugPanel";

export interface GameShellProps {
  readonly onReturnToMenu?: () => void;
  readonly onReady?: () => void;
  readonly suppressLoadingOverlay?: boolean;
}

export function GameShell({ onReturnToMenu, onReady, suppressLoadingOverlay }: GameShellProps = {}) {
  const [debugToggleHost, setDebugToggleHost] = useState<HTMLElement | null>(null);
  return (
    <TurnNotificationProvider>
      <AnimationDispatcherProvider>
        <GameIntroProvider>
          <CinematicProvider>
            <OverlayProvider>
              <DebugDisplayProvider>
                <PixiAppProvider>
                  <CardInteractionProvider>
                    <GameView
                      onReturnToMenu={onReturnToMenu}
                      onReady={onReady}
                      suppressLoadingOverlay={suppressLoadingOverlay}
                      debugToggleRef={setDebugToggleHost}
                    />
                    <LazyDebugPanel toggleHost={debugToggleHost} />
                  </CardInteractionProvider>
                </PixiAppProvider>
              </DebugDisplayProvider>
            </OverlayProvider>
          </CinematicProvider>
        </GameIntroProvider>
      </AnimationDispatcherProvider>
    </TurnNotificationProvider>
  );
}

export default GameShell;
