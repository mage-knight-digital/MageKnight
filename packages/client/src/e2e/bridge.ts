import type {
  MkE2EBoardStatus,
  MkE2EBridge,
  MkE2EHandStatus,
  MkE2EIntroStatus,
  MkE2ERendererHealth,
} from "./types";

declare global {
  interface Window {
    __mkE2E__?: MkE2EBridge;
  }
}

export const IS_E2E_BRIDGE_ENABLED =
  typeof __MK_E2E__ !== "undefined" && __MK_E2E__ === true;

type Provider<T> = () => T;

const DEFAULT_INTRO: MkE2EIntroStatus = {
  phase: "idle",
  isIntroComplete: false,
  isBoardLoading: true,
};

const DEFAULT_BOARD: MkE2EBoardStatus = {
  renderedEpoch: null,
  isSettling: false,
  heroCoord: null,
  heroViewportPoint: null,
  hexTargets: [],
};

const DEFAULT_HAND: MkE2EHandStatus = {
  renderedEpoch: null,
  isActive: false,
  viewMode: "board",
  isSettling: false,
  hoveredIndex: null,
  cards: [],
};

const DEFAULT_RENDERER: MkE2ERendererHealth = {
  rendererType: null,
  maxTextureSize: null,
  glError: null,
  placeholderTexturesDetected: 0,
};

let introProvider: Provider<MkE2EIntroStatus> | null = null;
let boardProvider: Provider<MkE2EBoardStatus> | null = null;
let handProvider: Provider<MkE2EHandStatus> | null = null;
let rendererProvider: Provider<MkE2ERendererHealth> | null = null;

function ensureBridgeInstalled(): void {
  if (!IS_E2E_BRIDGE_ENABLED || typeof window === "undefined") return;
  if (window.__mkE2E__) return;

  window.__mkE2E__ = {
    getIntroStatus: () => (introProvider ? introProvider() : DEFAULT_INTRO),
    getBoardStatus: () => (boardProvider ? boardProvider() : DEFAULT_BOARD),
    getHandTargets: () => (handProvider ? handProvider() : DEFAULT_HAND),
    getRendererHealth: () => (rendererProvider ? rendererProvider() : DEFAULT_RENDERER),
  };
}

function registerSlot<T>(
  assign: (fn: Provider<T> | null) => void,
  provider: Provider<T>,
): () => void {
  if (!IS_E2E_BRIDGE_ENABLED) return () => {};
  ensureBridgeInstalled();
  assign(provider);
  return () => {
    assign(null);
  };
}

export function registerE2EIntroProvider(provider: Provider<MkE2EIntroStatus>): () => void {
  return registerSlot((fn) => {
    introProvider = fn;
  }, provider);
}

export function registerE2EBoardProvider(provider: Provider<MkE2EBoardStatus>): () => void {
  return registerSlot((fn) => {
    boardProvider = fn;
  }, provider);
}

export function registerE2EHandProvider(provider: Provider<MkE2EHandStatus>): () => void {
  return registerSlot((fn) => {
    handProvider = fn;
  }, provider);
}

export function registerE2ERendererProvider(provider: Provider<MkE2ERendererHealth>): () => void {
  return registerSlot((fn) => {
    rendererProvider = fn;
  }, provider);
}
