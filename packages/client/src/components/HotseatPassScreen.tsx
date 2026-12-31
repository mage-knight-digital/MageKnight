import { HERO_NAMES, type HeroId } from "@mage-knight/shared";
import "./HotseatPassScreen.css";

interface HotseatPassScreenProps {
  readonly hero?: HeroId;
  readonly onContinue: () => void;
}

export function HotseatPassScreen({ hero, onContinue }: HotseatPassScreenProps) {
  const heroName = hero ? HERO_NAMES[hero] : "Next player";

  return (
    <div className="hotseat-pass wt-scrim-in" role="dialog" aria-modal="true" aria-labelledby="hotseat-pass-title">
      <div className="hotseat-pass__panel wt-modal-in">
        <h2 id="hotseat-pass-title" className="hotseat-pass__title">
          Pass to {heroName}
        </h2>
        <p className="hotseat-pass__copy">
          Your cards stay covered until you reveal them.
        </p>
        <button type="button" className="hotseat-pass__button" onClick={onContinue} autoFocus>
          Reveal turn
        </button>
      </div>
    </div>
  );
}
