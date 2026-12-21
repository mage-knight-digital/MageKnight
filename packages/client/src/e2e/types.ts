import type { IntroPhase } from "../contexts/GameIntroContext";

export interface ViewportPoint {
  readonly x: number;
  readonly y: number;
}

export interface ViewportBounds {
  readonly left: number;
  readonly top: number;
  readonly width: number;
  readonly height: number;
}

export interface RenderedHexTarget {
  readonly key: string;
  readonly q: number;
  readonly r: number;
  readonly isReachable: boolean;
  readonly isAdjacent: boolean;
  readonly viewportPoint: ViewportPoint;
}

export interface RenderedHandCardTarget {
  readonly originalIndex: number;
  readonly visibleIndex: number;
  readonly cardId: string;
  readonly viewportPoint: ViewportPoint;
  readonly bounds: ViewportBounds;
}

export interface MkE2EIntroStatus {
  readonly phase: IntroPhase;
  readonly isIntroComplete: boolean;
  readonly isBoardLoading: boolean;
}

export interface MkE2EBoardStatus {
  readonly renderedEpoch: number | null;
  readonly isSettling: boolean;
  readonly heroCoord: { readonly q: number; readonly r: number } | null;
  readonly heroViewportPoint: ViewportPoint | null;
  readonly hexTargets: readonly RenderedHexTarget[];
}

export interface MkE2EHandStatus {
  readonly renderedEpoch: number | null;
  readonly isActive: boolean;
  readonly viewMode: string;
  readonly isSettling: boolean;
  readonly hoveredIndex: number | null;
  readonly cards: readonly RenderedHandCardTarget[];
}

export interface MkE2ERendererHealth {
  readonly rendererType: number | null;
  readonly maxTextureSize: number | null;
  readonly glError: number | null;
  readonly placeholderTexturesDetected: number;
}

/**
 * Read-only geometry, rendered-epoch, and settling bridge exposed on
 * `window.__mkE2E__` strictly when built with `MK_E2E_BRIDGE=1`.
 */
export interface MkE2EBridge {
  getIntroStatus(): MkE2EIntroStatus;
  getBoardStatus(): MkE2EBoardStatus;
  getHandTargets(): MkE2EHandStatus;
  getRendererHealth(): MkE2ERendererHealth;
}
