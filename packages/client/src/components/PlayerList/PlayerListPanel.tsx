import { useState, useEffect, useRef } from "react";
import { HERO_NAMES } from "@mage-knight/shared";
import { useGame } from "../../hooks/useGame";
import { useGameIntro, UI_REVEAL_TIMING } from "../../contexts/GameIntroContext";
import { PlayerEntry } from "./PlayerEntry";
import "./PlayerListPanel.css";

export function PlayerListPanel() {
  const { state, myPlayerId } = useGame();
  const { shouldRevealUI, isIntroComplete } = useGameIntro();
  const [introAnimState, setIntroAnimState] = useState<"hidden" | "revealing" | "visible">(isIntroComplete ? "visible" : "hidden");
  const hasAnimatedRef = useRef(isIntroComplete);

  // Trigger reveal animation slightly after top bar
  useEffect(() => {
    if (shouldRevealUI && !hasAnimatedRef.current) {
      hasAnimatedRef.current = true;

      const revealTimer = setTimeout(() => {
        setIntroAnimState("revealing");
      }, UI_REVEAL_TIMING.topBar.delay + 50);

      const visibleTimer = setTimeout(() => {
        setIntroAnimState("visible");
      }, UI_REVEAL_TIMING.topBar.delay + 50 + 400);

      return () => {
        clearTimeout(revealTimer);
        clearTimeout(visibleTimer);
      };
    }
  }, [shouldRevealUI]);

  // Show immediately if intro already complete (e.g., hot reload)
  useEffect(() => {
    if (isIntroComplete && !hasAnimatedRef.current) {
      hasAnimatedRef.current = true;
      setIntroAnimState("visible");
    }
  }, [isIntroComplete]);

  if (!state) return null;

  // Only show for multiplayer (2+ players)
  const players = state.players;
  if (players.length < 2) return null;

  // Don't render until ready to show
  if (introAnimState === "hidden") return null;

  // Map turnOrder to Player objects, keeping eliminated seats visible at the end.
  const orderedIds = new Set(state.turnOrder);
  const playerList = [
    ...state.turnOrder
      .map(pid => players.find(p => p.id === pid))
      .filter((p): p is NonNullable<typeof p> => p != null),
    ...players.filter(p => p.eliminated && !orderedIds.has(p.id)),
  ];

  const currentPlayerId = state.currentPlayerId;
  const currentPlayer = playerList.find((entry) => entry.id === currentPlayerId);
  const currentName = currentPlayer ? HERO_NAMES[currentPlayer.hero] ?? currentPlayer.hero : "the next player";
  const lowestSeal = state.magicalSeals?.[0];
  const fameCap = lowestSeal ? Math.max(0, lowestSeal.threshold - 1) : undefined;

  const className = [
    "player-list-panel",
    introAnimState === "revealing" && "player-list-panel--intro-reveal",
  ].filter(Boolean).join(" ");

  return (
    <div className={className}>
      <p className="player-list-panel__turn" role="status" aria-live="polite">
        {currentPlayerId === myPlayerId ? "It is your turn" : `${currentName} is playing`}
      </p>
      <div className="player-list-panel__entries" role="list" aria-label="Players in turn order">
        {playerList.map((entry) => (
          <PlayerEntry
            key={entry.id}
            player={entry}
            isActive={entry.id === currentPlayerId}
            isLocalPlayer={entry.id === myPlayerId}
            fameCap={fameCap}
          />
        ))}
      </div>
    </div>
  );
}
