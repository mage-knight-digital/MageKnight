import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { App } from "./App";
import { installUiArtCssVars } from "./assets/ui";
import { loadAtlas } from "./utils/cardAtlas";
import { armBackgroundSpriteWarming } from "./utils/pixiTextureLoader";
import "./styles/fonts.css";
import "./styles/index.css";
import "./styles/animations/tile-reveal.css";

installUiArtCssVars();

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

// Atlas metadata is small and needed for sprite lookups. Large sprite sheets
// are warmed politely one-by-one only after a game's board intro finishes so
// landing/lobby screens and the intro sequence are never starved by 185MB of decodes.
loadAtlas().then(() => {
  createRoot(rootElement).render(
    <StrictMode>
      <App />
    </StrictMode>
  );

  armBackgroundSpriteWarming();
});
