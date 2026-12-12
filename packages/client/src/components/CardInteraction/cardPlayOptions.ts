/**
 * The ways a card in hand can be played right now, read from its legal
 * actions. Illegal basic and powered plays are still listed, because the card
 * still prints them; illegal sideways plays are left out.
 */

import type { BasicManaColor, SidewaysAs } from "@mage-knight/shared";
import type { CardActionGroup } from "../../rust/legalActionUtils";

export const CARD_ACTION_BASIC = "basic" as const;
export const CARD_ACTION_POWERED = "powered" as const;
export const CARD_ACTION_SIDEWAYS = "sideways" as const;
const CARD_ACTION_FREE = "free";

export interface CardPlayOption {
  readonly id: string;
  readonly actionType:
    | typeof CARD_ACTION_BASIC
    | typeof CARD_ACTION_POWERED
    | typeof CARD_ACTION_SIDEWAYS;
  readonly isLegal: boolean;
  /** Sideways plays: what the card counts as. */
  readonly sidewaysAs?: SidewaysAs;
  /** Powered plays: the mana it spends, or null when it is free. */
  readonly manaColor?: BasicManaColor | null;
}

export interface CardPlayOptions {
  readonly basic: CardPlayOption;
  /** One entry per way to pay. Always at least one, legal or not. */
  readonly powered: readonly CardPlayOption[];
  readonly sideways: readonly CardPlayOption[];
}

export function buildCardPlayOptions(group: CardActionGroup): CardPlayOptions {
  // Two copies of a card in hand list the same payment twice.
  const payments = [...new Set(group.powered.map((variant) => variant.manaColor as BasicManaColor | null))];

  return {
    basic: { id: CARD_ACTION_BASIC, actionType: CARD_ACTION_BASIC, isLegal: group.basic !== undefined },
    powered:
      payments.length === 0
        ? [{ id: CARD_ACTION_POWERED, actionType: CARD_ACTION_POWERED, isLegal: false }]
        : payments.map((manaColor) => ({
            id: `${CARD_ACTION_POWERED}-${manaColor ?? CARD_ACTION_FREE}`,
            actionType: CARD_ACTION_POWERED,
            isLegal: true,
            manaColor,
          })),
    sideways: [...new Set(group.sideways.map((variant) => variant.sidewaysAs as SidewaysAs))].map(
      (sidewaysAs) => ({
        id: `${CARD_ACTION_SIDEWAYS}-${sidewaysAs}`,
        actionType: CARD_ACTION_SIDEWAYS,
        isLegal: true,
        sidewaysAs,
      }),
    ),
  };
}
