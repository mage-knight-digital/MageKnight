// Independent replay of the enemy defeat flags a learning policy sees.
use mk_data::{cards::*, enemies::*, tactics::TACTIC_GREAT_START};
use mk_engine::{
    action_pipeline::apply_checked_action,
    setup::{create_solo_game, place_initial_tiles},
    undo::UndoStack,
};
use mk_types::{enums::*, hex::HexCoord, legal_action::LegalAction as A};
fn flags(final_phase: bool) -> (f32, f32) {
    let mut s = create_solo_game(110, Hero::Tovak);
    place_initial_tiles(&mut s);
    let mut u = UndoStack::new();
    let mut actions = vec![
        A::SelectTactic {
            tactic_id: TACTIC_GREAT_START.into(),
        },
        A::PlayCardBasic {
            hand_index: 0,
            card_id: CARD_MARCH.into(),
        },
    ];
    for c in [
        CARD_IMPROVISATION,
        CARD_TRANQUILITY,
        CARD_MANA_DRAW,
        CARD_TOVAK_COLD_TOUGHNESS,
    ] {
        actions.push(A::PlayCardSideways {
            hand_index: 0,
            card_id: c.into(),
            sideways_as: SidewaysAs::Move,
        });
    }
    for (q, r) in [(0, -1), (1, -2), (2, -3)] {
        actions.push(A::Move {
            target: HexCoord::new(q, r),
            cost: 2,
        });
    }
    actions.push(A::ChallengeRampaging {
        hex: HexCoord::new(3, -3),
    });
    if final_phase {
        actions.extend(vec![A::EndCombatPhase; 3]);
    }
    actions.push(A::SubsetSelect { index: 0 });
    actions.push(A::PlayCardPowered {
        hand_index: 1,
        card_id: CARD_SWIFTNESS.into(),
        mana_color: Some(BasicManaColor::White),
    });
    for a in actions {
        let e = s.action_epoch;
        apply_checked_action(&mut s, &mut u, 0, &a, e).unwrap();
    }
    if mk_engine::legal_actions::enumerate_legal_actions_with_undo(&s, 0, &u)
        .actions
        .contains(&A::ResolveChoice { choice_index: 0 })
    {
        let e = s.action_epoch;
        apply_checked_action(&mut s, &mut u, 0, &A::ResolveChoice { choice_index: 0 }, e).unwrap();
    }
    let c = s.combat.as_ref().unwrap();
    let enemy = &c.enemies[0];
    assert_eq!(enemy.enemy_id.as_str(), ENEMY_PROWLERS);
    let independent = mk_engine::combat_resolution::resolve_attack(
        &s.players[0].combat_accumulator.attack.ranged_elements,
        &[(enemy, get_enemy(ENEMY_PROWLERS).unwrap())],
        c.phase,
        &Default::default(),
    );
    assert!(independent.success);
    let v1 = mk_features::state_encoder::encode_state(&s, 0);
    let (v2, map) = mk_features::encode_state_v2(&s, 0);
    let a = &v1.combat_enemy_scalars[0];
    let b = &v2.entities[map.combat_enemy_by_raw_idx[0].unwrap()].scalars;
    println!(
        "phase={:?} standalone={:?} v1 damage/kill={:?} v2 damage/kill={:?}",
        c.phase,
        independent.success,
        &a[13..15],
        &b[47..49]
    );
    (a[14], b[48])
}
#[test]
fn control_opening_flags() {
    assert_eq!(flags(false), (1.0, 1.0));
}
#[test]
fn final_phase_flags() {
    assert_eq!(flags(true), (1.0, 1.0));
}
