/** Hero portraits cut to hexes and set together like a map tile. */

import { memo, useMemo, type CSSProperties, type ReactNode } from "react";
import type { HeroId } from "@mage-knight/shared";
import { HERO_NAMES, HERO_WOLFHAWK } from "@mage-knight/shared";
import { getHeroTokenUrl } from "../../assets/assetPaths";
import { UI_ART } from "../../assets/ui";
import { layOutHeroTile } from "./heroTileLayout";

/** Portraits whose face would fall outside a centred hex. */
const PORTRAIT_CROP: Partial<Record<HeroId, CSSProperties>> = {
  [HERO_WOLFHAWK]: { height: "132%", translate: "-56% -42.5%" },
};

type HexStyle = CSSProperties & Record<`--${string}`, number>;

interface HeroTileProps {
  readonly heroes: readonly HeroId[];
  readonly className?: string;
  /** Named when the tile is a control, so it reads as a group. */
  readonly label?: string;
  /** Draws one hero. Spread `style` on the element so it lands in its place. */
  readonly renderHero: (heroId: HeroId, index: number, style: CSSProperties) => ReactNode;
}

export function HeroTile({ heroes, className = "", label, renderHero }: HeroTileProps) {
  const layout = useMemo(() => layOutHeroTile(heroes.length), [heroes.length]);
  const size: HexStyle = { "--across": layout.across, "--down": layout.down };

  return (
    <div
      className={`setup-heroes ${className}`}
      role={label ? "group" : undefined}
      aria-label={label}
    >
      <div className="setup-heroes__tile" style={size}>
        {heroes.map((heroId, index) => {
          const { x, y } = layout.hexes[index]!;
          const place: HexStyle = { "--x": x, "--y": y };
          return renderHero(heroId, index, place);
        })}
      </div>
    </div>
  );
}

/** The portrait and nameplate inside one hex. */
export const HeroHexFace = memo(function HeroHexFace({
  heroId,
  note,
  isSelected = false,
}: {
  heroId: HeroId;
  note?: string | null;
  isSelected?: boolean;
}) {
  return (
    <span className="setup-hex__face">
      <img
        className="setup-hex__art"
        src={getHeroTokenUrl(heroId)}
        style={PORTRAIT_CROP[heroId]}
        alt=""
      />
      <img
        className="setup-hex__bezel"
        src={UI_ART.heroHexBezel}
        alt=""
        aria-hidden="true"
      />
      {isSelected && (
        <span
          className="setup-hex__check"
          data-testid={`hero-hex-selected-${heroId}`}
          aria-hidden="true"
        >
          <svg viewBox="0 0 16 16">
            <path
              d="M3.2 8.4 6.5 11.7 13 4.8"
              fill="none"
              stroke="currentColor"
              strokeWidth="2.4"
              strokeLinecap="round"
              strokeLinejoin="round"
            />
          </svg>
        </span>
      )}
      <span className="setup-hex__plate">
        <span className="setup-hex__name">{HERO_NAMES[heroId]}</span>
        {note && <span className="setup-hex__note">{note}</span>}
      </span>
    </span>
  );
});
