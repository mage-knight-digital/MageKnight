/**
 * Pure helpers for deciding when pointer hover over the PixiJS hex grid
 * (and its floating HexTooltip) must be suppressed because a modal overlay,
 * drag-pan, hovered hand card, or DOM UI surface sits above the map canvas.
 */

export type BoardPointerSurface = "canvas" | "tooltip" | "dom-ui";

export interface BoardHoverBlockState {
  readonly isOverlayActive: boolean;
  readonly isDragging: boolean;
  readonly pointerSurface: BoardPointerSurface;
  readonly isExternalSuppressed: boolean;
}

export function classifyBoardPointerTarget(
  target: EventTarget | null | undefined,
  canvas: HTMLCanvasElement | null | undefined,
): BoardPointerSurface {
  if (!target || !canvas || target === canvas) {
    return "canvas";
  }
  if (
    typeof Element !== "undefined" &&
    target instanceof Element &&
    target.closest(".hex-tooltip") !== null
  ) {
    return "tooltip";
  }
  return "dom-ui";
}

export function shouldBlockBoardHover(state: BoardHoverBlockState): boolean {
  return (
    state.isOverlayActive ||
    state.isDragging ||
    state.pointerSurface !== "canvas" ||
    state.isExternalSuppressed
  );
}

export function shouldDismissHexTooltipOnBlock(state: BoardHoverBlockState): boolean {
  if (!shouldBlockBoardHover(state)) {
    return false;
  }
  if (
    state.pointerSurface === "tooltip" &&
    !state.isOverlayActive &&
    !state.isDragging &&
    !state.isExternalSuppressed
  ) {
    return false;
  }
  return true;
}
