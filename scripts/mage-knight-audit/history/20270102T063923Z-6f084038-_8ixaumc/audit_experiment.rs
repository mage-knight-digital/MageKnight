// Independent adversarial verification for #1876:
// Krang's Mana Enhancement (`SKILL_KRANG_MANA_ENHANCEMENT`) triggers on 6 basic-mana
// spend paths but silently omits 11 other basic-mana spend mechanics.
//
// Authoritative rule: docs/reference/skills.md:129 ("Once per round, when you spend
// red/blue/green/white mana, gain a crystal of that color and place this skill token
// in the center until the start of your next turn.").
//
// Structure:
// - 2 passing controls:
//   1. `control_krang_mana_enhancement_from_setup_powered_card` (100% from_setup, seed 28)
//   2. `control_krang_mana_enhancement_existing_hooks_and_non_basic_exclusions`
// - 1 pure from_setup failing check:
//   3. `bug_krang_mana_enhancement_from_setup_crystallize` (100% from_setup, seed 28)
// - 11 per-mechanic failing checks verifying every claimed missing spend path individually:
//   Pure Magic, Mana Bolt, Crystallize/Crystal Joy, Blood of Ancients (basic),
//   Universal Power, Regenerate, Altem Mages ColdFire, BuySpell, AltarTribute,
//   SealGraveyard, RemoveMagicalSeal.

use mk_data::cards::{
    CARD_BLOOD_OF_ANCIENTS, CARD_CRYSTALLIZE, CARD_FIRE_BOLT, CARD_FIREBALL,
    CARD_GOLDYX_CRYSTAL_JOY, CARD_MAGIC_TALENT, CARD_MANA_BOLT, CARD_MARCH, CARD_PURE_MAGIC,
    CARD_RAGE, CARD_SONG_OF_WIND, CARD_WOUND,
};
use mk_data::enemies::ENEMY_PROWLERS;
use mk_data::enemy_piles::format_enemy_token_id;
use mk_data::scenarios::{
    apply_higher_level_variant, first_reconnaissance, SCENARIO_FIRST_RECONNAISSANCE,
};
use mk_data::skills::{
    SKILL_BRAEVALAR_SECRET_WAYS, SKILL_GOLDYX_UNIVERSAL_POWER, SKILL_KRANG_ARCANE_DISGUISE,
    SKILL_KRANG_MANA_ENHANCEMENT, SKILL_KRANG_REGENERATE,
};
use mk_data::tactics::TACTIC_GREAT_START;
use mk_data::units::{UNIT_ALTEM_MAGES, UNIT_FIRE_MAGES};
use mk_engine::{
    action_pipeline::apply_checked_action,
    combat::{execute_enter_combat, EnterCombatOptions},
    legal_actions::enumerate_legal_actions_with_undo,
    setup::{create_solo_game, create_solo_game_with_scenario, place_initial_tiles},
    undo::UndoStack,
};
use mk_types::{
    enums::{
        BasicManaColor, CombatPhase, Hero, MagicalSealsVariant, ManaColor, ManaSourceType,
        SiteType, TimeOfDay, UnitState,
    },
    ids::{CardId, EnemyTokenId, RuinsTokenId, SkillId, UnitId, UnitInstanceId},
    legal_action::{HigherLevelDraftAction, LegalAction as A, ManaSourceInfo},
    pending::{ActivePending, ChoiceResolution, LevelUpRewardPhase, UnitAbilityChoiceOption},
    scoring::ExpansionId,
    state::{
        CompetitiveVariantsConfig, GameState, InteractiveSkillPayload, LiberationSite, MagicalSeal,
        ManaToken, ManaTokenSource, PlayerUnit, RuinsToken, Site,
    },
};

const RUINS_ALTAR_RED: &str = "altar_red";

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

fn push_token(state: &mut GameState, color: ManaColor) {
    state.players[0].pure_mana.push(ManaToken {
        color,
        source: ManaTokenSource::Effect,
        cannot_power_spells: false,
    });
}

fn setup_krang_from_setup_seed28() -> (GameState, UndoStack) {
    // 100% legal from_setup: First Reconnaissance + Lost Legion + Starting at Level 2 (seed 28).
    // ZERO direct state mutation.
    let mut cfg = first_reconnaissance();
    cfg.enabled_expansions = vec![ExpansionId::LostLegion];
    apply_higher_level_variant(&mut cfg, 2, None).unwrap();
    let mut s =
        create_solo_game_with_scenario(28, Hero::Krang, cfg, SCENARIO_FIRST_RECONNAISSANCE);
    place_initial_tiles(&mut s);
    let mut u = UndoStack::new();

    let idx = match &s.players[0].pending.active {
        Some(ActivePending::LevelUpReward(r)) if r.phase == LevelUpRewardPhase::SelectSkill => r
            .drawn_skills
            .iter()
            .position(|sk| sk.as_str() == SKILL_KRANG_MANA_ENHANCEMENT)
            .expect("seed 28 offers SKILL_KRANG_MANA_ENHANCEMENT at Level 2"),
        other => panic!("expected LevelUpReward(SelectSkill), got {other:?}"),
    };
    checked(
        &mut s,
        &mut u,
        &A::ChooseLevelUpSkill {
            skill_index: idx,
            from_common_pool: false,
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
    (s, u)
}

fn setup_krang_controlled(seed: u32) -> (GameState, UndoStack) {
    let mut s = create_solo_game(seed, Hero::Krang);
    place_initial_tiles(&mut s);
    let mut u = UndoStack::new();
    checked(
        &mut s,
        &mut u,
        &A::SelectTactic {
            tactic_id: TACTIC_GREAT_START.into(),
        },
    );
    s.source.dice.clear();
    s.players[0].pure_mana.clear();
    s.players[0].crystals = Default::default();
    s.players[0].skills = vec![SkillId::from(SKILL_KRANG_MANA_ENHANCEMENT)];
    (s, u)
}

fn mana_enhancement_marked_color(state: &GameState) -> Option<BasicManaColor> {
    state.interactive_skill_center.iter().find_map(|p| {
        if p.skill_id.as_str() == SKILL_KRANG_MANA_ENHANCEMENT {
            match p.payload {
                InteractiveSkillPayload::ManaEnhancement { marked_color } => Some(marked_color),
                _ => None,
            }
        } else {
            None
        }
    })
}

fn make_ready_unit(instance_id: &str, unit_id: &str, level: u8) -> PlayerUnit {
    PlayerUnit {
        instance_id: UnitInstanceId::from(instance_id),
        unit_id: UnitId::from(unit_id),
        level,
        state: UnitState::Ready,
        wounded: false,
        poisoned: false,
        used_resistance_this_combat: false,
        used_ability_indices: Vec::new(),
        mana_token: None,
    }
}

#[test]
fn control_krang_mana_enhancement_from_setup_powered_card() {
    // 100% from_setup control (seed 28): Krang plays March powered with the Green Source die.
    let (mut s, mut u) = setup_krang_from_setup_seed28();
    let initial_green = s.players[0].crystals.green; // Krang starts with 1 Green crystal.
    let play_march = find_checked(&s, &u, |a| {
        matches!(a, A::PlayCardPowered { card_id, mana_color: Some(BasicManaColor::Green), .. } if card_id.as_str() == CARD_MARCH)
    });
    checked(&mut s, &mut u, &play_march);
    // Pick the Green Source die in ManaSourceSelect (since Krang also holds his starting Green crystal).
    if let Some(ActivePending::Choice(pc)) = &s.players[0].pending.active {
        if let ChoiceResolution::ManaSourceSelect { payments, .. } = &pc.resolution {
            let die_idx = payments
                .iter()
                .position(|p| {
                    matches!(
                        p.colored_source(),
                        mk_types::pending::CardManaSource::Spend(info)
                            if info.source_type == ManaSourceType::Die
                    )
                })
                .expect("Green Source die payment");
            checked(&mut s, &mut u, &A::ResolveChoice { choice_index: die_idx });
        }
    }

    assert_eq!(s.players[0].crystals.green, initial_green + 1);
    assert_eq!(mana_enhancement_marked_color(&s), Some(BasicManaColor::Green));
}

#[test]
fn control_krang_mana_enhancement_existing_hooks_and_non_basic_exclusions() {
    // 1. Existing hook: Unit ability slot mana cost (Fire Mages ability 1 costs Red).
    {
        let (mut s, mut u) = setup_krang_controlled(301);
        s.players[0].units.push(make_ready_unit("u_fm", UNIT_FIRE_MAGES, 3));
        push_token(&mut s, ManaColor::Red);
        let tok = EnemyTokenId::from(format_enemy_token_id(ENEMY_PROWLERS, 1));
        execute_enter_combat(&mut s, 0, &[tok], false, None, EnterCombatOptions::default()).unwrap();
        s.combat.as_mut().unwrap().phase = CombatPhase::Attack;
        let act = find_checked(&s, &u, |a| {
            matches!(a, A::ActivateUnit { ability_index: 1, .. })
        });
        checked(&mut s, &mut u, &act);
        assert_eq!(mana_enhancement_marked_color(&s), Some(BasicManaColor::Red));
        assert_eq!(s.players[0].crystals.red, 1);
    }

    // 2. Existing hook: Arcane Disguise flip-back (Green mana).
    {
        let (mut s, mut u) = setup_krang_controlled(302);
        s.players[0].skills.push(SkillId::from(SKILL_KRANG_ARCANE_DISGUISE));
        s.players[0]
            .skill_flip_state
            .flipped_skills
            .push(SkillId::from(SKILL_KRANG_ARCANE_DISGUISE));
        push_token(&mut s, ManaColor::Green);
        checked(
            &mut s,
            &mut u,
            &A::FlipSkillBack {
                skill_id: SkillId::from(SKILL_KRANG_ARCANE_DISGUISE),
            },
        );
        assert_eq!(mana_enhancement_marked_color(&s), Some(BasicManaColor::Green));
        assert_eq!(s.players[0].crystals.green, 1);
    }

    // 3. Existing hook: Song of Wind lake payment (Blue mana, after Gold powering).
    {
        let (mut s, mut u) = setup_krang_controlled(303);
        s.players[0].hand = vec![CardId::from(CARD_SONG_OF_WIND)];
        push_token(&mut s, ManaColor::Gold);
        push_token(&mut s, ManaColor::Blue);
        let play = find_checked(&s, &u, |a| {
            matches!(a, A::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_SONG_OF_WIND)
        });
        checked(&mut s, &mut u, &play);
        // Pay Blue for lake (choice 1)
        checked(&mut s, &mut u, &A::ResolveChoice { choice_index: 1 });
        assert_eq!(mana_enhancement_marked_color(&s), Some(BasicManaColor::Blue));
        assert_eq!(s.players[0].crystals.blue, 1);
    }

    // 4. Existing hook: Secret Ways lake payment (Blue mana).
    {
        let (mut s, mut u) = setup_krang_controlled(304);
        s.players[0].skills.push(SkillId::from(SKILL_BRAEVALAR_SECRET_WAYS));
        push_token(&mut s, ManaColor::Blue);
        checked(
            &mut s,
            &mut u,
            &A::UseSkill {
                skill_id: SkillId::from(SKILL_BRAEVALAR_SECRET_WAYS),
            },
        );
        checked(&mut s, &mut u, &A::ResolveChoice { choice_index: 1 });
        assert_eq!(mana_enhancement_marked_color(&s), Some(BasicManaColor::Blue));
        assert_eq!(s.players[0].crystals.blue, 1);
    }

    // 5. Existing hook: Magic Talent powered (Gold powering + Red spell gain).
    {
        let (mut s, mut u) = setup_krang_controlled(305);
        s.players[0].hand = vec![CardId::from(CARD_MAGIC_TALENT)];
        s.offers.spells = vec![CardId::from(CARD_FIREBALL)];
        push_token(&mut s, ManaColor::Gold);
        push_token(&mut s, ManaColor::Red);
        let play = find_checked(&s, &u, |a| {
            matches!(a, A::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_MAGIC_TALENT)
        });
        checked(&mut s, &mut u, &play);
        assert_eq!(mana_enhancement_marked_color(&s), Some(BasicManaColor::Red));
        assert_eq!(s.players[0].crystals.red, 1);
    }

    // 6. Non-basic exclusion (engine convention): Gold powering alone does NOT trigger.
    {
        let (mut s, mut u) = setup_krang_controlled(306);
        s.players[0].hand = vec![CardId::from(CARD_MARCH)];
        push_token(&mut s, ManaColor::Gold);
        let play = find_checked(&s, &u, |a| {
            matches!(a, A::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_MARCH)
        });
        checked(&mut s, &mut u, &play);
        assert_eq!(mana_enhancement_marked_color(&s), None);
        assert_eq!(s.players[0].crystals, Default::default());
    }
}

#[test]
fn bug_krang_mana_enhancement_from_setup_crystallize() {
    // 100% from_setup failing check (seed 28, same setup as passing March control!):
    // Krang plays Crystallize (basic) spending the Green Source die.
    let (mut s, mut u) = setup_krang_from_setup_seed28();
    let initial_green = s.players[0].crystals.green; // Krang starts with 1 Green crystal.
    let play_cryst = find_checked(&s, &u, |a| {
        matches!(a, A::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_CRYSTALLIZE)
    });
    checked(&mut s, &mut u, &play_cryst);
    // Pick Green in CrystallizeConsume choice.
    let green_idx = match &s.players[0].pending.active {
        Some(ActivePending::Choice(pc)) if matches!(pc.resolution, ChoiceResolution::CrystallizeConsume) => pc
            .options
            .iter()
            .position(|eff| matches!(eff, mk_types::effect::CardEffect::GainCrystal { color: Some(BasicManaColor::Green) }))
            .expect("Green option in CrystallizeConsume"),
        other => panic!("expected CrystallizeConsume, got {other:?}"),
    };
    checked(&mut s, &mut u, &A::ResolveChoice { choice_index: green_idx });

    // Crystallize itself granted +1 Green crystal; Mana Enhancement should grant another +1 Green crystal
    // and place SKILL_KRANG_MANA_ENHANCEMENT in interactive_skill_center marked Green.
    assert_eq!(
        mana_enhancement_marked_color(&s),
        Some(BasicManaColor::Green),
        "from_setup seed 28: Crystallize spent basic Green Source die but Mana Enhancement did not trigger (crystals.green={}, expected {})",
        s.players[0].crystals.green,
        initial_green + 2
    );
    assert_eq!(s.players[0].crystals.green, initial_green + 2);
}

#[test]
fn bug_1876_01_pure_magic_misses_mana_enhancement() {
    let (mut s, mut u) = setup_krang_controlled(311);
    s.players[0].hand = vec![CardId::from(CARD_PURE_MAGIC)];
    push_token(&mut s, ManaColor::Green);
    let play = find_checked(&s, &u, |a| {
        matches!(a, A::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_PURE_MAGIC)
    });
    checked(&mut s, &mut u, &play);
    assert_eq!(s.players[0].move_points, 4);
    assert_eq!(
        mana_enhancement_marked_color(&s),
        Some(BasicManaColor::Green),
        "Pure Magic (basic auto) spent Green mana without triggering Mana Enhancement"
    );
}

#[test]
fn bug_1876_02_mana_bolt_misses_mana_enhancement() {
    let (mut s, mut u) = setup_krang_controlled(312);
    s.players[0].hand = vec![CardId::from(CARD_MANA_BOLT)];
    // Gold pays the spell's Blue cast cost (no Mana Enhancement); Red pays Mana Bolt's extra mana.
    push_token(&mut s, ManaColor::Gold);
    push_token(&mut s, ManaColor::Red);
    let tok = EnemyTokenId::from(format_enemy_token_id(ENEMY_PROWLERS, 1));
    execute_enter_combat(&mut s, 0, &[tok], false, None, EnterCombatOptions::default()).unwrap();
    s.combat.as_mut().unwrap().phase = CombatPhase::Attack;
    let play = find_checked(&s, &u, |a| {
        matches!(a, A::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_MANA_BOLT)
    });
    checked(&mut s, &mut u, &play);
    assert_eq!(s.players[0].combat_accumulator.attack.normal_elements.cold_fire, 7);
    assert_eq!(
        mana_enhancement_marked_color(&s),
        Some(BasicManaColor::Red),
        "Mana Bolt (auto) spent Red mana without triggering Mana Enhancement"
    );
}

#[test]
fn bug_1876_03_crystal_joy_basic_misses_mana_enhancement() {
    let (mut s, mut u) = setup_krang_controlled(313);
    s.players[0].hand = vec![CardId::from(CARD_GOLDYX_CRYSTAL_JOY)];
    push_token(&mut s, ManaColor::Blue);
    let play = find_checked(&s, &u, |a| {
        matches!(a, A::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_GOLDYX_CRYSTAL_JOY)
    });
    checked(&mut s, &mut u, &play);
    assert_eq!(
        mana_enhancement_marked_color(&s),
        Some(BasicManaColor::Blue),
        "Crystal Joy (basic auto) spent Blue mana without triggering Mana Enhancement (crystals.blue={})",
        s.players[0].crystals.blue
    );
}

#[test]
fn bug_1876_04_blood_of_ancients_basic_misses_mana_enhancement() {
    let (mut s, mut u) = setup_krang_controlled(314);
    s.players[0].hand = vec![CardId::from(CARD_BLOOD_OF_ANCIENTS)];
    s.offers.advanced_actions = vec![CardId::from(CARD_FIRE_BOLT)];
    push_token(&mut s, ManaColor::Red);
    let play = find_checked(&s, &u, |a| {
        matches!(a, A::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_BLOOD_OF_ANCIENTS)
    });
    checked(&mut s, &mut u, &play);
    assert!(s.players[0].hand.iter().any(|c| c.as_str() == CARD_FIRE_BOLT));
    assert_eq!(
        mana_enhancement_marked_color(&s),
        Some(BasicManaColor::Red),
        "Blood of Ancients (basic) spent Red mana without triggering Mana Enhancement"
    );
}

#[test]
fn bug_1876_05_universal_power_misses_mana_enhancement() {
    let (mut s, mut u) = setup_krang_controlled(315);
    s.players[0].skills.push(SkillId::from(SKILL_GOLDYX_UNIVERSAL_POWER));
    s.players[0].hand = vec![CardId::from(CARD_RAGE)];
    push_token(&mut s, ManaColor::Red);
    checked(
        &mut s,
        &mut u,
        &A::UseSkill {
            skill_id: SkillId::from(SKILL_GOLDYX_UNIVERSAL_POWER),
        },
    );
    assert!(s.players[0].pure_mana.is_empty());
    assert_eq!(
        mana_enhancement_marked_color(&s),
        Some(BasicManaColor::Red),
        "Universal Power spent Red mana without triggering Mana Enhancement"
    );
}

#[test]
fn bug_1876_06_regenerate_misses_mana_enhancement() {
    let (mut s, mut u) = setup_krang_controlled(316);
    s.players[0].skills.push(SkillId::from(SKILL_KRANG_REGENERATE));
    s.players[0].hand = vec![CardId::from(CARD_WOUND)];
    push_token(&mut s, ManaColor::Red);
    checked(
        &mut s,
        &mut u,
        &A::UseSkill {
            skill_id: SkillId::from(SKILL_KRANG_REGENERATE),
        },
    );
    assert!(s.players[0].pure_mana.is_empty());
    assert_eq!(
        mana_enhancement_marked_color(&s),
        Some(BasicManaColor::Red),
        "Regenerate spent Red mana without triggering Mana Enhancement"
    );
}

#[test]
fn bug_1876_07_altem_mages_coldfire_misses_mana_enhancement() {
    let (mut s, mut u) = setup_krang_controlled(317);
    s.players[0].units.push(make_ready_unit("u_am", UNIT_ALTEM_MAGES, 4));
    push_token(&mut s, ManaColor::Blue);
    let tok = EnemyTokenId::from(format_enemy_token_id(ENEMY_PROWLERS, 1));
    execute_enter_combat(&mut s, 0, &[tok], false, None, EnterCombatOptions::default()).unwrap();
    s.combat.as_mut().unwrap().phase = CombatPhase::Attack;
    checked(
        &mut s,
        &mut u,
        &A::ActivateUnit {
            unit_instance_id: UnitInstanceId::from("u_am"),
            ability_index: 1,
        },
    );
    let blue_idx = match &s.players[0].pending.active {
        Some(ActivePending::UnitAbilityChoice { options, .. }) => options
            .iter()
            .position(|o| {
                matches!(
                    o,
                    UnitAbilityChoiceOption::GainColdFireAttack {
                        mana_cost: mk_types::pending::AltemMagesManaScaling::Blue,
                        ..
                    }
                )
            })
            .expect("Blue ColdFire Attack option"),
        other => panic!("expected UnitAbilityChoice, got {other:?}"),
    };
    checked(&mut s, &mut u, &A::ResolveChoice { choice_index: blue_idx });
    assert_eq!(s.players[0].combat_accumulator.attack.normal_elements.cold_fire, 7);
    assert_eq!(
        mana_enhancement_marked_color(&s),
        Some(BasicManaColor::Blue),
        "Altem Mages ColdFire Blue spent Blue mana without triggering Mana Enhancement"
    );
}

#[test]
fn bug_1876_08_buy_spell_misses_mana_enhancement() {
    let (mut s, mut u) = setup_krang_controlled(318);
    let pos = s.players[0].position.unwrap();
    s.map.hexes.get_mut(&pos.key()).unwrap().site = Some(Site {
        site_type: SiteType::MageTower,
        owner: Some(s.players[0].id.clone()),
        is_conquered: true,
        is_burned: false,
        city_color: None,
        mine_color: None,
        deep_mine_colors: None,
        is_secret: false,
    });
    s.offers.spells = vec![CardId::from(CARD_FIREBALL)];
    s.players[0].influence_points = 7;
    s.players[0].flags.insert(mk_types::state::PlayerFlags::IS_INTERACTING);
    push_token(&mut s, ManaColor::Red);
    let buy = find_checked(&s, &u, |a| matches!(a, A::BuySpell { .. }));
    checked(&mut s, &mut u, &buy);
    assert!(s.players[0].pure_mana.is_empty());
    assert_eq!(
        mana_enhancement_marked_color(&s),
        Some(BasicManaColor::Red),
        "BuySpell spent Red mana without triggering Mana Enhancement"
    );
}

#[test]
fn bug_1876_09_altar_tribute_misses_mana_enhancement() {
    let (mut s, mut u) = setup_krang_controlled(319);
    let pos = s.players[0].position.unwrap();
    let hex = s.map.hexes.get_mut(&pos.key()).unwrap();
    hex.site = Some(Site {
        site_type: SiteType::AncientRuins,
        owner: None,
        is_conquered: false,
        is_burned: false,
        city_color: None,
        mine_color: None,
        deep_mine_colors: None,
        is_secret: false,
    });
    hex.ruins_token = Some(RuinsToken {
        token_id: RuinsTokenId::from(RUINS_ALTAR_RED),
        is_revealed: true,
    });
    push_token(&mut s, ManaColor::Red);
    push_token(&mut s, ManaColor::Red);
    push_token(&mut s, ManaColor::Red);
    let altar = find_checked(&s, &u, |a| matches!(a, A::AltarTribute { .. }));
    checked(&mut s, &mut u, &altar);
    assert!(s.players[0].pure_mana.is_empty());
    assert_eq!(
        mana_enhancement_marked_color(&s),
        Some(BasicManaColor::Red),
        "AltarTribute spent 3 Red mana without triggering Mana Enhancement"
    );
}

#[test]
fn bug_1876_10_seal_graveyard_misses_mana_enhancement() {
    let (mut s, mut u) = setup_krang_controlled(320);
    s.time_of_day = TimeOfDay::Day;
    let pos = s.players[0].position.unwrap();
    s.map.hexes.get_mut(&pos.key()).unwrap().site = Some(Site {
        site_type: SiteType::Graveyard,
        owner: None,
        is_conquered: true,
        is_burned: false,
        city_color: None,
        mine_color: None,
        deep_mine_colors: None,
        is_secret: false,
    });
    s.map.liberation_sites.insert(
        pos.key(),
        LiberationSite {
            coord: pos,
            site_type: SiteType::Graveyard,
            is_liberated: true,
            liberated_by: Some(s.players[0].id.clone()),
            pending_spawns: Vec::new(),
            reward: None,
            reputation_bonus: 0,
            shield_on_liberate: false,
            requires_sealing: true,
            sealed_by: None,
        },
    );
    push_token(&mut s, ManaColor::Red);
    checked(
        &mut s,
        &mut u,
        &A::SealGraveyard {
            mana_source: ManaSourceInfo {
                source_type: ManaSourceType::Token,
                color: ManaColor::Red,
                die_id: None,
            },
        },
    );
    assert!(s.players[0].pure_mana.is_empty());
    assert_eq!(
        mana_enhancement_marked_color(&s),
        Some(BasicManaColor::Red),
        "SealGraveyard spent Red mana without triggering Mana Enhancement"
    );
}

#[test]
fn bug_1876_11_remove_magical_seal_misses_mana_enhancement() {
    let (mut s, mut u) = setup_krang_controlled(321);
    s.scenario_config.variants = CompetitiveVariantsConfig {
        magical_seals: Some(MagicalSealsVariant::Mild),
        ..Default::default()
    };
    s.magical_seals = vec![MagicalSeal {
        row: 1,
        threshold: 3,
        color: ManaColor::Red,
    }];
    push_token(&mut s, ManaColor::Red);
    checked(
        &mut s,
        &mut u,
        &A::RemoveMagicalSeal {
            row: 1,
            mana_color: ManaColor::Red,
        },
    );
    assert!(s.players[0].pure_mana.is_empty());
    assert!(s.magical_seals.is_empty());
    assert_eq!(
        mana_enhancement_marked_color(&s),
        Some(BasicManaColor::Red),
        "RemoveMagicalSeal spent Red mana without triggering Mana Enhancement"
    );
}
