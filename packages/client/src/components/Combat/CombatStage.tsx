/**
 * CombatStage - lazy-loaded combat Pixi backdrop + DOM overlay bundle,
 * prefetched politely after tabletop load so entering combat is seamless.
 */

import type { ClientCombatState } from "../../rust/types";
import { CombatOverlay } from "./CombatOverlay";
import { PixiCombatOverlay } from "./PixiCombatOverlay";

export interface CombatStageProps {
  readonly combat: ClientCombatState;
  readonly isOfferViewVisible?: boolean;
}

export function CombatStage({ combat, isOfferViewVisible = false }: CombatStageProps) {
  return (
    <>
      <PixiCombatOverlay />
      <CombatOverlay combat={combat} isOfferViewVisible={isOfferViewVisible} />
    </>
  );
}

export default CombatStage;
