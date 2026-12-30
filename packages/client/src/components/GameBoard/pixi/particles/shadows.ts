/**
 * Shadow Effects
 *
 * Drop shadows for 3D rising effects on tiles and small objects.
 * Geometry is built ONCE in the constructor and driven purely via Pixi
 * transform/alpha properties (zero per-frame allocations or tessellation rebuilds).
 */

import { Container, Graphics } from "pixi.js";
import type { PixelPosition } from "../types";
import { get7HexClusterVertices } from "./outlineTracers";
import { rotatePoint } from "../hexMath";

const DROP_SHADOW_BASE_ALPHA = 0.25;

/**
 * Drop shadow for 3D rising effect - uses hex cluster shape.
 */
export class DropShadow {
  private graphics: Graphics;
  private _scale = 1;
  private _alpha = 0.3;
  private _offsetY = 0;

  constructor(
    private container: Container,
    private center: PixelPosition,
    hexSize: number
  ) {
    this.graphics = new Graphics();
    this.graphics.zIndex = -1; // Below other content

    // Build the rotated 18-vertex hex-cluster polygon ONCE at local origin (0, 0).
    const rawVertices = get7HexClusterVertices(hexSize);
    const localPoints: number[] = new Array(rawVertices.length * 2);
    for (let i = 0; i < rawVertices.length; i++) {
      const v = rawVertices[i]!;
      const rotated = rotatePoint(v.x, v.y);
      localPoints[i * 2] = rotated.x;
      localPoints[i * 2 + 1] = rotated.y;
    }
    this.graphics.poly(localPoints).fill({ color: 0x000000, alpha: 1 });

    this.applyTransform();
    this.container.addChild(this.graphics);
  }

  getGraphics(): Graphics {
    return this.graphics;
  }

  set scale(value: number) {
    if (this._scale === value) return;
    this._scale = value;
    if (!this.graphics.destroyed) {
      this.graphics.scale.set(value);
    }
  }

  get scale(): number {
    return this._scale;
  }

  set alpha(value: number) {
    if (this._alpha === value) return;
    this._alpha = value;
    if (!this.graphics.destroyed) {
      this.graphics.alpha = Math.max(0, Math.min(1, value)) * (DROP_SHADOW_BASE_ALPHA / 0.3);
    }
  }

  get alpha(): number {
    return this._alpha;
  }

  set offsetY(value: number) {
    if (this._offsetY === value) return;
    this._offsetY = value;
    if (!this.graphics.destroyed) {
      this.graphics.position.set(this.center.x, this.center.y + value);
    }
  }

  get offsetY(): number {
    return this._offsetY;
  }

  private applyTransform(): void {
    this.graphics.position.set(this.center.x, this.center.y + this._offsetY);
    this.graphics.scale.set(this._scale);
    this.graphics.alpha = Math.max(0, Math.min(1, this._alpha)) * (DROP_SHADOW_BASE_ALPHA / 0.3);
  }

  destroy(): void {
    if (this.graphics.destroyed) return;
    if (!this.container.destroyed) {
      this.container.removeChild(this.graphics);
    }
    this.graphics.destroy();
  }
}

/**
 * Simple circular drop shadow for small objects like enemies.
 * Geometry is built ONCE and scaled/faded via Pixi transform properties.
 */
export class CircleShadow {
  private graphics: Graphics;
  private _scale = 1;
  private _alpha = 0.3;

  constructor(
    private container: Container,
    private center: PixelPosition,
    radius: number
  ) {
    this.graphics = new Graphics();
    this.graphics.zIndex = -1;
    this.graphics.circle(0, 0, radius).fill({ color: 0x000000, alpha: 1 });
    this.graphics.position.set(this.center.x, this.center.y);
    this.graphics.scale.set(this._scale);
    this.graphics.alpha = this._alpha;
    this.container.addChild(this.graphics);
  }

  getGraphics(): Graphics {
    return this.graphics;
  }

  set scale(value: number) {
    if (this._scale === value) return;
    this._scale = value;
    if (!this.graphics.destroyed) {
      this.graphics.scale.set(value);
    }
  }

  get scale(): number {
    return this._scale;
  }

  set alpha(value: number) {
    if (this._alpha === value) return;
    this._alpha = value;
    if (!this.graphics.destroyed) {
      this.graphics.alpha = Math.max(0, Math.min(1, value));
    }
  }

  get alpha(): number {
    return this._alpha;
  }

  destroy(): void {
    if (this.graphics.destroyed) return;
    if (!this.container.destroyed) {
      this.container.removeChild(this.graphics);
    }
    this.graphics.destroy();
  }
}
