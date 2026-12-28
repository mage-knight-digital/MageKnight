/**
 * PixiEnemyTokens - the round tokens of the enemies you are fighting.
 *
 * Their names and buttons are drawn under them by PixiEnemyCard.
 */

import { memo, useCallback, useEffect, useRef, useId, useState, type MutableRefObject } from "react";
import { Container, Graphics, Sprite, Texture, Assets, Text } from "pixi.js";
import type { ClientCombatEnemy } from "../../rust";
import { usePixiOverlay } from "../../hooks/usePixiOverlay";
import { Easing } from "../GameBoard/pixi/animations";
import { useViewport } from "../../hooks/useViewport";
import { PIXI_FONT_TITLE } from "../../utils/pixiFonts";
import { PIXI_Z_INDEX } from "../../utils/pixiLayers";
import { prefersReducedMotion } from "../../utils/reducedMotion";
import type { EnemyMovePreviewTone } from "./combatMathPreview";
import { getEnemyRow, type EnemyRow } from "./combatLayout";
import { getEnemyImageUrl } from "../../assets/assetPaths";

const COLORS = {
  RIM: 0x1b212e,
  RIM_TARGETED: 0xefc337,
  RIM_BLOCKED: 0x8fc4ea,
  RIM_PASS: 0x67d18c,
  RIM_WARN: 0xe89c54,
  FLASH_DEFEAT: 0xfff2c6,
  RING_DEFEAT: 0xefc337,
  RING_BLOCK: 0x8fc4ea,
  FAME_TEXT: 0xffdf78,
  FAME_STROKE: 0x161b26,
  SHADE: 0x141926,
};
const RIM_WIDTH = 5;
const TARGETED_RIM_WIDTH = 8;
const HOVER_RIM_WIDTH = 7;
const DEFEATED_SHADE = 0.72;
const BLOCKED_SHADE = 0.35;

interface EnemyTokenData {
  enemy: ClientCombatEnemy;
  isTargeted?: boolean;
}

export interface HoveredTokenPreview {
  readonly instanceId: string;
  readonly tone?: EnemyMovePreviewTone;
}

interface RimRecord {
  readonly border: Graphics;
  readonly radius: number;
  readonly baseColor: number;
  readonly baseWidth: number;
  readonly isDefeated: boolean;
}

interface PixiEnemyTokensProps {
  enemies: EnemyTokenData[];
  row?: EnemyRow;
  onEnemyClick?: (instanceId: string) => void;
  justDefeatedIds?: readonly string[];
  justBlockedIds?: readonly string[];
  fameDelta?: number;
  effectKey?: number;
  hoveredTarget?: HoveredTokenPreview | null;
  /** Optional imperative hover channel to update rim highlights with zero React re-renders. */
  hoveredBridgeRef?: MutableRefObject<((target: HoveredTokenPreview | null) => void) | null>;
}

interface RenderedTokenEntry {
  readonly signature: string;
  readonly container: Container;
}

function drawRim(border: Graphics, radius: number, color: number, width: number): void {
  border.clear();
  border.circle(0, 0, radius + RIM_WIDTH / 2);
  border.fill({ color: COLORS.RIM });
  border.stroke({ color, width });
}

export const PixiEnemyTokens = memo(function PixiEnemyTokens({
  enemies,
  row,
  onEnemyClick,
  justDefeatedIds = [],
  justBlockedIds = [],
  fameDelta = 0,
  effectKey = 0,
  hoveredTarget = null,
  hoveredBridgeRef,
}: PixiEnemyTokensProps) {
  const uniqueId = useId();
  const renderedTokensRef = useRef<Map<string, RenderedTokenEntry>>(new Map());
  const rimRecordsRef = useRef<Map<string, RimRecord>>(new Map());
  const tokenAnimIdsRef = useRef<Set<string>>(new Set());
  const activeHoveredTargetRef = useRef<HoveredTokenPreview | null>(hoveredTarget);

  const handleTeardown = useCallback(() => {
    renderedTokensRef.current.clear();
    rimRecordsRef.current.clear();
    tokenAnimIdsRef.current.clear();
  }, []);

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
  // Track which enemies have already played their entry animation
  const animatedEnemiesRef = useRef<Set<string>>(new Set());
  const fxLayerRef = useRef<Container | null>(null);
  const lastPlayedEffectKeyRef = useRef<number>(0);

  // Refs for one-shot impact pulses so hovering/resizing doesn't replay bursts.
  const impactRef = useRef({ justDefeatedIds, justBlockedIds, fameDelta, effectKey });
  useEffect(() => {
    impactRef.current = { justDefeatedIds, justBlockedIds, fameDelta, effectKey };
  });

  // Persistent sibling layer for one-shot bursts/+Fame pops so token rebuilds never clip them.
  useEffect(() => {
    const animManager = animManagerRef.current;
    if (!isReady || !overlayLayer || overlayLayer.destroyed) return;
    const fxLayer = new Container();
    fxLayer.label = `enemy-fx-${uniqueId}`;
    fxLayer.zIndex = PIXI_Z_INDEX.ENEMY_TOKENS + 1;
    fxLayer.eventMode = "none";
    fxLayer.interactiveChildren = false;
    overlayLayer.addChild(fxLayer);
    fxLayerRef.current = fxLayer;
    return () => {
      animManager?.cancelAll();
      if (!fxLayer.destroyed) {
        fxLayer.parent?.removeChild(fxLayer);
        fxLayer.destroy({ children: true });
      }
      fxLayerRef.current = null;
    };
  }, [isReady, overlayLayer, animManagerRef, uniqueId]);

  // Stable callback ref
  const onEnemyClickRef = useRef(onEnemyClick);
  useEffect(() => {
    onEnemyClickRef.current = onEnemyClick;
  }, [onEnemyClick]);

  // Preload enemy textures
  useEffect(() => {
    let isActive = true;

    const loadTextures = async () => {
      const urls = enemies.map((e) => getEnemyImageUrl(e.enemy.enemyId));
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

  const applyHoveredRimHighlight = useCallback((target: HoveredTokenPreview | null) => {
    activeHoveredTargetRef.current = target;
    for (const [instanceId, record] of rimRecordsRef.current.entries()) {
      if (record.border.destroyed) continue;
      if (target && target.instanceId === instanceId && !record.isDefeated) {
        const hoverColor =
          target.tone === "pass"
            ? COLORS.RIM_PASS
            : target.tone === "warn"
              ? COLORS.RIM_WARN
              : COLORS.RIM_TARGETED;
        drawRim(record.border, record.radius, hoverColor, HOVER_RIM_WIDTH);
      } else {
        drawRim(record.border, record.radius, record.baseColor, record.baseWidth);
      }
    }
  }, []);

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
    const trackTokenAnim = (id: string) => {
      tokenAnimIds.add(id);
      return id;
    };

    const { centers, tokenRadius: radius } = row ?? getEnemyRow(viewport, enemies.length);
    const impact = impactRef.current;
    const shouldPlayBurst =
      !prefersReducedMotion() &&
      impact.effectKey > 0 &&
      impact.effectKey !== lastPlayedEffectKeyRef.current &&
      (impact.justDefeatedIds.length > 0 || impact.justBlockedIds.length > 0);
    if (shouldPlayBurst) {
      lastPlayedEffectKeyRef.current = impact.effectKey;
    }
    const defeatedBurstSet = new Set(shouldPlayBurst ? impact.justDefeatedIds : []);
    const blockedBurstSet = new Set(shouldPlayBurst ? impact.justBlockedIds : []);
    const fxLayer = fxLayerRef.current;

    const activeIds = new Set(enemies.map((e) => e.enemy.instanceId));
    for (const [id, entry] of renderedTokens.entries()) {
      if (activeIds.has(id)) continue;
      animManager.cancel(`hover-${id}`);
      animManager.cancel(`entry-${id}`);
      animManager.cancel(`defeat-shade-${id}`);
      animManager.cancel(`defeat-punch-${id}`);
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
      const { enemy, isTargeted } = data;
      const pos = centers[index];
      if (!pos) return;

      const signature = [
        enemy.instanceId,
        enemy.enemyId,
        Math.round(pos.x * 10),
        Math.round(pos.y * 10),
        Math.round(radius * 10),
        isTargeted ? 1 : 0,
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
        animManager.cancel(`defeat-punch-${enemy.instanceId}`);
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

      // Circular mask
      const mask = new Graphics();
      mask.circle(0, 0, radius);
      mask.fill({ color: 0xffffff });

      // Rim: gold once it is the one you are attacking
      const isStanding = !enemy.isDefeated;
      const isAimedAt = Boolean(isTargeted) && isStanding;
      const baseColor = isAimedAt
        ? COLORS.RIM_TARGETED
        : enemy.isBlocked && isStanding
          ? COLORS.RIM_BLOCKED
          : COLORS.RIM;
      const baseWidth = isAimedAt ? TARGETED_RIM_WIDTH : RIM_WIDTH;
      const border = new Graphics();
      drawRim(border, radius, baseColor, baseWidth);
      border.zIndex = 0;
      tokenContainer.addChild(border);
      rimRecords.set(enemy.instanceId, {
        border,
        radius,
        baseColor,
        baseWidth,
        isDefeated: enemy.isDefeated,
      });

      // Enemy image sprite
      const imageUrl = getEnemyImageUrl(enemy.enemyId);
      let texture: Texture;
      try {
        texture = Assets.get(imageUrl) ?? Texture.EMPTY;
      } catch {
        texture = Texture.EMPTY;
      }

      const sprite = new Sprite(texture);
      sprite.anchor.set(0.5);
      sprite.width = radius * 2;
      sprite.height = radius * 2;
      sprite.mask = mask;
      sprite.zIndex = 1;

      tokenContainer.addChild(mask);
      tokenContainer.addChild(sprite);

      // Out of the fight: defeated, or stopped for now
      let shadeNode: Graphics | null = null;
      if (enemy.isDefeated || enemy.isBlocked) {
        const shade = new Graphics();
        shade.circle(0, 0, radius);
        shade.fill({ color: COLORS.SHADE, alpha: enemy.isDefeated ? DEFEATED_SHADE : BLOCKED_SHADE });
        shade.zIndex = 2;
        shade.eventMode = "none";
        tokenContainer.addChild(shade);
        shadeNode = shade;
      }

      // The whole token listens: Pixi lets the portrait hide the rim behind it from the pointer.
      tokenContainer.eventMode = "static";
      tokenContainer.cursor = "pointer";
      tokenContainer.on("pointertap", () => {
        if (isDestroyedRef.current) return;
        onEnemyClickRef.current?.(enemy.instanceId);
      });

      // Hover effect
      tokenContainer.on("pointerenter", () => {
        if (isDestroyedRef.current) return;
        animManager.animate(trackTokenAnim(`hover-${enemy.instanceId}`), tokenContainer, {
          endScale: 1.05,
          duration: 100,
          easing: Easing.easeOutQuad,
        });
      });

      tokenContainer.on("pointerleave", () => {
        if (isDestroyedRef.current) return;
        animManager.animate(trackTokenAnim(`hover-${enemy.instanceId}`), tokenContainer, {
          endScale: 1,
          duration: 100,
          easing: Easing.easeOutQuad,
        });
      });

      // Entry animation (slam in from above) - only for newly added enemies
      const hasAnimated = animatedEnemiesRef.current.has(enemy.instanceId) || prefersReducedMotion();
      if (!hasAnimated) {
        tokenContainer.alpha = 0;
        tokenContainer.scale.set(2);
        tokenContainer.y = pos.y - 100;

        scheduleTimeout(() => {
          if (isDestroyedRef.current || tokenContainer.destroyed || !tokenContainer.parent) return;
          animManager.animate(trackTokenAnim(`entry-${enemy.instanceId}`), tokenContainer, {
            endY: pos.y,
            endScale: 1,
            endAlpha: 1,
            duration: 500,
            easing: Easing.easeOutBack,
          });
        }, 100 + index * 150);

        // Mark this enemy as animated
        animatedEnemiesRef.current.add(enemy.instanceId);
      }

      // Tactile defeat burst + canonical +Fame pop (hosted on persistent fxLayer)
      if (defeatedBurstSet.has(enemy.instanceId)) {
        if (shadeNode) {
          shadeNode.alpha = 0;
          animManager.animate(trackTokenAnim(`defeat-shade-${enemy.instanceId}`), shadeNode, {
            endAlpha: 1,
            duration: 280,
            easing: Easing.easeOutQuad,
          });
        }
        tokenContainer.scale.set(1.1);
        animManager.animate(trackTokenAnim(`defeat-punch-${enemy.instanceId}`), tokenContainer, {
          endScale: 1,
          duration: 260,
          easing: Easing.easeOutQuad,
        });

        if (fxLayer && !fxLayer.destroyed) {
          const burstKey = `${impact.effectKey}-${enemy.instanceId}`;
          const flash = new Graphics();
          flash.circle(0, 0, radius);
          flash.fill({ color: COLORS.FLASH_DEFEAT, alpha: 0.9 });
          flash.position.set(pos.x, pos.y);
          fxLayer.addChild(flash);
          animManager.animate(`fx-defeat-flash-${burstKey}`, flash, {
            endAlpha: 0,
            duration: 260,
            easing: Easing.easeOutQuad,
            onComplete: () => {
              if (!flash.destroyed) flash.destroy();
            },
          });

          const ring = new Graphics();
          ring.circle(0, 0, radius);
          ring.stroke({ color: COLORS.RING_DEFEAT, width: 5, alpha: 0.95 });
          ring.position.set(pos.x, pos.y);
          fxLayer.addChild(ring);
          animManager.animate(`fx-defeat-ring-${burstKey}`, ring, {
            endScale: 1.38,
            endAlpha: 0,
            duration: 460,
            easing: Easing.easeOutQuad,
            onComplete: () => {
              if (!ring.destroyed) ring.destroy();
            },
          });

          if (impact.fameDelta > 0 && impact.justDefeatedIds.length === 1) {
            const famePop = new Text({
              text: `+${impact.fameDelta} Fame`,
              style: {
                fontFamily: PIXI_FONT_TITLE,
                fontSize: Math.max(22, Math.round(radius * 0.36)),
                fontWeight: "600",
                fill: COLORS.FAME_TEXT,
                stroke: { color: COLORS.FAME_STROKE, width: 5 },
              },
              resolution: Math.max(window.devicePixelRatio ?? 1, 2),
            });
            famePop.anchor.set(0.5);
            famePop.position.set(pos.x, pos.y - radius * 0.08);
            fxLayer.addChild(famePop);
            animManager.animate(`fx-fame-pop-${burstKey}`, famePop, {
              endY: pos.y - radius * 0.85,
              endAlpha: 0,
              duration: 1400,
              easing: Easing.easeOutQuad,
              onUpdate: (progress) => {
                // Keep +Fame crisp and readable during the first half of its rise.
                famePop.alpha = progress < 0.55 ? 1 : Math.max(0, 1 - (progress - 0.55) / 0.45);
              },
              onComplete: () => {
                if (!famePop.destroyed) famePop.destroy();
              },
            });
          }
        }
      } else if (blockedBurstSet.has(enemy.instanceId)) {
        if (shadeNode) {
          shadeNode.alpha = 0;
          animManager.animate(trackTokenAnim(`block-shade-${enemy.instanceId}`), shadeNode, {
            endAlpha: 1,
            duration: 260,
            easing: Easing.easeOutQuad,
          });
        }
        if (fxLayer && !fxLayer.destroyed) {
          const burstKey = `${impact.effectKey}-${enemy.instanceId}`;
          const shieldRing = new Graphics();
          shieldRing.circle(0, 0, radius);
          shieldRing.stroke({ color: COLORS.RING_BLOCK, width: 5, alpha: 0.95 });
          shieldRing.position.set(pos.x, pos.y);
          fxLayer.addChild(shieldRing);
          animManager.animate(`fx-block-ring-${burstKey}`, shieldRing, {
            endScale: 1.26,
            endAlpha: 0,
            duration: 380,
            easing: Easing.easeOutQuad,
            onComplete: () => {
              if (!shieldRing.destroyed) shieldRing.destroy();
            },
          });
        }
      }

      rootContainer.addChild(tokenContainer);
      renderedTokens.set(enemy.instanceId, { signature, container: tokenContainer });
    });

    if (rebuiltAny && activeHoveredTargetRef.current) {
      applyHoveredRimHighlight(activeHoveredTargetRef.current);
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
    enemies,
    row,
    texturesLoaded,
    viewport,
    applyHoveredRimHighlight,
  ]);

  // Update hovered token rim color in place (zero texture or sprite rebuilds).
  useEffect(() => {
    applyHoveredRimHighlight(hoveredTarget);
  }, [hoveredTarget, applyHoveredRimHighlight]);

  return null;
});
