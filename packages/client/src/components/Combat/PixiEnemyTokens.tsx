/**
 * PixiEnemyTokens - the round tokens of the enemies you are fighting.
 *
 * Their names and buttons are drawn under them by PixiEnemyCard.
 */

import { useEffect, useRef, useId, useState } from "react";
import { Container, Graphics, Sprite, Texture, Assets } from "pixi.js";
import type { ClientCombatEnemy } from "@mage-knight/shared";
import { usePixiApp } from "../../contexts/PixiAppContext";
import { AnimationManager, Easing } from "../GameBoard/pixi/animations";
import { useViewport } from "../../hooks/useViewport";
import { PIXI_Z_INDEX } from "../../utils/pixiLayers";
import { prefersReducedMotion } from "../../utils/reducedMotion";
import { getEnemyRow } from "./combatLayout";
import { getEnemyImageUrl } from "../../assets/assetPaths";

const COLORS = {
  RIM: 0x1b2438,
  RIM_TARGETED: 0xefc337,
  RIM_BLOCKED: 0x8fc4ea,
  SHADE: 0x1b2438,
};
const RIM_WIDTH = 5;
const TARGETED_RIM_WIDTH = 8;
const DEFEATED_SHADE = 0.72;
const BLOCKED_SHADE = 0.35;

interface EnemyTokenData {
  enemy: ClientCombatEnemy;
  isTargeted?: boolean;
}

interface PixiEnemyTokensProps {
  enemies: EnemyTokenData[];
  onEnemyClick?: (instanceId: string) => void;
}

export function PixiEnemyTokens({ enemies, onEnemyClick }: PixiEnemyTokensProps) {
  const uniqueId = useId();
  const { app, overlayLayer } = usePixiApp();
  const viewport = useViewport();
  const rootContainerRef = useRef<Container | null>(null);
  const animManagerRef = useRef<AnimationManager | null>(null);
  const isDestroyedRef = useRef(false);
  const textureKey = enemies.map((enemy) => enemy.enemy.enemyId).join("|");
  const [loadedTextureKey, setLoadedTextureKey] = useState<string | null>(null);
  const texturesLoaded = loadedTextureKey === textureKey;
  // Track which enemies have already played their entry animation
  const animatedEnemiesRef = useRef<Set<string>>(new Set());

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

  // Build the enemy tokens
  useEffect(() => {
    if (!app || !overlayLayer || !texturesLoaded) return;
    isDestroyedRef.current = false;

    const { centers, tokenRadius: radius } = getEnemyRow(viewport, enemies.length);

    // Create root container
    const rootContainer = new Container();
    rootContainer.label = `enemy-tokens-${uniqueId}`;
    rootContainer.zIndex = PIXI_Z_INDEX.ENEMY_TOKENS;
    rootContainer.sortableChildren = true;

    overlayLayer.addChild(rootContainer);
    overlayLayer.sortChildren();
    rootContainerRef.current = rootContainer;

    // Create animation manager
    const animManager = new AnimationManager();
    animManager.attach(app.ticker);
    animManagerRef.current = animManager;

    // Create each enemy token
    enemies.forEach((data, index) => {
      const { enemy, isTargeted } = data;
      const pos = centers[index];
      if (!pos) return;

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
      const border = new Graphics();
      border.circle(0, 0, radius + RIM_WIDTH / 2);
      border.fill({ color: COLORS.RIM });
      border.stroke({
        color: isAimedAt ? COLORS.RIM_TARGETED : enemy.isBlocked && isStanding ? COLORS.RIM_BLOCKED : COLORS.RIM,
        width: isAimedAt ? TARGETED_RIM_WIDTH : RIM_WIDTH,
      });
      border.zIndex = 0;
      tokenContainer.addChild(border);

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
      if (enemy.isDefeated || enemy.isBlocked) {
        const shade = new Graphics();
        shade.circle(0, 0, radius);
        shade.fill({ color: COLORS.SHADE, alpha: enemy.isDefeated ? DEFEATED_SHADE : BLOCKED_SHADE });
        shade.zIndex = 2;
        shade.eventMode = "none";
        tokenContainer.addChild(shade);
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
        animManager.animate(`hover-${enemy.instanceId}`, tokenContainer, {
          endScale: 1.05,
          duration: 100,
          easing: Easing.easeOutQuad,
        });
      });

      tokenContainer.on("pointerleave", () => {
        if (isDestroyedRef.current) return;
        animManager.animate(`hover-${enemy.instanceId}`, tokenContainer, {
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

        setTimeout(() => {
          if (isDestroyedRef.current || !tokenContainer.parent) return;
          animManager.animate(`entry-${enemy.instanceId}`, tokenContainer, {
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

      rootContainer.addChild(tokenContainer);
    });

    return () => {
      isDestroyedRef.current = true;

      if (animManagerRef.current) {
        animManagerRef.current.cancelAll();
        animManagerRef.current.detach();
        animManagerRef.current = null;
      }

      if (rootContainerRef.current) {
        if (rootContainerRef.current.parent) {
          rootContainerRef.current.parent.removeChild(rootContainerRef.current);
        }
        rootContainerRef.current.destroy({ children: true });
        rootContainerRef.current = null;
      }
    };
  }, [app, overlayLayer, uniqueId, enemies, texturesLoaded, viewport]);

  return null;
}
