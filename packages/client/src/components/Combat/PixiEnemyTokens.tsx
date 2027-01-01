/**
 * PixiEnemyTokens - the round tokens of the enemies you are fighting.
 *
 * Their names and buttons are drawn under them by PixiEnemyCard.
 */

import { memo, useCallback, useEffect, useRef, useId, useState, type MutableRefObject } from "react";
import { Container, Graphics, Sprite, Texture, Assets, Text } from "pixi.js";
import { ELEMENT_PHYSICAL } from "@mage-knight/shared";
import type { ClientCombatEnemy } from "../../rust";
import { usePixiOverlay } from "../../hooks/usePixiOverlay";
import { Easing } from "../GameBoard/pixi/animations";
import { useViewport } from "../../hooks/useViewport";
import { PIXI_FONT_TITLE } from "../../utils/pixiFonts";
import { PIXI_Z_INDEX } from "../../utils/pixiLayers";
import { prefersReducedMotion } from "../../utils/reducedMotion";
import { getCircularTokenTexture } from "../../utils/circularTokenTexture";
import { isSoftwareWebGLRenderer } from "../../utils/webglCapabilities";
import type { EnemyMovePreviewTone } from "./combatMathPreview";
import { getEnemyRow, type EnemyRow } from "./combatLayout";
import { CombatVfxPool, type CombatImpactElement } from "./combatVfx";
import {
  computeEnemyArrivalDropPx,
  computeEnemyArrivalStaggerMs,
  ENEMY_ARRIVAL_BASE_DELAY_MS,
  ENEMY_ARRIVAL_DURATION_MS,
  ENEMY_ARRIVAL_INITIAL_SCALE,
} from "./combatTransitions";
import { getEnemyImageUrl } from "../../assets/assetPaths";
import { UI_ART } from "../../assets/ui";
import { playSound } from "../../utils/audioManager";

/** Pixel-measured geometry of `combat-enemy-ring.webp` (384x384, hollow center d=278px, outer rim d=379px). */
export const ENEMY_RING_INNER_HOLE_RATIO = 278 / 384;
export const ENEMY_RING_OUTER_RATIO = 379 / 384;
export const DEFEATED_SEAL_DIAMETER_MULTIPLIER = 1.2;

/** Fit the sculpted battle bezel inside the combatLayout rim budget while seating enemy art flush against its inner lip. */
export function computeEnemyTokenRingGeometry(tokenRadius: number): {
  readonly ringDiameter: number;
  readonly artRadius: number;
  readonly outerRadius: number;
} {
  const rimAllowance = Math.min(6, Math.max(3, tokenRadius * 0.06));
  const outerRadius = tokenRadius + rimAllowance;
  const ringDiameter = (outerRadius * 2) / ENEMY_RING_OUTER_RATIO;
  const innerHoleRadius = (ringDiameter * ENEMY_RING_INNER_HOLE_RATIO) / 2;
  // Tuck artwork slightly beneath the sculpted inner bevel lip so zero hairline seam appears.
  const artRadius = innerHoleRadius + 1.5;
  return { ringDiameter, artRadius, outerRadius };
}

const COLORS = {
  RIM: 0x1b212e,
  RIM_TARGETED: 0xefc337,
  RIM_BLOCKED: 0x8fc4ea,
  RIM_PASS: 0x67d18c,
  RIM_WARN: 0xe89c54,
  RIM_INSPECT: 0xdfc07a,
  RIM_ATTACKER: 0xe06d58,
  RING_TINT_REST: 0xffffff,
  RING_TINT_TARGETED: 0xffe082,
  RING_TINT_BLOCKED: 0x9fc4e8,
  RING_TINT_PASS: 0x9cf0ba,
  RING_TINT_WARN: 0xffc68a,
  RING_TINT_INSPECT: 0xfce8b2,
  RING_TINT_ATTACKER: 0xffb3a1,
  RING_TINT_INELIGIBLE: 0x8c97ab,
  RING_TINT_DEFEATED: 0x7c8699,
  FLASH_DEFEAT: 0xfff2c6,
  RING_DEFEAT: 0xefc337,
  RING_BLOCK: 0x8fc4ea,
  FAME_TEXT: 0xffdf78,
  FAME_STROKE: 0x161b26,
  SHADE: 0x141926,
};
const RIM_WIDTH = 3;
const TARGETED_RIM_WIDTH = 5;
const HOVER_RIM_WIDTH = 5;
const INSPECT_RIM_WIDTH = 3.5;
const ATTACKER_RIM_WIDTH = 4;
const INSPECT_HOVER_SCALE = 1.04;
const DEFEATED_SHADE = 0.72;
const BLOCKED_SHADE = 0.35;
const INELIGIBLE_SHADE = 0.34;

export interface EnemyTokenData {
  enemy: ClientCombatEnemy;
  isTargeted?: boolean;
  /** True in Ranged & Siege when a living enemy cannot be targeted (e.g., double-fortified). */
  isIneligible?: boolean;
  /** True in Assign Damage for the enemy currently striking. */
  isActiveAttacker?: boolean;
}

export interface HoveredTokenPreview {
  readonly instanceId: string;
  readonly tone?: EnemyMovePreviewTone;
  /** True when hovering the token or its Band 1 Nameplate to inspect the Enemy Detail Folio. */
  readonly isInspect?: boolean;
}

interface RimRecord {
  readonly tokenContainer: Container;
  readonly border: Graphics;
  readonly ringSprite?: Sprite;
  readonly outerRadius: number;
  readonly baseColor: number;
  readonly baseWidth: number;
  readonly baseRingTint: number;
  readonly isDefeated: boolean;
}

interface PixiEnemyTokensProps {
  enemies: EnemyTokenData[];
  row?: EnemyRow;
  onEnemyClick?: (instanceId: string) => void;
  /** Fired when pointer enters/leaves a token for bidirectional Token <-> Nameplate inspect hover. */
  onEnemyHover?: (instanceId: string | null) => void;
  justDefeatedIds?: readonly string[];
  justBlockedIds?: readonly string[];
  justDamagedByIds?: readonly string[];
  defeatedFameById?: Readonly<Record<string, number>>;
  impactElement?: CombatImpactElement;
  justWonCombat?: boolean;
  fameDelta?: number;
  effectKey?: number;
  hoveredTarget?: HoveredTokenPreview | null;
  /** Optional imperative hover channel to update rim highlights with zero React re-renders. */
  hoveredBridgeRef?: MutableRefObject<((target: HoveredTokenPreview | null) => void) | null>;
  /** Stable key for the current combat encounter so mid-combat rebuilds never replay entry slams. */
  combatSessionKey?: string;
  /** Skip entry slam when entering via Undo, replay scrub, or mid-progress reload. */
  skipEntryAnimation?: boolean;
  /** Delay before token slams begin (sequenced right after Clash Herald exits). */
  arrivalBaseDelayMs?: number;
  /** Incremented by PlaytestTab's Replay Entry action to re-run the slam sequence on demand. */
  entryReplaySeq?: number;
}

interface RenderedTokenEntry {
  readonly signature: string;
  readonly container: Container;
  readonly restX: number;
  readonly restY: number;
  readonly radius: number;
  readonly index: number;
  readonly fame: number;
}

function drawRim(border: Graphics, outerRadius: number, color: number, width: number, showHalo: boolean): void {
  border.clear();
  // Grounding contact shadow behind the sculpted metal bezel.
  border.circle(0, 3, outerRadius + 2);
  border.fill({ color: 0x060910, alpha: 0.42 });
  if (showHalo) {
    border.circle(0, 0, outerRadius + 1);
    border.stroke({ color, width, alpha: 0.92 });
  }
}

export const PixiEnemyTokens = memo(function PixiEnemyTokens({
  enemies,
  row,
  onEnemyClick,
  onEnemyHover,
  justDefeatedIds = [],
  justBlockedIds = [],
  justDamagedByIds = [],
  defeatedFameById = {},
  impactElement = ELEMENT_PHYSICAL,
  justWonCombat = false,
  fameDelta = 0,
  effectKey = 0,
  hoveredTarget = null,
  hoveredBridgeRef,
  combatSessionKey,
  skipEntryAnimation = false,
  arrivalBaseDelayMs = ENEMY_ARRIVAL_BASE_DELAY_MS,
  entryReplaySeq = 0,
}: PixiEnemyTokensProps) {
  const uniqueId = useId();
  const renderedTokensRef = useRef<Map<string, RenderedTokenEntry>>(new Map());
  const rimRecordsRef = useRef<Map<string, RimRecord>>(new Map());
  const tokenAnimIdsRef = useRef<Set<string>>(new Set());
  const animatedEnemiesRef = useRef<Set<string>>(new Set());
  const arrivalDeadlinesRef = useRef<Map<string, number>>(new Map());
  const entryTimersRef = useRef<Map<string, ReturnType<typeof setTimeout>>>(new Map());
  const activeHoveredTargetRef = useRef<HoveredTokenPreview | null>(hoveredTarget);

  const clearEntryTimers = useCallback(() => {
    for (const timer of entryTimersRef.current.values()) {
      clearTimeout(timer);
    }
    entryTimersRef.current.clear();
  }, []);

  const handleTeardown = useCallback(() => {
    clearEntryTimers();
    arrivalDeadlinesRef.current.clear();
    renderedTokensRef.current.clear();
    rimRecordsRef.current.clear();
    tokenAnimIdsRef.current.clear();
  }, [clearEntryTimers]);

  const {
    app,
    overlayLayer,
    isReady,
    rootContainerRef,
    animManagerRef,
    isDestroyedRef,
    scheduleTimeout,
    clearScheduledTimeouts,
  } = usePixiOverlay({
    label: `enemy-tokens-${uniqueId}`,
    zIndex: PIXI_Z_INDEX.ENEMY_TOKENS,
    sortableChildren: true,
    onTeardown: handleTeardown,
  });
  const viewport = useViewport();
  const textureKey = enemies.map((enemy) => enemy.enemy.enemyId).join("|");
  const [loadedTextureKey, setLoadedTextureKey] = useState<string | null>(null);
  const texturesLoaded = loadedTextureKey === textureKey;
  // Track which enemies have already started/finished their entry animation (scoped to combatSessionKey + entryReplaySeq).
  const effectiveSessionKey = `${combatSessionKey ?? ""}#${entryReplaySeq}`;
  const seenSessionKeyRef = useRef<string>(effectiveSessionKey);
  const lastAppliedReplaySeqRef = useRef<number>(entryReplaySeq);
  useEffect(() => {
    if (seenSessionKeyRef.current !== effectiveSessionKey) {
      seenSessionKeyRef.current = effectiveSessionKey;
      clearEntryTimers();
      arrivalDeadlinesRef.current.clear();
      animatedEnemiesRef.current.clear();
    }
  }, [effectiveSessionKey, clearEntryTimers]);
  const fxLayerRef = useRef<Container | null>(null);
  const vfxPoolRef = useRef<CombatVfxPool | null>(null);
  const lastRebuildEffectKeyRef = useRef<number>(0);
  const lastPlayedEffectKeyRef = useRef<number>(0);

  // Refs for one-shot impact pulses so hovering/resizing doesn't replay bursts.
  const impactRef = useRef({
    justDefeatedIds,
    justBlockedIds,
    justDamagedByIds,
    defeatedFameById,
    impactElement,
    justWonCombat,
    fameDelta,
    effectKey,
  });
  useEffect(() => {
    impactRef.current = {
      justDefeatedIds,
      justBlockedIds,
      justDamagedByIds,
      defeatedFameById,
      impactElement,
      justWonCombat,
      fameDelta,
      effectKey,
    };
  });

  // Persistent sibling layer for pooled VFX bursts & +N Fame pops so token rebuilds never clip them.
  useEffect(() => {
    const animManager = animManagerRef.current;
    if (!isReady || !app || !overlayLayer || overlayLayer.destroyed) return;
    const fxLayer = new Container();
    fxLayer.label = `enemy-fx-${uniqueId}`;
    fxLayer.zIndex = PIXI_Z_INDEX.ENEMY_TOKENS + 1;
    fxLayer.eventMode = "none";
    fxLayer.interactiveChildren = false;
    overlayLayer.addChild(fxLayer);
    fxLayerRef.current = fxLayer;

    const vfxPool = new CombatVfxPool(fxLayer);
    vfxPool.attach(app.ticker);
    vfxPoolRef.current = vfxPool;

    return () => {
      vfxPool.destroy();
      vfxPoolRef.current = null;
      animManager?.cancelAll();
      if (!fxLayer.destroyed) {
        fxLayer.parent?.removeChild(fxLayer);
        fxLayer.destroy({ children: true });
      }
      fxLayerRef.current = null;
    };
  }, [isReady, app, overlayLayer, animManagerRef, uniqueId]);

  // Stable callback refs
  const onEnemyClickRef = useRef(onEnemyClick);
  const onEnemyHoverRef = useRef(onEnemyHover);
  useEffect(() => {
    onEnemyClickRef.current = onEnemyClick;
    onEnemyHoverRef.current = onEnemyHover;
  }, [onEnemyClick, onEnemyHover]);

  // Preload enemy textures
  useEffect(() => {
    let isActive = true;

    const loadTextures = async () => {
      const urls = [
        ...enemies.map((e) => getEnemyImageUrl(e.enemy.enemyId)),
        UI_ART.combatEnemyRing,
        UI_ART.combatDefeatedSeal,
      ];
      const uniqueUrls = [...new Set(urls)];

      try {
        await Promise.all(
          uniqueUrls.map((url) =>
            Assets.load(url).catch(() => {
              // Texture load failed, will use placeholder
              console.warn(`Failed to load enemy texture: ${url}`);
            })
          )
        );
        if (isActive) setLoadedTextureKey(textureKey);
      } catch {
        // Continue anyway with placeholders
        if (isActive) setLoadedTextureKey(textureKey);
      }
    };

    loadTextures();
    return () => {
      isActive = false;
    };
  }, [enemies, textureKey]);

  const applyHoveredRimHighlight = useCallback((target: HoveredTokenPreview | null, force = false) => {
    const prev = activeHoveredTargetRef.current;
    if (
      !force &&
      prev?.instanceId === target?.instanceId &&
      prev?.tone === target?.tone &&
      prev?.isInspect === target?.isInspect
    ) {
      return;
    }
    activeHoveredTargetRef.current = target;
    const animManager = animManagerRef.current;
    const snapMotion = prefersReducedMotion() || isSoftwareWebGLRenderer();
    for (const [instanceId, record] of rimRecordsRef.current.entries()) {
      if (record.border.destroyed || record.tokenContainer.destroyed) continue;
      const isTargetedToken = Boolean(target && target.instanceId === instanceId);
      const isInspectHover = isTargetedToken && Boolean(target?.isInspect);
      const isMoveHover = isTargetedToken && !target?.isInspect && !record.isDefeated;

      if (isInspectHover) {
        drawRim(record.border, record.outerRadius, COLORS.RIM_INSPECT, INSPECT_RIM_WIDTH, true);
        if (record.ringSprite && !record.ringSprite.destroyed) {
          record.ringSprite.tint = COLORS.RING_TINT_INSPECT;
        }
        const animId = `hover-${instanceId}`;
        tokenAnimIdsRef.current.add(animId);
        if (snapMotion || !animManager) {
          animManager?.cancel(animId);
          record.tokenContainer.scale.set(INSPECT_HOVER_SCALE);
        } else {
          animManager.animate(animId, record.tokenContainer, {
            endScale: INSPECT_HOVER_SCALE,
            duration: 100,
            easing: Easing.easeOutQuad,
          });
        }
      } else if (isMoveHover && target) {
        const hoverColor =
          target.tone === "pass"
            ? COLORS.RIM_PASS
            : target.tone === "warn"
              ? COLORS.RIM_WARN
              : COLORS.RIM_TARGETED;
        const hoverRingTint =
          target.tone === "pass"
            ? COLORS.RING_TINT_PASS
            : target.tone === "warn"
              ? COLORS.RING_TINT_WARN
              : COLORS.RING_TINT_TARGETED;
        drawRim(record.border, record.outerRadius, hoverColor, HOVER_RIM_WIDTH, true);
        if (record.ringSprite && !record.ringSprite.destroyed) {
          record.ringSprite.tint = hoverRingTint;
        }
        if (record.tokenContainer.scale.x !== 1) {
          const animId = `hover-${instanceId}`;
          if (snapMotion || !animManager) {
            animManager?.cancel(animId);
            record.tokenContainer.scale.set(1);
          } else {
            animManager.animate(animId, record.tokenContainer, {
              endScale: 1,
              duration: 100,
              easing: Easing.easeOutQuad,
            });
          }
        }
      } else {
        drawRim(
          record.border,
          record.outerRadius,
          record.baseColor,
          record.baseWidth,
          record.baseColor !== COLORS.RIM,
        );
        if (record.ringSprite && !record.ringSprite.destroyed) {
          record.ringSprite.tint = record.baseRingTint;
        }
        if (record.tokenContainer.scale.x !== 1) {
          const animId = `hover-${instanceId}`;
          tokenAnimIdsRef.current.add(animId);
          if (snapMotion || !animManager) {
            animManager?.cancel(animId);
            record.tokenContainer.scale.set(1);
          } else {
            animManager.animate(animId, record.tokenContainer, {
              endScale: 1,
              duration: 100,
              easing: Easing.easeOutQuad,
            });
          }
        }
      }
    }
  }, [animManagerRef]);

  useEffect(() => {
    if (!hoveredBridgeRef) return;
    hoveredBridgeRef.current = applyHoveredRimHighlight;
    return () => {
      hoveredBridgeRef.current = null;
    };
  }, [hoveredBridgeRef, applyHoveredRimHighlight]);

  // Diff and reconcile enemy tokens in place: unchanged enemies keep their existing
  // Container/Sprite/Mask/listeners across combat state updates with zero rebuild churn.
  useEffect(() => {
    const rootContainer = rootContainerRef.current;
    const animManager = animManagerRef.current;
    if (!isReady || !texturesLoaded || !rootContainer || rootContainer.destroyed || !animManager) return;

    const rimRecords = rimRecordsRef.current;
    const renderedTokens = renderedTokensRef.current;
    const tokenAnimIds = tokenAnimIdsRef.current;
    if (lastAppliedReplaySeqRef.current !== entryReplaySeq) {
      lastAppliedReplaySeqRef.current = entryReplaySeq;
      clearEntryTimers();
      arrivalDeadlinesRef.current.clear();
      animatedEnemiesRef.current.clear();
      clearScheduledTimeouts();
      for (const [id, entry] of renderedTokens.entries()) {
        animManager.cancel(`hover-${id}`);
        animManager.cancel(`entry-${id}`);
        animManager.cancel(`defeat-shade-${id}`);
        animManager.cancel(`defeat-seal-${id}`);
        animManager.cancel(`recoil-${id}`);
        animManager.cancel(`block-shudder-${id}`);
        animManager.cancel(`lunge-${id}`);
        animManager.cancel(`block-shade-${id}`);
        if (!entry.container.destroyed) {
          entry.container.parent?.removeChild(entry.container);
          entry.container.destroy({ children: true });
        }
        renderedTokens.delete(id);
        rimRecords.delete(id);
      }
    }
    const trackTokenAnim = (id: string) => {
      tokenAnimIds.add(id);
      return id;
    };

    const { centers, tokenRadius: radius } = row ?? getEnemyRow(viewport, enemies.length);
    const impact = impactRef.current;
    const reduced = prefersReducedMotion();
    const shouldPlayShadeRebuild =
      impact.effectKey > 0 &&
      impact.effectKey !== lastRebuildEffectKeyRef.current &&
      (impact.justDefeatedIds.length > 0 || impact.justBlockedIds.length > 0);
    if (shouldPlayShadeRebuild) {
      lastRebuildEffectKeyRef.current = impact.effectKey;
    }
    const defeatedBurstSet = new Set(shouldPlayShadeRebuild ? impact.justDefeatedIds : []);
    const blockedBurstSet = new Set(shouldPlayShadeRebuild ? impact.justBlockedIds : []);

    const activeIds = new Set(enemies.map((e) => e.enemy.instanceId));
    for (const [id, entry] of renderedTokens.entries()) {
      if (activeIds.has(id)) continue;
      animManager.cancel(`hover-${id}`);
      animManager.cancel(`entry-${id}`);
      animManager.cancel(`defeat-shade-${id}`);
      animManager.cancel(`defeat-seal-${id}`);
      animManager.cancel(`recoil-${id}`);
      animManager.cancel(`block-shudder-${id}`);
      animManager.cancel(`lunge-${id}`);
      animManager.cancel(`block-shade-${id}`);
      if (!entry.container.destroyed) {
        entry.container.parent?.removeChild(entry.container);
        entry.container.destroy({ children: true });
      }
      renderedTokens.delete(id);
      rimRecords.delete(id);
    }

    let rebuiltAny = false;

    // Create or reuse each enemy token
    enemies.forEach((data, index) => {
      const { enemy, isTargeted, isIneligible = false, isActiveAttacker = false } = data;
      const pos = centers[index];
      if (!pos) return;

      const signature = [
        enemy.instanceId,
        enemy.enemyId,
        Math.round(pos.x * 10),
        Math.round(pos.y * 10),
        Math.round(radius * 10),
        isTargeted ? 1 : 0,
        isIneligible ? 1 : 0,
        isActiveAttacker ? 1 : 0,
        enemy.isBlocked ? 1 : 0,
        enemy.isDefeated ? 1 : 0,
      ].join("|");

      const needsBurst =
        defeatedBurstSet.has(enemy.instanceId) || blockedBurstSet.has(enemy.instanceId);
      const existing = renderedTokens.get(enemy.instanceId);
      if (
        existing &&
        !existing.container.destroyed &&
        existing.container.parent === rootContainer &&
        existing.signature === signature &&
        !needsBurst
      ) {
        return;
      }

      rebuiltAny = true;
      if (existing) {
        animManager.cancel(`hover-${enemy.instanceId}`);
        animManager.cancel(`entry-${enemy.instanceId}`);
        animManager.cancel(`defeat-shade-${enemy.instanceId}`);
        animManager.cancel(`defeat-seal-${enemy.instanceId}`);
        animManager.cancel(`recoil-${enemy.instanceId}`);
        animManager.cancel(`block-shudder-${enemy.instanceId}`);
        animManager.cancel(`lunge-${enemy.instanceId}`);
        animManager.cancel(`block-shade-${enemy.instanceId}`);
        if (!existing.container.destroyed) {
          existing.container.parent?.removeChild(existing.container);
          existing.container.destroy({ children: true });
        }
        renderedTokens.delete(enemy.instanceId);
        rimRecords.delete(enemy.instanceId);
      }

      const tokenContainer = new Container();
      tokenContainer.label = `enemy-${enemy.instanceId}`;
      tokenContainer.x = pos.x;
      tokenContainer.y = pos.y;
      tokenContainer.sortableChildren = true;

      const { ringDiameter, artRadius, outerRadius } = computeEnemyTokenRingGeometry(radius);

      // State halo + contact shadow behind the sculpted metal battle bezel
      const isStanding = !enemy.isDefeated;
      const isAimedAt = Boolean(isTargeted) && isStanding;
      const isStriking = Boolean(isActiveAttacker) && isStanding && !enemy.isBlocked;
      const isWardVeiled = Boolean(isIneligible) && isStanding && !isAimedAt && !enemy.isBlocked;
      const baseColor = isAimedAt
        ? COLORS.RIM_TARGETED
        : isStriking
          ? COLORS.RIM_ATTACKER
          : enemy.isBlocked && isStanding
            ? COLORS.RIM_BLOCKED
            : COLORS.RIM;
      const baseWidth = isAimedAt
        ? TARGETED_RIM_WIDTH
        : isStriking
          ? ATTACKER_RIM_WIDTH
          : RIM_WIDTH;
      const baseRingTint = enemy.isDefeated
        ? COLORS.RING_TINT_DEFEATED
        : isAimedAt
          ? COLORS.RING_TINT_TARGETED
          : isStriking
            ? COLORS.RING_TINT_ATTACKER
            : enemy.isBlocked
              ? COLORS.RING_TINT_BLOCKED
              : isWardVeiled
                ? COLORS.RING_TINT_INELIGIBLE
                : COLORS.RING_TINT_REST;
      const border = new Graphics();
      drawRim(border, outerRadius, baseColor, baseWidth, baseColor !== COLORS.RIM);
      border.zIndex = 0;
      tokenContainer.addChild(border);

      // Enemy image sprite: prefer pre-clipped circular texture to eliminate WebGL stencil push/pop.
      const imageUrl = getEnemyImageUrl(enemy.enemyId);
      let rawTexture: Texture;
      try {
        rawTexture = Assets.get(imageUrl) ?? Texture.EMPTY;
      } catch {
        rawTexture = Texture.EMPTY;
      }

      const circularTexture = getCircularTokenTexture(rawTexture);
      const sprite = new Sprite(circularTexture ?? rawTexture);
      sprite.anchor.set(0.5);
      sprite.width = artRadius * 2;
      sprite.height = artRadius * 2;
      sprite.zIndex = 1;

      if (!circularTexture) {
        // Fallback circular stencil mask when Canvas 2D pre-clipping is unavailable (e.g. unit tests)
        const mask = new Graphics();
        mask.circle(0, 0, artRadius);
        mask.fill({ color: 0xffffff });
        sprite.mask = mask;
        tokenContainer.addChild(mask);
      }
      tokenContainer.addChild(sprite);

      // Out of the fight (defeated/blocked) or calm Fortress-Ward Veil on ineligible Ranged & Siege targets
      let shadeNode: Graphics | null = null;
      if (enemy.isDefeated || enemy.isBlocked || isWardVeiled) {
        const shade = new Graphics();
        shade.label = enemy.isDefeated
          ? "enemy-defeated-shade"
          : enemy.isBlocked
            ? "enemy-blocked-shade"
            : "enemy-ineligible-veil";
        shade.circle(0, 0, artRadius);
        shade.fill({
          color: COLORS.SHADE,
          alpha: enemy.isDefeated
            ? DEFEATED_SHADE
            : enemy.isBlocked
              ? BLOCKED_SHADE
              : INELIGIBLE_SHADE,
        });
        shade.zIndex = 2;
        shade.eventMode = "none";
        tokenContainer.addChild(shade);
        shadeNode = shade;
      }

      // Concentric sculpted iron-and-brass battle ring bezel around the enemy token
      let ringTexture: Texture | undefined;
      try {
        ringTexture = Assets.get(UI_ART.combatEnemyRing);
      } catch {
        ringTexture = undefined;
      }
      let ringSprite: Sprite | undefined;
      if (ringTexture && ringTexture !== Texture.EMPTY) {
        ringSprite = new Sprite(ringTexture);
        ringSprite.label = "enemy-ring-bezel";
        ringSprite.anchor.set(0.5);
        ringSprite.width = ringDiameter;
        ringSprite.height = ringDiameter;
        ringSprite.tint = baseRingTint;
        ringSprite.alpha = enemy.isDefeated ? 0.78 : isWardVeiled ? 0.86 : 1;
        ringSprite.zIndex = 3;
        ringSprite.eventMode = "none";
        tokenContainer.addChild(ringSprite);
      }

      rimRecords.set(enemy.instanceId, {
        tokenContainer,
        border,
        ringSprite,
        outerRadius,
        baseColor,
        baseWidth,
        baseRingTint,
        isDefeated: enemy.isDefeated,
      });

      // Defeated wax-and-iron heraldic stamp centered over defeated enemies
      let defeatedSealSprite: Sprite | null = null;
      if (enemy.isDefeated) {
        let sealTexture: Texture | undefined;
        try {
          sealTexture = Assets.get(UI_ART.combatDefeatedSeal);
        } catch {
          sealTexture = undefined;
        }
        if (sealTexture && sealTexture !== Texture.EMPTY) {
          const sealDiameter = radius * DEFEATED_SEAL_DIAMETER_MULTIPLIER;
          const seal = new Sprite(sealTexture);
          seal.label = "enemy-defeated-seal";
          seal.anchor.set(0.5);
          seal.width = sealDiameter;
          seal.height = sealDiameter;
          seal.zIndex = 4;
          seal.eventMode = "none";
          tokenContainer.addChild(seal);
          defeatedSealSprite = seal;
        }
      }

      // The whole token listens: Pixi lets the portrait hide the rim behind it from the pointer.
      tokenContainer.eventMode = "static";
      tokenContainer.cursor = "pointer";
      tokenContainer.on("pointertap", () => {
        if (isDestroyedRef.current) return;
        onEnemyClickRef.current?.(enemy.instanceId);
      });

      // Bidirectional Folio Inspect hover: Burnished Antique-Brass Halo + 1.04x gentle scale
      tokenContainer.on("pointerenter", () => {
        if (isDestroyedRef.current) return;
        if (onEnemyHoverRef.current) {
          onEnemyHoverRef.current(enemy.instanceId);
        } else {
          applyHoveredRimHighlight({ instanceId: enemy.instanceId, isInspect: true });
        }
      });

      tokenContainer.on("pointerleave", () => {
        if (isDestroyedRef.current) return;
        if (onEnemyHoverRef.current) {
          onEnemyHoverRef.current(null);
        } else {
          applyHoveredRimHighlight(null);
        }
      });

      // Entry animation (clamped war-table slam) using per-enemy deadlines so mid-delay
      // layout/texture rebuilds keep the token hidden until Beat 3 instead of popping in early.
      const hasAnimated =
        animatedEnemiesRef.current.has(enemy.instanceId) ||
        skipEntryAnimation ||
        prefersReducedMotion();
      if (!hasAnimated) {
        const dropPx = computeEnemyArrivalDropPx(radius);
        const staggerMs = computeEnemyArrivalStaggerMs(enemies.length);
        const prevTimer = entryTimersRef.current.get(enemy.instanceId);
        if (prevTimer !== undefined) {
          clearTimeout(prevTimer);
          entryTimersRef.current.delete(enemy.instanceId);
        }
        const now = typeof performance !== "undefined" ? performance.now() : Date.now();
        let deadline = arrivalDeadlinesRef.current.get(enemy.instanceId);
        if (deadline === undefined) {
          deadline = now + arrivalBaseDelayMs + index * staggerMs;
          arrivalDeadlinesRef.current.set(enemy.instanceId, deadline);
        }
        const remainingMs = Math.max(0, deadline - now);
        tokenContainer.alpha = 0;
        tokenContainer.scale.set(ENEMY_ARRIVAL_INITIAL_SCALE);
        tokenContainer.y = pos.y - dropPx;

        const timer = setTimeout(() => {
          entryTimersRef.current.delete(enemy.instanceId);
          arrivalDeadlinesRef.current.delete(enemy.instanceId);
          animatedEnemiesRef.current.add(enemy.instanceId);
          if (isDestroyedRef.current || tokenContainer.destroyed || !tokenContainer.parent) return;
          animManager.animate(trackTokenAnim(`entry-${enemy.instanceId}`), tokenContainer, {
            endY: pos.y,
            endScale: 1,
            endAlpha: 1,
            duration: ENEMY_ARRIVAL_DURATION_MS,
            easing: Easing.easeOutBack,
            onComplete: () => {
              if (isDestroyedRef.current || tokenContainer.destroyed) return;
              vfxPoolRef.current?.spawnLandingImpact(pos.x, pos.y, radius);
              if (index < 4) {
                playSound("enemySlam");
              }
            },
          });
        }, remainingMs);
        entryTimersRef.current.set(enemy.instanceId, timer);
      } else {
        const prevTimer = entryTimersRef.current.get(enemy.instanceId);
        if (prevTimer !== undefined) {
          clearTimeout(prevTimer);
          entryTimersRef.current.delete(enemy.instanceId);
        }
        arrivalDeadlinesRef.current.delete(enemy.instanceId);
        animatedEnemiesRef.current.add(enemy.instanceId);
      }

      // Shade & wax-seal reveal animations on freshly rebuilt defeated/blocked tokens
      if (defeatedBurstSet.has(enemy.instanceId) && !reduced) {
        if (shadeNode) {
          shadeNode.alpha = 0;
          animManager.animate(trackTokenAnim(`defeat-shade-${enemy.instanceId}`), shadeNode, {
            endAlpha: 1,
            duration: 240,
            easing: Easing.easeOutQuad,
          });
        }

        // Defeated wax seal drop-stamp (1.48 -> 1.0 over 240ms after 40ms delay)
        if (defeatedSealSprite) {
          const sealRef = defeatedSealSprite;
          const targetScaleX = sealRef.scale.x;
          sealRef.alpha = 0;
          sealRef.scale.set(targetScaleX * 1.48);
          scheduleTimeout(() => {
            if (isDestroyedRef.current || sealRef.destroyed || !sealRef.parent) return;
            animManager.animate(trackTokenAnim(`defeat-seal-${enemy.instanceId}`), sealRef, {
              endScale: targetScaleX,
              endAlpha: 1,
              duration: 240,
              easing: Easing.easeOutBack,
              onComplete: () => {
                if (!sealRef.destroyed) {
                  sealRef.scale.set(targetScaleX);
                  sealRef.alpha = 1;
                }
              },
              onCancel: () => {
                if (!sealRef.destroyed) {
                  sealRef.scale.set(targetScaleX);
                  sealRef.alpha = 1;
                }
              },
            });
          }, 40);
        }
      } else if (blockedBurstSet.has(enemy.instanceId) && !reduced) {
        if (shadeNode) {
          shadeNode.alpha = 0;
          animManager.animate(trackTokenAnim(`block-shade-${enemy.instanceId}`), shadeNode, {
            endAlpha: 1,
            duration: 240,
            easing: Easing.easeOutQuad,
          });
        }
      }

      rootContainer.addChild(tokenContainer);
      renderedTokens.set(enemy.instanceId, {
        signature,
        container: tokenContainer,
        restX: pos.x,
        restY: pos.y,
        radius,
        index,
        fame: enemy.fame,
      });
    });

    if (rebuiltAny && activeHoveredTargetRef.current) {
      applyHoveredRimHighlight(activeHoveredTargetRef.current, true);
    }
  }, [
    app,
    overlayLayer,
    isReady,
    rootContainerRef,
    animManagerRef,
    isDestroyedRef,
    scheduleTimeout,
    clearScheduledTimeouts,
    clearEntryTimers,
    enemies,
    row,
    texturesLoaded,
    viewport,
    applyHoveredRimHighlight,
    skipEntryAnimation,
    arrivalBaseDelayMs,
    entryReplaySeq,
  ]);

  // Trigger all combat impact VFX & kinetic animations keyed on effectKey
  // (works identically for live combat transitions and dev Playtest VFX previews).
  useEffect(() => {
    const animManager = animManagerRef.current;
    if (
      !isReady ||
      !texturesLoaded ||
      !animManager ||
      effectKey <= 0 ||
      effectKey === lastPlayedEffectKeyRef.current
    ) {
      return;
    }
    if (
      justDefeatedIds.length === 0 &&
      justBlockedIds.length === 0 &&
      justDamagedByIds.length === 0 &&
      !justWonCombat
    ) {
      return;
    }
    lastPlayedEffectKeyRef.current = effectKey;

    const reduced = prefersReducedMotion();
    const vfxPool = vfxPoolRef.current;
    const fxLayer = fxLayerRef.current;
    const tokenAnimIds = tokenAnimIdsRef.current;
    const trackTokenAnim = (id: string) => {
      tokenAnimIds.add(id);
      return id;
    };

    // 1. Defeat / Elemental attack bursts, recoil, shatter, and multi-kill +N Fame popups
    for (const defeatedId of justDefeatedIds) {
      const entry = renderedTokensRef.current.get(defeatedId);
      if (!entry || entry.container.destroyed) continue;
      const { container, restX, restY, radius, index, fame } = entry;

      vfxPool?.spawnElementalBurst(impactElement, restX, restY, radius);
      vfxPool?.spawnDefeatShatter(restX, restY, radius);

      if (!reduced) {
        // Two-phase knockback recoil (55ms easeOutQuad knockback -> 165ms easeOutBack spring return)
        const recoilX = index % 2 === 0 ? -4 : 4;
        const restorePose = () => {
          if (!container.destroyed) {
            container.position.set(restX, restY);
            container.scale.set(1);
          }
        };
        animManager.animate(trackTokenAnim(`recoil-${defeatedId}`), container, {
          endX: restX + recoilX,
          endY: restY - 11,
          endScale: 1.09,
          duration: 55,
          easing: Easing.easeOutQuad,
          onCancel: restorePose,
          onComplete: () => {
            if (isDestroyedRef.current || container.destroyed) return;
            animManager.animate(trackTokenAnim(`recoil-${defeatedId}`), container, {
              endX: restX,
              endY: restY,
              endScale: 1,
              duration: 165,
              easing: Easing.easeOutBack,
              onComplete: restorePose,
              onCancel: restorePose,
            });
          },
        });
      }

      // Multi-kill safe +N Fame popup above EVERY defeated enemy in justDefeatedIds
      const fameForEnemy =
        justDefeatedIds.length === 1 && fameDelta > 0
          ? fameDelta
          : (defeatedFameById[defeatedId] ?? fame);
      if (fxLayer && !fxLayer.destroyed && fameDelta > 0 && fameForEnemy > 0) {
        const burstKey = `${effectKey}-${defeatedId}`;
        const famePop = new Text({
          text: `+${fameForEnemy} Fame`,
          style: {
            fontFamily: PIXI_FONT_TITLE,
            fontSize: Math.max(22, Math.round(radius * 0.36)),
            fontWeight: "600",
            fill: COLORS.FAME_TEXT,
            stroke: { color: COLORS.FAME_STROKE, width: 5 },
          },
          resolution: Math.max(window.devicePixelRatio ?? 1, 2),
        });
        famePop.label = `fx-fame-pop-${defeatedId}`;
        famePop.anchor.set(0.5);
        famePop.position.set(restX, restY - radius * 0.08);
        famePop.scale.set(reduced ? 1 : 0.78);
        fxLayer.addChild(famePop);

        const cleanupFame = () => {
          if (!famePop.destroyed) {
            famePop.parent?.removeChild(famePop);
            famePop.destroy();
          }
        };

        animManager.animate(`fx-fame-pop-${burstKey}`, famePop, {
          endY: reduced ? restY - radius * 0.25 : restY - radius * 0.85,
          endAlpha: 0,
          duration: reduced ? 600 : 1100,
          easing: Easing.easeOutCubic,
          onUpdate: (eased) => {
            if (famePop.destroyed) return;
            famePop.alpha = eased < 0.55 ? 1 : Math.max(0, 1 - (eased - 0.55) / 0.45);
            if (!reduced) {
              if (eased < 0.08) {
                famePop.scale.set(0.78 + (eased / 0.08) * 0.3);
              } else if (eased < 0.16) {
                famePop.scale.set(1.08 - ((eased - 0.08) / 0.08) * 0.08);
              } else {
                famePop.scale.set(1);
              }
            }
          },
          onComplete: cleanupFame,
          onCancel: cleanupFame,
        });
      }
    }

    // 2. Confirmed Block shield-clang ripples & horizontal deflect shudder
    for (const blockedId of justBlockedIds) {
      const entry = renderedTokensRef.current.get(blockedId);
      if (!entry || entry.container.destroyed) continue;
      const { container, restX, restY, radius } = entry;

      vfxPool?.spawnShieldClang(restX, restY, radius);

      if (!reduced) {
        const restoreBlockX = () => {
          if (!container.destroyed) {
            container.position.set(restX, restY);
          }
        };
        animManager.animate(trackTokenAnim(`block-shudder-${blockedId}`), container, {
          duration: 160,
          easing: Easing.linear,
          onUpdate: (t) => {
            if (!container.destroyed) {
              container.x = restX + Math.sin(t * Math.PI * 3) * 5 * (1 - t);
            }
          },
          onComplete: restoreBlockX,
          onCancel: restoreBlockX,
        });
      }
    }

    // 3. Unblocked Wound strike lunge
    if (!reduced && justDamagedByIds.length > 0) {
      for (const attackerId of justDamagedByIds) {
        const entry = renderedTokensRef.current.get(attackerId);
        if (!entry || entry.container.destroyed) continue;
        const { container, restX, restY } = entry;
        const restorePose = () => {
          if (!container.destroyed) {
            container.position.set(restX, restY);
            container.scale.set(1);
          }
        };
        animManager.animate(trackTokenAnim(`lunge-${attackerId}`), container, {
          endX: restX,
          endY: restY + 12,
          endScale: 1.06,
          duration: 80,
          easing: Easing.easeOutQuad,
          onCancel: restorePose,
          onComplete: () => {
            if (isDestroyedRef.current || container.destroyed) return;
            animManager.animate(trackTokenAnim(`lunge-${attackerId}`), container, {
              endX: restX,
              endY: restY,
              endScale: 1,
              duration: 160,
              easing: Easing.easeOutCubic,
              onComplete: restorePose,
              onCancel: restorePose,
            });
          },
        });
      }
    }

    // 4. Combat Victory rising golden embers
    if (justWonCombat) {
      vfxPool?.spawnVictoryEmbers(viewport.width, viewport.height);
    }
  }, [
    isReady,
    texturesLoaded,
    effectKey,
    justDefeatedIds,
    justBlockedIds,
    justDamagedByIds,
    defeatedFameById,
    impactElement,
    fameDelta,
    justWonCombat,
    viewport.width,
    viewport.height,
    animManagerRef,
    isDestroyedRef,
  ]);

  // Update hovered token rim color in place (zero texture or sprite rebuilds).
  useEffect(() => {
    applyHoveredRimHighlight(hoveredTarget);
  }, [hoveredTarget, applyHoveredRimHighlight]);

  return null;
});
