import { useState, useCallback, useMemo } from "react";
import { useGame } from "../hooks/useGame";
import { extractTacticOptions } from "../rust/legalActionUtils";
import { useMyPlayer } from "../hooks/useMyPlayer";
import { useGameIntro } from "../contexts/GameIntroContext";
import { useCinematic } from "../contexts/CinematicContext";
import { useOverlay, useRegisterOverlay } from "../contexts/OverlayContext";
import { UnifiedCardMenu } from "./CardInteraction";
import { WaitingOverlay } from "./WaitingOverlay";
import { PixiHexGrid } from "./GameBoard/PixiHexGrid";
import { ManaSourceOverlay } from "./GameBoard/ManaSourceOverlay";
import { TopBar } from "./TopBar";
import { TurnActions } from "./TurnActions";
import { PlayerHand } from "./Hand/PlayerHand";
import { ChoiceSelection } from "./Overlays/ChoiceSelection";
import { RewardSelection } from "./Overlays/RewardSelection";
import { ManaStealDecision } from "./Overlays/ManaStealDecision";
import { RethinkDecision } from "./Overlays/RethinkDecision";
import { MidnightMeditationDecision } from "./Overlays/MidnightMeditationDecision";
import { PreparationDecision } from "./Overlays/PreparationDecision";
import { SparingPowerDecision } from "./Overlays/SparingPowerDecision";
import { LongNightDecision } from "./Overlays/LongNightDecision";
import { ManaSearchReroll } from "./Overlays/ManaSearchReroll";
import { GladeWoundDecision } from "./Overlays/GladeWoundDecision";
import { BannerProtectionDecision } from "./Overlays/BannerProtectionDecision";
import { TrainingDecision } from "./Overlays/TrainingDecision";
import { BookOfWisdomDecision } from "./Overlays/BookOfWisdomDecision";
import { TomeOfAllSpellsDecision } from "./Overlays/TomeOfAllSpellsDecision";
import { CircletOfProficiencyDecision } from "./Overlays/CircletOfProficiencyDecision";
import { CrystalJoyReclaimDecision } from "./Overlays/CrystalJoyReclaimDecision";
import { MeditationDecision } from "./Overlays/MeditationDecision";
import { RestCompletionOverlay } from "./Overlays/RestCompletionOverlay";
import { HexCostReductionOverlay } from "./Overlays/HexCostReductionOverlay";
import { TerrainCostReductionOverlay } from "./Overlays/TerrainCostReductionOverlay";
import { PlunderDecisionOverlay } from "./Overlays/PlunderDecisionOverlay";
import { LevelUpRewardSelection } from "./Overlays/LevelUpRewardSelection";
import { HealingAllocationOverlay } from "./Overlays/HealingAllocationOverlay";
import { CooperativeAssaultOverlay } from "./Overlays/CooperativeAssaultOverlay";
import { GameOverOverlay } from "./Overlays/GameOverOverlay";
import { CombatOverlay, PixiCombatOverlay } from "./Combat";
import { OfferView, type OfferPane } from "./OfferView";
import { ReplayControls, PolicyInfoPanel } from "./Replay";
import { ActivityFeed } from "./ActivityFeed/ActivityFeed";

export interface GameViewProps {
  readonly onReturnToMenu?: () => void;
}

export function GameView({ onReturnToMenu }: GameViewProps = {}) {
  const { state, legalActions } = useGame();
  const player = useMyPlayer();
  const { isIntroComplete } = useGameIntro();
  const { isInCinematic } = useCinematic();
  const { isOverlayActive } = useOverlay();
  const [isOfferViewVisible, setIsOfferViewVisible] = useState(false);
  const [offerViewInitialTab, setOfferViewInitialTab] = useState<OfferPane>("units");
  const [isHealingOverlayOpen, setIsHealingOverlayOpen] = useState(false);

  // Show combat overlay when in combat
  // Note: We check state.combat existence, not validActions.combat
  // validActions.combat may be undefined during choice resolution, but we still want
  // to show the combat scene (enemies, phase rail, etc.) while the player makes their choice
  const inCombat = state?.combat != null;


  // Register combat as an overlay to disable hex tooltips during combat
  useRegisterOverlay(inCombat);

  // Handle offer view state from PlayerHand
  const handleOfferViewChange = useCallback((isVisible: boolean) => {
    setIsOfferViewVisible(isVisible);
  }, []);

  // Handle closing offer view (from overlay click or S key in OfferView)
  const handleOfferViewClose = useCallback(() => {
    setIsOfferViewVisible(false);
  }, []);

  // Handle navigating to unit offer from SitePanel
  const handleNavigateToUnitOffer = useCallback(() => {
    setOfferViewInitialTab("units");
    setIsOfferViewVisible(true);
  }, []);

  // Handle navigating to spell offer from site actions
  const handleNavigateToSpellOffer = useCallback(() => {
    setOfferViewInitialTab("spells");
    setIsOfferViewVisible(true);
  }, []);

  // Handle opening / closing healing allocation overlay
  const handleOpenHealing = useCallback(() => {
    setIsHealingOverlayOpen(true);
  }, []);

  const handleCloseHealing = useCallback(() => {
    setIsHealingOverlayOpen(false);
  }, []);

  // Check if we're in tactic selection mode
  // Only dim the world after intro completes - don't dim during the theatrical reveal
  const tacticOptions = useMemo(() => extractTacticOptions(legalActions), [legalActions]);

  if (!state) {
    return <div className="loading">Loading game state...</div>;
  }
  const isTacticSelectionActive = player && player.selectedTactic === null && tacticOptions.length > 0;
  const shouldDimForTactics = isTacticSelectionActive && isIntroComplete;

  const appClassName = [
    "app",
    shouldDimForTactics && "app--tactic-selection",
    inCombat && "app--combat",
    isInCinematic && "app--cinematic",
    isOverlayActive && "app--overlay-active",
  ].filter(Boolean).join(" ");

  return (
    <div className={appClassName}>
      {/* Waiting overlay - shown when not player's turn */}
      <WaitingOverlay />

      {/* Overlays */}
      <UnifiedCardMenu />
      <ChoiceSelection />
      <RewardSelection />
      <LevelUpRewardSelection />
      <ManaStealDecision />
      <RethinkDecision />
      <MidnightMeditationDecision />
      <PreparationDecision />
      <SparingPowerDecision />
      <LongNightDecision />
      <ManaSearchReroll />
      <BannerProtectionDecision />
      <TrainingDecision />
      <BookOfWisdomDecision />
      <TomeOfAllSpellsDecision />
      <CircletOfProficiencyDecision />
      <GladeWoundDecision />
      <CrystalJoyReclaimDecision />
      <MeditationDecision />
      <RestCompletionOverlay />
      <HexCostReductionOverlay />
      <TerrainCostReductionOverlay />
      <PlunderDecisionOverlay />
      <HealingAllocationOverlay
        isOpen={isHealingOverlayOpen}
        onClose={handleCloseHealing}
      />
      <CooperativeAssaultOverlay />
      <GameOverOverlay onReturnToMenu={onReturnToMenu} />
      {inCombat && (
        <>
          <PixiCombatOverlay combat={state.combat} />
          <CombatOverlay combat={state.combat} />
        </>
      )}

      <TopBar />

      {/* Offer View - Inscryption-style offer display */}
      <OfferView isVisible={isOfferViewVisible} onClose={handleOfferViewClose} initialTab={offerViewInitialTab} />

      <main className="app__main">
        <div className="app__board">
          <PixiHexGrid
            onNavigateToUnitOffer={handleNavigateToUnitOffer}
            onNavigateToSpellOffer={handleNavigateToSpellOffer}
            onOpenHealing={handleOpenHealing}
          />
          {!inCombat && <ManaSourceOverlay />}
        </div>
      </main>

      <ActivityFeed />
      <PolicyInfoPanel />
      <PlayerHand onOfferViewChange={handleOfferViewChange} />
      <TurnActions onOpenHealing={handleOpenHealing} />
      <ReplayControls />
    </div>
  );
}
