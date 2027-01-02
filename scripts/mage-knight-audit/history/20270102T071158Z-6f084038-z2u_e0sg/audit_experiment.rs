// Independent adversarial verification for #1879 (fq5819cx):
// PvE Veil of Mist (`WOUND_IMMUNITY_ACTIVE`) ignores ALL wounds of a multi-wound
// attack instead of strictly the first Wound.
//
// Authoritative rule: docs/reference/spells.md:47 ("All your Units gain all resistances.
// Your hero ignores the first Wound from enemies this turn. Also ignore any additional
// effects of that wound.") + docs/rules/rulebook.md:747-750 (Hero damage is taken one
// Wound at a time per Armor value).
//
// Provides dedicated passing controls (missing as a separate check in fq5819cx/run.json!)
// AND 100% pure from_setup legal traces (ZERO state injection):
// - Passing control 1 (`from_setup`, seed 1834): Armor 4 Krang in Dungeon vs 1-wound mummy(4) -> 0 wounds.
// - Passing control 2 (controlled): Armor 3 Hero vs 1-wound Poison Cursed Hags(3) -> 0 hand, 0 discard.
// - Failing check 1 (`from_setup`, seed 720): Armor 3 Krang in Dungeon vs 2-wound manticore(4) -> 0 instead of 1.
// - Failing check 2 (controlled): Armor 2 Hero vs 2-wound Prowlers(4) & 2-wound Poison Cursed Hags(3).

use mk_data::cards::{CARD_KRANG_SAVAGE_HARVESTING, CARD_MARCH, CARD_MIST_FORM, CARD_STAMINA, CARD_SWIFTNESS, CARD_WOUND};
use mk_data::enemies::{ENEMY_CURSED_HAGS, ENEMY_MANTICORE, ENEMY_MUMMY, ENEMY_PROWLERS};
use mk_data::enemy_piles::format_enemy_token_id;
use mk_data::scenarios::{
    apply_higher_level_variant, solo_conquest, SCENARIO_SOLO_CONQUEST,
};
use mk_data::skills::SKILL_KRANG_SHAMANIC_RITUAL;
use mk_data::tactics::TACTIC_GREAT_START;
use mk_engine::{
    action_pipeline::apply_checked_action,
    combat::{execute_enter_combat, EnterCombatOptions},
    legal_actions::enumerate_legal_actions_with_undo,
    setup::{create_solo_game, create_solo_game_with_scenario, place_initial_tiles},
    undo::UndoStack,
};
use mk_types::{
    enums::{BasicManaColor, CombatPhase, Hero, ManaColor, SidewaysAs, SiteType, TimeOfDay},
    ids::{CardId, EnemyTokenId},
    legal_action::{HigherLevelDraftAction, LegalAction as A},
    pending::{ActivePending, LevelUpRewardPhase},
    scoring::ExpansionId,
    state::{GameState, ManaToken, ManaTokenSource, PlayerFlags},
};

fn checked(state: &mut GameState, undo: &mut UndoStack, action: &A) {
    let ep = state.action_epoch;
    apply_checked_action(state, undo, 0, action, ep)
        .unwrap_or_else(|e| panic!("checked action {action:?} failed: {e:?}"));
}

fn find_checked(state: &GameState, undo: &UndoStack, pred: impl Fn(&A) -> bool) -> A {
    let legal = enumerate_legal_actions_with_undo(state, 0, undo);
    legal.actions.into_iter().find(pred).unwrap_or_else(|| {
        let all = enumerate_legal_actions_with_undo(state, 0, undo).actions;
        panic!("expected matching legal action; available: {all:?}");
    })
}

fn hand_wounds(state: &GameState) -> usize {
    state.players[0]
        .hand
        .iter()
        .filter(|c| c.as_str() == CARD_WOUND)
        .count()
}

fn discard_wounds(state: &GameState) -> usize {
    state.players[0]
        .discard
        .iter()
        .filter(|c| c.as_str() == CARD_WOUND)
        .count()
}

/// 100% pure from_setup Dungeon trace: Krang drafts Shamanic Ritual + Mist Form + Blue/Green crystals,
/// enters the revealed Dungeon (Night mana rules apply), uses Shamanic Ritual for Black mana, casts
/// Mist Form powered (Veil of Mist), and takes the unblocked Dungeon enemy's attack.
fn run_from_setup_dungeon_veil(seed: u32, starting_level: u32, expected_enemy: &str) -> GameState {
    let mut cfg = solo_conquest();
    cfg.enabled_expansions = vec![ExpansionId::LostLegion];
    apply_higher_level_variant(&mut cfg, starting_level, None).unwrap();
    let mut s = create_solo_game_with_scenario(seed, Hero::Krang, cfg, SCENARIO_SOLO_CONQUEST);
    place_initial_tiles(&mut s);
    let mut u = UndoStack::new();

    while let Some(ActivePending::LevelUpReward(r)) = &s.players[0].pending.active {
        if r.phase != LevelUpRewardPhase::SelectSkill {
            break;
        }
        let idx = r
            .drawn_skills
            .iter()
            .position(|sk| sk.as_str() == SKILL_KRANG_SHAMANIC_RITUAL)
            .unwrap_or(0);
        checked(
            &mut s,
            &mut u,
            &A::ChooseLevelUpSkill {
                skill_index: idx,
                from_common_pool: false,
            },
        );
    }
    assert!(s.players[0]
        .skills
        .iter()
        .any(|sk| sk.as_str() == SKILL_KRANG_SHAMANIC_RITUAL));

    let free_aas = starting_level.saturating_sub(1) / 2;
    for _ in 0..free_aas {
        checked(
            &mut s,
            &mut u,
            &A::ResolveHigherLevelDraft {
                action: HigherLevelDraftAction::ClaimFreeAdvancedAction { index: 0 },
            },
        );
    }
    let mist_idx = match &s.players[0].pending.active {
        Some(ActivePending::HigherLevelDraft(d)) => d
            .drawn_spells
            .iter()
            .position(|c| c.as_str() == CARD_MIST_FORM)
            .expect("Mist Form in draft"),
        other => panic!("expected HigherLevelDraft, got {other:?}"),
    };
    checked(
        &mut s,
        &mut u,
        &A::ResolveHigherLevelDraft {
            action: HigherLevelDraftAction::BuySpell {
                index: mist_idx,
                use_crystal: false,
            },
        },
    );
    checked(
        &mut s,
        &mut u,
        &A::ResolveHigherLevelDraft {
            action: HigherLevelDraftAction::BuyCrystal {
                color: BasicManaColor::Blue,
            },
        },
    );
    checked(
        &mut s,
        &mut u,
        &A::ResolveHigherLevelDraft {
            action: HigherLevelDraftAction::BuyCrystal {
                color: BasicManaColor::Green,
            },
        },
    );
    checked(
        &mut s,
        &mut u,
        &A::ResolveHigherLevelDraft {
            action: HigherLevelDraftAction::Finish,
        },
    );
    checked(
        &mut s,
        &mut u,
        &A::SelectTactic {
            tactic_id: TACTIC_GREAT_START.into(),
        },
    );

    let dg_coord = s
        .map
        .hexes
        .values()
        .find_map(|h| {
            h.site
                .as_ref()
                .is_some_and(|st| st.site_type == SiteType::Dungeon)
                .then_some(h.coord)
        })
        .expect("Dungeon on initial map");

    for _ in 0..15 {
        let actions = enumerate_legal_actions_with_undo(&s, 0, &u).actions;
        if actions.contains(&A::EnterSite) && s.players[0].position == Some(dg_coord) {
            break;
        }
        if let Some(m) = actions
            .iter()
            .find(|a| matches!(a, A::Move { target, .. } if *target == dg_coord))
            .cloned()
        {
            checked(&mut s, &mut u, &m);
            continue;
        }
        let cur = s.players[0].position.unwrap();
        if let Some(m) = actions
            .iter()
            .filter(|a| matches!(a, A::Move { .. }))
            .min_by_key(|a| match a {
                A::Move { target, .. } => target.distance(dg_coord),
                _ => 99,
            })
            .cloned()
        {
            if let A::Move { target, .. } = m {
                if target.distance(dg_coord) < cur.distance(dg_coord) {
                    checked(&mut s, &mut u, &m);
                    continue;
                }
            }
        }
        if let Some(p) = actions
            .iter()
            .find(|a| {
                matches!(
                    a,
                    A::PlayCardPowered { card_id, .. }
                        if matches!(card_id.as_str(), CARD_MARCH | CARD_KRANG_SAVAGE_HARVESTING)
                )
            })
            .cloned()
        {
            checked(&mut s, &mut u, &p);
            continue;
        }
        if let Some(p) = actions
            .iter()
            .find(|a| {
                matches!(
                    a,
                    A::PlayCardBasic { card_id, .. }
                        if matches!(card_id.as_str(), CARD_MARCH | CARD_STAMINA | CARD_SWIFTNESS | CARD_KRANG_SAVAGE_HARVESTING)
                )
            })
            .cloned()
        {
            checked(&mut s, &mut u, &p);
            continue;
        }
        if let Some(sw) = actions
            .iter()
            .find(|a| {
                matches!(
                    a,
                    A::PlayCardSideways { card_id, sideways_as: SidewaysAs::Move, .. }
                        if card_id.as_str() != CARD_MIST_FORM
                )
            })
            .cloned()
        {
            checked(&mut s, &mut u, &sw);
            continue;
        }
        break;
    }

    checked(&mut s, &mut u, &A::EnterSite);
    assert_eq!(
        s.combat.as_ref().unwrap().enemies[0].enemy_id.as_str(),
        expected_enemy
    );

    // Use Shamanic Ritual to gain 1 Black mana token (allowed under Dungeon Night rules).
    checked(
        &mut s,
        &mut u,
        &A::UseSkill {
            skill_id: SKILL_KRANG_SHAMANIC_RITUAL.into(),
        },
    );
    let black_idx = match &s.players[0].pending.active {
        Some(ActivePending::Choice(pc)) => pc
            .options
            .iter()
            .position(|eff| {
                matches!(
                    eff,
                    mk_types::effect::CardEffect::GainMana {
                        color: ManaColor::Black,
                        ..
                    }
                )
            })
            .expect("Black mana option in Shamanic Ritual"),
        other => panic!("expected Choice for Shamanic Ritual, got {other:?}"),
    };
    checked(&mut s, &mut u, &A::ResolveChoice { choice_index: black_idx });

    // Cast Mist Form powered (Veil of Mist) using Blue crystal + Black token!
    let cast_veil = find_checked(&s, &u, |a| {
        matches!(a, A::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_MIST_FORM)
    });
    checked(&mut s, &mut u, &cast_veil);
    // If multiple Blue sources (crystal + Source die), pick the first payment.
    if let Some(ActivePending::Choice(pc)) = &s.players[0].pending.active {
        if matches!(pc.resolution, mk_types::pending::ChoiceResolution::ManaSourceSelect { .. }) {
            checked(&mut s, &mut u, &A::ResolveChoice { choice_index: 0 });
        }
    }
    assert!(s.players[0].flags.contains(PlayerFlags::WOUND_IMMUNITY_ACTIVE));

    // Advance RangedSiege -> Block -> AssignDamage (auto-assigns since Dungeons forbid Units).
    if s.combat.as_ref().unwrap().phase == CombatPhase::RangedSiege {
        checked(&mut s, &mut u, &A::EndCombatPhase);
    }
    if s.combat.as_ref().unwrap().phase == CombatPhase::Block {
        checked(&mut s, &mut u, &A::EndCombatPhase);
    }
    s
}

fn cast_veil_controlled(armor: u32, enemy: &str) -> GameState {
    let mut s = create_solo_game(213, Hero::Tovak);
    place_initial_tiles(&mut s);
    let mut u = UndoStack::new();
    checked(
        &mut s,
        &mut u,
        &A::SelectTactic {
            tactic_id: TACTIC_GREAT_START.into(),
        },
    );
    s.time_of_day = TimeOfDay::Night;
    s.source.dice.clear();
    s.players[0].armor = armor;
    s.players[0].hand = vec![CardId::from(CARD_MIST_FORM), CardId::from(CARD_MARCH)];
    s.players[0].pure_mana = vec![
        ManaToken {
            color: ManaColor::Blue,
            source: ManaTokenSource::Effect,
            cannot_power_spells: false,
        },
        ManaToken {
            color: ManaColor::Black,
            source: ManaTokenSource::Effect,
            cannot_power_spells: false,
        },
    ];
    let tok = EnemyTokenId::from(format_enemy_token_id(enemy, 1));
    execute_enter_combat(&mut s, 0, &[tok], false, None, EnterCombatOptions::default()).unwrap();
    let cast = find_checked(&s, &u, |a| {
        matches!(a, A::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_MIST_FORM)
    });
    checked(&mut s, &mut u, &cast);
    checked(&mut s, &mut u, &A::EndCombatPhase);
    checked(&mut s, &mut u, &A::EndCombatPhase);
    s
}

#[test]
fn control_veil_of_mist_pve_from_setup_single_wound() {
    // 100% from_setup control (seed 1834, Level 7 Armor 4 vs mummy attack 4 = 1 raw wound).
    let s = run_from_setup_dungeon_veil(1834, 7, ENEMY_MUMMY);
    assert_eq!(s.players[0].armor, 4);
    assert_eq!(hand_wounds(&s), 0);
    assert!(!s.players[0].flags.contains(PlayerFlags::WOUND_IMMUNITY_ACTIVE));
}

#[test]
fn control_veil_of_mist_pve_ignores_single_wound_and_poison_rider() {
    // Controlled 1-wound Poison attack (Cursed Hags 3 Physical Poison vs Armor 3 = 1 raw wound):
    // Veil of Mist ignores that 1 wound AND its Poison discard wound.
    let s = cast_veil_controlled(3, ENEMY_CURSED_HAGS);
    assert_eq!(hand_wounds(&s), 0);
    assert_eq!(discard_wounds(&s), 0);
    assert!(!s.players[0].flags.contains(PlayerFlags::WOUND_IMMUNITY_ACTIVE));
}

#[test]
fn bug_veil_of_mist_pve_from_setup_dungeon_multi_wound() {
    // 100% from_setup failing check (seed 720, Level 4 Armor 3 vs manticore attack 4 = 2 raw wounds).
    // Veil of Mist must ignore ONLY the first Wound, leaving 1 hand wound.
    let s = run_from_setup_dungeon_veil(720, 4, ENEMY_MANTICORE);
    assert_eq!(s.players[0].armor, 3);
    assert!(!s.players[0].flags.contains(PlayerFlags::WOUND_IMMUNITY_ACTIVE));
    assert_eq!(
        hand_wounds(&s),
        1,
        "100% from_setup Dungeon trace (seed 720): Veil of Mist ignored ALL 2 wounds of manticore(4) vs Armor 3 (got {} hand wounds, expected 1)",
        hand_wounds(&s)
    );
}

#[test]
fn bug_veil_of_mist_pve_multi_wound_and_poison_survivor() {
    // Controlled 2-wound non-poison (Prowlers 4 vs Armor 2 -> expected 1 hand wound)
    // and 2-wound Poison (Cursed Hags 3 Poison vs Armor 2 -> expected 1 hand + 1 discard wound).
    let s_prowlers = cast_veil_controlled(2, ENEMY_PROWLERS);
    assert_eq!(
        hand_wounds(&s_prowlers),
        1,
        "Veil of Mist vs 2-wound Prowlers(4)/Armor 2: got {} hand wounds, expected 1",
        hand_wounds(&s_prowlers)
    );
    let s_hags = cast_veil_controlled(2, ENEMY_CURSED_HAGS);
    assert_eq!(
        (hand_wounds(&s_hags), discard_wounds(&s_hags)),
        (1, 1),
        "Veil of Mist vs 2-wound Poison Cursed Hags(3)/Armor 2: got ({}, {}), expected (1, 1)",
        hand_wounds(&s_hags),
        discard_wounds(&s_hags)
    );
}
