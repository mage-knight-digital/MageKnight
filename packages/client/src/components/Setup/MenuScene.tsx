/**
 * The castle from the game's own day board beside a column for a title and
 * whatever the player does first: the main menu, or joining a room.
 */

import type { ReactNode } from "react";
import { assetUrl } from "../../assets/assetPaths";
import { UI_ART } from "../../assets/ui";

interface MenuSceneProps {
  readonly title: string;
  readonly children: ReactNode;
}

export function MenuScene({ title, children }: MenuSceneProps) {
  return (
    <div className="setup-screen">
      <main className="setup-menu">
        <div className="setup-menu__scene" aria-hidden="true">
          <div
            className="setup-menu__art"
            style={{ backgroundImage: `url(${assetUrl("heroes/day_board.png")})` }}
          />
        </div>

        <div className="setup-menu__panel">
          <div className="setup-menu__masthead">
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
          {children}
        </div>
      </main>
    </div>
  );
}
