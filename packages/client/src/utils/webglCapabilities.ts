/**
 * Lightweight WebGL capability detection for adapting rendering and speculative
 * background asset warming to software-rasterized or data-constrained clients.
 */

const SOFTWARE_WEBGL_PATTERN = /swiftshader|llvmpipe|softpipe|software|basic render/i;
const SOFTWARE_WEBGL_DOM_ATTR = "data-software-webgl";

let cachedSoftwareWebGL: boolean | null = null;

function syncSoftwareWebGLDomAttr(isSoftware: boolean): void {
  if (typeof document === "undefined" || !document.documentElement) return;
  if (isSoftware) {
    document.documentElement.setAttribute(SOFTWARE_WEBGL_DOM_ATTR, "true");
  } else {
    document.documentElement.removeAttribute(SOFTWARE_WEBGL_DOM_ATTR);
  }
}

function readRendererString(gl: WebGLRenderingContext | WebGL2RenderingContext): string {
  try {
    const debugInfo = gl.getExtension("WEBGL_debug_renderer_info");
    if (debugInfo) {
      const unmasked = gl.getParameter(debugInfo.UNMASKED_RENDERER_WEBGL);
      if (typeof unmasked === "string" && unmasked.length > 0) {
        return unmasked;
      }
    }
    const renderer = gl.getParameter(gl.RENDERER);
    return typeof renderer === "string" ? renderer : "";
  } catch {
    return "";
  }
}

function createProbeContext(
  attrs?: WebGLContextAttributes,
): { canvas: HTMLCanvasElement; gl: WebGLRenderingContext | WebGL2RenderingContext } | null {
  if (typeof document === "undefined") return null;
  const canvas = document.createElement("canvas");
  canvas.width = 1;
  canvas.height = 1;
  try {
    const gl = (canvas.getContext("webgl2", attrs) ??
      canvas.getContext("webgl", attrs)) as WebGL2RenderingContext | WebGLRenderingContext | null;
    if (!gl) {
      canvas.width = 0;
      canvas.height = 0;
      return null;
    }
    return { canvas, gl };
  } catch {
    canvas.width = 0;
    canvas.height = 0;
    return null;
  }
}

/**
 * Returns true when WebGL is backed by a software rasterizer (SwiftShader,
 * llvmpipe, softpipe, Microsoft Basic Render Driver) or fails
 * `failIfMajorPerformanceCaveat: true`. Returns false on hardware GPUs and
 * non-WebGL test environments (jsdom/happy-dom).
 *
 * Intentionally avoids calling `WEBGL_lose_context.loseContext()` because
 * Chromium logs a `WebGL: CONTEXT_LOST` console warning on forced loss.
 */
export function isSoftwareWebGLRenderer(): boolean {
  if (cachedSoftwareWebGL !== null) return cachedSoftwareWebGL;
  if (typeof document === "undefined") {
    cachedSoftwareWebGL = false;
    return false;
  }

  const strictProbe = createProbeContext({ failIfMajorPerformanceCaveat: true });
  if (strictProbe) {
    const renderer = readRendererString(strictProbe.gl);
    strictProbe.canvas.width = 0;
    strictProbe.canvas.height = 0;
    cachedSoftwareWebGL = SOFTWARE_WEBGL_PATTERN.test(renderer);
    syncSoftwareWebGLDomAttr(cachedSoftwareWebGL);
    return cachedSoftwareWebGL;
  }

  // Strict context creation failed: distinguish software WebGL (fallback succeeds)
  // from environments without WebGL at all (happy-dom/jsdom, where fallback is also null).
  const fallbackProbe = createProbeContext({ failIfMajorPerformanceCaveat: false });
  if (fallbackProbe) {
    fallbackProbe.canvas.width = 0;
    fallbackProbe.canvas.height = 0;
    cachedSoftwareWebGL = true;
    syncSoftwareWebGLDomAttr(true);
    return true;
  }

  cachedSoftwareWebGL = false;
  syncSoftwareWebGLDomAttr(false);
  return false;
}

/**
 * Publish `data-software-webgl="true"` on `<html>` once at startup so CSS can swap
 * CPU-heavy Gaussian `filter: drop-shadow(...)` passes for crisp box-shadows on SwiftShader
 * without altering Hardware GPU visuals.
 */
export function installSoftwareWebGLAttribute(): boolean {
  const isSoftware = isSoftwareWebGLRenderer();
  syncSoftwareWebGLDomAttr(isSoftware);
  return isSoftware;
}

/**
 * Returns true when speculative multi-sheet background preloading should be
 * skipped so CPU, RAM, or metered bandwidth is not consumed for unseen sheets.
 * Visible sheets continue to load on demand via Pixi `Assets.load` / CSS.
 */
export function shouldSkipSpeculativeAssetWarming(): boolean {
  if (isSoftwareWebGLRenderer()) return true;
  const connection =
    typeof navigator !== "undefined"
      ? (navigator as Navigator & { connection?: { saveData?: boolean } }).connection
      : undefined;
  return connection?.saveData === true;
}

/** Test-only override/reset for cached WebGL capability detection. */
export function setSoftwareWebGLRendererForTests(value: boolean | null): void {
  cachedSoftwareWebGL = value;
  if (value !== null) {
    syncSoftwareWebGLDomAttr(value);
  } else {
    syncSoftwareWebGLDomAttr(false);
  }
}
