import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { App } from "./App";
import { installUiArtCssVars } from "./assets/ui";
import { loadAtlas } from "./utils/cardAtlas";
import { installSoftwareWebGLAttribute } from "./utils/webglCapabilities";
import "./styles/index.css";

installUiArtCssVars();
installSoftwareWebGLAttribute();

if (!document.querySelector('link[data-mk-fonts="true"]')) {
  const fontStylesheet = document.createElement("link");
  fontStylesheet.rel = "stylesheet";
  fontStylesheet.href = "/fonts.css";
  fontStylesheet.dataset["mkFonts"] = "true";
  document.head.appendChild(fontStylesheet);
}

if (import.meta.env.DEV) {
  const originalRAF = window.requestAnimationFrame;
  window.requestAnimationFrame = (callback) => {
    return originalRAF((time) => {
      const start = performance.now();
      callback(time);
      const duration = performance.now() - start;
      if (duration > 50) {
        console.warn(`Slow rAF: ${duration.toFixed(1)}ms`, new Error().stack);
      }
    });
  };
}

const rootElement = document.getElementById("root");
if (!rootElement) {
  throw new Error("Root element not found");
}

// Render Menu immediately without gating FCP on atlas.json; load atlas metadata
// in parallel and arm polite post-intro sprite warming once metadata is ready.
createRoot(rootElement).render(
  <StrictMode>
    <App />
  </StrictMode>
);

void loadAtlas().then(() => {
  void import("./utils/pixiTextureLoader").then((m) => m.armBackgroundSpriteWarming());
});
