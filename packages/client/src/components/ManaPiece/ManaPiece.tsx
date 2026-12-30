import { memo } from "react";
import type { ManaColor } from "@mage-knight/shared";
import { getManaIconUrl } from "../../assets/assetPaths";
import { MANA_CRYSTAL_ART, UI_ART } from "../../assets/ui";
import "./ManaPiece.css";

export type ManaPieceVariant = "token" | "die" | "crystal";

interface ManaPieceProps {
  readonly color: ManaColor;
  /** Leave empty when the words beside it already name the colour. */
  readonly alt?: string;
  readonly className?: string;
  /** Visual form: loose circular token (default), brass-framed cube die, or faceted crystal gem. */
  readonly variant?: ManaPieceVariant;
}

/** A mana symbol on a face it stands out on. Fills the box it is given. */
export const ManaPiece = memo(function ManaPiece({ color, alt = "", className, variant = "token" }: ManaPieceProps) {
  const classNames = [
    "mana-piece",
    `mana-piece--${color}`,
    variant !== "token" && `mana-piece--${variant}`,
    className,
  ]
    .filter(Boolean)
    .join(" ");

  if (variant === "crystal") {
    return (
      <span className={classNames} data-variant="crystal">
        <img className="mana-piece__crystal" src={MANA_CRYSTAL_ART[color]} alt={alt} />
      </span>
    );
  }

  if (variant === "die") {
    return (
      <span className={classNames} data-variant="die">
        <span className="mana-piece__die-window" aria-hidden="true" />
        <img className="mana-piece__symbol" src={getManaIconUrl(color)} alt={alt} />
        <img className="mana-piece__bezel" src={UI_ART.manaDieBezelSlim} alt="" aria-hidden="true" />
      </span>
    );
  }

  return (
    <span className={classNames}>
      <img src={getManaIconUrl(color)} alt={alt} />
    </span>
  );
});
