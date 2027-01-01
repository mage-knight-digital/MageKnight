use mk_data::{cards::*, enemies::*, tactics::TACTIC_GREAT_START};
use mk_engine::{
    action_pipeline::apply_checked_action,
    combat_resolution::evaluate_attack,
    legal_actions::enumerate_legal_actions_with_undo,
    setup::{create_solo_game, place_initial_tiles},
    undo::UndoStack,
};
use mk_types::{enums::*, hex::HexCoord, legal_action::LegalAction as A, state::GameState};
#[derive(Clone)]
struct Game(GameState, UndoStack, Vec<A>);
impl Game {
    fn actions(&self) -> Vec<A> {
        enumerate_legal_actions_with_undo(&self.0, 0, &self.1).actions
    }
    fn go(&mut self, a: A) {
        let epoch = self.0.action_epoch;
        if let Err(e) = apply_checked_action(&mut self.0, &mut self.1, 0, &a, epoch) {
            panic!(
                "error {e:?} at {a:?} in {:?} after {:?}",
                self.actions(),
                self.2
            );
        }
        self.2.push(a);
    }
    fn open(seed: u32) -> Self {
        let mut s = create_solo_game(seed, Hero::Tovak);
        place_initial_tiles(&mut s);
        let mut game = Game(s, UndoStack::new(), Vec::new());
        game.go(A::SelectTactic {
            tactic_id: TACTIC_GREAT_START.into(),
        });
        game
    }
    fn attack_phase(&mut self) {
        for _ in 0..3 {
            if self.0.combat.as_ref().unwrap().phase == CombatPhase::Attack {
                break;
            }
            if self.actions().contains(&A::AssignDamageToHero {
                enemy_index: 0,
                attack_index: 0,
            }) {
                self.go(A::AssignDamageToHero {
                    enemy_index: 0,
                    attack_index: 0,
                });
            }
            self.go(A::EndCombatPhase);
        }
        assert_eq!(self.0.combat.as_ref().unwrap().phase, CombatPhase::Attack);
    }
    fn swift(&self) -> Option<A> {
        self.actions().into_iter().find(
            |a| matches!(a,A::PlayCardPowered{card_id,..} if card_id.as_str()==CARD_SWIFTNESS),
        )
    }
    fn attack(&mut self) -> u32 {
        self.go(A::SubsetSelect { index: 0 });
        self.go(self.swift().unwrap());
        if self
            .actions()
            .contains(&A::ResolveChoice { choice_index: 0 })
        {
            self.go(A::ResolveChoice { choice_index: 0 });
        }
        let c = self.0.combat.as_ref().unwrap();
        let e = evaluate_attack(
            &self.0,
            &self.0.players[0],
            c.declared_attack_targets.as_ref().unwrap(),
            c.declared_attack_type.unwrap(),
        )
        .unwrap();
        println!("history {:?} enemy={:?} phase={:?} declared={:?} pools={:?} evaluated={}/{} can_resolve={}",self.2,c.enemies[0].enemy_id,c.phase,c.declared_attack_type,self.0.players[0].combat_accumulator.attack,e.result.effective_attack,e.result.total_armor,self.actions().contains(&A::ResolveAttack));
        e.result.effective_attack
    }
}

fn opening() -> Game {
    for seed in [110] {
        let mut g = Game::open(seed);
        if !g.0.players[0]
            .hand
            .iter()
            .any(|c| c.as_str() == CARD_SWIFTNESS)
        {
            continue;
        }
        if !g
            .0
            .source
            .dice
            .iter()
            .any(|d| matches!(d.color, ManaColor::Gold | ManaColor::White))
        {
            continue;
        }
        while g.0.players[0].move_points < 6 {
            let m = g.actions();
            let a=m.iter().find(|a| matches!(a,A::PlayCardBasic{card_id,..} if matches!(card_id.as_str(),CARD_MARCH|CARD_STAMINA)))
            .or_else(||m.iter().find(|a| matches!(a,A::PlayCardSideways{card_id,..} if card_id.as_str()!=CARD_SWIFTNESS)));
            if let Some(a) = a {
                g.go(a.clone());
            } else {
                break;
            }
        }
        if g.0.players[0].move_points < 6 {
            continue;
        }
        for (q, r) in [(0, -1), (1, -2), (2, -3)] {
            g.go(A::Move {
                target: HexCoord::new(q, r),
                cost: 2,
            });
        }
        if let Some(ch) = g
            .actions()
            .into_iter()
            .find(|a| matches!(a, A::ChallengeRampaging { .. }))
        {
            g.go(ch);
            if g.actions().contains(&A::ConfirmRampagingChallenge) {
                g.go(A::ConfirmRampagingChallenge);
            }
            if let Some(c) = g.0.combat.as_ref() {
                if c.enemies.len() == 1 && c.enemies[0].enemy_id.as_str() == ENEMY_PROWLERS {
                    println!(
                        "SEED {seed} hand {:?} source {:?} menu {:?}",
                        g.0.players[0].hand,
                        g.0.source.dice,
                        g.actions()
                    );
                    return g;
                }
            }
        }
    }
    panic!("no match");
}

#[test]
fn control_opening_volley() {
    let mut g = opening();
    assert_eq!(g.attack(), 3);
    g.go(A::ResolveAttack);
    assert_eq!(g.0.players[0].fame, 2);
}
#[test]
fn attack_phase_swiftness() {
    let mut g = opening();
    g.attack_phase();
    let effective = g.attack();
    let c = g.0.combat.as_ref().unwrap();
    let enemy = &c.enemies[0];
    let check = mk_engine::combat_resolution::resolve_attack(
        &g.0.players[0].combat_accumulator.attack.ranged_elements,
        &[(enemy, get_enemy(ENEMY_PROWLERS).unwrap())],
        CombatPhase::Attack,
        &Default::default(),
    );
    println!(
        "Standalone combat total {} vs declared total {effective}",
        check.effective_attack
    );
    assert!(check.success);
    assert_eq!(check.effective_attack, 3);
    assert!(g.actions().contains(&A::ResolveAttack));
    g.go(A::ResolveAttack);
    assert_eq!(g.0.players[0].fame, 2);
}
use mk_data::{
    scenarios::{solo_conquest, SCENARIO_SOLO_CONQUEST},
    units::UNIT_ALTEM_MAGES,
};
use mk_types::{
    ids::*,
    state::{ManaToken, ManaTokenSource, PlayerUnit},
};
fn siege_case(convert: bool) {
    // Late-game snapshot. A city recruit, a black die and a White crystal.
    let mut g = (1..500)
        .find_map(|seed| {
            let mut s = mk_engine::setup::create_solo_game_with_scenario(
                seed,
                Hero::Tovak,
                solo_conquest(),
                SCENARIO_SOLO_CONQUEST,
            );
            place_initial_tiles(&mut s);
            s.round_phase = RoundPhase::PlayerTurns;
            s.current_player_index = 0;
            s.round = 4;
            s.time_of_day = TimeOfDay::Night;
            let p = &mut s.players[0];
            p.position = Some(HexCoord::new(2, -3));
            p.deck.append(&mut p.hand);
            for id in [
                CARD_SWIFTNESS,
                CARD_MARCH,
                CARD_RAGE,
                CARD_STAMINA,
                CARD_PROMISE,
            ] {
                let i = p.deck.iter().position(|c| c.as_str() == id).unwrap();
                p.hand.push(p.deck.remove(i));
            }
            p.pure_mana.push(ManaToken {
                source: ManaTokenSource::Crystal,
                color: ManaColor::White,
                cannot_power_spells: false,
            });
            let mages = s
                .decks
                .elite_unit_deck
                .iter()
                .position(|u| u.as_str() == UNIT_ALTEM_MAGES)?;
            let id = s.decks.elite_unit_deck.remove(mages);
            p.units.push(PlayerUnit {
                instance_id: UnitInstanceId::from(UNIT_ALTEM_MAGES),
                unit_id: id,
                level: 4,
                state: UnitState::Ready,
                wounded: false,
                poisoned: false,
                used_resistance_this_combat: false,
                used_ability_indices: vec![],
                mana_token: None,
            });
            for (d, color) in
                s.source
                    .dice
                    .iter_mut()
                    .zip([ManaColor::Black, ManaColor::Blue, ManaColor::Green])
            {
                d.color = color;
                d.is_depleted = false;
            }
            let mut g = Game(s, UndoStack::new(), vec![]);
            let a = g
                .actions()
                .into_iter()
                .find(|a| matches!(a, A::ChallengeRampaging { .. }))?;
            g.go(a);
            if g.0.combat.as_ref()?.enemies[0].enemy_id.as_str() != ENEMY_CURSED_HAGS {
                return None;
            }
            println!("found Hags at seed {seed}");
            Some(g)
        })
        .unwrap();
    if convert {
        g.go(A::ActivateUnit {
            unit_instance_id: UnitInstanceId::from(UNIT_ALTEM_MAGES),
            ability_index: 2,
        });
        g.go(A::ResolveChoice { choice_index: 1 });
    }
    let effective = g.attack();
    if g.actions().contains(&A::ResolveAttack) {
        g.go(A::ResolveAttack);
        println!("fame after resolution: {}", g.0.players[0].fame);
    }
    assert_eq!(
        effective, 3,
        "giving one source the Siege property cannot create a second attack"
    );
    assert_eq!(g.0.players[0].fame, 0);
}
#[test]
fn control_hags() {
    siege_case(false)
}
#[test]
fn altem_hags() {
    siege_case(true)
}

// Exhaustively generate small elemental pools, using integer arithmetic independent of
// the engine's efficiency flags. Single-target attack resistance only in this matrix.
#[test]
fn elemental_properties() {
    use mk_engine::combat_resolution::{calculate_effective_attack, calculate_effective_block};
    use mk_types::state::ElementalValues;
    let mut checked = 0;
    for i in 0..625u32 {
        let (p, f, b, c) = (i % 5, i / 5 % 5, i / 25 % 5, i / 125 % 5);
        let pool = ElementalValues {
            physical: p,
            fire: f,
            ice: b,
            cold_fire: c,
        };
        for (element, total) in [
            (Element::Physical, p + f + b + c),
            (Element::Fire, b + c + (p + f) / 2),
            (Element::Ice, f + c + (p + b) / 2),
            (Element::ColdFire, c + (p + f + b) / 2),
        ] {
            assert_eq!(calculate_effective_block(&pool, element), total);
            checked += 1;
        }
        for mask in 0..8 {
            use mk_types::enums::ResistanceElement::*;
            let mut rs = vec![];
            if mask & 1 != 0 {
                rs.push(Physical);
            }
            if mask & 2 != 0 {
                rs.push(Fire);
            }
            if mask & 4 != 0 {
                rs.push(Ice);
            }
            let weak = if mask & 1 == 0 { 0 } else { p }
                + if mask & 2 == 0 { 0 } else { f }
                + if mask & 4 == 0 { 0 } else { b }
                + if mask & 6 == 6 { c } else { 0 };
            assert_eq!(
                calculate_effective_attack(&pool, &rs),
                p + f + b + c - weak + weak / 2
            );
            checked += 1;
        }
    }
    println!("{checked} elemental efficiency cases");
    assert_eq!(checked, 7500);
}

// Meter final-attack pool selection against the standalone resolver by splitting
// the same physical total over legal attack types on an unfortified single enemy.
#[test]
fn final_attack_partition_invariance() {
    let mut g = opening();
    g.attack_phase();
    g.go(A::SubsetSelect { index: 0 });
    let mut checked = 0;
    let mut disagree = 0;
    let mut flipped = 0;
    for normal in 0..=4 {
        for ranged in 0..=4 {
            for siege in 0..=4 {
                let acc = &mut g.0.players[0].combat_accumulator.attack;
                acc.normal = normal;
                acc.normal_elements.physical = normal;
                acc.ranged = ranged;
                acc.ranged_elements.physical = ranged;
                acc.siege = siege;
                acc.siege_elements.physical = siege;
                let c = g.0.combat.as_ref().unwrap();
                let declared = evaluate_attack(
                    &g.0,
                    &g.0.players[0],
                    c.declared_attack_targets.as_ref().unwrap(),
                    c.declared_attack_type.unwrap(),
                )
                .unwrap()
                .result;
                let printed = normal + ranged + siege;
                let standalone = mk_engine::combat_resolution::resolve_attack(
                    &mk_types::state::ElementalValues {
                        physical: printed,
                        ..Default::default()
                    },
                    &[(&c.enemies[0], get_enemy(ENEMY_PROWLERS).unwrap())],
                    CombatPhase::Attack,
                    &Default::default(),
                );
                assert_eq!(standalone.effective_attack, printed);
                if declared.effective_attack != printed {
                    disagree += 1;
                }
                if declared.success != standalone.success {
                    flipped += 1;
                }
                checked += 1;
            }
        }
    }
    println!(
        "partitioned pools={checked} total mismatches={disagree} outcome mismatches={flipped}"
    );
    assert_eq!(disagree, 0);
    assert_eq!(flipped, 0);
}

// A full game from the portal to a black-mana Altem Mages activation.
// Call to Arms borrows the actual offered unit. The control branches at
// challenge time and uses the very same hand, enemy, and source.
fn natural_hags(with_modifier: bool) {
    use mk_engine::setup::{try_create_solo_game_with_scenario, validate_and_apply_custom_map};
    use mk_types::{legal_action::HigherLevelDraftAction as D, state::CustomMapConfig};
    let mut cfg = solo_conquest();
    mk_data::scenarios::apply_higher_level_variant(&mut cfg, 9, None).unwrap();
    validate_and_apply_custom_map(
        &mut cfg,
        &CustomMapConfig {
            map_shape: None,
            countryside_tile_count: Some(2),
            core_tile_count: Some(0),
            city_tile_count: Some(1),
        },
    )
    .unwrap();
    let mut s =
        try_create_solo_game_with_scenario(1196, Hero::Tovak, cfg, SCENARIO_SOLO_CONQUEST).unwrap();
    place_initial_tiles(&mut s);
    let mut g = Game(s, UndoStack::new(), vec![]);
    for _ in 0..4 {
        g.go(A::ChooseLevelUpSkill {
            from_common_pool: false,
            skill_index: 0,
        });
    }
    for _ in 0..4 {
        g.go(A::ResolveHigherLevelDraft {
            action: D::ClaimFreeAdvancedAction { index: 0 },
        });
    }
    for action in [
        D::BuySpell {
            index: 6,
            use_crystal: false,
        },
        D::BuyCrystal {
            color: BasicManaColor::White,
        },
        D::BuyCrystal {
            color: BasicManaColor::White,
        },
        D::Finish,
    ] {
        g.go(A::ResolveHigherLevelDraft { action });
    }
    g.go(A::SelectTactic {
        tactic_id: TACTIC_GREAT_START.into(),
    });
    for id in [CARD_MARCH, CARD_STAMINA] {
        g.go(g
            .actions()
            .into_iter()
            .find(|a| matches!(a,A::PlayCardPowered{card_id,..} if card_id.as_str()==id))
            .unwrap());
    }
    for (q, r) in [(0, -1), (1, -2), (2, -3)] {
        g.go(A::Move {
            target: HexCoord::new(q, r),
            cost: 2,
        });
    }
    g.go(A::Explore {
        target_center: HexCoord::new(4, -5),
    });
    g.go(A::EndTurn);
    for _ in 0..5 {
        g.go(A::DeclinePlunder);
        g.go(g
            .actions()
            .into_iter()
            .find(|a| matches!(a, A::PlayCardSideways { .. }))
            .unwrap());
        g.go(A::EndTurn);
    }
    g.go(A::SelectTactic {
        tactic_id: mk_data::tactics::TACTIC_FROM_THE_DUSK.into(),
    });
    assert_eq!(g.0.offers.units[0].as_str(), UNIT_ALTEM_MAGES);
    for _ in 0..2 {
        for _ in 0..6 {
            g.go(g.actions().into_iter().find(|a|matches!(a,A::PlayCardSideways{card_id,..} if !matches!(card_id.as_str(),CARD_SWIFTNESS|CARD_CALL_TO_ARMS))).unwrap());
        }
        g.go(A::EndTurn);
        g.go(A::DeclinePlunder);
    }
    g.go(A::ChallengeRampaging {
        hex: HexCoord::new(3, -3),
    });
    assert_eq!(
        g.0.combat.as_ref().unwrap().enemies[0].enemy_id.as_str(),
        ENEMY_CURSED_HAGS
    );
    if with_modifier {
        g.go(g
            .actions()
            .into_iter()
            .find(
                |a| matches!(a,A::PlayCardBasic{card_id,..} if card_id.as_str()==CARD_CALL_TO_ARMS),
            )
            .unwrap());
        g.go(A::ResolveChoice { choice_index: 0 });
        println!("ability choice {:?}", g.0.players[0].pending);
        g.go(A::ResolveChoice { choice_index: 1 });
    }
    let fame = g.0.players[0].fame;
    let effective = g.attack();
    if g.actions().contains(&A::ResolveAttack) {
        g.go(A::ResolveAttack);
    }
    println!("Fame {fame} -> {}", g.0.players[0].fame);
    assert_eq!(
        effective, 3,
        "one Ranged 3 stays 3 after conversion to Siege"
    );
    assert_eq!(g.0.players[0].fame, fame);
}
#[test]
fn natural_altem_mages() {
    natural_hags(true);
}
#[test]
fn control_natural_hags() {
    natural_hags(false);
}
