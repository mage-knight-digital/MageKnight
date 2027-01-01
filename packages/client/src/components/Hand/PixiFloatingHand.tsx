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
import { Container, Graphics, GraphicsContext, Sprite, Text, type Texture } from "pixi.js";
import { CARD_WOUND, formatEntityName, type PlayableCard } from "@mage-knight/shared";
import type { CardId } from "../../rust/types";
import {
  getCardBackTexture,
  getCardTexture,
  getPlaceholderTexture,
  getReadyCardBackTexture,
  getReadyCardTexture,
  getWarmedSheetSource,
} from "../../utils/pixiTextureLoader";
import { getCardSpriteData, getInsetSpriteSourceRect } from "../../utils/cardAtlas";
import { requestCroppedSprite } from "../../utils/warmedSpriteCanvas";
import { calculateZIndex, CARD_FAN_BASE_SCALE, CARD_FAN_HOVER, type CardFanViewMode } from "../../utils/cardFanLayout";
import { PIXI_FONT_UI } from "../../utils/pixiFonts";
import { playSound } from "../../utils/audioManager";
import { shouldUseHoverTilt } from "../../utils/juiceCapabilities";
import { prefersReducedMotion } from "../../utils/reducedMotion";
import { isSoftwareWebGLRenderer } from "../../utils/webglCapabilities";
import { useOptionalBoardHoverSuppression, useOverlayFlags } from "../../contexts/OverlayContext";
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
const HOVER_SOUND_THROTTLE_MS = 45;
const CARD_FLIGHT_LEAN_MAX_RAD = 0.075;
const CARD_FLIGHT_LEAN_DIST_PX = 420;
const HOVER_SHEEN_DURATION_MS = 190;
const CARD_TO_STAGE_DURATION_MS = 300;
const CARD_RETURN_DURATION_MS = 300;
const CARD_HANDOVER_DURATION_MS = 150;
/** Smooth upward glide for surviving hand cards after a staged card lands on the played mat. */
export const CARD_LIFT_AFTER_PLAY_DURATION_MS = 240;
/** While a card is held up, the rest of the hand sinks by this share of its height. */
const LOWERED_HAND_SHARE = 0.5;
const STAGED_CARD_Z_INDEX = 1000;

const CARD_CORNER_RADIUS_SHARE = 0.046;
const PLAYABLE_BEVEL_WIDTH = 1.75;
const HOVER_BEVEL_WIDTH = 2.25;
const IDLE_BEVEL_WIDTH = 1.5;
const PARLEY_DIRECT_EDGE_WIDTH = 2.5;
const STAGED_BEVEL_LOCAL_WIDTH = 0.9;
const CASING_WIDTH = 1;

const CARD_FRAME_PALETTE = {
  day: {
    playableAura: 0xefc337,
    playableAuraAlpha: 0.2,
    playableRim: 0xc6a04e,
    casing: 0x121722,
    idleRim: 0x182030,
    idleTint: 0x8d97aa,
  },
  night: {
    playableAura: 0x9eb8e8,
    playableAuraAlpha: 0.24,
    playableRim: 0xa2b6d8,
    casing: 0x0a0e1a,
    idleRim: 0x0d1222,
    idleTint: 0x7f8ba6,
  },
} as const;

const ACTIVE_GOLD_RIM = 0xefc337;
const PARLEY_PILL_BG = 0x171e2c;
const PARLEY_PILL_TEXT = 0xf6f1db;
const PARLEY_SIDEWAYS_EDGE = 0x9a8150;
const WOUND_BADGE_BG = 0x7a2a31;
const WOUND_BADGE_EDGE = 0xe89c8a;
const WOUND_BADGE_TEXT = 0xfff1e6;

function isDomNight(): boolean {
  return (
    typeof document !== "undefined" &&
    document.documentElement.getAttribute("data-time-of-day") === "night"
  );
}

const MAX_HAND_FRAME_CONTEXT_CACHE = 48;
const handFrameContextCache = new Map<string, GraphicsContext>();

function getOrCreateFrameContext(
  key: string,
  build: (ctx: GraphicsContext) => void,
): GraphicsContext {
  const existing = handFrameContextCache.get(key);
  if (existing) {
    // Refresh LRU order
    handFrameContextCache.delete(key);
    handFrameContextCache.set(key, existing);
    return existing;
  }
  if (handFrameContextCache.size >= MAX_HAND_FRAME_CONTEXT_CACHE) {
    const oldestKey = handFrameContextCache.keys().next().value;
    if (oldestKey !== undefined) {
      const oldest = handFrameContextCache.get(oldestKey);
      handFrameContextCache.delete(oldestKey);
      oldest?.destroy();
    }
  }
  const ctx = new GraphicsContext();
  build(ctx);
  handFrameContextCache.set(key, ctx);
  return ctx;
}

const MAX_HAND_SHEEN_CONTEXT_CACHE = 16;
const handSheenContextCache = new Map<string, GraphicsContext>();

function getOrCreateSheenContext(width: number, height: number): GraphicsContext {
  const key = `${width}|${height}`;
  const existing = handSheenContextCache.get(key);
  if (existing) {
    handSheenContextCache.delete(key);
    handSheenContextCache.set(key, existing);
    return existing;
  }
  if (handSheenContextCache.size >= MAX_HAND_SHEEN_CONTEXT_CACHE) {
    const oldestKey = handSheenContextCache.keys().next().value;
    if (oldestKey !== undefined) {
      const oldest = handSheenContextCache.get(oldestKey);
      handSheenContextCache.delete(oldestKey);
      oldest?.destroy();
    }
  }
  const radius = width * CARD_CORNER_RADIUS_SHARE;
  const stripWidth = width * 0.28;
  const skewX = width * 0.14;
  const topY = radius;
  const botY = Math.max(topY + 4, height - radius);
  const ctx = new GraphicsContext();
  ctx.poly([skewX, topY, skewX + stripWidth, topY, stripWidth, botY, 0, botY], true);
  ctx.fill({ color: 0xffffff, alpha: 0.18 });
  handSheenContextCache.set(key, ctx);
  return ctx;
}

/** Dispose shared hand-card GraphicsContexts (useful for tests & session teardown). */
export function disposeHandFrameContexts(): void {
  for (const ctx of handFrameContextCache.values()) {
    ctx.destroy();
  }
  handFrameContextCache.clear();
  for (const ctx of handSheenContextCache.values()) {
    ctx.destroy();
  }
  handSheenContextCache.clear();
}

/** Current cached shared hand-card GraphicsContext count (for diagnostics & tests). */
export function getHandFrameContextCacheSize(): number {
  return handFrameContextCache.size;
}

/** Draw grounding shadow + burnished brass/silver bevel framing using shared GraphicsContexts. */
function buildHandCardFrames(params: {
  readonly width: number;
  readonly height: number;
  readonly isPlayable: boolean;
  readonly isParleyDirect: boolean;
  readonly isStackedWound: boolean;
  readonly isNight: boolean;
}): {
  readonly restFrame: Graphics;
  readonly hoverFrame: Graphics | null;
  readonly stagedFrame: Graphics | null;
} {
  const { width, height, isPlayable, isParleyDirect, isStackedWound, isNight } = params;
  const radius = width * CARD_CORNER_RADIUS_SHARE;
  const palette = isNight ? CARD_FRAME_PALETTE.night : CARD_FRAME_PALETTE.day;
  const themeTag = isNight ? "n" : "d";
  const restVariant = isParleyDirect
    ? "parley"
    : isPlayable
      ? "playable"
      : isStackedWound
        ? "stacked"
        : "idle";

  const restCtx = getOrCreateFrameContext(
    `rest|${width}|${height}|${restVariant}|${themeTag}`,
    (g) => {
      if (isParleyDirect) {
        g.roundRect(-2, 4, width + 4, height + 4, radius + 2);
        g.fill({ color: 0x050810, alpha: 0.48 });
        g.roundRect(-5, -5, width + 10, height + 10, radius + 5);
        g.fill({ color: ACTIVE_GOLD_RIM, alpha: 0.3 });
        const outer = PARLEY_DIRECT_EDGE_WIDTH + CASING_WIDTH;
        g.roundRect(-outer, -outer, width + outer * 2, height + outer * 2, radius + outer);
        g.fill({ color: palette.casing });
        g.roundRect(
          -PARLEY_DIRECT_EDGE_WIDTH,
          -PARLEY_DIRECT_EDGE_WIDTH,
          width + PARLEY_DIRECT_EDGE_WIDTH * 2,
          height + PARLEY_DIRECT_EDGE_WIDTH * 2,
          radius + PARLEY_DIRECT_EDGE_WIDTH,
        );
        g.fill({ color: ACTIVE_GOLD_RIM });
      } else if (isPlayable) {
        g.roundRect(-2, 4, width + 4, height + 4, radius + 2);
        g.fill({ color: 0x050810, alpha: 0.48 });
        const aura = PLAYABLE_BEVEL_WIDTH + 2.5;
        g.roundRect(-aura, -aura, width + aura * 2, height + aura * 2, radius + aura);
        g.fill({ color: palette.playableAura, alpha: palette.playableAuraAlpha });
        const outer = PLAYABLE_BEVEL_WIDTH + CASING_WIDTH;
        g.roundRect(-outer, -outer, width + outer * 2, height + outer * 2, radius + outer);
        g.fill({ color: palette.casing });
        g.roundRect(
          -PLAYABLE_BEVEL_WIDTH,
          -PLAYABLE_BEVEL_WIDTH,
          width + PLAYABLE_BEVEL_WIDTH * 2,
          height + PLAYABLE_BEVEL_WIDTH * 2,
          radius + PLAYABLE_BEVEL_WIDTH,
        );
        g.fill({ color: palette.playableRim });
      } else {
        g.roundRect(-2, 3, width + 4, height + 4, radius + 2);
        g.fill({ color: 0x050810, alpha: isStackedWound ? 0.24 : 0.36 });
        g.roundRect(
          -IDLE_BEVEL_WIDTH,
          -IDLE_BEVEL_WIDTH,
          width + IDLE_BEVEL_WIDTH * 2,
          height + IDLE_BEVEL_WIDTH * 2,
          radius + IDLE_BEVEL_WIDTH,
        );
        g.fill({ color: palette.idleRim });
      }
    },
  );
  const restFrame = new Graphics(restCtx);
  restFrame.label = "card-frame-rest";

  let hoverFrame: Graphics | null = null;
  let stagedFrame: Graphics | null = null;
  if (isPlayable) {
    const hoverCtx = getOrCreateFrameContext(`hover|${width}|${height}|${themeTag}`, (g) => {
      g.roundRect(-2, 8, width + 4, height + 4, radius + 2);
      g.fill({ color: 0x050810, alpha: 0.56 });
      const hoverAura = HOVER_BEVEL_WIDTH + 3;
      g.roundRect(-hoverAura, -hoverAura, width + hoverAura * 2, height + hoverAura * 2, radius + hoverAura);
      g.fill({ color: ACTIVE_GOLD_RIM, alpha: 0.32 });
      const hoverOuter = HOVER_BEVEL_WIDTH + CASING_WIDTH;
      g.roundRect(
        -hoverOuter,
        -hoverOuter,
        width + hoverOuter * 2,
        height + hoverOuter * 2,
        radius + hoverOuter,
      );
      g.fill({ color: palette.casing });
      g.roundRect(
        -HOVER_BEVEL_WIDTH,
        -HOVER_BEVEL_WIDTH,
        width + HOVER_BEVEL_WIDTH * 2,
        height + HOVER_BEVEL_WIDTH * 2,
        radius + HOVER_BEVEL_WIDTH,
      );
      g.fill({ color: ACTIVE_GOLD_RIM });
    });
    hoverFrame = new Graphics(hoverCtx);
    hoverFrame.label = "card-frame-hover";
    hoverFrame.visible = false;

    const stagedCtx = getOrCreateFrameContext(`staged|${width}|${height}|${themeTag}`, (g) => {
      g.roundRect(-1.5, 3, width + 3, height + 3, radius + 1.5);
      g.fill({ color: 0x050810, alpha: 0.44 });
      const stagedOuter = STAGED_BEVEL_LOCAL_WIDTH + 0.5;
      g.roundRect(
        -stagedOuter,
        -stagedOuter,
        width + stagedOuter * 2,
        height + stagedOuter * 2,
        radius + stagedOuter,
      );
      g.fill({ color: palette.casing });
      g.roundRect(
        -STAGED_BEVEL_LOCAL_WIDTH,
        -STAGED_BEVEL_LOCAL_WIDTH,
        width + STAGED_BEVEL_LOCAL_WIDTH * 2,
        height + STAGED_BEVEL_LOCAL_WIDTH * 2,
        radius + STAGED_BEVEL_LOCAL_WIDTH,
      );
      g.fill({ color: palette.playableRim });
    });
    stagedFrame = new Graphics(stagedCtx);
    stagedFrame.label = "card-frame-staged";
    stagedFrame.visible = false;
  }

  return { restFrame, hoverFrame, stagedFrame };
}

function setCardFrameMode(
  container: Container,
  mode: "rest" | "hover" | "staged",
): void {
  const restFrame = container.getChildByLabel("card-frame-rest");
  const hoverFrame = container.getChildByLabel("card-frame-hover");
  const stagedFrame = container.getChildByLabel("card-frame-staged");
  if (!hoverFrame && !stagedFrame) return;
  if (restFrame) restFrame.visible = mode === "rest";
  if (hoverFrame) hoverFrame.visible = mode === "hover";
  if (stagedFrame) stagedFrame.visible = mode === "staged";
}

const INTERACTIVE_SELECTOR = 'button, [role="button"], input, select, a, [data-interactive="true"]';
const HAND_CARD_HOVER_SUPPRESSION_SOURCE = "hand-card-hover";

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
  /** True when the tabletop is in Night mode (shifts playable rim to moonlit silver-brass). */
  isNight?: boolean;
  /**
   * Read-only spectator card-back fan count (renders `cardBackCount` fanned `card_back.jpg`
   * backs with zero secret hand IDs and zero pointer/keyboard interaction).
   */
  cardBackCount?: number;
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
  isNight,
  cardBackCount,
  onHoverChange,
}: PixiFloatingHandProps) {
  const effectiveNight = isNight ?? isDomNight();
  const isSpectatorCardBacks = typeof cardBackCount === "number";
  const effectiveHand = useMemo<readonly CardId[]>(
    () =>
      isSpectatorCardBacks
        ? Array.from({ length: Math.max(0, cardBackCount) }, (_, idx) => `__card_back_${idx}` as CardId)
        : hand,
    [isSpectatorCardBacks, cardBackCount, hand],
  );
  const { isOverlayActive, hasDismissiblePanel } = useOverlayFlags();
  const boardHoverSuppression = useOptionalBoardHoverSuppression();
  const { state: cardInteractionState } = useCardInteraction();

  const cardContainersRef = useRef<Map<number, Container>>(new Map());
  /** The card on its way to the stage. Set before React renders, so a hand update cannot destroy it. */
  const stagedIndexRef = useRef<number | null>(null);
  const hoveredIndexRef = useRef<number | null>(null);
  const lastHoverSoundAtRef = useRef<number>(-Infinity);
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
  /** Smoothly lift surviving cards back from sunken pose after a staged card commits to PlayArea. */
  const shouldLiftRemainingAfterPlayRef = useRef(false);
  /** Height at which the currently retained card sprites were drawn. */
  const drawnCardHeightRef = useRef(0);
  /** The hand those sprites show. It lags behind `effectiveHand` while new textures load. */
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
    shouldLiftRemainingAfterPlayRef.current = false;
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

  const cardCount = effectiveHand.length;

  const card = useMemo(() => {
    const height = Math.round(viewport.height * CARD_FAN_BASE_SCALE);
    return { height, width: Math.round(height * CARD_ASPECT) };
  }, [viewport.height]);

  useLayoutEffect(() => {
    epochRef.current = epoch ?? null;
    viewModeRef.current = viewMode;
    isActiveRef.current = isActive;
    if (
      stagedIndexRef.current === null &&
      !isReturningRef.current &&
      drawnHandRef.current === effectiveHand &&
      (effectiveHand.length === 0 || cardContainersRef.current.size === effectiveHand.length)
    ) {
      renderedEpochRef.current = epochRef.current;
    }
  }, [epoch, viewMode, isActive, effectiveHand]);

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

  const playableIndicesKey = useMemo(() => {
    if (isSpectatorCardBacks || playableCards.size === 0) return "";
    return Array.from(playableCards.keys())
      .sort((a, b) => a - b)
      .join(",");
  }, [isSpectatorCardBacks, playableCards]);
  const playableIndices = useMemo(
    () =>
      playableIndicesKey
        ? new Set(playableIndicesKey.split(",").map(Number))
        : new Set<number>(),
    [playableIndicesKey],
  );
  const parleyModesKey = useMemo(() => {
    if (isSpectatorCardBacks || !isParleying || !parleyCardModes || parleyCardModes.size === 0) {
      return "";
    }
    return Array.from(parleyCardModes.entries())
      .sort((a, b) => a[0] - b[0])
      .map(([idx, mode]) => `${idx}:${mode}`)
      .join(",");
  }, [isSpectatorCardBacks, isParleying, parleyCardModes]);
  const parleyCardModesRef = useRef(parleyCardModes);
  useLayoutEffect(() => {
    parleyCardModesRef.current = parleyCardModes;
  }, [parleyCardModes]);
  const compaction = useMemo(
    () => computeHandCompaction(effectiveHand, playableIndices, viewMode),
    [effectiveHand, playableIndices, viewMode],
  );

  const restPoses = useMemo(
    () => getCompactedRestPoses(effectiveHand, compaction, card.width, viewMode, viewport, card.height),
    [effectiveHand, compaction, card.width, card.height, viewMode, viewport],
  );

  // Tuck the fanned hand softly downward and clear of right-docked scouting panels (e.g. SitePanel)
  // so rightmost cards are never sliced mid-face on 960x640 or 1024x768 viewports.
  const isTuckedForPanel = hasDismissiblePanel && !inCombat && viewMode === "ready";

  const placement = useMemo(() => {
    const handWidth = getHandWidth(compaction.primaryIndices.length, card.width, viewMode, viewport, card.height);
    const base = getHandPlacement(
      viewMode,
      viewport,
      handWidth,
      card.height,
      focusBottomClearance,
    );
    if (!isTuckedForPanel) return base;
    let shiftedX = base.x;
    if (viewport.width > 768) {
      const sitePanelWidth = Math.min(Math.max(viewport.width * 0.34, 300), 396);
      const panelLeft = viewport.width - sitePanelWidth;
      const visualHalfW = (handWidth * base.scale) / 2 + 16;
      const maxCenterX = panelLeft - visualHalfW;
      if (shiftedX > maxCenterX) {
        shiftedX = Math.max(visualHalfW + 8, maxCenterX);
      }
    }
    return {
      ...base,
      x: Math.round(shiftedX),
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
    (
      index: number,
      pose: Partial<CardPose> & { readonly alpha?: number },
      durationMs: number,
      onComplete?: () => void,
      options?: { readonly flightLean?: boolean },
    ) => {
      const container = cardContainersRef.current.get(index);
      if (!container || container.destroyed) return;
      const dx = pose.x !== undefined ? pose.x - container.x : 0;
      const flightLeanRad =
        options?.flightLean && !prefersReducedMotion() && Math.abs(dx) > 1
          ? Math.max(-1, Math.min(1, dx / CARD_FLIGHT_LEAN_DIST_PX)) * CARD_FLIGHT_LEAN_MAX_RAD
          : 0;
      animationManagerRef.current?.animate(`hand-card-${index}`, container, {
        endX: pose.x,
        endY: pose.y,
        endScale: pose.scale,
        endRotation: pose.rotation,
        endAlpha: pose.alpha,
        duration: animationDuration(durationMs),
        easing: Easing.easeOutCubic,
        onUpdate:
          flightLeanRad !== 0
            ? (easedProgress) => {
                if (container.destroyed || easedProgress >= 1) return;
                container.rotation += Math.sin(easedProgress * Math.PI) * flightLeanRad;
              }
            : undefined,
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
        const isRaised = !isStackedWound && index === nextHovered;
        setCardFrameMode(container, isRaised ? "hover" : "rest");
        const pose = isRaised ? raised[index] : rest[index];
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

  const cancelCardSheen = useCallback(
    (index: number | null) => {
      if (index === null) return;
      animationManagerRef.current?.cancel(`hand-sheen-${index}`);
      const container = cardContainersRef.current.get(index);
      if (!container || container.destroyed) return;
      const sheen = container.getChildByLabel("card-hover-sheen");
      if (sheen && !sheen.destroyed) {
        sheen.alpha = 0;
        sheen.visible = false;
      }
    },
    [animationManagerRef],
  );

  const triggerCardSheen = useCallback(
    (index: number) => {
      if (!shouldUseHoverTilt()) return;
      const animManager = animationManagerRef.current;
      const container = cardContainersRef.current.get(index);
      if (!animManager || !container || container.destroyed) return;
      const { width, height } = drawnCardSizeRef.current;
      if (width <= 0 || height <= 0) return;

      let sheen = container.getChildByLabel("card-hover-sheen") as Graphics | null;
      if (!sheen || sheen.destroyed) {
        sheen = new Graphics(getOrCreateSheenContext(width, height));
        sheen.label = "card-hover-sheen";
        sheen.eventMode = "none";
        sheen.visible = false;
        sheen.alpha = 0;
        container.addChild(sheen);
      }

      const travelX = Math.max(0, width * 0.58);
      sheen.visible = true;
      sheen.position.set(0, 0);
      sheen.alpha = 0;

      const sheenRef = sheen;
      animManager.animate(`hand-sheen-${index}`, sheenRef, {
        endX: travelX,
        duration: HOVER_SHEEN_DURATION_MS,
        easing: Easing.easeOutQuad,
        onUpdate: (progress) => {
          if (!sheenRef.destroyed) {
            sheenRef.alpha = Math.sin(progress * Math.PI) * 0.85;
          }
        },
        onComplete: () => {
          if (!sheenRef.destroyed) {
            sheenRef.alpha = 0;
            sheenRef.visible = false;
          }
        },
        onCancel: () => {
          if (!sheenRef.destroyed) {
            sheenRef.alpha = 0;
            sheenRef.visible = false;
          }
        },
      });
    },
    [animationManagerRef],
  );

  const hoverCard = useCallback(
    (index: number | null) => {
      const prevHovered = hoveredIndexRef.current;
      if (prevHovered === index) return;
      if (prevHovered !== null) {
        cancelCardSheen(prevHovered);
      }
      if (index !== null) {
        const now = performance.now();
        if (now - lastHoverSoundAtRef.current >= HOVER_SOUND_THROTTLE_MS) {
          lastHoverSoundAtRef.current = now;
          playSound("cardHover");
        }
      }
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
        const comp = hoverPoseStateRef.current.compaction;
        const isStackedWound = comp.isCompacted && comp.stackedIndices.has(index);
        if (!isStackedWound) {
          triggerCardSheen(index);
        }
      }
      applyHoverAnimations(index);
      boardHoverSuppression?.setSuppressed(HAND_CARD_HOVER_SUPPRESSION_SOURCE, index !== null);
      onHoverChange?.(index);
    },
    [applyHoverAnimations, boardHoverSuppression, cancelCardSheen, triggerCardSheen, onHoverChange],
  );

  useEffect(() => {
    return () => {
      boardHoverSuppression?.setSuppressed(HAND_CARD_HOVER_SUPPRESSION_SOURCE, false);
      onHoverChange?.(null);
    };
  }, [boardHoverSuppression, onHoverChange]);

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

  // Draw the cards (synchronous fast-path when cached so post-play hand lift has zero frame gap).
  useLayoutEffect(() => {
    const handContainer = handContainerRef.current;
    if (!handContainer || handContainer.destroyed || !isAppReady) return;
    let isStale = false;

    const renderWithTextures = (textures: readonly Texture[]) => {
      if (isStale || isDestroyedRef.current || handContainer.destroyed) return;
      // A staged card belongs to the stage until its play resolves.
      if (stagedIndexRef.current !== null) {
        needsRebuildAfterReturnRef.current = true;
        return;
      }
      needsRebuildAfterReturnRef.current = false;
      isReturningRef.current = false;
      const shouldLiftFromLowered =
        shouldLiftRemainingAfterPlayRef.current && !isSpectatorCardBacks && !prefersReducedMotion();
      shouldLiftRemainingAfterPlayRef.current = false;

      drawnCardHeightRef.current = card.height;
      drawnCardSizeRef.current = card;
      drawnHandRef.current = effectiveHand;
      renderedEpochRef.current = epochRef.current;

      for (const child of handContainer.removeChildren()) child.destroy({ children: true });
      cardContainersRef.current.clear();

      const computeCardZIndex = (index: number) => {
        if (compaction.isCompacted && compaction.stackedIndices.has(index)) {
          return -10 - index;
        }
        return calculateZIndex(index, effectiveHand.length, topIndexRef.current);
      };

      const palette = effectiveNight ? CARD_FRAME_PALETTE.night : CARD_FRAME_PALETTE.day;

      effectiveHand.forEach((cardId, index) => {
        const rest = restPoses[index];
        const raised = raisedPoses[index];
        if (!rest || !raised) return;
        const isPlayable = !isSpectatorCardBacks && playableIndices.has(index);
        const isStackedWound = compaction.isCompacted && compaction.stackedIndices.has(index);
        const parleyMode =
          !isSpectatorCardBacks && isParleying ? parleyCardModesRef.current?.get(index) : undefined;
        const isParleyDirect = parleyMode === "direct";
        const isHovered = !isSpectatorCardBacks && !isStackedWound && hoveredIndexRef.current === index;
        const targetPose = isHovered ? raised : rest;

        const cardContainer = new Container();
        cardContainer.pivot.set(card.width / 2, card.height);
        cardContainer.eventMode = "none";
        cardContainer.zIndex = computeCardZIndex(index);
        if (shouldLiftFromLowered) {
          applyPose(cardContainer, {
            ...rest,
            y: rest.y + card.height * LOWERED_HAND_SHARE,
          });
        } else {
          applyPose(cardContainer, targetPose);
        }

        const { restFrame, hoverFrame, stagedFrame } = buildHandCardFrames({
          width: card.width,
          height: card.height,
          isPlayable,
          isParleyDirect,
          isStackedWound,
          isNight: effectiveNight,
        });
        cardContainer.addChild(restFrame);
        if (hoverFrame) cardContainer.addChild(hoverFrame);
        if (stagedFrame) cardContainer.addChild(stagedFrame);
        if (isHovered) setCardFrameMode(cardContainer, "hover");

        const sprite = new Sprite(textures[index] ?? getPlaceholderTexture());
        sprite.width = card.width;
        sprite.height = card.height;
        if (!isSpectatorCardBacks && !isPlayable && cardId !== CARD_WOUND) {
          sprite.tint = palette.idleTint;
        }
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
            color: isDirect ? ACTIVE_GOLD_RIM : PARLEY_SIDEWAYS_EDGE,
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

        if (!isSpectatorCardBacks && compaction.isCompacted && compaction.anchorIndex === index) {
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
        if (shouldLiftFromLowered) {
          poseCard(index, targetPose, CARD_LIFT_AFTER_PLAY_DURATION_MS);
        }
      });
      handContainer.sortChildren();
    };

    if (stagedIndexRef.current !== null) {
      needsRebuildAfterReturnRef.current = true;
      return;
    }

    if (effectiveHand.length === 0) {
      renderWithTextures([]);
      return;
    }

    if (isSpectatorCardBacks) {
      const readyBack = getReadyCardBackTexture();
      if (readyBack) {
        renderWithTextures(effectiveHand.map(() => readyBack));
        return;
      }
      void getCardBackTexture().then((backTex) => {
        renderWithTextures(effectiveHand.map(() => backTex));
      });
      return () => {
        isStale = true;
      };
    }

    // Pure O(1) ready-cache fast-path: surviving hand cards after a card play are already
    // materialized so post-play hand lift has zero frame gap; uncached cards go through
    // async off-main-thread `createImageBitmap` cropping with zero 157MB Skia main-thread stall.
    const readyTextures = effectiveHand.map((cardId) => getReadyCardTexture(cardId));
    if (readyTextures.every((tex): tex is Texture => tex !== null)) {
      renderWithTextures(readyTextures);
      return;
    }

    void Promise.all(effectiveHand.map((cardId) => getCardTexture(cardId))).then((textures) => {
      renderWithTextures(textures);
    });
    return () => {
      isStale = true;
    };
  }, [
    app,
    overlayLayer,
    effectiveHand,
    isSpectatorCardBacks,
    effectiveNight,
    compaction,
    restPoses,
    raisedPoses,
    card,
    isAppReady,
    handContainerRef,
    isDestroyedRef,
    playableIndices,
    isParleying,
    parleyModesKey,
    poseCard,
    rebuildCount,
  ]);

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

    playSound("cardCancel");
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
        setCardFrameMode(container, "rest");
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

    const releaseStagedCard = (liftRemaining: boolean) => {
      stagedIndexRef.current = null;
      needsRebuildAfterReturnRef.current = false;
      shouldLiftRemainingAfterPlayRef.current = liftRemaining;
      topIndexRef.current = null;
      hoverCard(null);
      setRebuildCount((count) => count + 1);
    };

    if (cardInteractionState.type === CARD_INTERACTION_STATE_EFFECT_CHOICE) {
      poseCard(stagedIndex, { alpha: 0 }, CARD_HANDOVER_DURATION_MS, () => releaseStagedCard(false));
    } else if (cardInteractionState.type === CARD_INTERACTION_STATE_IDLE && selectedIndex === null) {
      releaseStagedCard(true);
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

    // Pre-crop the full-size stage face off the main thread during the 300ms glide to stage
    // so choice cards (Concentration, Battle Versatility, Mana Draw) blit synchronously on prompt open.
    const stagedCardId = hand[index];
    const stagedSprite = stagedCardId ? getCardSpriteData(stagedCardId) : null;
    const stagedSource = stagedSprite ? getWarmedSheetSource(stagedSprite.src) : null;
    if (stagedSprite && stagedSource) {
      const inset = getInsetSpriteSourceRect(stagedSprite);
      const stageWidth = Math.round(stage.height * (inset.aspectRatio || CARD_ASPECT));
      void requestCroppedSprite(
        stagedSource,
        inset.sx,
        inset.sy,
        inset.sw,
        inset.sh,
        stageWidth,
        stage.height,
      );
    }

    container.zIndex = STAGED_CARD_Z_INDEX;
    cancelCardSheen(index);
    setCardFrameMode(container, "staged");
    const parleyBadge = container.getChildByLabel("parley-card-badge");
    if (parleyBadge) parleyBadge.visible = false;
    handContainer.sortChildren();
    playSound("cardStage");
    poseCard(
      index,
      {
        x: (stage.left + stage.width / 2 - placement.x) / placement.scale,
        y: (stage.top + stage.height - placement.y) / placement.scale,
        scale: stage.height / (spriteHeight * placement.scale),
        rotation: 0,
      },
      CARD_TO_STAGE_DURATION_MS,
      undefined,
      { flightLean: true }
    );
    restPoses.forEach((pose, otherIndex) => {
      if (otherIndex === index) return;
      poseCard(otherIndex, { ...pose, y: pose.y + spriteHeight * LOWERED_HAND_SHARE }, CARD_TO_STAGE_DURATION_MS);
    });

    onCardClick({ index });
    return true;
  }, [hand, playableCards, viewport, inCombat, placement, card, restPoses, poseCard, cancelCardSheen, onCardClick, handContainerRef]);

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

  const ignoresPointer =
    isSpectatorCardBacks ||
    shouldIgnoreHandClick({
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
      boardHoverSuppression?.setSuppressed(HAND_CARD_HOVER_SUPPRESSION_SOURCE, false);
      onHoverChange?.(null);
    }
  }, [ignoresPointer, boardHoverSuppression, onHoverChange]);

  useEffect(() => {
    if (!isAppReady || ignoresPointer) return;

    const isOverControl = (event: MouseEvent) =>
      event.target instanceof Element && event.target.closest(INTERACTIVE_SELECTOR) !== null;

    const handleMouseMove = (event: MouseEvent) => {
      // Fast-path: skip DOM selector walks and rotated-card hit-tests when the pointer
      // is high in the board/combat region and no card is currently hovered.
      if (hoveredIndexRef.current === null && viewMode === "ready") {
        const rectTop = canvasRectRef.current?.top ?? 0;
        const handCeilingY = rectTop + placement.y - card.height * placement.scale * 1.75;
        if (event.clientY < handCeilingY) return;
      }
      const nextHovered = isOverControl(event) ? null : findCardAt(event.clientX, event.clientY);
      hoverCard(nextHovered);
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
  }, [
    isAppReady,
    ignoresPointer,
    viewMode,
    placement.x,
    placement.y,
    placement.scale,
    card.width,
    card.height,
    toCanvasPoint,
    findCardAt,
    findClickedCardAt,
    hoverCard,
    stageCard,
    playableCards,
    animationManagerRef,
  ]);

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
