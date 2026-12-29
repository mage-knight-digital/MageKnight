/**
 * CombatStage - lazy-loaded combat Pixi backdrop + DOM overlay bundle,
 * prefetched politely after tabletop load so entering combat is seamless.
 */

import type { ClientCombatState } from "../../rust/types";
import { CombatOverlay } from "./CombatOverlay";
import { PixiCombatOverlay } from "./PixiCombatOverlay";

export interface CombatStageProps {
  readonly combat: ClientCombatState;
}

export function CombatStage({ combat }: CombatStageProps) {
  return (
    <>
      <PixiCombatOverlay />
      <CombatOverlay combat={combat} />
    </>
  );
}

export default CombatStage;
