/**
 * Demand-driven PixiJS v8 render scheduler.
 *
 * Pixi's built-in `TickerPlugin` calls `app.render()` unconditionally 60 times/sec even
 * when nothing in the scene graph changed (e.g. static combat screens or idle map on
 * software WebGL). Inspecting Pixi v8's internal `RenderGroup` dirty flags before
 * invoking `app.render()` cuts idle WebGL draw calls to 0/sec with zero missed frames.
 */

import { UPDATE_PRIORITY, type Application, type Container } from "pixi.js";

interface PixiRenderGroupBucket {
  readonly index: number;
}

interface PixiRenderGroupLike {
  readonly structureDidChange?: boolean;
  readonly childrenRenderablesToUpdate?: PixiRenderGroupBucket | null;
  readonly childrenToUpdate?: Record<string, PixiRenderGroupBucket | undefined> | null;
  readonly _onRenderContainers?: readonly unknown[] | null;
  readonly isCachedAsTexture?: boolean;
  readonly textureNeedsUpdate?: boolean;
  readonly root?: { readonly didChange?: boolean } | null;
  readonly renderGroupChildren?: readonly PixiRenderGroupLike[] | null;
}

type StageWithRenderGroup = Container & {
  readonly renderGroup?: PixiRenderGroupLike | null;
  readonly didChange?: boolean;
};

function isRenderGroupDirty(rg: PixiRenderGroupLike): boolean {
  if (rg.structureDidChange) return true;
  if (rg.isCachedAsTexture && rg.textureNeedsUpdate) return true;
  if (rg.childrenRenderablesToUpdate && rg.childrenRenderablesToUpdate.index > 0) return true;
  if (rg._onRenderContainers && rg._onRenderContainers.length > 0) return true;

  const byDepth = rg.childrenToUpdate;
  if (byDepth) {
    for (const depth in byDepth) {
      const bucket = byDepth[depth];
      if (bucket && bucket.index > 0) return true;
    }
  }

  const children = rg.renderGroupChildren;
  if (children) {
    for (let i = 0; i < children.length; i++) {
      const child = children[i];
      if (child && isRenderGroupDirty(child)) return true;
    }
  }

  return false;
}

/**
 * Returns true if the Pixi v8 stage has pending structural, transform, or renderable
 * changes that require a WebGL frame render. Falls back to `true` when `renderGroup`
 * metadata is unavailable (e.g. non-standard mock stages).
 *
 * Note: PixiJS v8 sets `stage.didChange = true` when creating the root `RenderGroup`
 * and never resets it on the root container (`updateRenderGroupTransform` only copies
 * `root.localTransform` and only descendant `childrenToUpdate` clear `didChange`).
 * Checking the `RenderGroup` update queues directly avoids permanent false positives.
 */
export function isPixiStageDirty(stage: Container | null | undefined): boolean {
  if (!stage || stage.destroyed) return false;
  const withGroup = stage as StageWithRenderGroup;
  if (!withGroup.renderGroup) return true;
  return isRenderGroupDirty(withGroup.renderGroup);
}

export interface DemandDrivenRenderController {
  /** Guarantee at least `frames` upcoming render passes (e.g. after resize or context restore). */
  readonly requestRender: (frames?: number) => void;
  /** Restore ticker listener cleanup on unmount. */
  readonly detach: () => void;
}

/**
 * Replace Pixi `TickerPlugin`'s unconditional `app.render` listener with a demand-driven
 * render check at `UPDATE_PRIORITY.LOW`. Keeps a 1-frame settle pass after any dirty frame
 * so `@pixi/layout` / `sortChildren` updates always flush on screen.
 */
export function attachDemandDrivenRender(app: Application): DemandDrivenRenderController {
  let forceFrames = 3;
  let settleFrames = 0;
  let lastStageVisible = app.stage?.visible ?? true;
  let lastStageAlpha = app.stage?.alpha ?? 1;

  // Remove Pixi TickerPlugin's unconditional render listener (bound with context `app`).
  try {
    app.ticker.remove(app.render, app);
  } catch {
    // Ignore if ticker was customized or mocked.
  }

  const requestRender = (frames = 2) => {
    if (frames > forceFrames) {
      forceFrames = frames;
    }
  };

  const onTick = () => {
    if (!app.stage || app.stage.destroyed) return;
    const stagePropChanged =
      app.stage.visible !== lastStageVisible || app.stage.alpha !== lastStageAlpha;
    if (stagePropChanged) {
      lastStageVisible = app.stage.visible;
      lastStageAlpha = app.stage.alpha;
    }
    const dirty = stagePropChanged || isPixiStageDirty(app.stage);
    if (dirty) {
      app.render();
      forceFrames = Math.max(0, forceFrames - 1);
      // One trailing settle frame ensures prerender hooks (@pixi/layout) flush cleanly.
      settleFrames = 1;
      return;
    }
    if (forceFrames > 0) {
      forceFrames -= 1;
      app.render();
      return;
    }
    if (settleFrames > 0) {
      settleFrames -= 1;
      if (isPixiStageDirty(app.stage)) {
        app.render();
      }
    }
  };

  app.ticker.add(onTick, undefined, UPDATE_PRIORITY.LOW);

  const canvas = app.canvas;
  const onContextRestored = () => requestRender(2);
  canvas?.addEventListener?.("webglcontextrestored", onContextRestored);

  return {
    requestRender,
    detach: () => {
      canvas?.removeEventListener?.("webglcontextrestored", onContextRestored);
      try {
        app.ticker.remove(onTick);
      } catch {
        // Ticker may already be destroyed during HMR/unmount.
      }
    },
  };
}
