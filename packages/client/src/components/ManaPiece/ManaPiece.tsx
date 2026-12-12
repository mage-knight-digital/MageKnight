import type { ManaColor } from "@mage-knight/shared";
import { getManaIconUrl } from "../../assets/assetPaths";
import "./ManaPiece.css";

interface ManaPieceProps {
  readonly color: ManaColor;
  /** Leave empty when the words beside it already name the colour. */
  readonly alt?: string;
  readonly className?: string;
}

/** A mana symbol on a face it stands out on. Fills the box it is given. */
export function ManaPiece({ color, alt = "", className }: ManaPieceProps) {
  const classNames = ["mana-piece", `mana-piece--${color}`, className].filter(Boolean).join(" ");
  return (
    <span className={classNames}>
      <img src={getManaIconUrl(color)} alt={alt} />
    </span>
  );
}
