import { useState, useCallback, useEffect } from "react";
import { useGame } from "../hooks/useGame";
import { useCinematic } from "../contexts/CinematicContext";
import { useOverlay, useRegisterOverlay } from "../contexts/OverlayContext";
import { UnifiedCardMenu } from "./CardInteraction";
import { WaitingOverlay } from "./WaitingOverlay";
import { PixiHexGrid } from "./GameBoard/PixiHexGrid";
import { ManaSourceOverlay } from "./GameBoard/ManaSourceOverlay";
import { RoundBoard } from "./RoundBoard";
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
import { HandCardQuestion } from "./Overlays/HandCardQuestion";
import { SpokenQuestionOverlay } from "./Overlays/SpokenQuestionOverlay";
import { LevelUpRewardSelection } from "./Overlays/LevelUpRewardSelection";
import { HealingAllocationOverlay } from "./Overlays/HealingAllocationOverlay";
import { GameOverOverlay } from "./Overlays/GameOverOverlay";
import { CombatOverlay, PixiCombatOverlay } from "./Combat";
import { OfferView, type OfferPane } from "./OfferView";
import { ReplayControls, PolicyInfoPanel } from "./Replay";
import { ActivityFeed } from "./ActivityFeed/ActivityFeed";

/** Read by the night palette in styles/index.css. */
const TIME_OF_DAY_ATTRIBUTE = "data-time-of-day";

export interface GameViewProps {
  readonly onReturnToMenu?: () => void;
}

export function GameView({ onReturnToMenu }: GameViewProps = {}) {
  const { state } = useGame();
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


  // The whole table changes colour with the sky
  const timeOfDay = state?.timeOfDay;
  useEffect(() => {
    const root = document.documentElement;
    if (timeOfDay) root.setAttribute(TIME_OF_DAY_ATTRIBUTE, timeOfDay);
    return () => root.removeAttribute(TIME_OF_DAY_ATTRIBUTE);
  }, [timeOfDay]);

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

  // Lays one of the offers out over the map, from the site panel or a site's moves
  const handleOpenOffer = useCallback((pane: OfferPane) => {
    setOfferViewInitialTab(pane);
    setIsOfferViewVisible(true);
  }, []);

  // Handle opening / closing healing allocation overlay
  const handleOpenHealing = useCallback(() => {
    setIsHealingOverlayOpen(true);
  }, []);

  const handleCloseHealing = useCallback(() => {
    setIsHealingOverlayOpen(false);
  }, []);

  if (!state) {
    return <div className="loading">Loading game state...</div>;
  }

  const appClassName = [
    "app",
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
      <HandCardQuestion />
      <SpokenQuestionOverlay />
      <HealingAllocationOverlay
        isOpen={isHealingOverlayOpen}
        onClose={handleCloseHealing}
      />
      <GameOverOverlay onReturnToMenu={onReturnToMenu} />
      {inCombat && (
        <>
          <PixiCombatOverlay />
          <CombatOverlay combat={state.combat} />
        </>
      )}

      <RoundBoard />
      <ManaSourceOverlay />

      {/* Offer View - the three offers, laid out over the map */}
      <OfferView isVisible={isOfferViewVisible} onClose={handleOfferViewClose} initialTab={offerViewInitialTab} />

      <main className="app__main">
        <div className="app__board">
          <PixiHexGrid
            onOpenOffer={handleOpenOffer}
            onOpenHealing={handleOpenHealing}
          />
        </div>
      </main>

      <PolicyInfoPanel />
      <PlayerHand isOfferViewVisible={isOfferViewVisible} onOfferViewChange={handleOfferViewChange} />
      <TurnActions
        onOpenHealing={handleOpenHealing}
        onOpenOffer={handleOpenOffer}
        areOffersOpen={isOfferViewVisible}
        chronicle={<ActivityFeed />}
      />
      <ReplayControls />
    </div>
  );
}
