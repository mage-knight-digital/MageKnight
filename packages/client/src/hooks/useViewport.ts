import { useEffect, useState } from "react";
import type { Viewport } from "../components/CardInteraction/cardStageGeometry";

const FALLBACK_VIEWPORT: Viewport = { width: 1280, height: 720 };

function readViewport(): Viewport {
  if (typeof window === "undefined") return FALLBACK_VIEWPORT;
  return { width: window.innerWidth, height: window.innerHeight };
}

/** The window's size, kept up to date, for what cannot be sized in CSS. */
export function useViewport(): Viewport {
  const [viewport, setViewport] = useState(readViewport);
  useEffect(() => {
    const handleResize = () => setViewport(readViewport());
    window.addEventListener("resize", handleResize);
    return () => window.removeEventListener("resize", handleResize);
  }, []);
  return viewport;
}
