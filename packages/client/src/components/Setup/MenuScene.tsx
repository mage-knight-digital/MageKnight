/**
 * Painted twilight citadel vista beside a column for a title and
 * whatever the player does first: the main menu, or joining a room.
 *
 * When `panelKey` changes (e.g., Menu ↔ Join), `.setup-menu__scene` stays
 * mounted so the vista remains anchored with zero re-zoom or flash while only
 * the panel contents crossfade/slide.
 */

import type { ReactNode } from "react";
import { UI_ART } from "../../assets/ui";
import "./SetupScreen.css";

export type SetupViewDir = "in" | "out";

interface MenuSceneProps {
  readonly title: string;
  readonly panelKey?: string;
  readonly viewDir?: SetupViewDir;
  /** When true (e.g., JoinGame stage-2 hero picker), hides the vista so the full setup screen fills the shell without unmounting children. */
  readonly isFullScreen?: boolean;
  /** Set true after initial mount when switching panels (Menu ↔ Join) to run the 200ms crossfade/slide. */
  readonly animatePanelSwap?: boolean;
  readonly children: ReactNode;
}

export function MenuScene({
  title,
  panelKey,
  viewDir,
  isFullScreen = false,
  animatePanelSwap = false,
  children,
}: MenuSceneProps) {
  return (
    <div
      className={`setup-screen${isFullScreen ? " setup-screen--lobby-takeover" : ""}`}
      data-view-dir={viewDir}
    >
      <main
        className={`setup-menu${isFullScreen ? " setup-menu--fullscreen" : ""}${panelKey === "join" ? " setup-menu--join" : ""}`}
      >
        <div
          className="setup-menu__scene"
          aria-hidden="true"
          hidden={isFullScreen}
        >
          <div
            className="setup-menu__art"
            style={{ backgroundImage: `url("${UI_ART.menuCitadelVista}")` }}
          />
        </div>

        <div className={`setup-menu__panel${isFullScreen ? " setup-menu__panel--fullscreen" : ""}`}>
          {!isFullScreen && (
            <div
              className={`setup-menu__masthead${animatePanelSwap ? " setup-menu__panel-swap" : ""}`}
              key={panelKey ? `masthead:${panelKey}` : undefined}
            >
              <img
                className="setup-menu__crest"
                src={UI_ART.crestSunDay}
                alt=""
                aria-hidden="true"
              />
              <h1 className="setup-menu__title">{title}</h1>
              <img
                className="setup-menu__divider"
                src={UI_ART.cardTrayDivider}
                alt=""
                aria-hidden="true"
              />
            </div>
          )}
          <div
            className={`setup-menu__content${animatePanelSwap ? " setup-menu__panel-swap" : ""}`}
            key={panelKey ? `content:${panelKey}` : undefined}
          >
            {children}
          </div>
        </div>
      </main>
    </div>
  );
}
