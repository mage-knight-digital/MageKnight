import { describe, expect, it, mock } from "bun:test";
import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { act, useEffect } from "react";
import {
  BASE_HEROES,
  CARD_RAGE,
  COMBAT_PHASE_ASSIGN_DAMAGE,
  COMBAT_PHASE_BLOCK,
  ELEMENT_PHYSICAL,
  ENEMY_DIGGERS,
  ENEMY_GUARDSMEN,
  ENEMY_ORC_SKIRMISHERS,
  HERO_ARYTHEA,
  HERO_KRANG,
  PLAY_SIDEWAYS_AS_ATTACK,
  PLAY_SIDEWAYS_AS_BLOCK,
  PLAY_SIDEWAYS_AS_INFLUENCE,
  PLAY_SIDEWAYS_AS_MOVE,
  UNIT_ALTEM_MAGES,
  UNIT_GUARDIAN_GOLEMS,
  UNIT_HERBALIST,
  UNIT_ILLUSIONISTS,
  UNIT_PEASANTS,
  UNIT_STATE_READY,
  UNIT_UTEM_GUARDSMEN,
  type CardId,
} from "@mage-knight/shared";
import { ActivityFeed } from "../src/components/ActivityFeed/ActivityFeed";
import {
  CardInteractionProvider,
  UnifiedCardMenu,
  useCardInteraction,
  type CardInteractionAction,
  type CardInteractionState,
} from "../src/components/CardInteraction";
import { CARD_INTERACTION_OPEN_MENU } from "../src/components/CardInteraction/types";
import { CombatPhaseTrack } from "../src/components/Combat/CombatPhaseTrack";
import {
  computeTotalIncomingDamage,
  getBlockMovePreview,
  getEnemyStatusMathReadout,
} from "../src/components/Combat/combatMathPreview";
import { countActionableReadyUnits, PlayerHand } from "../src/components/Hand/PlayerHand";
import { OfferView } from "../src/components/OfferView/OfferView";
import { getUnitRecruitSiteLabels } from "../src/components/OfferView/offerViewModel";
import { MusterStep } from "../src/components/Setup/MusterStep";
import { AnimationDispatcherProvider } from "../src/contexts/AnimationDispatcherContext";
import { GameContext } from "../src/contexts/GameContext";
import { GameIntroProvider } from "../src/contexts/GameIntroContext";
import { OverlayProvider } from "../src/contexts/OverlayContext";
import { PixiAppProvider } from "../src/contexts/PixiAppContext";
import { groupCardActions } from "../src/rust/legalActionUtils";
import {
  PENDING_KIND_SITE_REWARD_CHOICE,
  type ClientEnemyAttackDamage,
  type LegalAction,
} from "../src/rust/types";
import {
  createCombatEnemy,
  createCombatState,
  createMinimalPlayer,
  createMinimalState,
  createMockGameContext,
  createZeroCombatAccumulator,
} from "./helpers/clientStateFixtures";
import { mountInDom } from "./helpers/domTestHarness";

const CARD_FIREBALL = "fireball" as CardId;
const CARD_AMBUSH = "ambush" as CardId;

interface CardHandle {
  state: CardInteractionState;
  dispatch: (action: CardInteractionAction) => void;
}

function CardProbe({ handle }: { readonly handle: CardHandle }) {
  const { state, dispatch } = useCardInteraction();
  useEffect(() => {
    handle.state = state;
    handle.dispatch = dispatch;
  });
  return null;
}

function makeAttackDamage(remainingDamage: number, totalDamage = remainingDamage): ClientEnemyAttackDamage {
  return {
    totalDamage,
    remainingDamage,
    element: ELEMENT_PHYSICAL,
    isBrutal: false,
    isPoison: false,
    isParalyze: false,
  };
}

describe("Pass 3 Wave 3: Combat Awareness, Card Staging, Offers, Muster & Chronicle", () => {
  describe("Pillar 1: Actionable Ready-Units badge, Assign Damage queue, Total Incoming & Multi-Attack clarity", () => {
    it("counts distinct actionable units across ActivateUnit and AssignDamageToUnit and renders badge on Units tab", () => {
      const units = [
        {
          instanceId: "u_peasants",
          unitId: UNIT_PEASANTS,
          level: 1,
          state: UNIT_STATE_READY,
          wounded: false,
          woundCount: 0,
        },
        {
          instanceId: "u_herbalists",
          unitId: UNIT_HERBALIST,
          level: 1,
          state: UNIT_STATE_READY,
          wounded: false,
          woundCount: 0,
        },
      ];
      const player = createMinimalPlayer({ units, hand: [CARD_RAGE] });

      const abilityActions: LegalAction[] = [
        { ActivateUnit: { unit_instance_id: "u_peasants", ability_index: 0 } },
        { ActivateUnit: { unit_instance_id: "u_peasants", ability_index: 1 } },
        { ActivateUnit: { unit_instance_id: "u_herbalists", ability_index: 0 } },
      ];
      expect(countActionableReadyUnits(player, abilityActions)).toEqual({
        total: 2,
        abilityCount: 2,
        damageAbsorbCount: 0,
      });

      const damageActions: LegalAction[] = [
        { AssignDamageToUnit: { enemy_index: 0, attack_index: 0, unit_instance_id: "u_peasants" } },
      ];
      expect(countActionableReadyUnits(player, damageActions)).toEqual({
        total: 1,
        abilityCount: 0,
        damageAbsorbCount: 1,
      });

      const state = createMinimalState({ players: [player] });
      const renderHand = (actions: LegalAction[]) => (
        <GameContext.Provider value={createMockGameContext(state, actions)}>
          <AnimationDispatcherProvider>
            <GameIntroProvider initialComplete>
              <OverlayProvider>
                <PixiAppProvider>
                  <CardInteractionProvider>
                    <PlayerHand />
                  </CardInteractionProvider>
                </PixiAppProvider>
              </OverlayProvider>
            </GameIntroProvider>
          </AnimationDispatcherProvider>
        </GameContext.Provider>
      );
      const dom = mountInDom(renderHand(abilityActions));

      try {
        const badge = dom.query('[data-testid="units-tab-ready-badge"]');
        expect(badge).not.toBeNull();
        expect(badge?.textContent).toBe("2 ready");

        // Also stays visible during Assign Damage when a unit can absorb incoming damage.
        dom.render(renderHand(damageActions));
        expect(dom.query('[data-testid="units-tab-ready-badge"]')?.textContent).toBe("1 ready");

        // Re-render with zero legal unit actions: badge disappears cleanly.
        dom.render(renderHand([]));
        expect(dom.query('[data-testid="units-tab-ready-badge"]')).toBeNull();
      } finally {
        dom.unmount();
      }
    });

    it("surfaces Queued damage readouts, Total Incoming summary in CombatPhaseTrack, and Multi-Attack Atk 1/2 clarity", () => {
      const diggers = createCombatEnemy({
        instanceId: "enemy_0",
        enemyId: ENEMY_DIGGERS,
        name: "Diggers",
        attack: 3,
        attacksDamageRemaining: [makeAttackDamage(3)],
      });
      const skirmishers = createCombatEnemy({
        instanceId: "enemy_1",
        enemyId: ENEMY_ORC_SKIRMISHERS,
        name: "Orc Skirmishers",
        attack: 1,
        attacks: [
          { damage: 1, element: ELEMENT_PHYSICAL, ability: null },
          { damage: 1, element: ELEMENT_PHYSICAL, ability: null },
        ],
        attacksDamageRemaining: [makeAttackDamage(1), makeAttackDamage(1)],
      });
      const guardsmen = createCombatEnemy({
        instanceId: "enemy_2",
        enemyId: ENEMY_GUARDSMEN,
        name: "Guardsmen",
        attack: 3,
        attacksDamageRemaining: [makeAttackDamage(3)],
      });

      // Block phase multi-attack clarity (Orc Skirmishers)
      const blockCombat = createCombatState({
        phase: COMBAT_PHASE_BLOCK,
        enemies: [diggers, skirmishers, guardsmen],
      });
      const zeroAcc = createZeroCombatAccumulator();
      expect(getEnemyStatusMathReadout(skirmishers, blockCombat, zeroAcc, false, undefined, [])).toEqual({
        label: "0/1 Blk · Atk 1/2",
        progress: 0,
        tone: "muted",
      });
      expect(getBlockMovePreview(skirmishers, 1, zeroAcc)?.label).toBe("Needs 1 blk · Atk 2/2");

      // Assign Damage queued readouts & front-enemy single-vs-multi suppression
      const damageCombat = createCombatState({
        phase: COMBAT_PHASE_ASSIGN_DAMAGE,
        enemies: [diggers, skirmishers, guardsmen],
      });
      // Front single-attack enemy (Diggers) owns "Take 3 damage" button, so no duplicate Queued pill
      expect(getEnemyStatusMathReadout(diggers, damageCombat, zeroAcc, false, undefined, [], 0)).toBeNull();
      // Non-front multi-attack enemy (Orc Skirmishers) shows Queued 1+1 dmg
      expect(getEnemyStatusMathReadout(skirmishers, damageCombat, zeroAcc, false, undefined, [])).toEqual({
        label: "Queued 1+1 dmg",
        progress: 1,
        tone: "warn",
      });
      // Non-front single-attack enemy (Guardsmen) shows Queued 3 dmg
      expect(getEnemyStatusMathReadout(guardsmen, damageCombat, zeroAcc, false, undefined, [])).toEqual({
        label: "Queued 3 dmg",
        progress: 1,
        tone: "warn",
      });
      // Front multi-attack enemy displays Atk 1/2 progress
      expect(getEnemyStatusMathReadout(skirmishers, damageCombat, zeroAcc, false, undefined, [], 0)).toEqual({
        label: "Atk 1/2",
        progress: 0.5,
        tone: "warn",
      });

      const incoming = computeTotalIncomingDamage(damageCombat);
      expect(incoming).toEqual({ totalDamage: 8, attackCount: 4 });

      const dom = mountInDom(
        <CombatPhaseTrack
          phase={COMBAT_PHASE_ASSIGN_DAMAGE}
          isAtFortifiedSite
          incomingDamage={incoming}
        />,
      );
      try {
        const badge = dom.query('[data-testid="combat-incoming-damage"]');
        expect(badge).not.toBeNull();
        expect(badge?.textContent).toContain("Incoming: 8 dmg");
      } finally {
        dom.unmount();
      }
    });
  });

  describe("Pillar 2: UnifiedCardMenu sideways +1 yields, non-occluding reason badge, and OfferView ergonomics", () => {
    it("displays +1 numeric yields on sideways buttons and attaches distinct basic/powered reason hooks clear of the central gem", () => {
      const legalActions: LegalAction[] = [
        { PlayCardSideways: { hand_index: 0, card_id: CARD_RAGE, sideways_as: PLAY_SIDEWAYS_AS_MOVE } },
        { PlayCardSideways: { hand_index: 0, card_id: CARD_RAGE, sideways_as: PLAY_SIDEWAYS_AS_INFLUENCE } },
        { PlayCardSideways: { hand_index: 0, card_id: CARD_RAGE, sideways_as: PLAY_SIDEWAYS_AS_ATTACK } },
        { PlayCardSideways: { hand_index: 0, card_id: CARD_RAGE, sideways_as: PLAY_SIDEWAYS_AS_BLOCK } },
      ];
      const handle: CardHandle = { state: { type: "idle" }, dispatch: () => {} };
      const state = createMinimalState({ players: [createMinimalPlayer({ hand: [CARD_RAGE] })] });
      const dom = mountInDom(
        <OverlayProvider>
          <GameContext.Provider value={createMockGameContext(state, legalActions)}>
            <CardInteractionProvider>
              <CardProbe handle={handle} />
              <UnifiedCardMenu />
            </CardInteractionProvider>
          </GameContext.Provider>
        </OverlayProvider>,
      );

      try {
        const cardActions = groupCardActions(legalActions).get(0)!;
        act(() => {
          handle.dispatch({
            type: CARD_INTERACTION_OPEN_MENU,
            cardId: CARD_RAGE,
            cardIndex: 0,
            snapshotEpoch: 1,
            cardActions,
          });
        });

        const sidewaysLabels = dom
          .queryAll(".card-stage__sideways-label")
          .map((el) => el.textContent?.trim());
        expect(sidewaysLabels).toEqual(["+1 Move", "+1 Influence", "+1 Attack", "+1 Block"]);

        expect(dom.query(".card-stage__panel--basic [data-testid='card-stage-basic-reason']")).not.toBeNull();
        expect(dom.query(".card-stage__panel--powered [data-testid='card-stage-powered-reason']")).not.toBeNull();

        const css = readFileSync(
          resolve(import.meta.dir, "../src/components/CardInteraction/UnifiedCardMenu.css"),
          "utf8",
        );
        expect(css).not.toContain("#f6f4d6");
        expect(css).toContain(".card-stage__panel--basic .card-stage__reason");
      } finally {
        dom.unmount();
      }
    });

    it("renders OfferView Close button, live tab counts, and unit recruit-site badges (and hides Close in mandatory reward mode)", () => {
      expect(getUnitRecruitSiteLabels(UNIT_UTEM_GUARDSMEN)).toEqual(["Village", "Keep"]);
      expect(getUnitRecruitSiteLabels(UNIT_ILLUSIONISTS)).toEqual(["Mage Tower", "Monastery"]);
      expect(getUnitRecruitSiteLabels(UNIT_GUARDIAN_GOLEMS)).toEqual(["Mage Tower", "Keep"]);
      expect(getUnitRecruitSiteLabels(UNIT_ALTEM_MAGES)).toEqual(["City"]);

      const state = createMinimalState({
        offers: {
          units: [UNIT_UTEM_GUARDSMEN, UNIT_ILLUSIONISTS, UNIT_GUARDIAN_GOLEMS],
          spells: [CARD_FIREBALL, CARD_FIREBALL],
          advancedActions: [CARD_AMBUSH],
          monasteryAdvancedActions: [],
        },
      });
      const onClose = mock(() => {});

      const dom = mountInDom(
        <OverlayProvider>
          <GameContext.Provider value={createMockGameContext(state, [])}>
            <OfferView isVisible onClose={onClose} />
          </GameContext.Provider>
        </OverlayProvider>,
      );

      try {
        expect(dom.query('[data-testid="offer-tab-count-units"]')?.textContent).toBe("3");
        expect(dom.query('[data-testid="offer-tab-count-spells"]')?.textContent).toBe("2");
        expect(dom.query('[data-testid="offer-tab-count-advancedActions"]')?.textContent).toBe("1");

        // Unit sockets stay clean at rest; hovering a unit card opens its Recruit At callout with site names
        expect(dom.happyWindow.document.body.querySelector('[data-testid="offer-unit-sites"]')).toBeNull();
        const slots = dom.queryAll(".offer-view__slot");
        expect(slots).toHaveLength(3);
        act(() => {
          slots[0]?.dispatchEvent(new dom.happyWindow.MouseEvent("mouseover", { bubbles: true }) as unknown as Event);
        });
        const firstSiteList = dom.happyWindow.document.body.querySelector('[data-testid="offer-unit-sites"]');
        expect(firstSiteList?.textContent).toContain("Village");
        expect(firstSiteList?.textContent).toContain("Keep");
        act(() => {
          slots[1]?.dispatchEvent(new dom.happyWindow.MouseEvent("mouseover", { bubbles: true }) as unknown as Event);
        });
        const secondSiteList = dom.happyWindow.document.body.querySelector('[data-testid="offer-unit-sites"]');
        expect(secondSiteList?.textContent).toContain("Mage Tower");
        expect(secondSiteList?.textContent).toContain("Monastery");

        const closeBtn = dom.query('[data-testid="offer-view-close"]') as HTMLButtonElement | null;
        expect(closeBtn).not.toBeNull();
        act(() => closeBtn?.click());
        expect(onClose).toHaveBeenCalledTimes(1);

        // Mandatory reward mode hides the Close button
        const rewardState = createMinimalState({
          players: [
            createMinimalPlayer({
              pending: { kind: PENDING_KIND_SITE_REWARD_CHOICE, label: "Reward", options: [] },
            }),
          ],
          offers: state.offers,
        });
        dom.render(
          <OverlayProvider>
            <GameContext.Provider value={createMockGameContext(rewardState, ["ForfeitUnitReward"])}>
              <OfferView isVisible isRewardMode onClose={onClose} />
            </GameContext.Provider>
          </OverlayProvider>,
        );
        expect(dom.query('[data-testid="offer-view-close"]')).toBeNull();
      } finally {
        dom.unmount();
      }
    });
  });

  describe("Pillar 3: MusterStep inline Choose button, selected checkmark badge & Lost Legion card status", () => {
    it("allows confirming hero selection from the dossier button, shows selected hex checkmark, and dims inactive Lost Legion cards", () => {
      const assigned: string[] = [];
      const renderMuster = (seats: readonly (typeof HERO_ARYTHEA | null)[], isLostLegionEnabled: boolean) => (
        <MusterStep
          availableHeroes={BASE_HEROES}
          seats={seats}
          activeSeatIndex={0}
          allSelected={seats[0] !== null}
          isLostLegionEnabled={isLostLegionEnabled}
          onSelectSeat={() => {}}
          onAssignHero={(heroId) => assigned.push(heroId)}
          onClearSeat={() => {}}
          onNext={() => {}}
        />
      );

      const dom = mountInDom(renderMuster([null], false));
      try {
        const chooseBtn = dom.query('[data-testid="hero-choose-inline-btn"]') as HTMLButtonElement | null;
        expect(chooseBtn).not.toBeNull();
        expect(chooseBtn?.textContent).toBe("Choose Arythea");
        expect(dom.query('[data-testid="hero-hex-selected-arythea"]')).toBeNull();

        // Lost Legion off -> Mana Pull chip is marked inactive with explanatory title
        const inactiveChip = dom.query('[data-testid="signature-card-inactive"]');
        expect(inactiveChip).not.toBeNull();
        expect(inactiveChip?.textContent).toContain("Lost Legion off");
        expect(inactiveChip?.getAttribute("title")).toContain("Lost Legion");

        act(() => chooseBtn?.click());
        expect(assigned).toEqual([HERO_ARYTHEA]);

        // Once seated, dossier shows Selected badge + hex portrait shows checkmark medallion
        dom.render(renderMuster([HERO_ARYTHEA], true));
        expect(dom.query('[data-testid="hero-choose-inline-btn"]')).toBeNull();
        expect(dom.query('[data-testid="hero-selection-state"]')?.textContent).toContain("Selected: Arythea");
        expect(dom.query('[data-testid="hero-hex-selected-arythea"]')).not.toBeNull();
        expect(dom.query('[data-testid="signature-card-inactive"]')).toBeNull();

        // Guard against Bun CSS bundler dropping `border-image: none;` shorthand on disabled brass CTAs.
        const setupCss = readFileSync(
          resolve(import.meta.dir, "../src/components/Setup/SetupScreen.css"),
          "utf8",
        );
        expect(setupCss).toContain("border-image-source: none;");
        expect(setupCss).not.toMatch(/border-image\s*:\s*none\s*;/);
      } finally {
        dom.unmount();
      }
    });
  });

  describe("Pillar 4: Chronicle expanded header deduplication, chevron & semantic accents", () => {
    it("displays Chronicle (L) + count + open chevron when expanded without duplicating the latest line", () => {
      const state = createMinimalState({
        players: [createMinimalPlayer({ id: "player_0", hero: HERO_KRANG })],
      });
      const events = [
        { type: "gameStarted", player_count: 1, scenario: "first_reconnaissance" },
        { type: "turnStarted", player_id: "player_0", round: 1, time_of_day: "day" },
      ];
      const dom = mountInDom(
        <GameContext.Provider value={createMockGameContext(state, [], () => {}, { events })}>
          <ActivityFeed />
        </GameContext.Provider>,
      );

      try {
        const toggle = dom.query("button.activity-feed__toggle") as HTMLButtonElement;
        expect(toggle.getAttribute("aria-expanded")).toBe("false");
        expect(toggle.textContent).toBe("Round 1, Day: Krang's turn");
        expect(dom.query('[data-testid="chronicle-chevron"]')?.classList.contains("activity-feed__chevron--open")).toBe(false);

        act(() => toggle.click());
        expect(toggle.getAttribute("aria-expanded")).toBe("true");
        expect(dom.query('[data-testid="chronicle-expanded-title"]')?.textContent).toContain("Chronicle (L)");
        expect(dom.query('[data-testid="chronicle-entry-count"]')?.textContent).toBe("2");
        expect(toggle.textContent).not.toContain("Krang's turn");
        expect(dom.query('[data-testid="chronicle-chevron"]')?.classList.contains("activity-feed__chevron--open")).toBe(true);

        const css = readFileSync(
          resolve(import.meta.dir, "../src/components/ActivityFeed/ActivityFeed.css"),
          "utf8",
        );
        expect(css).toContain(".activity-feed__msg--combat");
        expect(css).toContain(".activity-feed__msg--progression");
        expect(css).toContain(".activity-feed__msg--boundary");
      } finally {
        dom.unmount();
      }
    });
  });
});
