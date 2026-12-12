/**
 * The castle from the game's own day board beside a column for a title and
 * whatever the player does first: the main menu, or joining a room.
 */

import type { ReactNode } from "react";
import { assetUrl } from "../../assets/assetPaths";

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
          <h1 className="setup-menu__title">{title}</h1>
          {children}
        </div>
      </main>
    </div>
  );
}
