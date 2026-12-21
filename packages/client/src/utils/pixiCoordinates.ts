export interface CanvasRectLike {
  readonly left: number;
  readonly top: number;
  readonly width: number;
  readonly height: number;
}

export interface ScreenSizeLike {
  readonly width: number;
  readonly height: number;
}

export interface Point2D {
  readonly x: number;
  readonly y: number;
}

/**
 * Convert a viewport CSS point (`MouseEvent.clientX`/`clientY`) into Pixi
 * canvas screen coordinates, accounting for canvas origin offset and CSS scale.
 */
export function viewportPointToCanvasPoint(
  canvasRect: CanvasRectLike,
  screenSize: ScreenSizeLike,
  clientX: number,
  clientY: number,
): Point2D {
  const scaleX = canvasRect.width > 0 ? screenSize.width / canvasRect.width : 1;
  const scaleY = canvasRect.height > 0 ? screenSize.height / canvasRect.height : 1;
  return {
    x: (clientX - canvasRect.left) * scaleX,
    y: (clientY - canvasRect.top) * scaleY,
  };
}

/**
 * Convert a Pixi canvas screen coordinate back into viewport CSS coordinates
 * (`clientX`/`clientY` space) for hit-testing and automated pointer input.
 */
export function canvasPointToViewportPoint(
  canvasRect: CanvasRectLike,
  screenSize: ScreenSizeLike,
  canvasX: number,
  canvasY: number,
): Point2D {
  const scaleX = screenSize.width > 0 ? canvasRect.width / screenSize.width : 1;
  const scaleY = screenSize.height > 0 ? canvasRect.height / screenSize.height : 1;
  return {
    x: canvasRect.left + canvasX * (canvasRect.width > 0 ? scaleX : 1),
    y: canvasRect.top + canvasY * (canvasRect.height > 0 ? scaleY : 1),
  };
}
