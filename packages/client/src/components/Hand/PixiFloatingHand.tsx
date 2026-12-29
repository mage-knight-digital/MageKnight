/**
 * PixiFloatingHand - the player's hand, drawn on the shared Pixi overlay.
 *
 * Cards fan along the bottom edge. The one under the pointer stands up tall
 * enough to read. Clicking it carries it to the card stage, where
 * UnifiedCardMenu lays buttons over its printed effects.
 *
 * The canvas takes no pointer events over the hand, so hover and clicks are
 * read from the document and matched against the fan. Playable cards also get a
 * visually hidden button each, for the keyboard and for screen readers.
 */

import { memo, useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import { Container, Graphics, Sprite, Text } from "pixi.js";
import { CARD_WOUND, formatEntityName, type PlayableCard } from "@mage-knight/shared";
import type { CardId } from "../../rust/types";
import { getCardTexture, getPlaceholderTexture, getWarmedSheetSource } from "../../utils/pixiTextureLoader";
import { getCardSpriteData, getInsetSpriteSourceRect } from "../../utils/cardAtlas";
import { requestCroppedSprite } from "../../utils/warmedSpriteCanvas";
import { calculateZIndex, CARD_FAN_BASE_SCALE, CARD_FAN_HOVER, type CardFanViewMode } from "../../utils/cardFanLayout";
import { PIXI_FONT_UI } from "../../utils/pixiFonts";
import { playSound } from "../../utils/audioManager";
import { prefersReducedMotion } from "../../utils/reducedMotion";
import { isSoftwareWebGLRenderer } from "../../utils/webglCapabilities";
import { useOverlayFlags } from "../../contexts/OverlayContext";
import { useViewport } from "../../hooks/useViewport";
import { useCardInteraction } from "../CardInteraction";
import {
  CARD_INTERACTION_STATE_COMPLETING,
  CARD_INTERACTION_STATE_EFFECT_CHOICE,
  CARD_INTERACTION_STATE_IDLE,
  CARD_STAGE_POINTER_DISMISS_EVENT,
} from "../CardInteraction/types";
import { CARD_ASPECT, getCardStageRect } from "../CardInteraction/cardStageGeometry";
import { usePixiOverlay } from "../../hooks/usePixiOverlay";
import { Easing } from "../GameBoard/pixi/animations";
import { PIXI_Z_INDEX } from "../../utils/pixiLayers";
import { canvasPointToViewportPoint, viewportPointToCanvasPoint } from "../../utils/pixiCoordinates";
import { IS_E2E_BRIDGE_ENABLED, registerE2EHandProvider } from "../../e2e/bridge";
import { VIEW_MODE_TRANSITION_MS } from "../../utils/carouselViewModes";
import { observeElementsResize } from "../../utils/observeResize";
import { useCombatEnemyControlsBottom } from "../../utils/combatLayoutSync";
import { useSiteParleyBottom } from "../../utils/parleyLayoutSync";
import type { ParleyCardMode } from "../SiteParley";
import { shouldIgnoreHandClick } from "./handPointerGuards";
import {
  computeHandCompaction,
  findClickedCardIndex,
  findHoveredCardIndex,
  getCompactedRestPoses,
  getHandPlacement,
  getHandWidth,
  getRaisedPose,
  type CardPose,
  type HandPlacement,
} from "./handFan";

const HOVER_DURATION_MS = CARD_FAN_HOVER.durationSec * 1000; // matches the card slide sound
const CARD_TO_STAGE_DURATION_MS = 300;
const CARD_RETURN_DURATION_MS = 300;
const CARD_HANDOVER_DURATION_MS = 150;
/** While a card is held up, the rest of the hand sinks by this share of its height. */
const LOWERED_HAND_SHARE = 0.5;
const STAGED_CARD_Z_INDEX = 1000;

const CARD_EDGE_WIDTH = 3;
const PARLEY_DIRECT_EDGE_WIDTH = 3.5;
const PLAYABLE_EDGE_COLOR = 0xf6f4d6;
const PARLEY_DIRECT_EDGE_COLOR = 0xefc337;
const IDLE_EDGE_COLOR = 0x1b2438;
const IDLE_CARD_TINT = 0x9aa5b8;
const PARLEY_PILL_BG = 0x171e2c;
const PARLEY_PILL_TEXT = 0xf6f1db;
const PARLEY_SIDEWAYS_EDGE = 0x9a8150;
const WOUND_BADGE_BG = 0x7a2a31;
const WOUND_BADGE_EDGE = 0xe89c8a;
const WOUND_BADGE_TEXT = 0xfff1e6;

const INTERACTIVE_SELECTOR = 'button, [role="button"], input, select, a, [data-interactive="true"]';

export type HandViewMode = CardFanViewMode;

export interface CardClickInfo {
  index: number;
}

interface PixiFloatingHandProps {
  hand: readonly CardId[];
  playableCards: Map<number, PlayableCard>;
  selectedIndex: number | null;
  onCardClick: (info: CardClickInfo) => void;
  viewMode: HandViewMode;
  /** Whether the hand is the pane on show */
  isActive?: boolean;
  /** Combat counts as an overlay for the map, but the hand stays in play */
  inCombat?: boolean;
  /** True during Site Parley Mode: show non-dimming Influence & +1 Infl badges and clear the tray on hover. */
  isParleying?: boolean;
  /** Per-hand-index playability classification during Parley. */
  parleyCardModes?: ReadonlyMap<number, ParleyCardMode>;
  /** Latest engine snapshot epoch rendered onto the Pixi hand (used by E2E bridge). */
  epoch?: number;
  /** Notifies parent when pointer/keyboard hover changes so overlays like Expand Hand yield cleanly. */
  onHoverChange?: (hoveredIndex: number | null) => void;
}

function animationDuration(durationMs: number): number {
  return prefersReducedMotion() ? 1 : durationMs;
}

function hoverAnimationDuration(durationMs: number): number {
  return prefersReducedMotion() || isSoftwareWebGLRenderer() ? 1 : durationMs;
}

function isAtPose(container: Container, pose: CardPose): boolean {
  return (
    Math.abs(container.x - pose.x) < 0.1 &&
    Math.abs(container.y - pose.y) < 0.1 &&
    Math.abs(container.rotation - pose.rotation) < 0.001 &&
    Math.abs(container.scale.x - pose.scale) < 0.001 &&
    Math.abs(container.scale.y - pose.scale) < 0.001
  );
}

function applyPose(container: Container, pose: CardPose): void {
  container.position.set(pose.x, pose.y);
  container.rotation = pose.rotation;
  container.scale.set(pose.scale);
}

export const PixiFloatingHand = memo(function PixiFloatingHand({
  hand,
  playableCards,
  selectedIndex,
  onCardClick,
  viewMode,
  isActive = true,
  inCombat = false,
  isParleying = false,
  parleyCardModes,
  epoch,
  onHoverChange,
}: PixiFloatingHandProps) {
  const { isOverlayActive, hasDismissiblePanel } = useOverlayFlags();
  const { state: cardInteractionState } = useCardInteraction();

  const cardContainersRef = useRef<Map<number, Container>>(new Map());
  /** The card on its way to the stage. Set before React renders, so a hand update cannot destroy it. */
  const stagedIndexRef = useRef<number | null>(null);
  const hoveredIndexRef = useRef<number | null>(null);
  /** The card last hovered stays on top of its neighbours after the pointer leaves. */
  const topIndexRef = useRef<number | null>(null);
  const prevViewModeRef = useRef<HandViewMode>(viewMode);
  const prevPanelTuckRef = useRef<boolean>(false);
  const prevSelectedIndexRef = useRef<number | null>(null);
  /** Where the hand lay when the staged card last took aim at the stage. */
  const aimedFromRef = useRef<HandPlacement | null>(null);
  /** Set when the draw effect skips while a card is staged (e.g. viewport resize). */
  const needsRebuildAfterReturnRef = useRef(false);
  /** True while a cancelled card is animating back before a deferred geometry rebuild. */
  const isReturningRef = useRef(false);
  /** Height at which the currently retained card sprites were drawn. */
  const drawnCardHeightRef = useRef(0);
  /** The hand those sprites show. It lags behind `hand` while new textures load. */
  const drawnHandRef = useRef<readonly CardId[]>([]);
  const epochRef = useRef<number | null>(epoch ?? null);
  const renderedEpochRef = useRef<number | null>(null);
  const viewModeRef = useRef<HandViewMode>(viewMode);
  const isActiveRef = useRef(isActive);
  const drawnCardSizeRef = useRef({ width: 0, height: 0 });

  const handleTeardown = useCallback(() => {
    cardContainersRef.current.clear();
    needsRebuildAfterReturnRef.current = false;
    isReturningRef.current = false;
  }, []);

  const {
    app,
    overlayLayer,
    isReady: isAppReady,
    rootContainerRef: handContainerRef,
    animManagerRef: animationManagerRef,
    isDestroyedRef,
  } = usePixiOverlay({
    label: "floating-hand",
    zIndex: PIXI_Z_INDEX.HAND,
    sortableChildren: true,
    interactive: false,
    initialVisible: false,
    onTeardown: handleTeardown,
  });

  const combatEnemyBottomY = useCombatEnemyControlsBottom(inCombat);
  const parleyTrayBottomY = useSiteParleyBottom(isParleying && !inCombat);
  const viewport = useViewport();
  /** Bumped to redraw the hand once a staged card has left it. */
  const [rebuildCount, setRebuildCount] = useState(0);

  const cardCount = hand.length;

  const card = useMemo(() => {
    const height = Math.round(viewport.height * CARD_FAN_BASE_SCALE);
    return { height, width: Math.round(height * CARD_ASPECT) };
  }, [viewport.height]);

  useEffect(() => {
    epochRef.current = epoch ?? null;
    viewModeRef.current = viewMode;
    isActiveRef.current = isActive;
  }, [epoch, viewMode, isActive]);

  const focusBottomClearance = useMemo(() => {
    if (viewMode !== "focus" || typeof document === "undefined") return undefined;
    let maxHeight = 0;
    for (const selector of [".hero-mat", ".hero-mat__tabs", ".turn-plate", ".activity-feed__toggle"]) {
      const el = document.querySelector(selector);
      if (!el) continue;
      const rect = el.getBoundingClientRect();
      if (rect.height > 0 && rect.top < viewport.height) {
        maxHeight = Math.max(maxHeight, Math.ceil(viewport.height - rect.top + 14));
      }
    }
    return maxHeight > 0 ? maxHeight : undefined;
  }, [viewMode, viewport.height]);

  const playableIndices = useMemo(() => new Set(playableCards.keys()), [playableCards]);
  const compaction = useMemo(
    () => computeHandCompaction(hand, playableIndices, viewMode),
    [hand, playableIndices, viewMode],
  );

  const restPoses = useMemo(
    () => getCompactedRestPoses(hand, compaction, card.width, viewMode, viewport, card.height),
    [hand, compaction, card.width, card.height, viewMode, viewport],
  );

  // Tuck the fanned hand softly downward while a right-docked scouting panel (e.g. SitePanel)
  // is open on tighter screens so cards are never chopped mid-face across the panel border.
  const isTuckedForPanel = hasDismissiblePanel && !inCombat && viewMode === "ready";

  const placement = useMemo(() => {
    const base = getHandPlacement(
      viewMode,
      viewport,
      getHandWidth(compaction.primaryIndices.length, card.width, viewMode, viewport, card.height),
      card.height,
      focusBottomClearance,
    );
    if (!isTuckedForPanel) return base;
    return {
      ...base,
      y: base.y + Math.round(card.height * 0.42),
    };
  }, [viewMode, viewport, compaction.primaryIndices.length, card, focusBottomClearance, isTuckedForPanel]);

  const raisedPoses = useMemo(() => {
    const minTopY =
      inCombat && combatEnemyBottomY !== null
        ? combatEnemyBottomY + 6
        : isParleying && parleyTrayBottomY !== null
          ? parleyTrayBottomY + 6
          : undefined;
    return restPoses.map((pose) =>
      getRaisedPose(
        pose,
        placement,
        viewport,
        card,
        minTopY !== undefined ? { minTopY } : undefined,
      ),
    );
  }, [restPoses, placement, viewport, card, inCombat, combatEnemyBottomY, isParleying, parleyTrayBottomY]);

  const poseCard = useCallback(
    (index: number, pose: Partial<CardPose> & { readonly alpha?: number }, durationMs: number, onComplete?: () => void) => {
      const container = cardContainersRef.current.get(index);
      if (!container || container.destroyed) return;
      animationManagerRef.current?.animate(`hand-card-${index}`, container, {
        endX: pose.x,
        endY: pose.y,
        endScale: pose.scale,
        endRotation: pose.rotation,
        endAlpha: pose.alpha,
        duration: animationDuration(durationMs),
        easing: Easing.easeOutCubic,
        onComplete,
      });
    },
    [animationManagerRef]
  );

  const hoverPoseStateRef = useRef({
    cardCount,
    compaction,
    raisedPoses,
    restPoses,
  });
  useLayoutEffect(() => {
    hoverPoseStateRef.current = {
      cardCount,
      compaction,
      raisedPoses,
      restPoses,
    };
  }, [cardCount, compaction, raisedPoses, restPoses]);

  /** Imperatively animate hovered/settled cards on the Pixi layer with zero React re-renders. */
  const applyHoverAnimations = useCallback(
    (nextHovered: number | null) => {
      if (stagedIndexRef.current !== null || isReturningRef.current) return;
      const {
        cardCount: count,
        compaction: comp,
        raisedPoses: raised,
        restPoses: rest,
      } = hoverPoseStateRef.current;
      const hoverMs = hoverAnimationDuration(HOVER_DURATION_MS);
      const animManager = animationManagerRef.current;
      cardContainersRef.current.forEach((container, index) => {
        const isStackedWound = comp.isCompacted && comp.stackedIndices.has(index);
        container.zIndex = isStackedWound ? -10 - index : calculateZIndex(index, count, topIndexRef.current);
        const pose = !isStackedWound && index === nextHovered ? raised[index] : rest[index];
        if (!pose) return;
        // Skip scheduling no-op tweens on cards already resting at their exact pose.
        if (isAtPose(container, pose) && !animManager?.isAnimating(`hand-card-${index}`)) {
          return;
        }
        poseCard(index, pose, hoverMs);
      });
      handContainerRef.current?.sortChildren();
    },
    [poseCard, handContainerRef, animationManagerRef],
  );

  const sidewaysPreviewStateRef = useRef({ hand, playableCards, viewport, inCombat });
  useLayoutEffect(() => {
    sidewaysPreviewStateRef.current = { hand, playableCards, viewport, inCombat };
  }, [hand, playableCards, viewport, inCombat]);

  const hoverCard = useCallback(
    (index: number | null) => {
      if (hoveredIndexRef.current === index) return;
      if (hoveredIndexRef.current === null) playSound("cardHover");
      hoveredIndexRef.current = index;
      if (index !== null) {
        topIndexRef.current = index;
        // Pre-crop the sideways preview thumbnail off-main-thread while the player hovers
        // a sideways-playable card so clicking to stage it blits synchronously on frame 0 in ~0.1ms.
        const {
          hand: currentHand,
          playableCards: currentPlayable,
          viewport: vp,
          inCombat: combat,
        } = sidewaysPreviewStateRef.current;
        const hoveredCardId = currentPlayable.get(index)?.canPlaySideways
          ? currentHand[index]
          : undefined;
        const spriteData = hoveredCardId ? getCardSpriteData(hoveredCardId) : null;
        const warmedSource = spriteData ? getWarmedSheetSource(spriteData.src) : null;
        if (spriteData && warmedSource) {
          const inset = getInsetSpriteSourceRect(spriteData);
          const stageHeight = getCardStageRect(vp, { inCombat: combat }).height;
          const sidewaysHeight = Math.round(stageHeight * 0.3);
          const displayWidth = Math.round(sidewaysHeight * (inset.aspectRatio || CARD_ASPECT));
          void requestCroppedSprite(
            warmedSource,
            inset.sx,
            inset.sy,
            inset.sw,
            inset.sh,
            displayWidth,
            sidewaysHeight,
          );
        }
      }
      applyHoverAnimations(index);
      onHoverChange?.(index);
    },
    [applyHoverAnimations, onHoverChange],
  );

  useEffect(() => {
    return () => {
      onHoverChange?.(null);
    };
  }, [onHoverChange]);

  // Place the hand for the current view, sliding there when the view changes.
  useEffect(() => {
    const handContainer = handContainerRef.current;
    // The board may already have torn down the canvas this container was on.
    if (!handContainer || handContainer.destroyed) return;

    const isViewChange =
      prevViewModeRef.current !== viewMode || prevPanelTuckRef.current !== isTuckedForPanel;
    prevViewModeRef.current = viewMode;
    prevPanelTuckRef.current = isTuckedForPanel;
    handContainer.visible = isActive && placement.visible;

    const animManager = animationManagerRef.current;
    if (isViewChange && handContainer.visible && animManager) {
      animManager.animate("hand-view-mode", handContainer, {
        endX: placement.x,
        endY: placement.y,
        endScale: placement.scale,
        duration: animationDuration(VIEW_MODE_TRANSITION_MS),
        easing: Easing.easeOutCubic,
      });
    } else {
      animManager?.cancel("hand-view-mode");
      handContainer.position.set(placement.x, placement.y);
      handContainer.scale.set(placement.scale);
    }
  }, [app, overlayLayer, isAppReady, handContainerRef, animationManagerRef, isActive, viewMode, isTuckedForPanel, placement]);

  // Draw the cards.
  useEffect(() => {
    const handContainer = handContainerRef.current;
    if (!handContainer || handContainer.destroyed || !isAppReady) return;
    let isStale = false;

    const drawCards = async () => {
      if (stagedIndexRef.current !== null) {
        needsRebuildAfterReturnRef.current = true;
        return;
      }
      const textures = await Promise.all(hand.map((cardId) => getCardTexture(cardId)));
      if (isStale || isDestroyedRef.current || handContainer.destroyed) return;
      // A staged card belongs to the stage until its play resolves.
      if (stagedIndexRef.current !== null) {
        needsRebuildAfterReturnRef.current = true;
        return;
      }
      needsRebuildAfterReturnRef.current = false;
      isReturningRef.current = false;
      drawnCardHeightRef.current = card.height;
      drawnCardSizeRef.current = card;
      drawnHandRef.current = hand;
      renderedEpochRef.current = epochRef.current;

      for (const child of handContainer.removeChildren()) child.destroy({ children: true });
      cardContainersRef.current.clear();

      const computeCardZIndex = (index: number) => {
        if (compaction.isCompacted && compaction.stackedIndices.has(index)) {
          return -10 - index;
        }
        return calculateZIndex(index, hand.length, topIndexRef.current);
      };

      hand.forEach((cardId, index) => {
        const rest = restPoses[index];
        const raised = raisedPoses[index];
        if (!rest || !raised) return;
        const isPlayable = playableCards.has(index);
        const isStackedWound = compaction.isCompacted && compaction.stackedIndices.has(index);
        const parleyMode = isParleying ? parleyCardModes?.get(index) : undefined;
        const isParleyDirect = parleyMode === "direct";
        const edgeWidth = isParleyDirect ? PARLEY_DIRECT_EDGE_WIDTH : CARD_EDGE_WIDTH;

        const cardContainer = new Container();
        cardContainer.pivot.set(card.width / 2, card.height);
        cardContainer.eventMode = "none";
        cardContainer.zIndex = computeCardZIndex(index);
        applyPose(cardContainer, !isStackedWound && hoveredIndexRef.current === index ? raised : rest);

        const radius = card.width * 0.045;
        // Combine drop shadow and card edge into a single Graphics node (halves hand Graphics draw calls).
        const frame = new Graphics();
        frame.roundRect(
          -edgeWidth - 3,
          -edgeWidth + 3,
          card.width + edgeWidth * 2,
          card.height + edgeWidth * 2,
          radius + edgeWidth
        );
        frame.fill({ color: 0x050810, alpha: isStackedWound ? 0.24 : 0.36 });
        frame.roundRect(
          -edgeWidth,
          -edgeWidth,
          card.width + edgeWidth * 2,
          card.height + edgeWidth * 2,
          radius + edgeWidth
        );
        frame.fill({
          color: isParleyDirect
            ? PARLEY_DIRECT_EDGE_COLOR
            : isPlayable
              ? PLAYABLE_EDGE_COLOR
              : IDLE_EDGE_COLOR,
        });
        cardContainer.addChild(frame);

        const sprite = new Sprite(textures[index] ?? getPlaceholderTexture());
        sprite.width = card.width;
        sprite.height = card.height;
        if (!isPlayable && cardId !== CARD_WOUND) sprite.tint = IDLE_CARD_TINT;
        if (isStackedWound) sprite.tint = 0xbfc6d4;
        cardContainer.addChild(sprite);

        if (parleyMode && !isStackedWound) {
          const badge = new Container();
          badge.label = "parley-card-badge";
          const isDirect = parleyMode === "direct";
          const label = new Text({
            text: isDirect ? "Play" : "+1 Infl",
            style: {
              fontFamily: PIXI_FONT_UI,
              fontSize: Math.max(12, Math.min(13, Math.round(card.width * 0.095))),
              fontWeight: "700",
              fill: PARLEY_PILL_TEXT,
            },
            resolution: Math.max(window.devicePixelRatio ?? 1, 2),
          });
          label.anchor.set(0.5);
          const padX = 6;
          const badgeW = Math.min(card.width - 10, Math.ceil(label.width) + padX * 2);
          const badgeH = Math.max(19, Math.ceil(label.height) + 4);
          const pill = new Graphics();
          pill.roundRect(-badgeW / 2, -badgeH / 2, badgeW, badgeH, 5);
          pill.fill({ color: PARLEY_PILL_BG, alpha: 0.96 });
          pill.stroke({
            color: isDirect ? PARLEY_DIRECT_EDGE_COLOR : PARLEY_SIDEWAYS_EDGE,
            width: isDirect ? 1.4 : 1.1,
          });
          if (label.width > badgeW - 8) {
            label.scale.set((badgeW - 8) / label.width);
          }
          badge.addChild(pill, label);
          // Straddle the top frame edge so printed card artwork and mana gems remain unobstructed.
          badge.position.set(card.width / 2, badgeH / 2 - 4);
          cardContainer.addChild(badge);
        }

        if (compaction.isCompacted && compaction.anchorIndex === index) {
          const badge = new Container();
          badge.label = "hand-wound-stack-badge";
          const label = new Text({
            text: `Wounds ×${compaction.woundCount}`,
            style: {
              fontFamily: PIXI_FONT_UI,
              fontSize: Math.max(12, Math.round(card.width * 0.115)),
              fontWeight: "700",
              fill: WOUND_BADGE_TEXT,
            },
            resolution: Math.max(window.devicePixelRatio ?? 1, 2),
          });
          label.anchor.set(0.5);
          const padX = 8;
          const badgeW = Math.min(card.width - 8, Math.ceil(label.width) + padX * 2);
          const badgeH = Math.max(20, Math.ceil(label.height) + 6);
          const pill = new Graphics();
          pill.roundRect(-badgeW / 2, -badgeH / 2, badgeW, badgeH, badgeH / 2);
          pill.fill({ color: WOUND_BADGE_BG, alpha: 0.96 });
          pill.stroke({ color: WOUND_BADGE_EDGE, width: 1.4 });
          if (label.width > badgeW - 10) {
            label.scale.set((badgeW - 10) / label.width);
          }
          badge.addChild(pill, label);
          badge.position.set(card.width / 2, badgeH / 2 + 6);
          cardContainer.addChild(badge);
        }

        handContainer.addChild(cardContainer);
        cardContainersRef.current.set(index, cardContainer);
      });
      handContainer.sortChildren();
    };

    void drawCards();
    return () => {
      isStale = true;
    };
  }, [app, overlayLayer, hand, compaction, restPoses, raisedPoses, card, isAppReady, handContainerRef, isDestroyedRef, playableCards, isParleying, parleyCardModes, rebuildCount]);

  // Re-sync hover poses if card geometry changes while a card is already hovered.
  useEffect(() => {
    if (hoveredIndexRef.current === null) return;
    applyHoverAnimations(hoveredIndexRef.current);
  }, [cardCount, compaction, raisedPoses, restPoses, applyHoverAnimations]);

  // The stage gave the card back: return it to the fan and lift the rest of the hand.
  useEffect(() => {
    const returnedIndex = prevSelectedIndexRef.current;
    const wasSelected = returnedIndex !== null;
    prevSelectedIndexRef.current = selectedIndex;

    const handContainer = handContainerRef.current;
    if (handContainer && !handContainer.destroyed) {
      handContainer.zIndex = selectedIndex !== null ? PIXI_Z_INDEX.HAND_ACTIVE : PIXI_Z_INDEX.HAND;
      overlayLayer?.sortChildren();
    }

    const isBeingPlayed =
      cardInteractionState.type === CARD_INTERACTION_STATE_COMPLETING || cardInteractionState.type === CARD_INTERACTION_STATE_EFFECT_CHOICE;
    if (!wasSelected || selectedIndex !== null || isBeingPlayed) return;

    stagedIndexRef.current = null;
    topIndexRef.current = null;
    const shouldRebuild = needsRebuildAfterReturnRef.current;
    needsRebuildAfterReturnRef.current = false;
    const triggerRebuild = shouldRebuild
      ? () => {
          isReturningRef.current = false;
          setRebuildCount((count) => count + 1);
        }
      : undefined;
    const returnedContainer = cardContainersRef.current.get(returnedIndex);
    const canAttachOnReturn =
      triggerRebuild !== undefined &&
      returnedContainer !== undefined &&
      !returnedContainer.destroyed &&
      animationManagerRef.current !== null;
    if (canAttachOnReturn) {
      isReturningRef.current = true;
    }
    hoverCard(null);
    let rebuildAttached = false;
    restPoses.forEach((pose, index) => {
      const container = cardContainersRef.current.get(index);
      if (container && !container.destroyed) {
        container.zIndex = calculateZIndex(index, cardCount, topIndexRef.current);
        const badge = container.getChildByLabel("parley-card-badge");
        if (badge) badge.visible = true;
      }
      const onComplete = canAttachOnReturn && index === returnedIndex ? triggerRebuild : undefined;
      if (onComplete) rebuildAttached = true;
      poseCard(index, pose, CARD_RETURN_DURATION_MS, onComplete);
    });
    handContainer?.sortChildren();
    if (triggerRebuild && !rebuildAttached) {
      triggerRebuild();
    }
  }, [selectedIndex, cardCount, restPoses, cardInteractionState.type, overlayLayer, poseCard, hoverCard, handContainerRef, animationManagerRef]);

  // The card was played: hand it over to the stage, or redraw the hand without it.
  useEffect(() => {
    const stagedIndex = stagedIndexRef.current;
    if (stagedIndex === null) return;

    const releaseStagedCard = () => {
      stagedIndexRef.current = null;
      needsRebuildAfterReturnRef.current = false;
      topIndexRef.current = null;
      hoverCard(null);
      setRebuildCount((count) => count + 1);
    };

    if (cardInteractionState.type === CARD_INTERACTION_STATE_EFFECT_CHOICE) {
      poseCard(stagedIndex, { alpha: 0 }, CARD_HANDOVER_DURATION_MS, releaseStagedCard);
    } else if (cardInteractionState.type === CARD_INTERACTION_STATE_IDLE && selectedIndex === null) {
      releaseStagedCard();
    }
  }, [cardInteractionState.type, selectedIndex, poseCard, hoverCard]);

  /** Pick a card up: it flies to the stage while the rest of the hand sinks out of the way. */
  const stageCard = useCallback((index: number): boolean => {
    const handContainer = handContainerRef.current;
    const container = cardContainersRef.current.get(index);
    if (!handContainer || handContainer.destroyed || !container || container.destroyed || !playableCards.has(index)) {
      return false;
    }
    if (drawnHandRef.current[index] !== hand[index]) return false;

    if (isReturningRef.current) {
      isReturningRef.current = false;
      needsRebuildAfterReturnRef.current = true;
    }
    stagedIndexRef.current = index;
    aimedFromRef.current = placement;
    const stage = getCardStageRect(viewport, { inCombat });
    const spriteHeight = drawnCardHeightRef.current || card.height;

    container.zIndex = STAGED_CARD_Z_INDEX;
    const parleyBadge = container.getChildByLabel("parley-card-badge");
    if (parleyBadge) parleyBadge.visible = false;
    handContainer.sortChildren();
    poseCard(
      index,
      {
        x: (stage.left + stage.width / 2 - placement.x) / placement.scale,
        y: (stage.top + stage.height - placement.y) / placement.scale,
        scale: stage.height / (spriteHeight * placement.scale),
        rotation: 0,
      },
      CARD_TO_STAGE_DURATION_MS
    );
    restPoses.forEach((pose, otherIndex) => {
      if (otherIndex === index) return;
      poseCard(otherIndex, { ...pose, y: pose.y + spriteHeight * LOWERED_HAND_SHARE }, CARD_TO_STAGE_DURATION_MS);
    });

    onCardClick({ index });
    return true;
  }, [hand, playableCards, viewport, inCombat, placement, card, restPoses, poseCard, onCardClick, handContainerRef]);

  // Keep a staged card aligned with the DOM stage if the viewport resizes while it is held up.
  useEffect(() => {
    const stagedIndex = stagedIndexRef.current;
    if (stagedIndex === null || cardInteractionState.type === CARD_INTERACTION_STATE_EFFECT_CHOICE) return;
    // Opening the card's menu brings us here too, while it is still flying up.
    if (aimedFromRef.current === placement) return;
    const container = cardContainersRef.current.get(stagedIndex);
    if (!container || container.destroyed) return;
    aimedFromRef.current = placement;
    const stage = getCardStageRect(viewport, { inCombat });
    const spriteHeight = drawnCardHeightRef.current || card.height;
    animationManagerRef.current?.cancel(`hand-card-${stagedIndex}`);
    applyPose(container, {
      x: (stage.left + stage.width / 2 - placement.x) / placement.scale,
      y: (stage.top + stage.height - placement.y) / placement.scale,
      scale: stage.height / (spriteHeight * placement.scale),
      rotation: 0,
    });
  }, [viewport, inCombat, placement, card.height, cardInteractionState.type, animationManagerRef]);

  const canvasRectRef = useRef<DOMRect | null>(null);
  const zOrderCacheRef = useRef<{
    cardCount: number;
    topIndex: number | null;
    zOrder: number[];
  } | null>(null);

  useEffect(() => {
    const canvas = app?.canvas;
    if (!canvas) {
      canvasRectRef.current = null;
      return;
    }
    const updateRect = () => {
      canvasRectRef.current = canvas.getBoundingClientRect();
    };
    updateRect();
    const stopObserving = observeElementsResize([canvas], updateRect);
    window.addEventListener("resize", updateRect, { passive: true });
    window.addEventListener("scroll", updateRect, { passive: true, capture: true });
    return () => {
      stopObserving();
      window.removeEventListener("resize", updateRect);
      window.removeEventListener("scroll", updateRect, true);
    };
  }, [app]);

  const getZOrder = useCallback((): readonly number[] => {
    const topIndex = topIndexRef.current;
    let cached = zOrderCacheRef.current;
    if (!cached || cached.cardCount !== restPoses.length || cached.topIndex !== topIndex) {
      cached = {
        cardCount: restPoses.length,
        topIndex,
        zOrder: restPoses.map((_, index) =>
          compaction.isCompacted && compaction.stackedIndices.has(index)
            ? -10 - index
            : calculateZIndex(index, restPoses.length, topIndex),
        ),
      };
      zOrderCacheRef.current = cached;
    }
    return cached.zOrder;
  }, [restPoses, compaction]);

  const toCanvasPoint = useCallback((clientX: number, clientY: number) => {
    const canvas = app?.canvas;
    if (!canvas || !app?.screen) {
      return { x: clientX, y: clientY };
    }
    const rect = canvasRectRef.current ?? canvas.getBoundingClientRect();
    canvasRectRef.current = rect;
    return viewportPointToCanvasPoint(rect, app.screen, clientX, clientY);
  }, [app]);

  /** The card under a screen position, or null. Keeps the raised card hovered over its upper face and wings. */
  const findCardAt = useCallback((clientX: number, clientY: number): number | null => {
    if (restPoses.length === 0) return null;
    const canvasPoint = toCanvasPoint(clientX, clientY);
    const point = { x: (canvasPoint.x - placement.x) / placement.scale, y: (canvasPoint.y - placement.y) / placement.scale };
    const hit = findHoveredCardIndex(point, restPoses, raisedPoses, hoveredIndexRef.current, getZOrder(), card);
    if (hit !== null && compaction.isCompacted && compaction.stackedIndices.has(hit)) {
      return compaction.anchorIndex;
    }
    return hit;
  }, [toCanvasPoint, placement, restPoses, raisedPoses, getZOrder, card, compaction]);

  /** The card visibly under a click, testing each card's rendered pose in depth order. */
  const findClickedCardAt = useCallback((clientX: number, clientY: number): number | null => {
    const canvasPoint = toCanvasPoint(clientX, clientY);
    const point = { x: (canvasPoint.x - placement.x) / placement.scale, y: (canvasPoint.y - placement.y) / placement.scale };
    return findClickedCardIndex(point, restPoses, raisedPoses, hoveredIndexRef.current, getZOrder(), card);
  }, [toCanvasPoint, placement, restPoses, raisedPoses, getZOrder, card]);

  useEffect(() => {
    if (!IS_E2E_BRIDGE_ENABLED) return;
    return registerE2EHandProvider(() => {
      const rect = app?.canvas?.getBoundingClientRect();
      const screen = app?.screen;
      const currentCard = drawnCardSizeRef.current;
      const rawCards = Array.from(cardContainersRef.current.entries())
        .filter(([, container]) => !container.destroyed)
        .map(([originalIndex, container]) => {
          const toViewport = (lx: number, ly: number) => {
            const globalPt = container.toGlobal({ x: lx, y: ly });
            return rect && screen
              ? canvasPointToViewportPoint(rect, screen, globalPt.x, globalPt.y)
              : { x: globalPt.x, y: globalPt.y };
          };
          const corners = [
            toViewport(0, 0),
            toViewport(currentCard.width, 0),
            toViewport(currentCard.width, currentCard.height),
            toViewport(0, currentCard.height),
          ];
          const xs = corners.map((p) => p.x);
          const ys = corners.map((p) => p.y);
          const left = Math.min(...xs);
          const top = Math.min(...ys);
          const right = Math.max(...xs);
          const bottom = Math.max(...ys);
          return {
            originalIndex,
            cardId: drawnHandRef.current[originalIndex] ?? "",
            viewportPoint: toViewport(currentCard.width / 2, currentCard.height / 2),
            bounds: { left, top, width: right - left, height: bottom - top },
          };
        });
      const visibleOrder = [...rawCards].sort((a, b) => a.viewportPoint.x - b.viewportPoint.x);
      const visibleIndexByOriginal = new Map(
        visibleOrder.map((entry, visibleIndex) => [entry.originalIndex, visibleIndex])
      );
      return {
        renderedEpoch: renderedEpochRef.current,
        isActive: isActiveRef.current,
        viewMode: viewModeRef.current,
        isSettling: (animationManagerRef.current?.activeCount ?? 0) > 0,
        hoveredIndex: hoveredIndexRef.current,
        cards: rawCards.map((entry) => ({
          ...entry,
          visibleIndex: visibleIndexByOriginal.get(entry.originalIndex) ?? entry.originalIndex,
        })),
      };
    });
  }, [app, animationManagerRef]);

  const ignoresPointer = shouldIgnoreHandClick({
    viewMode,
    isActive,
    isOverlayActive,
    inCombat,
    cardInteractionType: cardInteractionState.type,
  });

  useEffect(() => {
    if (!ignoresPointer) return;
    if (hoveredIndexRef.current !== null) {
      hoveredIndexRef.current = null;
      onHoverChange?.(null);
    }
  }, [ignoresPointer, onHoverChange]);

  useEffect(() => {
    if (!isAppReady || ignoresPointer) return;

    const isOverControl = (event: MouseEvent) =>
      event.target instanceof Element && event.target.closest(INTERACTIVE_SELECTOR) !== null;

    const handleMouseMove = (event: MouseEvent) => {
      hoverCard(isOverControl(event) ? null : findCardAt(event.clientX, event.clientY));
    };

    const handleClick = (event: MouseEvent) => {
      if (isOverControl(event)) return;
      const index = findClickedCardAt(event.clientX, event.clientY);
      if (index === null || !playableCards.has(index)) return;
      if (!stageCard(index)) return;
      event.stopPropagation();
      event.preventDefault();
    };

    document.addEventListener("mousemove", handleMouseMove);
    // Capture, so a click on a card never reaches the map beneath it.
    document.addEventListener("click", handleClick, true);
    return () => {
      document.removeEventListener("mousemove", handleMouseMove);
      document.removeEventListener("click", handleClick, true);
    };
  }, [isAppReady, ignoresPointer, findCardAt, findClickedCardAt, hoverCard, stageCard, playableCards]);

  // These buttons leave while a card is held up, and the keyboard with them.
  const handRef = useRef<HTMLDivElement>(null);
  const cardFromKeyboard = useRef<{ readonly cardId: CardId; readonly index: number } | null>(null);
  const suppressFocusHoverRef = useRef(false);
  useEffect(() => {
    const handlePointerDismiss = () => {
      cardFromKeyboard.current = null;
      topIndexRef.current = null;
      hoverCard(null);
    };
    window.addEventListener(CARD_STAGE_POINTER_DISMISS_EVENT, handlePointerDismiss);
    return () => window.removeEventListener(CARD_STAGE_POINTER_DISMISS_EVENT, handlePointerDismiss);
  }, [hoverCard]);
  useEffect(() => {
    if (ignoresPointer || !cardFromKeyboard.current) return;
    const { cardId, index } = cardFromKeyboard.current;
    cardFromKeyboard.current = null;
    // Never yank focus back (which raises the hovered card) when CardStage yielded to another dialog.
    const active = typeof document !== "undefined" ? document.activeElement : null;
    const inEnemyDetail = typeof document !== "undefined" && document.querySelector(".enemy-detail-panel") !== null;
    if (inEnemyDetail || (active && active !== document.body && !handRef.current?.contains(active))) {
      hoverCard(null);
      return;
    }
    const exact = handRef.current?.querySelector<HTMLElement>(
      `[data-card-id="${cardId}"][data-card-index="${index}"]`
    );
    const fallback = handRef.current?.querySelector<HTMLElement>(`[data-card-id="${cardId}"]`);
    // Restore keyboard focus cleanly after CardStage Escape without leaving the card stuck raised.
    suppressFocusHoverRef.current = true;
    (exact ?? fallback ?? handRef.current)?.focus();
    suppressFocusHoverRef.current = false;
  }, [ignoresPointer, hoverCard]);

  if (ignoresPointer) return null;

  return (
    <div className="visually-hidden" role="group" aria-label="Your hand" ref={handRef} tabIndex={-1}>
      {hand.map((cardId, index) =>
        playableCards.has(index) ? (
          <button
            // Two copies of a card are told apart by their place in the hand.
            key={`${cardId}-${index}`}
            type="button"
            onFocus={(event) => {
              if (suppressFocusHoverRef.current) return;
              if (event.currentTarget.matches(":focus-visible")) {
                hoverCard(index);
              }
            }}
            onBlur={() => hoverCard(null)}
            onClick={() => {
              if (stageCard(index)) {
                cardFromKeyboard.current = { cardId, index };
              }
            }}
            data-card-id={cardId}
            data-card-index={index}
          >
            {`Pick up ${formatEntityName(cardId)}`}
          </button>
        ) : null
      )}
    </div>
  );
});
