use mk_data::{cards::*, units::UNIT_PEASANTS};
use mk_engine::{
    action_pipeline::apply_checked_action,
    legal_actions::enumerate_legal_actions_with_undo,
    setup::{create_solo_game, place_initial_tiles},
    undo::UndoStack,
};
use mk_types::{
    enums::{BasicManaColor, Hero, RoundPhase, SiteType, UnitState},
    ids::{CardId, UnitId, UnitInstanceId},
    legal_action::LegalAction as Act,
    state::{GameState, PlayerUnit},
};

fn fixture(hand: &[&str]) -> (GameState, UndoStack) {
    let mut s = create_solo_game(42, Hero::Tovak);
    place_initial_tiles(&mut s);
    s.round_phase = RoundPhase::PlayerTurns;
    s.players[0].hand = hand.iter().map(|&c| CardId::from(c)).collect();
    s.offers
        .artifacts
        .retain(|card| !hand.contains(&card.as_str()));
    (s, UndoStack::new())
}
fn menu(s: &GameState, u: &UndoStack) -> Vec<Act> {
    enumerate_legal_actions_with_undo(s, 0, u).actions
}
fn step(s: &mut GameState, u: &mut UndoStack, a: Act) {
    let e = s.action_epoch;
    let actions = menu(s, u);
    assert!(actions.contains(&a), "{a:?} absent in {actions:?}");
    apply_checked_action(s, u, 0, &a, e).unwrap();
    let p = &s.players[0];
    println!(
        "{a:?} => hand={:?} deck_len={} HP={} influence={} fame={} undo_depth={}",
        p.hand,
        p.deck.len(),
        p.healing_points,
        p.influence_points,
        p.fame,
        u.depth()
    );
}
fn basic(id: &str) -> Act {
    Act::PlayCardBasic {
        hand_index: 0,
        card_id: CardId::from(id),
    }
}
fn powered(id: &str, mana_color: Option<BasicManaColor>) -> Act {
    Act::PlayCardPowered {
        hand_index: 0,
        card_id: CardId::from(id),
        mana_color,
    }
}
fn peasants(s: &mut GameState, wounded: bool) -> UnitInstanceId {
    let instance_id = UnitInstanceId::from(UNIT_PEASANTS);
    s.players[0].units.push(PlayerUnit {
        unit_id: UnitId::from(UNIT_PEASANTS),
        instance_id: instance_id.clone(),
        level: 1,
        state: UnitState::Ready,
        wounded,
        poisoned: false,
        used_resistance_this_combat: false,
        used_ability_indices: vec![],
        mana_token: None,
    });
    instance_id
}
fn heal_peasants(wound: bool) {
    let (mut s, mut u) = fixture(&[CARD_TRANQUILITY, CARD_PROMISE]);
    if wound {
        s.players[0].hand.push(CardId::from(CARD_WOUND));
    }
    let unit_instance_id = peasants(&mut s, true);
    step(&mut s, &mut u, basic(CARD_TRANQUILITY));
    step(&mut s, &mut u, Act::ResolveChoice { choice_index: 0 });
    step(&mut s, &mut u, Act::SpendHealingOnUnit { unit_instance_id });
    assert!(!s.players[0].units[0].wounded);
    assert_eq!(s.players[0].hand.contains(&CardId::from(CARD_WOUND)), wound);
}
#[test]
fn control_tranquility_only_unit() {
    heal_peasants(false)
}
#[test]
fn tranquility_can_heal_unit_with_hero_wounded() {
    heal_peasants(true)
}

fn grail_site(draw: bool) {
    let (mut s, mut u) = fixture(&[CARD_GOLDEN_GRAIL, CARD_PROMISE, CARD_WOUND, CARD_RAGE]);
    let village = s
        .map
        .hexes
        .values()
        .find(|h| {
            h.site
                .as_ref()
                .is_some_and(|site| site.site_type == SiteType::Village)
        })
        .unwrap();
    s.players[0].position = Some(village.coord);
    s.players[0].crystals.white = 1;
    s.players[0].deck = vec![CardId::from(CARD_WOUND)];
    if draw {
        s.players[0].deck.push(CardId::from(CARD_MARCH));
    }
    step(&mut s, &mut u, powered(CARD_GOLDEN_GRAIL, None));
    assert_eq!(u.depth(), 0);
    assert!(s.players[0].hand.contains(&CardId::from(CARD_WOUND)));
    step(&mut s, &mut u, Act::BeginInteraction);
    step(
        &mut s,
        &mut u,
        powered(CARD_PROMISE, Some(BasicManaColor::White)),
    );
    let before = s.players[0].hand.clone();
    step(&mut s, &mut u, Act::InteractSite { healing: 1 });
    assert_eq!(s.players[0].hand.contains(&CardId::from(CARD_MARCH)), draw);
    let undoable = menu(&s, &u).contains(&Act::Undo);
    if undoable {
        step(&mut s, &mut u, Act::Undo);
        assert_eq!(s.players[0].hand, before);
        if draw {
            assert_eq!(s.players[0].deck[0], CardId::from(CARD_MARCH));
        }
    }
    assert!(
        !undoable,
        "InteractSite currently blocks Undo, including with a revealed draw"
    );
}
#[test]
fn grail_hidden_draw_bars_undo() {
    grail_site(true)
}
#[test]
fn control_grail_empty_deck_also_checkpointed() {
    grail_site(false)
}

fn time_bending(via_talent: bool) {
    use mk_types::{
        enums::{ManaColor, TimeOfDay},
        state::PlayerFlags,
    };
    let source = if via_talent {
        CARD_MAGIC_TALENT
    } else {
        CARD_SPACE_BENDING
    };
    let (mut s, mut u) = fixture(&[source, CARD_MARCH]);
    s.time_of_day = TimeOfDay::Night;
    s.round = 2;
    s.source.dice[0].color = ManaColor::Black;
    s.source.dice[0].is_depleted = false;
    for die in s.source.dice.iter_mut().skip(1) {
        die.color = ManaColor::Red;
        die.is_depleted = false;
    }
    s.players[0].crystals.blue = 1;
    s.offers.spells = vec![CardId::from(CARD_FIREBALL), CardId::from(CARD_FLAME_WALL)];
    if via_talent {
        s.players[0].hand.push(CardId::from(CARD_CRYSTALLIZE));
        s.offers.spells.push(CardId::from(CARD_SPACE_BENDING));
        step(&mut s, &mut u, basic(CARD_MAGIC_TALENT));
        step(&mut s, &mut u, Act::ResolveChoice { choice_index: 1 });
        assert!(s.players[0]
            .discard
            .contains(&CardId::from(CARD_CRYSTALLIZE)));
        assert!(s.offers.spells.contains(&CardId::from(CARD_SPACE_BENDING)));
    } else {
        s.offers.spells.push(CardId::from(CARD_TREMOR));
        step(&mut s, &mut u, powered(source, Some(BasicManaColor::Blue)));
    }
    step(&mut s, &mut u, basic(CARD_MARCH));
    step(&mut s, &mut u, Act::EndTurn);
    let p = &s.players[0];
    assert!(p.flags.contains(PlayerFlags::IS_TIME_BENT_TURN));
    assert!(p.hand.contains(&CardId::from(CARD_MARCH)));
    assert_eq!(
        p.time_bending_set_aside_cards,
        vec![CardId::from(source)],
        "Time Bending set-aside missing, hand = {:?}",
        p.hand
    );
    assert!(!p.hand.contains(&CardId::from(source)));
}
#[test]
fn time_bending_sets_aside_magic_talent() {
    time_bending(true)
}
#[test]
fn control_direct_time_bending() {
    time_bending(false)
}

fn challenge(s: &mut GameState, u: &mut UndoStack) {
    let village = s
        .map
        .hexes
        .values()
        .find(|h| {
            h.site
                .as_ref()
                .is_some_and(|site| site.site_type == SiteType::Village)
        })
        .unwrap();
    s.players[0].position = Some(village.coord);
    let a = menu(s, u)
        .into_iter()
        .find(|a| matches!(a, Act::ChallengeRampaging { .. }))
        .expect("adjacent rampager");
    step(s, u, a);
    if s.combat.is_none() {
        step(s, u, Act::ConfirmRampagingChallenge);
    }
    assert!(s.combat.is_some());
}
fn tome_cure(in_combat: bool) {
    let (mut s, mut u) = fixture(&[CARD_TOME_OF_ALL_SPELLS, CARD_MARCH, CARD_WOUND, CARD_WOUND]);
    s.offers.spells = vec![
        CardId::from(CARD_CURE),
        CardId::from(CARD_FIREBALL),
        CardId::from(CARD_FLAME_WALL),
    ];
    if in_combat {
        challenge(&mut s, &mut u);
    }
    let before = s.players[0].deck.len();
    step(&mut s, &mut u, basic(CARD_TOME_OF_ALL_SPELLS));
    step(
        &mut s,
        &mut u,
        Act::ResolveTomeOfAllSpells { selection_index: 0 },
    );
    step(
        &mut s,
        &mut u,
        Act::ResolveTomeOfAllSpells { selection_index: 0 },
    );
    assert_eq!(s.combat.is_some(), in_combat);
    let p = &s.players[0];
    assert_eq!(
        p.wounds_healed_from_hand_this_turn,
        if in_combat { 0 } else { 2 },
        "Tome must obey Cure's healing phase restriction"
    );
    assert_eq!(p.deck.len(), if in_combat { before } else { before - 2 });
}
#[test]
fn tome_cannot_heal_during_combat() {
    tome_cure(true)
}
#[test]
fn control_tome_outside_combat() {
    tome_cure(false)
}
#[test]
fn control_direct_cure_in_combat() {
    let (mut s, mut u) = fixture(&[CARD_CURE, CARD_MARCH, CARD_WOUND, CARD_WOUND]);
    s.players[0].crystals.green = 1;
    assert!(menu(&s, &u).contains(&basic(CARD_CURE)));
    challenge(&mut s, &mut u);
    assert!(!menu(&s, &u).contains(&basic(CARD_CURE)));
}

#[test]
fn seed_31_peasants_without_injected_state() {
    use mk_data::tactics::TACTIC_GREAT_START;
    use mk_types::{enums::SidewaysAs, hex::HexCoord};
    let mut s = create_solo_game(31, Hero::Tovak);
    place_initial_tiles(&mut s);
    let mut u = UndoStack::new();
    step(
        &mut s,
        &mut u,
        Act::SelectTactic {
            tactic_id: TACTIC_GREAT_START.into(),
        },
    );
    step(
        &mut s,
        &mut u,
        powered(CARD_MARCH, Some(BasicManaColor::Green)),
    );
    step(
        &mut s,
        &mut u,
        Act::PlayCardBasic {
            hand_index: 4,
            card_id: CardId::from(CARD_MARCH),
        },
    );
    for (q, r) in [(0, -1), (1, -2), (2, -3)] {
        step(
            &mut s,
            &mut u,
            Act::Move {
                target: HexCoord::new(q, r),
                cost: 2,
            },
        );
    }
    step(&mut s, &mut u, Act::BeginInteraction);
    for _ in 0..4 {
        let card_id = s.players[0].hand[0].clone();
        step(
            &mut s,
            &mut u,
            Act::PlayCardSideways {
                hand_index: 0,
                card_id,
                sideways_as: SidewaysAs::Influence,
            },
        );
    }
    let recruit = menu(&s, &u)
        .into_iter()
        .find(|a| matches!(a,Act::RecruitUnit{unit_id,..} if unit_id.as_str()==UNIT_PEASANTS))
        .unwrap();
    step(&mut s, &mut u, recruit);
    step(&mut s, &mut u, Act::EndTurn);
    let unit_instance_id = s.players[0].units[0].instance_id.clone();
    println!("after end turn = {:?}", menu(&s, &u));
    if menu(&s, &u).contains(&Act::DeclinePlunder) {
        step(&mut s, &mut u, Act::DeclinePlunder);
    }
    let a = menu(&s, &u)
        .into_iter()
        .find(|a| matches!(a, Act::ChallengeRampaging { .. }))
        .unwrap();
    step(&mut s, &mut u, a);
    println!(
        "enemy = {:?}",
        s.combat.as_ref().unwrap().enemies[0].enemy_id
    );
    step(&mut s, &mut u, Act::EndCombatPhase);
    step(&mut s, &mut u, Act::EndCombatPhase);
    step(
        &mut s,
        &mut u,
        Act::AssignDamageToUnit {
            enemy_index: 0,
            attack_index: 0,
            unit_instance_id: unit_instance_id.clone(),
        },
    );
    step(
        &mut s,
        &mut u,
        Act::AssignDamageToHero {
            enemy_index: 0,
            attack_index: 0,
        },
    );
    step(&mut s, &mut u, Act::EndCombatPhase);
    step(&mut s, &mut u, Act::EndCombatPhase);
    assert!(s.combat.is_none());
    assert!(s.players[0].units[0].wounded);
    assert!(s.players[0].hand.contains(&CardId::from(CARD_WOUND)));
    step(
        &mut s,
        &mut u,
        Act::PlayCardBasic {
            hand_index: 1,
            card_id: CardId::from(CARD_TRANQUILITY),
        },
    );
    step(&mut s, &mut u, Act::ResolveChoice { choice_index: 0 });
    step(&mut s, &mut u, Act::SpendHealingOnUnit { unit_instance_id });
    assert!(!s.players[0].units[0].wounded);
}
fn monastery(seed_deck: bool) {
    use mk_data::tactics::TACTIC_GREAT_START;
    use mk_types::{enums::SidewaysAs, hex::HexCoord};
    let mut cfg = mk_data::scenarios::solo_conquest();
    cfg.enabled_expansions
        .push(mk_types::scoring::ExpansionId::LostLegion);
    let mut s = mk_engine::setup::create_solo_game_with_scenario(
        5,
        Hero::Tovak,
        cfg,
        mk_data::scenarios::SCENARIO_SOLO_CONQUEST,
    );
    place_initial_tiles(&mut s);
    let mut u = UndoStack::new();
    step(
        &mut s,
        &mut u,
        Act::SelectTactic {
            tactic_id: TACTIC_GREAT_START.into(),
        },
    );
    if seed_deck {
        s.decks.artifact_deck = ARTIFACT_IDS.iter().copied().map(CardId::from).collect();
        s.decks.artifact_deck_initialized = true;
    }
    println!("artifact deck before = {}", s.decks.artifact_deck.len());
    step(
        &mut s,
        &mut u,
        Act::PlayCardBasic {
            hand_index: 3,
            card_id: CARD_STAMINA.into(),
        },
    );
    for hand_index in [0, 0, 1] {
        let card_id = s.players[0].hand[hand_index].clone();
        step(
            &mut s,
            &mut u,
            Act::PlayCardSideways {
                hand_index,
                card_id,
                sideways_as: SidewaysAs::Move,
            },
        );
    }
    for (q, r, cost) in [(1, -1, 3), (2, -2, 2)] {
        step(
            &mut s,
            &mut u,
            Act::Move {
                target: HexCoord::new(q, r),
                cost,
            },
        );
    }
    step(&mut s, &mut u, Act::BurnMonastery);
    println!(
        "enemy = {:?}",
        s.combat.as_ref().unwrap().enemies[0].enemy_id
    );
    step(&mut s, &mut u, Act::EndCombatPhase);
    step(&mut s, &mut u, Act::EndCombatPhase);
    step(&mut s, &mut u, Act::EndCombatPhase);
    step(
        &mut s,
        &mut u,
        powered(CARD_RAGE, Some(BasicManaColor::Red)),
    );
    step(&mut s, &mut u, Act::ResolveChoice { choice_index: 0 });
    step(
        &mut s,
        &mut u,
        Act::PlayCardSideways {
            hand_index: 0,
            card_id: CARD_SWIFTNESS.into(),
            sideways_as: SidewaysAs::Attack,
        },
    );
    step(&mut s, &mut u, Act::SubsetSelect { index: 0 });
    if menu(&s, &u).contains(&Act::SubsetConfirm) {
        step(&mut s, &mut u, Act::SubsetConfirm);
    }
    step(&mut s, &mut u, Act::ResolveAttack);
    if s.combat.is_some() {
        step(&mut s, &mut u, Act::EndCombatPhase);
    }
    let site = s.map.hexes[&HexCoord::new(2, -2).key()]
        .site
        .as_ref()
        .unwrap();
    assert!(site.is_burned);
    println!("burned {:?} pending {:?}", site, s.players[0].pending);
    if !menu(&s, &u)
        .iter()
        .any(|a| matches!(a, Act::SelectArtifact { .. }))
    {
        step(&mut s, &mut u, Act::EndTurn);
        for _ in 0..3 {
            let Some(a) = menu(&s, &u).into_iter().find(|a| {
                matches!(
                    a,
                    Act::ChooseLevelUpSkill { .. } | Act::ChooseLevelUpAdvancedAction { .. }
                )
            }) else {
                break;
            };
            step(&mut s, &mut u, a);
        }
    }
    println!("menu after = {:?}", menu(&s, &u));
    assert_eq!(
        menu(&s, &u)
            .iter()
            .filter(|a| matches!(a, Act::SelectArtifact { .. }))
            .count(),
        2,
        "first monastery must award one of two artifacts"
    );
}
#[test]
fn seed_5_monastery_reward_no_edits() {
    monastery(false)
}
#[test]
fn control_monastery_with_full_deck() {
    monastery(true)
}
fn higher_level(seed: u32) -> (GameState, UndoStack) {
    use mk_data::scenarios::*;
    let mut cfg = solo_conquest();
    apply_higher_level_variant(&mut cfg, 2, None).unwrap();
    let mut s = mk_engine::setup::create_solo_game_with_scenario(
        seed,
        Hero::Tovak,
        cfg,
        SCENARIO_SOLO_CONQUEST,
    );
    place_initial_tiles(&mut s);
    let mut u = UndoStack::new();
    let a = menu(&s, &u)
        .into_iter()
        .find(|a| {
            matches!(
                a,
                Act::ChooseLevelUpSkill {
                    from_common_pool: false,
                    ..
                }
            )
        })
        .unwrap();
    let e = s.action_epoch;
    apply_checked_action(&mut s, &mut u, 0, &a, e).unwrap();
    (s, u)
}
fn take_artifact(s: &mut GameState, u: &mut UndoStack) {
    use mk_types::legal_action::HigherLevelDraftAction as Draft;
    for a in [
        Act::ResolveHigherLevelDraft {
            action: Draft::BuyArtifact { index: 0 },
        },
        Act::ResolveHigherLevelDraft {
            action: Draft::Finish,
        },
        Act::SelectTactic {
            tactic_id: mk_data::tactics::TACTIC_GREAT_START.into(),
        },
    ] {
        let e = s.action_epoch;
        apply_checked_action(s, u, 0, &a, e).unwrap();
    }
}
#[test]
fn box_reads_real_deck() {
    let (mut s, mut u) = higher_level(103);
    take_artifact(&mut s, &mut u);
    let p = &s.players[0];
    let hand_index = p
        .hand
        .iter()
        .position(|c| c.as_str() == CARD_MYSTERIOUS_BOX)
        .unwrap();
    let top = s.decks.artifact_deck[0].clone();
    assert_eq!(s.decks.artifact_deck.len(), ARTIFACT_IDS.len() - 1);
    println!(
        "real top={top:?}, deck={}, offer={:?}",
        s.decks.artifact_deck.len(),
        s.offers.artifacts
    );
    step(
        &mut s,
        &mut u,
        Act::PlayCardBasic {
            hand_index,
            card_id: CARD_MYSTERIOUS_BOX.into(),
        },
    );
    assert_eq!(
        s.players[0]
            .mysterious_box_state
            .as_ref()
            .unwrap()
            .revealed_artifact_id,
        top
    );
}
#[test]
fn seed_462_tome_in_attack() {
    use mk_types::{
        enums::{CombatPhase, SidewaysAs},
        hex::HexCoord,
    };
    let (mut s, mut u) = higher_level(462);
    take_artifact(&mut s, &mut u);
    step(
        &mut s,
        &mut u,
        Act::PlayCardPowered {
            hand_index: 2,
            card_id: CARD_STAMINA.into(),
            mana_color: Some(BasicManaColor::Blue),
        },
    );
    if menu(&s, &u).contains(&Act::ResolveChoice { choice_index: 0 }) {
        step(&mut s, &mut u, Act::ResolveChoice { choice_index: 0 });
    }
    for _ in 0..2 {
        let card_id = s.players[0].hand[2].clone();
        step(
            &mut s,
            &mut u,
            Act::PlayCardSideways {
                hand_index: 2,
                card_id,
                sideways_as: SidewaysAs::Move,
            },
        );
    }
    for (q, r) in [(0, -1), (1, -2), (2, -3)] {
        step(
            &mut s,
            &mut u,
            Act::Move {
                target: HexCoord::new(q, r),
                cost: 2,
            },
        );
    }
    step(
        &mut s,
        &mut u,
        Act::ChallengeRampaging {
            hex: HexCoord::new(3, -3),
        },
    );
    for _ in 0..3 {
        step(&mut s, &mut u, Act::EndCombatPhase);
    }
    assert_eq!(s.combat.as_ref().unwrap().phase, CombatPhase::Attack);
    let wounds = s.players[0]
        .hand
        .iter()
        .filter(|c| c.as_str() == CARD_WOUND)
        .count();
    assert_eq!(wounds, 3);
    let deck = s.players[0].deck.len();
    step(
        &mut s,
        &mut u,
        Act::PlayCardBasic {
            hand_index: 1,
            card_id: CARD_TOME_OF_ALL_SPELLS.into(),
        },
    );
    step(
        &mut s,
        &mut u,
        Act::ResolveTomeOfAllSpells { selection_index: 0 },
    );
    println!("combat spell prompt {:?}", s.players[0].pending.active);
    if !menu(&s, &u).contains(&Act::ResolveTomeOfAllSpells { selection_index: 0 }) {
        return;
    }
    step(
        &mut s,
        &mut u,
        Act::ResolveTomeOfAllSpells { selection_index: 0 },
    );
    assert_eq!(s.combat.as_ref().unwrap().phase, CombatPhase::Attack);
    println!(
        "healed={} drawn={}",
        s.players[0].wounds_healed_from_hand_this_turn,
        deck - s.players[0].deck.len()
    );
    assert_eq!(s.players[0].wounds_healed_from_hand_this_turn, 0);
}

// Diagnostic only. Mirror the old offer representation by moving one real card so
// the only difference from the legal replay is which collection holds the top card.
#[test]
fn control_box_with_legacy_offer() {
    let (mut s, mut u) = higher_level(103);
    take_artifact(&mut s, &mut u);
    let hand_index = s.players[0]
        .hand
        .iter()
        .position(|c| c.as_str() == CARD_MYSTERIOUS_BOX)
        .unwrap();
    let top = s.decks.artifact_deck.remove(0);
    s.offers.artifacts.push(top.clone());
    step(
        &mut s,
        &mut u,
        Act::PlayCardBasic {
            hand_index,
            card_id: CARD_MYSTERIOUS_BOX.into(),
        },
    );
    assert_eq!(
        s.players[0]
            .mysterious_box_state
            .as_ref()
            .unwrap()
            .revealed_artifact_id,
        top
    );
    assert!(!u.can_undo());
}
