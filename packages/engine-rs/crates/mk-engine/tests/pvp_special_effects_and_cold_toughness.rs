//! Integration tests for PvP Special Combat Effects (`#459`) and
//! Tovak's Cold Toughness PvP scaling (`#135`).

use arrayvec::ArrayVec;
use mk_data::cards::{
    CARD_BANNER_OF_FEAR, CARD_BANNER_OF_FORTITUDE, CARD_BANNER_OF_PROTECTION, CARD_BURNING_SHIELD,
    CARD_CHARM, CARD_CHILL, CARD_CHILLING_STARE, CARD_CONCENTRATION, CARD_COUNTERATTACK, CARD_CURE,
    CARD_DEMOLISH, CARD_DETERMINATION, CARD_EXPOSE, CARD_FIREBALL, CARD_FLAME_WALL,
    CARD_MAGIC_TALENT,
    CARD_MANA_BOLT, CARD_MARCH, CARD_MIST_FORM, CARD_RAGE, CARD_RUBY_RING, CARD_SHIELD_BASH,
    CARD_TOME_OF_ALL_SPELLS, CARD_TOVAK_COLD_TOUGHNESS, CARD_TREMOR, CARD_WHIRLWIND,
    CARD_WINGS_OF_WIND,
};
use mk_data::scenarios::{full_conquest_2p, SCENARIO_FULL_CONQUEST_2P};
use mk_data::skills::{
    SKILL_BRAEVALAR_ELEMENTAL_RESISTANCE, SKILL_BRAEVALAR_FORKED_LIGHTNING,
    SKILL_BRAEVALAR_NATURES_VENGEANCE, SKILL_KRANG_BATTLE_HARDENED, SKILL_KRANG_CURSE,
    SKILL_TOVAK_RESISTANCE_BREAK, SKILL_WOLFHAWK_DUELING, SKILL_WOLFHAWK_KNOW_YOUR_PREY,
    SKILL_WOLFHAWK_TAUNT, SKILL_WOLFHAWK_WOLFS_HOWL,
};
use mk_data::units::{
    UNIT_ALTEM_MAGES, UNIT_AMOTEP_FREEZERS, UNIT_DELPHANA_MASTERS, UNIT_FIRE_MAGES,
    UNIT_ICE_MAGES, UNIT_ILLUSIONISTS, UNIT_PEASANTS, UNIT_SHOCKTROOPS, UNIT_SORCERERS,
    UNIT_UTEM_SWORDSMEN,
};
use mk_engine::action_pipeline::apply_legal_action;
use mk_engine::combat_resolution::{pvp_effective_unit_armor, pvp_unit_effective_damage_cost};
use mk_engine::effect_queue::EffectQueue;
use mk_engine::legal_actions::enumerate_legal_actions_with_undo;
use mk_engine::pvp::{cancel_current_pvp_attack, finish_pvp_combat, pvp_enemy_count};
use mk_engine::setup::{create_multiplayer_game, place_initial_tiles};
use mk_engine::undo::UndoStack;
use mk_types::effect::{CardEffect, EffectCondition, ScalingFactor};
use mk_types::enums::{
    BasicManaColor, CombatType, Element, Hero, ManaColor, PvpCombatPhase, PvpDefenderAttendance,
    PvpSubPhase, RoundPhase, SiteType, Terrain, TileId, TimeOfDay, UnitState,
};
use mk_types::events::GameEvent;
use mk_types::hex::HexCoord;
use mk_types::ids::{
    CardId, CombatInstanceId, ModifierId, PlayerId, SkillId, UnitId, UnitInstanceId,
};
use mk_types::legal_action::LegalAction;
use mk_types::modifier::{
    ActiveModifier, EnemyStat as ModEnemyStat, ModifierDuration, ModifierEffect, ModifierScope,
    ModifierSource,
};
use mk_types::pending::{ActivePending, ChoiceResolution, PvpBlockEffectTargetKind};
use mk_types::state::{
    BannerAttachment, ElementalValues, GameState, HexState, InteractiveSkillPayload,
    InteractiveSkillPlacement, ManaToken, ManaTokenSource, PlayerFlags, PlayerUnit, Site,
};

const P0: &str = "player_0";
const P1: &str = "player_1";
const U_A: &str = "u_a";
const U_B: &str = "u_b";
const U_C: &str = "u_c";
const U_D: &str = "u_d";
const MOD_TEST_CLOAK: &str = "test_cloak_of_shielding";
const MOD_TEST_ELEM_RES: &str = "test_elem_res";
const MOD_TEST_BATTLE_HARDENED: &str = "test_battle_hardened";
const MOD_TEST_DISEASE: &str = "test_disease";
const MOD_TEST_COMBAT: &str = "test_combat_mod";
const MOD_TEST_RUBY_ENDLESS: &str = "test_ruby_endless";

fn make_hex(coord: HexCoord, terrain: Terrain, site: Option<Site>) -> HexState {
    HexState {
        coord,
        terrain,
        tile_id: TileId::StartingA,
        site,
        enemies: ArrayVec::new(),
        rampaging_enemies: ArrayVec::new(),
        shield_tokens: Vec::new(),
        ruins_token: None,
    }
}

fn make_keep(owner: PlayerId) -> Site {
    Site {
        site_type: SiteType::Keep,
        owner: Some(owner),
        is_conquered: true,
        is_burned: false,
        city_color: None,
        mine_color: None,
        is_secret: false,
        deep_mine_colors: None,
    }
}

fn give_unit(
    state: &mut GameState,
    player_idx: usize,
    instance_id: &str,
    unit_id: &str,
    unit_state: UnitState,
    wounded: bool,
) {
    let level = mk_data::units::get_unit(unit_id).map_or(1, |d| d.level);
    state.players[player_idx].units.push(PlayerUnit {
        instance_id: UnitInstanceId::from(instance_id),
        unit_id: UnitId::from(unit_id),
        level,
        state: unit_state,
        wounded,
        used_resistance_this_combat: false,
        used_ability_indices: Vec::new(),
        mana_token: None,
        poisoned: false,
    });
}

fn give_mana(state: &mut GameState, player_idx: usize, color: ManaColor) {
    state.players[player_idx].pure_mana.push(ManaToken {
        color,
        source: ManaTokenSource::Effect,
        cannot_power_spells: false,
    });
}

fn setup_pvp(
    seed: u32,
    heroes: (Hero, Hero),
    attendance: PvpDefenderAttendance,
    fortified: bool,
) -> (GameState, UndoStack) {
    let mut state = create_multiplayer_game(
        seed,
        &[heroes.0, heroes.1],
        full_conquest_2p(),
        SCENARIO_FULL_CONQUEST_2P,
    );
    place_initial_tiles(&mut state);
    state.source.dice.clear();
    state.round_phase = RoundPhase::PlayerTurns;
    state.time_of_day = TimeOfDay::Day;
    state.current_player_index = state
        .turn_order
        .iter()
        .position(|id| id.as_str() == P0)
        .unwrap() as u32;
    for p in &mut state.players {
        p.pending = Default::default();
        p.hand = vec![CardId::from(CARD_MARCH), CardId::from(CARD_RAGE)];
        p.deck = vec![CardId::from(CARD_MARCH), CardId::from(CARD_DETERMINATION)];
        p.pure_mana.clear();
        p.crystals = Default::default();
    }
    let origin = HexCoord::new(0, 0);
    let combat_hex = HexCoord::new(1, 0);
    let site = fortified.then(|| make_keep(PlayerId::from(P1)));
    state
        .map
        .hexes
        .insert(origin.key(), make_hex(origin, Terrain::Plains, None));
    state
        .map
        .hexes
        .insert(combat_hex.key(), make_hex(combat_hex, Terrain::Plains, site));
    state.players[0].position = Some(origin);
    state.players[0].last_move_from = Some(origin);
    state.players[0].position = Some(combat_hex);
    state.players[0].turn_move_history = vec![origin, combat_hex];
    state.players[1].position = Some(combat_hex);

    let mut undo = UndoStack::new();
    apply(
        &mut state,
        &mut undo,
        0,
        LegalAction::InitiatePvp {
            target_player_id: PlayerId::from(P1),
        },
    );
    apply(
        &mut state,
        &mut undo,
        1,
        LegalAction::ChoosePvpAttendance { attendance },
    );
    (state, undo)
}

fn apply(
    state: &mut GameState,
    undo: &mut UndoStack,
    player_idx: usize,
    action: LegalAction,
) -> Vec<GameEvent> {
    let epoch = state.action_epoch;
    let res = apply_legal_action(state, undo, player_idx, &action, epoch)
        .unwrap_or_else(|e| panic!("action {action:?} failed for player {player_idx}: {e:?}"));
    let mut events = std::mem::take(&mut state.event_buffer);
    events.extend(res.events);
    events
}

fn apply_err(
    state: &mut GameState,
    undo: &mut UndoStack,
    player_idx: usize,
    action: LegalAction,
) {
    let epoch = state.action_epoch;
    assert!(
        apply_legal_action(state, undo, player_idx, &action, epoch).is_err(),
        "expected action {action:?} to fail for player {player_idx}"
    );
}

fn pass_to_melee(state: &mut GameState, undo: &mut UndoStack) {
    assert_eq!(state.pvp_combat.as_ref().unwrap().phase, PvpCombatPhase::RangedSiege);
    // Defender (P1) acts first in RangedSiege!
    apply(state, undo, 1, LegalAction::EndCombatPhase);
    apply(state, undo, 0, LegalAction::EndCombatPhase);
    assert_eq!(state.pvp_combat.as_ref().unwrap().phase, PvpCombatPhase::Melee);
    assert_eq!(state.pvp_combat.as_ref().unwrap().sub_phase, PvpSubPhase::Attack);
}

fn pass_defender_ranged_to_aggressor(state: &mut GameState, undo: &mut UndoStack) {
    assert_eq!(state.pvp_combat.as_ref().unwrap().phase, PvpCombatPhase::RangedSiege);
    assert_eq!(state.pvp_combat.as_ref().unwrap().sub_phase, PvpSubPhase::Attack);
    apply(state, undo, 1, LegalAction::EndCombatPhase);
}

fn apply_effect_with_source(
    state: &mut GameState,
    player_idx: usize,
    effect: &CardEffect,
    source_card_id: Option<&CardId>,
    undo: Option<&mut UndoStack>,
) {
    let mut q = EffectQueue::new();
    q.push(effect.clone(), source_card_id.cloned());
    q.drain_with_undo(state, player_idx, undo);
}

fn legal_actions(state: &GameState, player_idx: usize, undo: &UndoStack) -> Vec<LegalAction> {
    enumerate_legal_actions_with_undo(state, player_idx, undo).actions
}

fn play_card_basic(
    state: &mut GameState,
    undo: &mut UndoStack,
    player_idx: usize,
    card_id: &str,
) -> Vec<GameEvent> {
    state.players[player_idx].hand.push(CardId::from(card_id));
    let hand_index = state.players[player_idx].hand.len() - 1;
    apply(
        state,
        undo,
        player_idx,
        LegalAction::PlayCardBasic {
            hand_index,
            card_id: CardId::from(card_id),
        },
    )
}

fn play_card_powered(
    state: &mut GameState,
    undo: &mut UndoStack,
    player_idx: usize,
    card_id: &str,
) -> Vec<GameEvent> {
    state.players[player_idx].hand.push(CardId::from(card_id));
    let hand_index = state.players[player_idx].hand.len() - 1;
    apply(
        state,
        undo,
        player_idx,
        LegalAction::PlayCardPowered {
            hand_index,
            card_id: CardId::from(card_id),
            mana_color: None,
        },
    )
}

// =============================================================================
// 1. Unit targeting, Red/Blue restrictions, resistance strips, Armor min-1,
//    Destroy -> Wound + Banner of Fortitude, Hero never targetable
// =============================================================================

#[test]
fn red_and_blue_restrictions_and_resistance_strip_unlock_chain() {
    let (mut state, mut undo) = setup_pvp(1, (Hero::Tovak, Hero::Arythea), PvpDefenderAttendance::Full, false);
    pass_to_melee(&mut state, &mut undo);
    // Defender has Fire Mages (Fire resist) and Ice Mages (Ice resist).
    give_unit(&mut state, 1, U_A, UNIT_FIRE_MAGES, UnitState::Ready, false);
    give_unit(&mut state, 1, U_B, UNIT_ICE_MAGES, UnitState::Ready, false);

    // Expose (Green/Red? No, Expose basic strips resistances on non-AI target) -> Tremor hits Fire Mages!
    let base_fm_armor = pvp_effective_unit_armor(&state, 1, 0).unwrap();
    assert_eq!(base_fm_armor, 4);

    // Direct Demolish (Red) on Fire Mages alone must NOT affect Fire-resistant Fire Mages.
    state.players[1].units[1].wounded = true; // Only Fire Mages unwounded
    give_mana(&mut state, 0, ManaColor::Red);
    state.players[0].hand.push(CardId::from(CARD_DEMOLISH));
    let hand_idx = state.players[0].hand.len() - 1;
    apply(
        &mut state,
        &mut undo,
        0,
        LegalAction::PlayCardBasic {
            hand_index: hand_idx,
            card_id: CardId::from(CARD_DEMOLISH),
        },
    );
    assert!(
        state.players[0].pending.active.is_none(),
        "Demolish basic applies without prompting"
    );
    assert_eq!(
        pvp_effective_unit_armor(&state, 1, 0).unwrap(),
        4,
        "Red Demolish AllEnemies must not reduce Fire-resistant Fire Mages"
    );
    // Now strip Fire resistance via Expose basic (White spell).
    give_mana(&mut state, 0, ManaColor::White);
    play_card_basic(&mut state, &mut undo, 0, CARD_EXPOSE);
    // After Expose removes Fire resistance, Demolish's existing modifier dynamically unlocks!
    assert_eq!(
        pvp_effective_unit_armor(&state, 1, 0).unwrap(),
        3,
        "Removing Fire resistance must unlock existing Red Demolish armor modifier (4 - 1 = 3)"
    );
    // Unwound Ice Mages to verify Blue Chill is excluded by Ice resistance.
    state.players[1].units[1].wounded = false;
    state.players[0].units.clear();
    give_unit(&mut state, 0, U_C, UNIT_FIRE_MAGES, UnitState::Ready, false);
    // Enter defender attack with Ice Mages (unit 1) vs blocker P0 holding Chill.
    apply(&mut state, &mut undo, 0, LegalAction::EndCombatPhase); // P0 pass
    apply(
        &mut state,
        &mut undo,
        1,
        LegalAction::ActivateUnit {
            unit_instance_id: UnitInstanceId::from(U_B),
            ability_index: 0, // Ice Mages Attack 4 Ice
        },
    );
    apply(&mut state, &mut undo, 1, LegalAction::ResolveAttack);
    assert_eq!(state.pvp_combat.as_ref().unwrap().sub_phase, PvpSubPhase::Block);
    give_mana(&mut state, 0, ManaColor::Blue);
    state.players[0].hand.push(CardId::from(CARD_CHILL));
    let chill_idx = state.players[0].hand.len() - 1;
    let legal = legal_actions(&state, 0, &undo);
    assert!(
        !legal.iter().any(|a| matches!(a, LegalAction::PlayCardBasic { hand_index, .. } if *hand_index == chill_idx)),
        "Blue Chill must not be playable when the only contributing unit is Ice-resistant"
    );
}

#[test]
fn red_demolish_powered_wounds_not_destroys_and_respects_fortitude() {
    let (mut state, mut undo) = setup_pvp(2, (Hero::Arythea, Hero::Tovak), PvpDefenderAttendance::Full, false);
    state.time_of_day = TimeOfDay::Night;
    pass_to_melee(&mut state, &mut undo);
    give_unit(&mut state, 1, U_A, UNIT_PEASANTS, UnitState::Ready, false);
    give_unit(&mut state, 1, U_B, UNIT_FIRE_MAGES, UnitState::Ready, false);
    state.players[1].attached_banners.push(BannerAttachment {
        banner_id: CardId::from(CARD_BANNER_OF_FORTITUDE),
        unit_instance_id: UnitInstanceId::from(U_A),
        is_used_this_round: false,
    });

    // Disintegrate (Demolish powered) must auto-target Peasants (Fire Mages excluded by Fire resistance).
    give_mana(&mut state, 0, ManaColor::Red);
    give_mana(&mut state, 0, ManaColor::Black);
    play_card_powered(&mut state, &mut undo, 0, CARD_DEMOLISH);
    assert_eq!(state.players[1].units.len(), 2, "Destroy in PvP never removes unit from army");
    assert!(!state.players[1].units[0].wounded, "Banner of Fortitude negates Disintegrate wound");
    assert!(state.players[1].units[0].used_resistance_this_combat);
    assert!(state.players[1].attached_banners[0].is_used_this_round);

    // Second Disintegrate wounds Peasants (Fortitude already spent) and emits UnitWounded.
    give_mana(&mut state, 0, ManaColor::Red);
    give_mana(&mut state, 0, ManaColor::Black);
    let events = play_card_powered(&mut state, &mut undo, 0, CARD_DEMOLISH);
    assert!(state.players[1].units[0].wounded, "Second Disintegrate wounds Peasants");
    assert!(!state.players[1].units[1].wounded, "Fire Mages remain immune to Red Disintegrate");
    assert!(events.iter().any(|e| matches!(
        e,
        GameEvent::UnitWounded { player_id, unit_id }
            if player_id.as_str() == P1 && unit_id.as_str() == UNIT_PEASANTS
    )));
}

#[test]
fn tome_and_magic_talent_preserve_true_source_card_color() {
    let (mut state, mut undo) = setup_pvp(3, (Hero::Goldyx, Hero::Tovak), PvpDefenderAttendance::Full, false);
    pass_to_melee(&mut state, &mut undo);
    give_unit(&mut state, 1, U_A, UNIT_FIRE_MAGES, UnitState::Ready, false);
    // Simulate playing Red Demolish via Tome of All Spells / Magic Talent (top of play_area is artifact/AA, NOT Red).
    state.players[0].play_area.push(CardId::from(CARD_TOME_OF_ALL_SPELLS));
    let effect = CardEffect::ApplyModifier {
        effect: ModifierEffect::EnemyStat {
            stat: ModEnemyStat::Armor,
            amount: -2,
            minimum: 1,
            attack_index: None,
            per_resistance: false,
            fortified_amount: None,
            exclude_resistance: None,
        },
        duration: ModifierDuration::Combat,
        scope: ModifierScope::AllEnemies,
    };
    apply_effect_with_source(&mut state, 0, &effect, Some(&CardId::from(CARD_DEMOLISH)), Some(&mut undo));
    assert_eq!(
        pvp_effective_unit_armor(&state, 1, 0).unwrap(),
        4,
        "source_card_id = CARD_DEMOLISH must keep Red restriction even when play_area top is Tome of All Spells"
    );
    state.players[0].play_area.push(CardId::from(CARD_MAGIC_TALENT));
    apply_effect_with_source(&mut state, 0, &effect, Some(&CardId::from(CARD_DEMOLISH)), Some(&mut undo));
    assert_eq!(pvp_effective_unit_armor(&state, 1, 0).unwrap(), 4);
}

#[test]
fn armor_reduction_clamps_to_minimum_one() {
    let (mut state, mut undo) = setup_pvp(4, (Hero::Krang, Hero::Tovak), PvpDefenderAttendance::Full, false);
    pass_to_melee(&mut state, &mut undo);
    give_unit(&mut state, 1, U_A, UNIT_PEASANTS, UnitState::Ready, false); // Armor 3
    let pid = PlayerId::from(P0);
    state.active_modifiers.push(ActiveModifier {
        id: ModifierId::from(MOD_TEST_DISEASE),
        source: ModifierSource::Card {
            card_id: CardId::from(CARD_CURE),
            player_id: pid.clone(),
        },
        duration: ModifierDuration::Combat,
        scope: ModifierScope::OneEnemy {
            enemy_id: U_A.to_string(),
        },
        effect: ModifierEffect::EnemyStat {
            stat: ModEnemyStat::Armor,
            amount: -100,
            minimum: 1,
            attack_index: None,
            per_resistance: false,
            fortified_amount: None,
            exclude_resistance: None,
        },
        created_at_round: 1,
        created_by_player_id: pid,
    });
    assert_eq!(pvp_effective_unit_armor(&state, 1, 0), Some(1));
    assert_eq!(
        pvp_unit_effective_damage_cost(&state, 1, 0, &ElementalValues { physical: 5, ..Default::default() }),
        Some(1)
    );
    let _ = undo;
}

#[test]
fn fortified_zero_units_allows_sorcerers_strip_and_dynamic_tremor_reverts() {
    let (mut state, mut undo) = setup_pvp(5, (Hero::Tovak, Hero::Arythea), PvpDefenderAttendance::Full, true);
    pass_defender_ranged_to_aggressor(&mut state, &mut undo);
    give_unit(&mut state, 0, U_A, UNIT_SORCERERS, UnitState::Ready, false);
    give_mana(&mut state, 0, ManaColor::White);
    // Defender has 0 units; Sorcerers white mana must still be legal to strip fortification + gain Ranged 3!
    let legal = legal_actions(&state, 0, &undo);
    let strip_action = legal
        .iter()
        .find(|a| matches!(a, LegalAction::ActivateUnit { unit_instance_id, ability_index: 1 } if unit_instance_id.as_str() == U_A))
        .cloned()
        .expect("Sorcerers white mana must strip fortification even when defender has 0 units");
    apply(&mut state, &mut undo, 0, strip_action);
    assert_eq!(state.players[0].combat_accumulator.attack.ranged, 3);
    assert!(!mk_engine::pvp::is_pvp_fortified_for_player(
        &state,
        state.pvp_combat.as_ref().unwrap(),
        0
    ));

    // Fresh fortified combat: Tremor powered (-3/-6) drops Peasants armor 3 -> 1 while fortified;
    // against a higher-armor unit (Amotep Freezers armor 6): fortified -> 1 (6-6=0 clamped 1),
    // after stripping fortification -> 3 (6-3=3)!
    let (mut state, mut undo) = setup_pvp(6, (Hero::Tovak, Hero::Arythea), PvpDefenderAttendance::Full, true);
    state.time_of_day = TimeOfDay::Night;
    pass_defender_ranged_to_aggressor(&mut state, &mut undo);
    give_unit(&mut state, 0, U_A, UNIT_SORCERERS, UnitState::Ready, false);
    give_unit(&mut state, 1, U_B, UNIT_AMOTEP_FREEZERS, UnitState::Ready, false); // Armor 6
    give_mana(&mut state, 0, ManaColor::Green);
    give_mana(&mut state, 0, ManaColor::Black);
    play_card_powered(&mut state, &mut undo, 0, CARD_TREMOR);
    apply(&mut state, &mut undo, 0, LegalAction::ResolveChoice { choice_index: 0 });
    assert_eq!(pvp_effective_unit_armor(&state, 1, 0), Some(1), "Fortified Tremor powered: 6 - 6 -> min 1");
    give_mana(&mut state, 0, ManaColor::White);
    apply(
        &mut state,
        &mut undo,
        0,
        LegalAction::ActivateUnit {
            unit_instance_id: UnitInstanceId::from(U_A),
            ability_index: 1, // Sorcerers strip fortification
        },
    );
    assert_eq!(pvp_effective_unit_armor(&state, 1, 0), Some(3), "Unfortified after strip: 6 - 3 = 3");
}

#[test]
fn hero_is_never_targetable_by_unit_effects_when_defender_has_zero_units() {
    let (mut state, mut undo) = setup_pvp(7, (Hero::Tovak, Hero::Wolfhawk), PvpDefenderAttendance::Full, false);
    pass_to_melee(&mut state, &mut undo);
    // P0 is active in Melee; P1 has 0 units.
    state.players[0].skills.push(SkillId::from(SKILL_TOVAK_RESISTANCE_BREAK));
    state.players[0].skills.push(SkillId::from(SKILL_WOLFHAWK_TAUNT));
    state.players[0].hand.push(CardId::from(CARD_TREMOR));
    give_mana(&mut state, 0, ManaColor::Green);
    let legal_p0 = legal_actions(&state, 0, &undo);
    assert!(!legal_p0.iter().any(|a| matches!(a, LegalAction::UseSkill { skill_id } if skill_id.as_str() == SKILL_TOVAK_RESISTANCE_BREAK)));
    assert!(!legal_p0.iter().any(|a| matches!(a, LegalAction::UseSkill { skill_id } if skill_id.as_str() == SKILL_WOLFHAWK_TAUNT)));

    // Declare a hero-only attack (Rage basic) and verify active blocker P1 is NOT offered Chill.
    play_card_basic(&mut state, &mut undo, 0, CARD_RAGE);
    if state.players[0].pending.has_active() {
        apply(&mut state, &mut undo, 0, LegalAction::ResolveChoice { choice_index: 0 });
    }
    apply(&mut state, &mut undo, 0, LegalAction::ResolveAttack);
    state.players[1].hand.push(CardId::from(CARD_CHILL));
    give_mana(&mut state, 1, ManaColor::Blue);
    let legal_p1 = legal_actions(&state, 1, &undo);
    assert!(!legal_p1.iter().any(|a| matches!(a, LegalAction::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_CHILL)));
}

// =============================================================================
// 2. Prevent Attack, hybrid contributor deduction, self-wounded contributor,
//    and mixed-element adjust_pvp_unit_pending_attack
// =============================================================================

#[test]
fn prevent_attack_illusionists_wings_banner_fear_and_possess_enemy() {
    let (mut state, mut undo) = setup_pvp(8, (Hero::Arythea, Hero::Tovak), PvpDefenderAttendance::Full, false);
    state.time_of_day = TimeOfDay::Night;
    pass_to_melee(&mut state, &mut undo);
    // P0 attacks with Hero Rage (2P) + Fire Mages (3F) + Peasants (2P) -> 4P + 3F = 7
    give_unit(&mut state, 0, U_A, UNIT_FIRE_MAGES, UnitState::Ready, false);
    give_unit(&mut state, 0, U_B, UNIT_PEASANTS, UnitState::Ready, false);
    give_unit(&mut state, 0, U_C, UNIT_UTEM_SWORDSMEN, UnitState::Ready, false);
    play_card_basic(&mut state, &mut undo, 0, CARD_RAGE); // +2P (Choice: Attack vs Block)
    apply(&mut state, &mut undo, 0, LegalAction::ResolveChoice { choice_index: 0 });
    apply(&mut state, &mut undo, 0, LegalAction::ActivateUnit { unit_instance_id: UnitInstanceId::from(U_A), ability_index: 0 }); // +3F
    apply(&mut state, &mut undo, 0, LegalAction::ActivateUnit { unit_instance_id: UnitInstanceId::from(U_B), ability_index: 0 }); // +2P
    // Self-wounded contributor: Utem Swordsmen Attack 6 wound-self!
    apply(&mut state, &mut undo, 0, LegalAction::ActivateUnit { unit_instance_id: UnitInstanceId::from(U_C), ability_index: 2 });
    apply(&mut state, &mut undo, 0, LegalAction::ResolveChoice { choice_index: 0 });
    assert!(state.players[0].units[2].wounded, "Utem Swordsmen self-wound applied");
    apply(&mut state, &mut undo, 0, LegalAction::ResolveAttack);
    // Pending: 4P + 3F + 6P = 10P + 3F = 13
    assert_eq!(state.pvp_combat.as_ref().unwrap().pending_attack.as_ref().unwrap().total_attack, 13);

    // P1 uses Illusionists (White) to cancel self-wounded Utem Swordsmen (still preventable!).
    give_unit(&mut state, 1, U_D, UNIT_ILLUSIONISTS, UnitState::Ready, false);
    give_mana(&mut state, 1, ManaColor::White);
    apply(&mut state, &mut undo, 1, LegalAction::ActivateUnit { unit_instance_id: UnitInstanceId::from(U_D), ability_index: 1 });
    assert!(matches!(state.players[1].pending.active, Some(ActivePending::SelectCombatEnemy { .. })));
    apply(&mut state, &mut undo, 1, LegalAction::ResolveChoice { choice_index: 2 }); // U_C (Utem)
    assert_eq!(state.players[0].units[2].state, UnitState::Spent, "Prevented unit remains Spent");
    assert_eq!(state.pvp_combat.as_ref().unwrap().pending_attack.as_ref().unwrap().total_attack, 7);

    // P1 uses PossessEnemy (Charm powered) on Fire Mages -> deducts 3F and defers 3F Melee to next attack!
    give_mana(&mut state, 1, ManaColor::White);
    give_mana(&mut state, 1, ManaColor::Black);
    play_card_powered(&mut state, &mut undo, 1, CARD_CHARM);
    // Remaining eligible: U_A (Fire Mages) and U_B (Peasants)
    apply(&mut state, &mut undo, 1, LegalAction::ResolveChoice { choice_index: 0 }); // U_A
    let pending = state.pvp_combat.as_ref().unwrap().pending_attack.as_ref().unwrap();
    assert_eq!(pending.total_attack, 4);
    assert_eq!(pending.elements.fire, 0);
    assert_eq!(pending.elements.physical, 4);

    // Finish blocking (0 block -> 4 remaining -> attacker skips assign damage), P1 enters Melee Attack with +3F possessed!
    apply(&mut state, &mut undo, 1, LegalAction::EndCombatPhase);
    apply(&mut state, &mut undo, 0, LegalAction::EndCombatPhase);
    assert_eq!(state.players[1].combat_accumulator.attack.normal_elements.fire, 3);

    // Test Banner of Fear +1 fame without triggering mid-PvP level-up pending choices.
    let (mut s2, mut u2) = setup_pvp(9, (Hero::Arythea, Hero::Tovak), PvpDefenderAttendance::Full, false);
    pass_to_melee(&mut s2, &mut u2);
    give_unit(&mut s2, 0, U_A, UNIT_PEASANTS, UnitState::Ready, false);
    give_unit(&mut s2, 1, U_B, UNIT_PEASANTS, UnitState::Ready, false);
    s2.players[1].attached_banners.push(BannerAttachment {
        banner_id: CardId::from(CARD_BANNER_OF_FEAR),
        unit_instance_id: UnitInstanceId::from(U_B),
        is_used_this_round: false,
    });
    s2.players[1].fame = 2; // 1 away from level 2 threshold (3)
    apply(&mut s2, &mut u2, 0, LegalAction::ActivateUnit { unit_instance_id: UnitInstanceId::from(U_A), ability_index: 0 });
    apply(&mut s2, &mut u2, 0, LegalAction::ResolveAttack);
    apply(
        &mut s2,
        &mut u2,
        1,
        LegalAction::UseBannerFear {
            unit_instance_id: UnitInstanceId::from(U_B),
            enemy_instance_id: CombatInstanceId::from(U_A),
            attack_index: 0,
        },
    );
    assert_eq!(s2.players[1].fame, 3);
    assert!(s2.players[1].pending.active.is_none(), "No mid-PvP level-up pending from Banner of Fear");
    assert_eq!(s2.pvp_combat.as_ref().unwrap().pending_attack.as_ref().unwrap().total_attack, 0);

    // Test Wings of Night multi-target escalating Move cost.
    let (mut s3, mut u3) = setup_pvp(10, (Hero::Goldyx, Hero::Tovak), PvpDefenderAttendance::Full, false);
    s3.time_of_day = TimeOfDay::Night;
    pass_to_melee(&mut s3, &mut u3);
    give_unit(&mut s3, 0, U_A, UNIT_PEASANTS, UnitState::Ready, false);
    give_unit(&mut s3, 0, U_B, UNIT_PEASANTS, UnitState::Ready, false);
    apply(&mut s3, &mut u3, 0, LegalAction::ActivateUnit { unit_instance_id: UnitInstanceId::from(U_A), ability_index: 0 });
    apply(&mut s3, &mut u3, 0, LegalAction::ActivateUnit { unit_instance_id: UnitInstanceId::from(U_B), ability_index: 0 });
    apply(&mut s3, &mut u3, 0, LegalAction::ResolveAttack);
    s3.players[1].move_points = 1;
    give_mana(&mut s3, 1, ManaColor::Black);
    give_mana(&mut s3, 1, ManaColor::White);
    play_card_powered(&mut s3, &mut u3, 1, CARD_WINGS_OF_WIND);
    apply(&mut s3, &mut u3, 1, LegalAction::ResolveChoice { choice_index: 0 }); // 1st free (U_A)
    apply(&mut s3, &mut u3, 1, LegalAction::ResolveChoice { choice_index: 1 }); // 2nd costs 1 move (index 0 is Done)
    assert_eq!(s3.players[1].move_points, 0);
    assert_eq!(s3.pvp_combat.as_ref().unwrap().pending_attack.as_ref().unwrap().total_attack, 0);
}

#[test]
fn banner_of_fear_powered_and_basic_reuse_in_pvp() {
    // 1. Powered: NOT enumerated in PvP Attack sub-phase; IS enumerated in PvP Block.
    //    With 2 contributing opponent units: skip 1 then Done leaves the 2nd attacking;
    //    skipping both costs 0 move and ends cleanly with no stray choice.
    let setup_two_units = || {
        let (mut s, mut u) = setup_pvp(12, (Hero::Goldyx, Hero::Tovak), PvpDefenderAttendance::Full, false);
        pass_to_melee(&mut s, &mut u);
        give_unit(&mut s, 0, U_A, UNIT_PEASANTS, UnitState::Ready, false);
        give_unit(&mut s, 0, U_B, UNIT_PEASANTS, UnitState::Ready, false);
        s.players[1].hand.push(CardId::from(CARD_BANNER_OF_FEAR));
        s.players[1].move_points = 0;
        (s, u)
    };

    let (mut s_attack, u_attack) = setup_two_units();
    // Attacker (P0) is in Attack sub-phase — give P0 Banner of Fear and assert pruned.
    s_attack.players[0].hand.push(CardId::from(CARD_BANNER_OF_FEAR));
    assert!(
        !legal_actions(&s_attack, 0, &u_attack).iter().any(|a| matches!(
            a,
            LegalAction::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_BANNER_OF_FEAR
        )),
        "Banner of Fear powered must not be enumerated in PvP Attack sub-phase"
    );

    // Branch A: skip 1 then Done.
    let (mut s_done, mut u_done) = setup_two_units();
    apply(&mut s_done, &mut u_done, 0, LegalAction::ActivateUnit { unit_instance_id: UnitInstanceId::from(U_A), ability_index: 0 });
    apply(&mut s_done, &mut u_done, 0, LegalAction::ActivateUnit { unit_instance_id: UnitInstanceId::from(U_B), ability_index: 0 });
    apply(&mut s_done, &mut u_done, 0, LegalAction::ResolveAttack);
    play_card_powered(&mut s_done, &mut u_done, 1, CARD_BANNER_OF_FEAR);
    apply(&mut s_done, &mut u_done, 1, LegalAction::ResolveChoice { choice_index: 0 }); // skip U_A (0 move)
    apply(&mut s_done, &mut u_done, 1, LegalAction::ResolveChoice { choice_index: 0 }); // Done
    assert!(s_done.players[1].pending.active.is_none());
    assert_eq!(s_done.players[1].move_points, 0);
    assert_eq!(s_done.pvp_combat.as_ref().unwrap().pending_attack.as_ref().unwrap().total_attack, 2);

    // Branch B: skip both (0 move cost, ends cleanly with no stray choice).
    let (mut s_both, mut u_both) = setup_two_units();
    apply(&mut s_both, &mut u_both, 0, LegalAction::ActivateUnit { unit_instance_id: UnitInstanceId::from(U_A), ability_index: 0 });
    apply(&mut s_both, &mut u_both, 0, LegalAction::ActivateUnit { unit_instance_id: UnitInstanceId::from(U_B), ability_index: 0 });
    apply(&mut s_both, &mut u_both, 0, LegalAction::ResolveAttack);
    play_card_powered(&mut s_both, &mut u_both, 1, CARD_BANNER_OF_FEAR);
    apply(&mut s_both, &mut u_both, 1, LegalAction::ResolveChoice { choice_index: 0 }); // skip U_A
    apply(&mut s_both, &mut u_both, 1, LegalAction::ResolveChoice { choice_index: 1 }); // skip U_B (index 0 is Done)
    assert!(s_both.players[1].pending.active.is_none());
    assert_eq!(s_both.players[1].move_points, 0);
    assert_eq!(s_both.pvp_combat.as_ref().unwrap().pending_attack.as_ref().unwrap().total_attack, 0);

    // 2. Basic in PvP Block: leaves is_used_this_round == false and is reusable in the same round after readying.
    let (mut s_basic, mut u_basic) = setup_two_units();
    give_unit(&mut s_basic, 1, U_A, UNIT_PEASANTS, UnitState::Ready, false);
    s_basic.players[1].attached_banners.push(BannerAttachment {
        banner_id: CardId::from(CARD_BANNER_OF_FEAR),
        unit_instance_id: UnitInstanceId::from(U_A),
        is_used_this_round: false,
    });
    apply(&mut s_basic, &mut u_basic, 0, LegalAction::ActivateUnit { unit_instance_id: UnitInstanceId::from(U_A), ability_index: 0 });
    apply(&mut s_basic, &mut u_basic, 0, LegalAction::ActivateUnit { unit_instance_id: UnitInstanceId::from(U_B), ability_index: 0 });
    apply(&mut s_basic, &mut u_basic, 0, LegalAction::ResolveAttack);
    let fame_before = s_basic.players[1].fame;
    apply(
        &mut s_basic,
        &mut u_basic,
        1,
        LegalAction::UseBannerFear {
            unit_instance_id: UnitInstanceId::from(U_A),
            enemy_instance_id: CombatInstanceId::from(U_A),
            attack_index: 0,
        },
    );
    assert!(!s_basic.players[1].attached_banners[0].is_used_this_round);
    assert_eq!(s_basic.players[1].units[0].state, UnitState::Spent);
    assert_eq!(s_basic.players[1].fame, fame_before + 1);

    // Ready unit again in same round and cancel second contributing opponent unit.
    s_basic.players[1].units[0].state = UnitState::Ready;
    let second_fear = LegalAction::UseBannerFear {
        unit_instance_id: UnitInstanceId::from(U_A),
        enemy_instance_id: CombatInstanceId::from(U_B),
        attack_index: 0,
    };
    assert!(legal_actions(&s_basic, 1, &u_basic).contains(&second_fear));
    apply(&mut s_basic, &mut u_basic, 1, second_fear);
    assert!(!s_basic.players[1].attached_banners[0].is_used_this_round);
    assert_eq!(s_basic.players[1].fame, fame_before + 2);
    assert_eq!(s_basic.pvp_combat.as_ref().unwrap().pending_attack.as_ref().unwrap().total_attack, 0);
}

#[test]
fn mixed_element_attack_reduction_deducts_targeted_unit_element_only() {
    let (mut state, mut undo) = setup_pvp(11, (Hero::Tovak, Hero::Krang), PvpDefenderAttendance::Full, false);
    pass_to_melee(&mut state, &mut undo);
    // Hero contributes 4 Physical (Rage powered), Fire Mages contribute 3 Fire (Ranged 3 Fire).
    give_unit(&mut state, 0, U_A, UNIT_FIRE_MAGES, UnitState::Ready, false);
    give_mana(&mut state, 0, ManaColor::Red);
    play_card_powered(&mut state, &mut undo, 0, CARD_RAGE); // +4P (always Attack)
    if state.players[0].pending.has_active() {
        apply(&mut state, &mut undo, 0, LegalAction::ResolveChoice { choice_index: 0 });
    }
    apply(&mut state, &mut undo, 0, LegalAction::ActivateUnit { unit_instance_id: UnitInstanceId::from(U_A), ability_index: 0 }); // +3F
    apply(&mut state, &mut undo, 0, LegalAction::ResolveAttack);
    let before = state.pvp_combat.as_ref().unwrap().pending_attack.as_ref().unwrap();
    assert_eq!(before.elements.physical, 4);
    assert_eq!(before.elements.fire, 3);

    // P1 casts Curse (-1 Attack) on Fire Mages -> MUST deduct Fire (3 -> 2), NOT Physical!
    state.players[1].skills.push(SkillId::from(SKILL_KRANG_CURSE));
    apply(&mut state, &mut undo, 1, LegalAction::UseSkill { skill_id: SkillId::from(SKILL_KRANG_CURSE) });
    apply(&mut state, &mut undo, 1, LegalAction::ResolveChoice { choice_index: 0 }); // Attack -1
    let after = state.pvp_combat.as_ref().unwrap().pending_attack.as_ref().unwrap();
    assert_eq!(after.elements.physical, 4, "Hero Physical must be untouched");
    assert_eq!(after.elements.fire, 2, "Targeted Fire Mages Fire contribution must drop 3 -> 2");
    assert_eq!(after.total_attack, 6);
    // Shocktroops Weaken (-1 Attack, -1 Armor) drops Fire 2 -> 1 while Physical stays 4.
    give_unit(&mut state, 1, U_B, UNIT_SHOCKTROOPS, UnitState::Ready, false);
    apply(&mut state, &mut undo, 1, LegalAction::ActivateUnit { unit_instance_id: UnitInstanceId::from(U_B), ability_index: 1 });
    let after2 = state.pvp_combat.as_ref().unwrap().pending_attack.as_ref().unwrap();
    assert_eq!(after2.elements.physical, 4, "Hero Physical must remain untouched");
    assert_eq!(after2.elements.fire, 1, "Targeted Fire Mages Fire contribution must drop 2 -> 1");
    assert_eq!(after2.total_attack, 5);
}

#[test]
fn prevent_attack_whirlwind_amotep_freezers_and_delphana_blue() {
    // Verify Whirlwind basic, Amotep Freezers, and Delphana Masters Blue all deduct contributing unit.
    let (mut state, mut undo) = setup_pvp(12, (Hero::Tovak, Hero::Arythea), PvpDefenderAttendance::Full, false);
    pass_to_melee(&mut state, &mut undo);
    give_unit(&mut state, 0, U_A, UNIT_PEASANTS, UnitState::Ready, false);
    give_unit(&mut state, 1, U_B, UNIT_AMOTEP_FREEZERS, UnitState::Ready, false);
    give_unit(&mut state, 1, U_C, UNIT_DELPHANA_MASTERS, UnitState::Ready, false);
    apply(&mut state, &mut undo, 0, LegalAction::ActivateUnit { unit_instance_id: UnitInstanceId::from(U_A), ability_index: 0 });
    apply(&mut state, &mut undo, 0, LegalAction::ResolveAttack);
    give_mana(&mut state, 1, ManaColor::White);
    play_card_basic(&mut state, &mut undo, 1, CARD_WHIRLWIND);
    assert_eq!(state.pvp_combat.as_ref().unwrap().pending_attack.as_ref().unwrap().total_attack, 0);

    // Amotep Freezers blue mana skips attack + reduces armor -3.
    let (mut s2, mut u2) = setup_pvp(13, (Hero::Tovak, Hero::Arythea), PvpDefenderAttendance::Full, false);
    pass_to_melee(&mut s2, &mut u2);
    give_unit(&mut s2, 0, U_A, UNIT_AMOTEP_FREEZERS, UnitState::Ready, false); // Armor 6
    give_unit(&mut s2, 1, U_B, UNIT_AMOTEP_FREEZERS, UnitState::Ready, false);
    u2 = UndoStack::new();
    apply(&mut s2, &mut u2, 0, LegalAction::ActivateUnit { unit_instance_id: UnitInstanceId::from(U_A), ability_index: 0 });
    apply(&mut s2, &mut u2, 0, LegalAction::ResolveAttack);
    give_mana(&mut s2, 1, ManaColor::Blue);
    apply(&mut s2, &mut u2, 1, LegalAction::ActivateUnit { unit_instance_id: UnitInstanceId::from(U_B), ability_index: 2 });
    assert_eq!(s2.pvp_combat.as_ref().unwrap().pending_attack.as_ref().unwrap().total_attack, 0);
    assert_eq!(pvp_effective_unit_armor(&s2, 0, 0), Some(3));

    // Delphana Masters blue mana skips non-Ice-resistant contributor.
    let (mut s3, mut u3) = setup_pvp(14, (Hero::Tovak, Hero::Arythea), PvpDefenderAttendance::Full, false);
    pass_to_melee(&mut s3, &mut u3);
    give_unit(&mut s3, 0, U_A, UNIT_PEASANTS, UnitState::Ready, false);
    give_unit(&mut s3, 1, U_B, UNIT_DELPHANA_MASTERS, UnitState::Ready, false);
    apply(&mut s3, &mut u3, 0, LegalAction::ActivateUnit { unit_instance_id: UnitInstanceId::from(U_A), ability_index: 0 });
    apply(&mut s3, &mut u3, 0, LegalAction::ResolveAttack);
    give_mana(&mut s3, 1, ManaColor::Blue);
    apply(&mut s3, &mut u3, 1, LegalAction::ActivateUnit { unit_instance_id: UnitInstanceId::from(U_B), ability_index: 0 });
    assert_eq!(s3.pvp_combat.as_ref().unwrap().pending_attack.as_ref().unwrap().total_attack, 0);
}

// =============================================================================
// 3. Block specials, remaining_damage == 0 gate, Burning Shield + Shield Bash
//    chaining, Chilling Stare auto-apply, Know Your Prey split, stale reset
// =============================================================================

#[test]
fn partial_block_suppresses_block_specials_and_full_block_chains_burning_shield_and_shield_bash() {
    // Partial block suppresses Burning Shield (Destroy), Shield Bash, DefeatIfBlocked, Disease, Counterattack.
    let (mut state, mut undo) = setup_pvp(20, (Hero::Tovak, Hero::Arythea), PvpDefenderAttendance::Full, false);
    pass_to_melee(&mut state, &mut undo);
    give_unit(&mut state, 0, U_A, UNIT_PEASANTS, UnitState::Ready, false); // Attack 2P
    give_unit(&mut state, 0, U_B, UNIT_PEASANTS, UnitState::Ready, false); // Attack 2P
    give_unit(&mut state, 1, U_C, UNIT_DELPHANA_MASTERS, UnitState::Ready, false);
    apply(&mut state, &mut undo, 0, LegalAction::ActivateUnit { unit_instance_id: UnitInstanceId::from(U_A), ability_index: 0 });
    apply(&mut state, &mut undo, 0, LegalAction::ActivateUnit { unit_instance_id: UnitInstanceId::from(U_B), ability_index: 0 });
    apply(&mut state, &mut undo, 0, LegalAction::ResolveAttack); // 4P
    give_mana(&mut state, 1, ManaColor::Red);
    apply(&mut state, &mut undo, 1, LegalAction::ActivateUnit { unit_instance_id: UnitInstanceId::from(U_C), ability_index: 1 }); // DefeatIfBlocked
    apply(&mut state, &mut undo, 1, LegalAction::ResolveChoice { choice_index: 0 }); // U_A
    // Partial block (only 2 block < 4 attack)
    state.players[1].combat_accumulator.block = 2;
    state.players[1].combat_accumulator.block_elements.physical = 2;
    apply(&mut state, &mut undo, 1, LegalAction::EndCombatPhase);
    assert!(!state.players[0].units[0].wounded, "Partial block must NOT trigger DefeatIfBlocked");
    assert!(state.pvp_combat.as_ref().unwrap().last_block_reduced_to_zero_by.is_none());
    assert_eq!(state.pvp_combat.as_ref().unwrap().blocked_enemy_counts_by_player.get(&PlayerId::from(P1)).copied().unwrap_or(0), 0);

    // Full block with BOTH Burning Shield (Destroy) AND Shield Bash (excess > 0) chains follow-up choice!
    let (mut s2, mut u2) = setup_pvp(21, (Hero::Tovak, Hero::Arythea), PvpDefenderAttendance::Full, false);
    s2.time_of_day = TimeOfDay::Night;
    pass_to_melee(&mut s2, &mut u2);
    give_unit(&mut s2, 0, U_A, UNIT_PEASANTS, UnitState::Ready, false); // Armor 3
    give_unit(&mut s2, 0, U_B, UNIT_PEASANTS, UnitState::Ready, false); // Armor 3
    apply(&mut s2, &mut u2, 0, LegalAction::ActivateUnit { unit_instance_id: UnitInstanceId::from(U_A), ability_index: 0 }); // 2P
    apply(&mut s2, &mut u2, 0, LegalAction::ActivateUnit { unit_instance_id: UnitInstanceId::from(U_B), ability_index: 0 }); // 2P
    apply(&mut s2, &mut u2, 0, LegalAction::ResolveAttack); // 4P
    give_mana(&mut s2, 1, ManaColor::Red);
    give_mana(&mut s2, 1, ManaColor::Black);
    play_card_powered(&mut s2, &mut u2, 1, CARD_BURNING_SHIELD); // Compound: Block 4 Fire + BurningShieldActive(Destroy)
    give_mana(&mut s2, 1, ManaColor::Blue);
    play_card_powered(&mut s2, &mut u2, 1, CARD_SHIELD_BASH); // +5P block + ShieldBashArmorReduction
    apply(&mut s2, &mut u2, 1, LegalAction::EndCombatPhase); // full block with excess > 0!
    // Must prompt BurningShieldWound for 2 eligible Peasants, with ShieldBash follow-up!
    match &s2.players[1].pending.active {
        Some(ActivePending::Choice(c)) => match &c.resolution {
            ChoiceResolution::PvpBlockEffectTarget {
                kind,
                eligible_unit_ids,
                candidate_unit_ids,
                remaining_burning_destroys: 0,
                follow_up_shield_bash,
            } => {
                assert_eq!(*kind, PvpBlockEffectTargetKind::BurningShieldWound);
                assert_eq!(eligible_unit_ids.len(), 2);
                assert_eq!(
                    candidate_unit_ids,
                    &vec![UnitInstanceId::from(U_A), UnitInstanceId::from(U_B)]
                );
                assert!(follow_up_shield_bash.is_some());
            }
            other => panic!("expected PvpBlockEffectTarget, got {other:?}"),
        },
        other => panic!("expected Choice pending, got {other:?}"),
    }
    // Wound U_A -> Shield Bash auto-applies to remaining unwounded U_B!
    apply(&mut s2, &mut u2, 1, LegalAction::ResolveChoice { choice_index: 0 });
    assert!(s2.players[0].units[0].wounded, "Burning Shield wounded U_A");
    assert!(
        pvp_effective_unit_armor(&s2, 0, 1).unwrap() < 3,
        "Chained Shield Bash must reduce remaining unwounded U_B's armor"
    );
    // Verify last_block_reduced_to_zero_by enables Counterattack, then resets on pass.
    assert_eq!(
        s2.pvp_combat.as_ref().unwrap().last_block_reduced_to_zero_by.as_ref().map(|p| p.as_str()),
        Some(P1)
    );
    play_card_basic(&mut s2, &mut u2, 1, CARD_COUNTERATTACK);
    assert!(s2.players[1].combat_accumulator.attack.normal > 2, "Counterattack scales with PerEnemyBlocked");
    // Disease (Cure powered) sets blocked units' armor to 1.
    give_unit(&mut s2, 0, U_C, UNIT_AMOTEP_FREEZERS, UnitState::Ready, false); // unblocked: armor stays 6
    s2.players[0].units[0].wounded = false; // re-unwound U_A temporarily to verify Disease on blocked units
    give_mana(&mut s2, 1, ManaColor::Green);
    give_mana(&mut s2, 1, ManaColor::Black);
    play_card_powered(&mut s2, &mut u2, 1, CARD_CURE);
    assert_eq!(pvp_effective_unit_armor(&s2, 0, 0), Some(1), "Disease sets blocked U_A armor to 1");
    assert_eq!(pvp_effective_unit_armor(&s2, 0, 2), Some(6), "Disease leaves unblocked U_C armor at 6");
    apply(&mut s2, &mut u2, 1, LegalAction::EndCombatPhase); // pass resets last_block_reduced_to_zero_by
    assert!(s2.pvp_combat.as_ref().unwrap().last_block_reduced_to_zero_by.is_none());
}

#[test]
fn burning_shield_attack_defers_from_ranged_siege_to_melee() {
    let (mut state, mut undo) = setup_pvp(22, (Hero::Tovak, Hero::Arythea), PvpDefenderAttendance::Full, false);
    pass_defender_ranged_to_aggressor(&mut state, &mut undo);
    give_unit(&mut state, 0, U_A, UNIT_FIRE_MAGES, UnitState::Ready, false); // Ranged 3F
    apply(&mut state, &mut undo, 0, LegalAction::ActivateUnit { unit_instance_id: UnitInstanceId::from(U_A), ability_index: 0 });
    apply(&mut state, &mut undo, 0, LegalAction::ResolveAttack);
    give_mana(&mut state, 1, ManaColor::Red);
    play_card_basic(&mut state, &mut undo, 1, CARD_BURNING_SHIELD); // Compound: Fire Block 4 + Attack mode
    state.players[1].combat_accumulator.block_elements.ice = 6; // Full swift-like block (6/2 = 3 >= 3)
    apply(&mut state, &mut undo, 1, LegalAction::EndCombatPhase);
    // Deferred Fire attack should NOT be in RangedSiege accumulator yet, but granted when P1 enters Melee Attack.
    assert_eq!(state.players[1].combat_accumulator.attack.normal_elements.fire, 0);
    apply(&mut state, &mut undo, 1, LegalAction::EndCombatPhase); // P1 pass
    apply(&mut state, &mut undo, 0, LegalAction::EndCombatPhase); // P0 pass -> Melee (P0 attacks)
    apply(&mut state, &mut undo, 0, LegalAction::EndCombatPhase); // P0 pass -> P1 Melee Attack!
    assert_eq!(
        state.players[1].combat_accumulator.attack.normal_elements.fire,
        4,
        "Burning Shield Attack 4 Fire deferred from RangedSiege into P1's Melee Attack"
    );
}

#[test]
fn chilling_stare_auto_applies_and_know_your_prey_deduplicates_targets() {
    let (mut state, mut undo) = setup_pvp(23, (Hero::Wolfhawk, Hero::Tovak), PvpDefenderAttendance::Full, false);
    pass_defender_ranged_to_aggressor(&mut state, &mut undo);
    give_unit(&mut state, 0, U_A, UNIT_FIRE_MAGES, UnitState::Ready, false); // Ranged 3F (Fire resist)
    give_unit(&mut state, 0, U_B, UNIT_SORCERERS, UnitState::Ready, false); // Ranged 3P (Fire+Ice resist)
    give_unit(&mut state, 0, U_C, UNIT_FIRE_MAGES, UnitState::Ready, false); // 2nd non-Ice-resistant unit
    apply(&mut state, &mut undo, 0, LegalAction::ActivateUnit { unit_instance_id: UnitInstanceId::from(U_A), ability_index: 0 });
    apply(&mut state, &mut undo, 0, LegalAction::ActivateUnit { unit_instance_id: UnitInstanceId::from(U_C), ability_index: 0 });
    apply(&mut state, &mut undo, 0, LegalAction::ResolveAttack);

    // Chilling Stare basic with 2 non-Ice-resistant units must auto-apply swiftness_removed (no unit picker!).
    play_card_basic(&mut state, &mut undo, 1, CARD_CHILLING_STARE);
    assert!(state.pvp_combat.as_ref().unwrap().swiftness_removed);
    assert!(state.players[1].pending.active.is_none(), "Chilling Stare basic must not prompt meaningless picker");

    // Know Your Prey: only resistant units + 1 opponent attack target (NOT non-resistant units).
    let (mut s2, mut u2) = setup_pvp(24, (Hero::Wolfhawk, Hero::Tovak), PvpDefenderAttendance::Full, false);
    pass_defender_ranged_to_aggressor(&mut s2, &mut u2);
    give_unit(&mut s2, 0, U_A, UNIT_PEASANTS, UnitState::Ready, false); // 0 resistances
    give_unit(&mut s2, 0, U_B, UNIT_FIRE_MAGES, UnitState::Ready, false); // Fire resist + Ranged 3F
    apply(&mut s2, &mut u2, 0, LegalAction::ActivateUnit { unit_instance_id: UnitInstanceId::from(U_B), ability_index: 0 });
    apply(&mut s2, &mut u2, 0, LegalAction::ResolveAttack);
    s2.players[1].skills.push(SkillId::from(SKILL_WOLFHAWK_KNOW_YOUR_PREY));
    apply(&mut s2, &mut u2, 1, LegalAction::UseSkill { skill_id: SkillId::from(SKILL_WOLFHAWK_KNOW_YOUR_PREY) });
    match &s2.players[1].pending.active {
        Some(ActivePending::Choice(c)) => match &c.resolution {
            ChoiceResolution::KnowYourPreyTarget { eligible_enemy_ids } => {
                assert_eq!(
                    eligible_enemy_ids,
                    &vec![U_B.to_string(), P0.to_string()],
                    "Know Your Prey must offer only resistant units + 1 attack target"
                );
            }
            other => panic!("expected KnowYourPreyTarget, got {other:?}"),
        },
        other => panic!("expected Choice pending, got {other:?}"),
    }
    // Picking attack target (index 1) offers ONLY Swiftness strip & Fire->Physical convert (no RemoveResistance).
    apply(&mut s2, &mut u2, 1, LegalAction::ResolveChoice { choice_index: 1 });
    match &s2.players[1].pending.active {
        Some(ActivePending::Choice(c)) => match &c.resolution {
            ChoiceResolution::KnowYourPreyOption { options, .. } => {
                assert_eq!(options.len(), 2, "Only NullifyAbility(Swift) + ConvertElement(Fire->Physical)");
            }
            other => panic!("expected KnowYourPreyOption, got {other:?}"),
        },
        other => panic!("expected Choice pending, got {other:?}"),
    }
    // Apply NullifyAbility(Swift) (choice 0) -> 1:1 block!
    apply(&mut s2, &mut u2, 1, LegalAction::ResolveChoice { choice_index: 0 });
    assert!(s2.pvp_combat.as_ref().unwrap().swiftness_removed);
}

// =============================================================================
// 4. Skills, Shocktroops Taunt redirect, HeroDamageReduction, Mist Form, Cloak
// =============================================================================

#[test]
fn shocktroops_taunt_forces_assign_damage_target_until_absorbed() {
    let (mut state, mut undo) = setup_pvp(30, (Hero::Tovak, Hero::Arythea), PvpDefenderAttendance::Full, false);
    pass_to_melee(&mut state, &mut undo);
    give_unit(&mut state, 0, U_C, UNIT_AMOTEP_FREEZERS, UnitState::Ready, false); // Attack 5P
    give_unit(&mut state, 1, U_A, UNIT_SHOCKTROOPS, UnitState::Ready, false); // Armor 3
    give_unit(&mut state, 1, U_B, UNIT_PEASANTS, UnitState::Ready, false); // Armor 3
    state.players[1].discard.push(CardId::from(CARD_RUBY_RING)); // stealable artifact check
    apply(&mut state, &mut undo, 0, LegalAction::ActivateUnit { unit_instance_id: UnitInstanceId::from(U_C), ability_index: 0 }); // +5P
    play_card_basic(&mut state, &mut undo, 0, CARD_RAGE); // +2P -> total 7P
    if state.players[0].pending.has_active() {
        apply(&mut state, &mut undo, 0, LegalAction::ResolveChoice { choice_index: 0 });
    }
    apply(&mut state, &mut undo, 0, LegalAction::ResolveAttack);
    // P1 activates Shocktroops Taunt (ability_index 2): Attack -3 (7 -> 4) + redirect!
    apply(&mut state, &mut undo, 1, LegalAction::ActivateUnit { unit_instance_id: UnitInstanceId::from(U_A), ability_index: 2 });
    assert_eq!(state.pvp_combat.as_ref().unwrap().pending_attack.as_ref().unwrap().total_attack, 4);
    apply(&mut state, &mut undo, 1, LegalAction::EndCombatPhase); // 0 block -> AssignDamage with 4 remaining
    assert_eq!(state.pvp_combat.as_ref().unwrap().sub_phase, PvpSubPhase::AssignDamage);

    // Every non-Taunt action (incl. StealPvpArtifact and ForcePvpRetreat) must be rejected!
    apply_err(&mut state, &mut undo, 0, LegalAction::AssignPvpDamageToHero);
    apply_err(&mut state, &mut undo, 0, LegalAction::AssignPvpDamageToUnit { unit_instance_id: UnitInstanceId::from(U_B) });
    apply_err(
        &mut state,
        &mut undo,
        0,
        LegalAction::StealPvpArtifact {
            card_id: CardId::from(CARD_RUBY_RING),
            location: mk_types::enums::PvpArtifactLocation::Discard,
            unit_instance_id: None,
        },
    );
    apply_err(
        &mut state,
        &mut undo,
        0,
        LegalAction::ForcePvpRetreat {
            destination: HexCoord::new(0, 0),
            cost: 2,
        },
    );
    apply_err(&mut state, &mut undo, 0, LegalAction::EndCombatPhase);
    let legal = legal_actions(&state, 0, &undo);
    assert_eq!(
        legal.iter().filter(|a| !matches!(a, LegalAction::Undo)).collect::<Vec<_>>(),
        vec![&LegalAction::AssignPvpDamageToUnit { unit_instance_id: UnitInstanceId::from(U_A) }]
    );
    apply(&mut state, &mut undo, 0, LegalAction::AssignPvpDamageToUnit { unit_instance_id: UnitInstanceId::from(U_A) });
    assert!(state.players[1].units[0].wounded);
}

#[test]
fn skills_forked_lightning_dueling_natures_vengeance_wolfs_howl_and_defenses() {
    let (mut state, mut undo) = setup_pvp(31, (Hero::Braevalar, Hero::Wolfhawk), PvpDefenderAttendance::Full, true);
    pass_defender_ranged_to_aggressor(&mut state, &mut undo);
    state.players[0].skills.push(SkillId::from(SKILL_BRAEVALAR_FORKED_LIGHTNING));
    // Fortified RangedSiege blocks Forked Lightning for active P0.
    assert!(
        !legal_actions(&state, 0, &undo)
            .iter()
            .any(|a| matches!(a, LegalAction::UseSkill { skill_id } if skill_id.as_str() == SKILL_BRAEVALAR_FORKED_LIGHTNING))
    );
    // Unfortified RangedSiege allows Forked Lightning for active P0.
    let (mut unfort, mut unfort_undo) = setup_pvp(131, (Hero::Braevalar, Hero::Wolfhawk), PvpDefenderAttendance::Full, false);
    pass_defender_ranged_to_aggressor(&mut unfort, &mut unfort_undo);
    unfort.players[0].skills.push(SkillId::from(SKILL_BRAEVALAR_FORKED_LIGHTNING));
    assert!(
        legal_actions(&unfort, 0, &unfort_undo)
            .iter()
            .any(|a| matches!(a, LegalAction::UseSkill { skill_id } if skill_id.as_str() == SKILL_BRAEVALAR_FORKED_LIGHTNING))
    );
    // Advance fortified combat to Melee (P0 active) and use Forked Lightning.
    apply(&mut state, &mut undo, 0, LegalAction::EndCombatPhase);
    assert_eq!(state.pvp_combat.as_ref().unwrap().phase, PvpCombatPhase::Melee);
    apply(&mut state, &mut undo, 0, LegalAction::UseSkill { skill_id: SkillId::from(SKILL_BRAEVALAR_FORKED_LIGHTNING) });
    assert_eq!(state.players[0].combat_accumulator.attack.ranged_elements.cold_fire, 1);

    // Dueling: Block 1 + deferred Melee Attack 1; Nature's Vengeance + Wolf's Howl return.
    let (mut s2, mut u2) = setup_pvp(32, (Hero::Braevalar, Hero::Wolfhawk), PvpDefenderAttendance::Full, false);
    pass_to_melee(&mut s2, &mut u2);
    give_unit(&mut s2, 0, U_A, UNIT_PEASANTS, UnitState::Ready, false);
    apply(&mut s2, &mut u2, 0, LegalAction::ActivateUnit { unit_instance_id: UnitInstanceId::from(U_A), ability_index: 0 });
    apply(&mut s2, &mut u2, 0, LegalAction::ResolveAttack);
    s2.players[1].skills.push(SkillId::from(SKILL_WOLFHAWK_DUELING));
    s2.players[1].skills.push(SkillId::from(SKILL_BRAEVALAR_NATURES_VENGEANCE));
    apply(&mut s2, &mut u2, 1, LegalAction::UseSkill { skill_id: SkillId::from(SKILL_WOLFHAWK_DUELING) });
    assert_eq!(s2.players[1].combat_accumulator.block, 1);
    apply(&mut s2, &mut u2, 1, LegalAction::UseSkill { skill_id: SkillId::from(SKILL_BRAEVALAR_NATURES_VENGEANCE) });
    assert_eq!(s2.pvp_combat.as_ref().unwrap().pending_attack.as_ref().unwrap().total_attack, 1);
    // Return Wolf's Howl from interactive center (Armor -1, Attack -1).
    s2.interactive_skill_center.push(InteractiveSkillPlacement {
        skill_id: SkillId::from(SKILL_WOLFHAWK_WOLFS_HOWL),
        owner_id: PlayerId::from(P0),
        placement_turn: 1,
        payload: InteractiveSkillPayload::WolfsHowl,
    });
    apply(&mut s2, &mut u2, 1, LegalAction::ReturnInteractiveSkill { skill_id: SkillId::from(SKILL_WOLFHAWK_WOLFS_HOWL) });
    assert_eq!(pvp_effective_unit_armor(&s2, 0, 0), Some(2));
    assert_eq!(s2.pvp_combat.as_ref().unwrap().pending_attack.as_ref().unwrap().total_attack, 0);
    // Full block -> P1 enters Melee Attack with Dueling +1P!
    apply(&mut s2, &mut u2, 1, LegalAction::EndCombatPhase);
    assert_eq!(s2.players[1].combat_accumulator.attack.normal_elements.physical, 1);

    // HeroDamageReduction skips AssignDamage when reduced to 0.
    let (mut s3, mut u3) = setup_pvp(33, (Hero::Krang, Hero::Braevalar), PvpDefenderAttendance::Full, false);
    pass_to_melee(&mut s3, &mut u3);
    play_card_basic(&mut s3, &mut u3, 0, CARD_RAGE); // 2P
    if s3.players[0].pending.has_active() {
        apply(&mut s3, &mut u3, 0, LegalAction::ResolveChoice { choice_index: 0 });
    }
    apply(&mut s3, &mut u3, 0, LegalAction::ResolveAttack);
    s3.active_modifiers.push(ActiveModifier {
        id: ModifierId::from(MOD_TEST_BATTLE_HARDENED),
        source: ModifierSource::Skill {
            skill_id: SkillId::from(SKILL_KRANG_BATTLE_HARDENED),
            player_id: PlayerId::from(P1),
        },
        duration: ModifierDuration::Combat,
        scope: ModifierScope::SelfScope,
        effect: ModifierEffect::HeroDamageReduction {
            amount: 2,
            elements: vec![Element::Physical],
        },
        created_at_round: 1,
        created_by_player_id: PlayerId::from(P1),
    });
    s3.active_modifiers.push(ActiveModifier {
        id: ModifierId::from(MOD_TEST_ELEM_RES),
        source: ModifierSource::Skill {
            skill_id: SkillId::from(SKILL_BRAEVALAR_ELEMENTAL_RESISTANCE),
            player_id: PlayerId::from(P1),
        },
        duration: ModifierDuration::Combat,
        scope: ModifierScope::SelfScope,
        effect: ModifierEffect::HeroDamageReduction {
            amount: 1,
            elements: vec![Element::Fire],
        },
        created_at_round: 1,
        created_by_player_id: PlayerId::from(P1),
    });
    apply(&mut s3, &mut u3, 1, LegalAction::EndCombatPhase);
    assert_eq!(
        s3.pvp_combat.as_ref().unwrap().sub_phase,
        PvpSubPhase::Attack,
        "HeroDamageReduction lowering remaining damage to 0 must skip AssignDamage"
    );

    // Mist Form (WOUND_IMMUNITY_ACTIVE) & Cloak of Shielding (IgnoreNextWound) each negate 1 Hero wound.
    let (mut s4, mut u4) = setup_pvp(34, (Hero::Tovak, Hero::Arythea), PvpDefenderAttendance::Full, false);
    pass_to_melee(&mut s4, &mut u4);
    s4.players[1].armor = 2;
    give_mana(&mut s4, 0, ManaColor::Red);
    play_card_powered(&mut s4, &mut u4, 0, CARD_RAGE); // 4P
    apply(&mut s4, &mut u4, 0, LegalAction::ResolveAttack);
    s4.players[1].flags.insert(PlayerFlags::WOUND_IMMUNITY_ACTIVE);
    s4.active_modifiers.push(ActiveModifier {
        id: ModifierId::from(MOD_TEST_CLOAK),
        source: ModifierSource::Card {
            card_id: CardId::from(CARD_MIST_FORM),
            player_id: PlayerId::from(P1),
        },
        duration: ModifierDuration::Combat,
        scope: ModifierScope::SelfScope,
        effect: ModifierEffect::IgnoreNextWound,
        created_at_round: 1,
        created_by_player_id: PlayerId::from(P1),
    });
    apply(&mut s4, &mut u4, 1, LegalAction::EndCombatPhase);
    let e1 = apply(&mut s4, &mut u4, 0, LegalAction::AssignPvpDamageToHero);
    let e2 = apply(&mut s4, &mut u4, 0, LegalAction::AssignPvpDamageToHero);
    assert!(e1.iter().any(|e| matches!(e, GameEvent::PvpDamageAssigned { wounds: 0, .. })));
    assert!(e2.iter().any(|e| matches!(e, GameEvent::PvpDamageAssigned { wounds: 0, .. })));
    assert!(!s4.players[1].flags.contains(PlayerFlags::WOUND_IMMUNITY_ACTIVE));

    // Resistance Break (-1 armor per resistance) and Wolfhawk Taunt (Attack -1 vs Attack +2 / Armor -2).
    let (mut s5, mut u5) = setup_pvp(35, (Hero::Tovak, Hero::Wolfhawk), PvpDefenderAttendance::Full, false);
    pass_to_melee(&mut s5, &mut u5);
    give_unit(&mut s5, 1, U_A, UNIT_SORCERERS, UnitState::Ready, false); // Armor 4, 2 resistances (Fire, Ice)
    s5.players[0].skills.push(SkillId::from(SKILL_TOVAK_RESISTANCE_BREAK));
    apply(&mut s5, &mut u5, 0, LegalAction::UseSkill { skill_id: SkillId::from(SKILL_TOVAK_RESISTANCE_BREAK) });
    assert_eq!(pvp_effective_unit_armor(&s5, 1, 0), Some(2), "Resistance Break reduces Sorcerers armor 4 -> 2");
    give_unit(&mut s5, 0, U_B, UNIT_AMOTEP_FREEZERS, UnitState::Ready, false); // Armor 6
    s5.players[0].skills.push(SkillId::from(SKILL_WOLFHAWK_TAUNT));
    apply(&mut s5, &mut u5, 0, LegalAction::UseSkill { skill_id: SkillId::from(SKILL_WOLFHAWK_TAUNT) });
    apply(&mut s5, &mut u5, 0, LegalAction::ResolveChoice { choice_index: 1 }); // Attack +2, Armor -2
    assert_eq!(pvp_effective_unit_armor(&s5, 1, 0), Some(1), "Wolfhawk Taunt further reduces armor 2 - 2 -> min 1");
}

// =============================================================================
// 5. PerEnemy scaling, combat modifier lifecycle & SkipBlockAndDamage
// =============================================================================

#[test]
fn per_enemy_union_count_modifier_persistence_and_phase_skip() {
    let (mut state, mut undo) = setup_pvp(40, (Hero::Tovak, Hero::Arythea), PvpDefenderAttendance::Full, false);
    // P1 has 1 Ready unwounded unit, 1 Spent attacking unit, 1 Wounded unit -> union = 2 + 1 Hero = 3.
    give_unit(&mut state, 1, U_A, UNIT_PEASANTS, UnitState::Ready, false);
    give_unit(&mut state, 1, U_B, UNIT_FIRE_MAGES, UnitState::Ready, false);
    give_unit(&mut state, 1, U_C, UNIT_PEASANTS, UnitState::Ready, true);
    state.players[0].position = state.players[1].position;
    apply(&mut state, &mut undo, 1, LegalAction::ActivateUnit { unit_instance_id: UnitInstanceId::from(U_B), ability_index: 0 }); // Ranged 3F (Spent)
    apply(&mut state, &mut undo, 1, LegalAction::ResolveAttack);
    // From P0's perspective: U_A (Ready) U U_B (attack contributor) + Hero = 3 (U_C wounded excluded).
    assert_eq!(pvp_enemy_count(&state, 0), 3);

    // Combat-duration modifier persists from RangedSiege into Melee and expires on finish_pvp_combat.
    state.active_modifiers.push(ActiveModifier {
        id: ModifierId::from(MOD_TEST_COMBAT),
        source: ModifierSource::Card {
            card_id: CardId::from(CARD_TREMOR),
            player_id: PlayerId::from(P0),
        },
        duration: ModifierDuration::Combat,
        scope: ModifierScope::OneEnemy { enemy_id: U_A.to_string() },
        effect: ModifierEffect::EnemyStat {
            stat: ModEnemyStat::Armor,
            amount: -1,
            minimum: 1,
            attack_index: None,
            per_resistance: false,
            fortified_amount: None,
            exclude_resistance: None,
        },
        created_at_round: 1,
        created_by_player_id: PlayerId::from(P0),
    });
    // Phase Skip (cancel_current_pvp_attack / SkipBlockAndDamage): 0 damage, units stay Spent, cards stay in play_area, checkpoint set!
    let events = cancel_current_pvp_attack(&mut state);
    assert!(events.iter().any(|e| matches!(e, GameEvent::PvpAttackCancelled { phase: PvpCombatPhase::RangedSiege, .. })));
    assert_eq!(state.players[1].units[1].state, UnitState::Spent);
    assert!(state.pvp_combat.as_ref().unwrap().pending_attack.is_none());
    assert_eq!(state.pvp_combat.as_ref().unwrap().sub_phase, PvpSubPhase::Attack);
    assert_eq!(state.pvp_combat.as_ref().unwrap().current_attacker_id.as_ref().map(|p| p.as_str()), Some(P0));
    assert!(state.active_modifiers.iter().any(|m| m.id.as_str() == MOD_TEST_COMBAT));

    // Also verify CardEffect::SkipBlockAndDamage sets undo checkpoint when applied in Block.
    apply(&mut state, &mut undo, 0, LegalAction::EndCombatPhase);
    apply(&mut state, &mut undo, 1, LegalAction::EndCombatPhase); // Melee
    apply(&mut state, &mut undo, 0, LegalAction::PlayCardBasic { hand_index: 1, card_id: CardId::from(CARD_RAGE) });
    if state.players[0].pending.has_active() {
        apply(&mut state, &mut undo, 0, LegalAction::ResolveChoice { choice_index: 0 });
    }
    apply(&mut state, &mut undo, 0, LegalAction::ResolveAttack);
    apply_effect_with_source(&mut state, 1, &CardEffect::SkipBlockAndDamage, None, Some(&mut undo));
    assert!(!undo.can_undo(), "SkipBlockAndDamage must set undo checkpoint");
    assert!(state.players[0].play_area.contains(&CardId::from(CARD_RAGE)), "Attacker card stays in play_area");
    assert!(state.active_modifiers.iter().any(|m| m.id.as_str() == MOD_TEST_COMBAT), "Combat mod persists into Melee");
    finish_pvp_combat(&mut state);
    assert!(!state.active_modifiers.iter().any(|m| m.id.as_str() == MOD_TEST_COMBAT), "Combat mod expires after PvP");
}

#[test]
fn flame_wave_scales_per_enemy_in_pvp() {
    let (mut state, mut undo) =
        setup_pvp(41, (Hero::Tovak, Hero::Arythea), PvpDefenderAttendance::Full, false);
    // Opponent Hero + 2 ready unwounded units -> N = 3 -> 11 Fire Attack / 13 Fire Block.
    give_unit(&mut state, 1, U_A, UNIT_PEASANTS, UnitState::Ready, false);
    give_unit(&mut state, 1, U_B, UNIT_FIRE_MAGES, UnitState::Ready, false);
    state.players[0].position = state.players[1].position;
    state.time_of_day = TimeOfDay::Night;
    state.source.dice.clear();
    state.players[0].hand = vec![CardId::from(CARD_FLAME_WALL)];
    state.players[0].pure_mana.push(mk_types::state::ManaToken {
        color: ManaColor::Red,
        source: mk_types::state::ManaTokenSource::Effect,
        cannot_power_spells: false,
    });
    state.players[0].pure_mana.push(mk_types::state::ManaToken {
        color: ManaColor::Black,
        source: mk_types::state::ManaTokenSource::Effect,
        cannot_power_spells: false,
    });
    state.pvp_combat.as_mut().unwrap().phase = PvpCombatPhase::Melee;
    state.pvp_combat.as_mut().unwrap().sub_phase = PvpSubPhase::Attack;
    state.pvp_combat.as_mut().unwrap().current_attacker_id = Some(PlayerId::from(P0));
    assert_eq!(pvp_enemy_count(&state, 0), 3);

    apply(
        &mut state,
        &mut undo,
        0,
        LegalAction::PlayCardPowered {
            hand_index: 0,
            card_id: CardId::from(CARD_FLAME_WALL),
            mana_color: Some(BasicManaColor::Red),
        },
    );
    match state.players[0].pending.active.as_ref() {
        Some(mk_types::pending::ActivePending::Choice(choice)) => {
            assert!(matches!(
                choice.options.as_slice(),
                [
                    CardEffect::GainAttack {
                        amount: 11,
                        combat_type: CombatType::Melee,
                        element: Element::Fire,
                    },
                    CardEffect::GainBlock {
                        amount: 13,
                        element: Element::Fire,
                    },
                ]
            ));
        }
        other => panic!("Expected scaled Flame Wave choice in PvP, got {other:?}"),
    }
    apply(&mut state, &mut undo, 0, LegalAction::ResolveChoice { choice_index: 0 });
    assert_eq!(state.players[0].combat_accumulator.attack.normal_elements.fire, 11);
}

// =============================================================================
// 6. Cold Toughness (#135): opponent attack mana scaling, isolation, undo, PvE
// =============================================================================

#[test]
fn cold_toughness_scales_with_opponent_attack_mana_and_isolates_blocker_mana() {
    // 0 opponent mana -> Ice Block 5
    let (mut state, mut undo) = setup_pvp(50, (Hero::Arythea, Hero::Tovak), PvpDefenderAttendance::Full, false);
    pass_to_melee(&mut state, &mut undo);
    play_card_basic(&mut state, &mut undo, 0, CARD_RAGE); // 0 mana
    if state.players[0].pending.has_active() {
        apply(&mut state, &mut undo, 0, LegalAction::ResolveChoice { choice_index: 0 });
    }
    apply(&mut state, &mut undo, 0, LegalAction::ResolveAttack);
    assert_eq!(state.pvp_combat.as_ref().unwrap().pending_attack.as_ref().unwrap().mana_spent, 0);
    give_mana(&mut state, 1, ManaColor::Blue);
    play_card_powered(&mut state, &mut undo, 1, CARD_TOVAK_COLD_TOUGHNESS);
    assert_eq!(state.players[1].combat_accumulator.block_elements.ice, 5);

    // Powered action (+1) + Powered spell (+2) + Mana Bolt powered (+3 total) + Altem Mages Blue+Red (+2)
    let (mut s2, mut u2) = setup_pvp(51, (Hero::Arythea, Hero::Tovak), PvpDefenderAttendance::Full, false);
    s2.time_of_day = TimeOfDay::Night;
    pass_to_melee(&mut s2, &mut u2);
    give_unit(&mut s2, 0, U_A, UNIT_ALTEM_MAGES, UnitState::Ready, false);
    give_mana(&mut s2, 0, ManaColor::Red); // Rage powered (+1)
    play_card_powered(&mut s2, &mut u2, 0, CARD_RAGE);
    if s2.players[0].pending.has_active() {
        apply(&mut s2, &mut u2, 0, LegalAction::ResolveChoice { choice_index: 0 });
    }
    give_mana(&mut s2, 0, ManaColor::Red); // Fireball powered (+2)
    give_mana(&mut s2, 0, ManaColor::Black);
    play_card_powered(&mut s2, &mut u2, 0, CARD_FIREBALL);
    give_mana(&mut s2, 0, ManaColor::Blue); // Mana Bolt powered (+2 for spell +1 extra color = +3)
    give_mana(&mut s2, 0, ManaColor::Black);
    give_mana(&mut s2, 0, ManaColor::White);
    play_card_powered(&mut s2, &mut u2, 0, CARD_MANA_BOLT);
    // Resolve Mana Bolt extra color choice
    if s2.players[0].pending.has_active() {
        apply(&mut s2, &mut u2, 0, LegalAction::ResolveChoice { choice_index: 0 });
    }
    // Altem Mages ColdFire with Blue + Red (+2): options 0=AtkFree,1=BlkFree,2=AtkBlue,3=BlkBlue,4=AtkRed,5=BlkRed,6=AtkBoth,7=BlkBoth
    give_mana(&mut s2, 0, ManaColor::Blue);
    give_mana(&mut s2, 0, ManaColor::Red);
    apply(&mut s2, &mut u2, 0, LegalAction::ActivateUnit { unit_instance_id: UnitInstanceId::from(U_A), ability_index: 1 });
    apply(&mut s2, &mut u2, 0, LegalAction::ResolveChoice { choice_index: 6 }); // Both Blue + Red Attack
    apply(&mut s2, &mut u2, 0, LegalAction::ResolveAttack);
    assert_eq!(s2.pvp_combat.as_ref().unwrap().pending_attack.as_ref().unwrap().mana_spent, 8);
    // Blocker holds Cold Toughness and boosts with Concentration (+1 blocker mana MUST NOT count!).
    s2.players[1].hand.push(CardId::from(CARD_TOVAK_COLD_TOUGHNESS));
    give_mana(&mut s2, 1, ManaColor::Green);
    play_card_powered(&mut s2, &mut u2, 1, CARD_CONCENTRATION);
    if let Some(ActivePending::Choice(choice)) = &s2.players[1].pending.active {
        let ct_choice_idx = match &choice.resolution {
            ChoiceResolution::BoostTarget { eligible_hand_indices } => eligible_hand_indices
                .iter()
                .position(|&hi| s2.players[1].hand[hi].as_str() == CARD_TOVAK_COLD_TOUGHNESS)
                .expect("Cold Toughness must be eligible for Concentration boost"),
            other => panic!("expected BoostTarget choice, got {other:?}"),
        };
        apply(&mut s2, &mut u2, 1, LegalAction::ResolveChoice { choice_index: ct_choice_idx });
    }
    let ct_idx = s2.players[1]
        .hand
        .iter()
        .position(|c| c.as_str() == CARD_TOVAK_COLD_TOUGHNESS);
    // BoostTarget plays the selected card directly to play_area or boosts it on play;
    // handle both depending on whether Concentration consumed Cold Toughness directly.
    if let Some(ct_idx) = ct_idx {
        give_mana(&mut s2, 1, ManaColor::Blue);
        apply(
            &mut s2,
            &mut u2,
            1,
            LegalAction::PlayCardPowered {
                hand_index: ct_idx,
                card_id: CardId::from(CARD_TOVAK_COLD_TOUGHNESS),
                mana_color: None,
            },
        );
    }
    assert_eq!(
        s2.pvp_combat.as_ref().unwrap().pending_attack.as_ref().unwrap().mana_spent,
        8,
        "Blocker's Concentration and Cold Toughness mana must never modify pending_attack.mana_spent"
    );
    assert_eq!(
        s2.players[1].combat_accumulator.block_elements.ice,
        5 + 8 + 2,
        "Cold Toughness powered (5 base + 8 opponent attack mana + 2 Concentration boost = 15)"
    );

    // Pre-combat / DefenderAttendance mana does not leak into current_attack_mana_spent,
    // and RangedSiege Swift-like 2:1 rounding floors properly (5/2=2, 6/2=3, 7/2=3).
    assert_eq!(
        mk_engine::pvp::evaluate_pvp_block(
            &ElementalValues { physical: 3, ..Default::default() },
            &ElementalValues { ice: 5, ..Default::default() },
            &ElementalValues::default(),
            true,
        ).damage_reduction,
        2
    );
    assert_eq!(
        mk_engine::pvp::evaluate_pvp_block(
            &ElementalValues { physical: 3, ..Default::default() },
            &ElementalValues { ice: 6, ..Default::default() },
            &ElementalValues::default(),
            true,
        ).damage_reduction,
        3
    );
    assert_eq!(
        mk_engine::pvp::evaluate_pvp_block(
            &ElementalValues { physical: 3, ..Default::default() },
            &ElementalValues { ice: 7, ..Default::default() },
            &ElementalValues::default(),
            true,
        ).damage_reduction,
        3
    );

    // EndlessMana ring cast counts as 1 (basic) / 2 (powered) mana spent; undo rolls back mana counter.
    let (mut s3, mut u3) = setup_pvp(52, (Hero::Arythea, Hero::Tovak), PvpDefenderAttendance::Full, false);
    pass_to_melee(&mut s3, &mut u3);
    s3.active_modifiers.push(ActiveModifier {
        id: ModifierId::from(MOD_TEST_RUBY_ENDLESS),
        source: ModifierSource::Card {
            card_id: CardId::from(CARD_RUBY_RING),
            player_id: PlayerId::from(P0),
        },
        duration: ModifierDuration::Turn,
        scope: ModifierScope::SelfScope,
        effect: ModifierEffect::EndlessMana {
            colors: vec![ManaColor::Red],
        },
        created_at_round: 1,
        created_by_player_id: PlayerId::from(P0),
    });
    u3.save(&s3);
    play_card_basic(&mut s3, &mut u3, 0, CARD_FIREBALL);
    assert_eq!(s3.pvp_combat.as_ref().unwrap().current_attack_mana_spent, 1);
    apply(&mut s3, &mut u3, 0, LegalAction::Undo);
    assert_eq!(s3.pvp_combat.as_ref().unwrap().current_attack_mana_spent, 0);
    // Pass resets mana spent.
    play_card_basic(&mut s3, &mut u3, 0, CARD_FIREBALL);
    assert_eq!(s3.pvp_combat.as_ref().unwrap().current_attack_mana_spent, 1);
    apply(&mut s3, &mut u3, 0, LegalAction::EndCombatPhase);
    assert_eq!(s3.pvp_combat.as_ref().unwrap().current_attack_mana_spent, 0);

    // PvE branch: powered Cold Toughness outside PvP grants 5 Ice block + ColdToughnessBlock modifier.
    let mut solo = mk_engine::setup::create_solo_game(53, Hero::Tovak);
    solo.combat = Some(Box::default());
    let ct_def = mk_data::cards::get_card(CARD_TOVAK_COLD_TOUGHNESS).unwrap();
    assert!(matches!(
        ct_def.powered_effect,
        CardEffect::Conditional {
            condition: EffectCondition::InPvpCombat,
            ..
        }
    ));
    assert!(matches!(
        &ct_def.powered_effect,
        CardEffect::Conditional { then_effect, .. }
            if matches!(
                then_effect.as_ref(),
                CardEffect::Scaling { factor: ScalingFactor::PerOpponentAttackMana, .. }
            )
    ));
    apply_effect_with_source(&mut solo, 0, &ct_def.powered_effect, Some(&CardId::from(CARD_TOVAK_COLD_TOUGHNESS)), None);
    assert_eq!(solo.players[0].combat_accumulator.block_elements.physical, 0);
    assert_eq!(solo.players[0].combat_accumulator.block_elements.ice, 5);
    assert!(solo.active_modifiers.iter().any(|m| matches!(
        m.effect,
        ModifierEffect::ColdToughnessBlock {
            element: Element::Ice,
        }
    )));
    let _ = (CombatType::Melee, Element::Physical);
}

#[test]
fn multiple_burning_shield_destroys_prompt_sequentially_before_shield_bash() {
    let (mut state, mut undo) = setup_pvp(60, (Hero::Tovak, Hero::Arythea), PvpDefenderAttendance::Full, false);
    state.time_of_day = TimeOfDay::Night;
    pass_to_melee(&mut state, &mut undo);
    give_unit(&mut state, 0, U_A, UNIT_PEASANTS, UnitState::Ready, false);
    give_unit(&mut state, 0, U_B, UNIT_PEASANTS, UnitState::Ready, false);
    give_unit(&mut state, 0, U_C, UNIT_PEASANTS, UnitState::Ready, false);
    apply(&mut state, &mut undo, 0, LegalAction::ActivateUnit { unit_instance_id: UnitInstanceId::from(U_A), ability_index: 0 }); // 2P
    apply(&mut state, &mut undo, 0, LegalAction::ActivateUnit { unit_instance_id: UnitInstanceId::from(U_B), ability_index: 0 }); // 2P
    apply(&mut state, &mut undo, 0, LegalAction::ActivateUnit { unit_instance_id: UnitInstanceId::from(U_C), ability_index: 0 }); // 2P
    apply(&mut state, &mut undo, 0, LegalAction::ResolveAttack); // 6P

    // Play two powered Burning Shields (4+4=8 Fire block, 2 Destroy triggers) + powered Shield Bash (+5P, excess 7).
    give_mana(&mut state, 1, ManaColor::Red);
    give_mana(&mut state, 1, ManaColor::Black);
    play_card_powered(&mut state, &mut undo, 1, CARD_BURNING_SHIELD);
    give_mana(&mut state, 1, ManaColor::Red);
    give_mana(&mut state, 1, ManaColor::Black);
    play_card_powered(&mut state, &mut undo, 1, CARD_BURNING_SHIELD);
    give_mana(&mut state, 1, ManaColor::Blue);
    play_card_powered(&mut state, &mut undo, 1, CARD_SHIELD_BASH);
    apply(&mut state, &mut undo, 1, LegalAction::EndCombatPhase);

    // First prompt: 3 eligible, 1 remaining destroy after this pick.
    match &state.players[1].pending.active {
        Some(ActivePending::Choice(c)) => match &c.resolution {
            ChoiceResolution::PvpBlockEffectTarget {
                kind,
                eligible_unit_ids,
                candidate_unit_ids,
                remaining_burning_destroys,
                follow_up_shield_bash,
            } => {
                assert_eq!(*kind, PvpBlockEffectTargetKind::BurningShieldWound);
                assert_eq!(eligible_unit_ids.len(), 3);
                assert_eq!(
                    candidate_unit_ids,
                    &vec![
                        UnitInstanceId::from(U_A),
                        UnitInstanceId::from(U_B),
                        UnitInstanceId::from(U_C),
                    ]
                );
                assert_eq!(*remaining_burning_destroys, 1);
                assert!(follow_up_shield_bash.is_some());
            }
            other => panic!("expected PvpBlockEffectTarget, got {other:?}"),
        },
        other => panic!("expected first BurningShieldWound prompt, got {other:?}"),
    }
    apply(&mut state, &mut undo, 1, LegalAction::ResolveChoice { choice_index: 0 }); // wounds U_A
    assert!(state.players[0].units[0].wounded);

    // Second prompt: 2 eligible (U_B, U_C), 0 remaining destroys after this pick.
    match &state.players[1].pending.active {
        Some(ActivePending::Choice(c)) => match &c.resolution {
            ChoiceResolution::PvpBlockEffectTarget {
                kind,
                eligible_unit_ids,
                candidate_unit_ids,
                remaining_burning_destroys,
                follow_up_shield_bash,
            } => {
                assert_eq!(*kind, PvpBlockEffectTargetKind::BurningShieldWound);
                assert_eq!(eligible_unit_ids.len(), 2);
                assert_eq!(
                    candidate_unit_ids,
                    &vec![
                        UnitInstanceId::from(U_A),
                        UnitInstanceId::from(U_B),
                        UnitInstanceId::from(U_C),
                    ]
                );
                assert_eq!(*remaining_burning_destroys, 0);
                assert!(follow_up_shield_bash.is_some());
            }
            other => panic!("expected second PvpBlockEffectTarget, got {other:?}"),
        },
        other => panic!("expected second BurningShieldWound prompt, got {other:?}"),
    }
    apply(&mut state, &mut undo, 1, LegalAction::ResolveChoice { choice_index: 0 }); // wounds U_B
    assert!(state.players[0].units[1].wounded);
    assert!(!state.players[0].units[2].wounded);
    // Shield Bash auto-applies to remaining unwounded U_C (armor 3 -> min 1).
    assert_eq!(pvp_effective_unit_armor(&state, 0, 2), Some(1));
}

#[test]
fn skip_block_clears_burning_shield_and_taunt_ignores_benched_unit() {
    // 1. SkipBlockAndDamage clears untriggered BurningShieldActive so it cannot leak.
    let (mut state, mut undo) = setup_pvp(61, (Hero::Tovak, Hero::Arythea), PvpDefenderAttendance::Full, false);
    state.time_of_day = TimeOfDay::Night;
    pass_to_melee(&mut state, &mut undo);
    give_unit(&mut state, 0, U_A, UNIT_PEASANTS, UnitState::Ready, false);
    apply(&mut state, &mut undo, 0, LegalAction::ActivateUnit { unit_instance_id: UnitInstanceId::from(U_A), ability_index: 0 });
    apply(&mut state, &mut undo, 0, LegalAction::ResolveAttack);
    give_mana(&mut state, 1, ManaColor::Red);
    give_mana(&mut state, 1, ManaColor::Black);
    play_card_powered(&mut state, &mut undo, 1, CARD_BURNING_SHIELD);
    apply_effect_with_source(&mut state, 1, &CardEffect::SkipBlockAndDamage, None, Some(&mut undo));
    assert!(
        !state.active_modifiers.iter().any(|m| matches!(m.effect, ModifierEffect::BurningShieldActive { .. })),
        "SkipBlockAndDamage must clear untriggered BurningShieldActive modifiers"
    );

    // 2. Shocktroops Taunt targeting a benched (non-contributing) unit must NOT redirect pending attack.
    let (mut s2, mut u2) = setup_pvp(62, (Hero::Tovak, Hero::Arythea), PvpDefenderAttendance::Full, false);
    pass_to_melee(&mut s2, &mut u2);
    give_unit(&mut s2, 0, U_A, UNIT_AMOTEP_FREEZERS, UnitState::Ready, false); // contributes 5P
    give_unit(&mut s2, 0, U_B, UNIT_PEASANTS, UnitState::Ready, false); // benched (does NOT attack)
    give_unit(&mut s2, 1, U_C, UNIT_SHOCKTROOPS, UnitState::Ready, false);
    apply(&mut s2, &mut u2, 0, LegalAction::ActivateUnit { unit_instance_id: UnitInstanceId::from(U_A), ability_index: 0 });
    apply(&mut s2, &mut u2, 0, LegalAction::ResolveAttack);
    apply(&mut s2, &mut u2, 1, LegalAction::ActivateUnit { unit_instance_id: UnitInstanceId::from(U_C), ability_index: 2 }); // Taunt
    apply(&mut s2, &mut u2, 1, LegalAction::ResolveChoice { choice_index: 1 }); // U_B (benched)
    assert!(
        s2.pvp_combat.as_ref().unwrap().pending_attack.as_ref().unwrap().taunt_redirect_unit_id.is_none(),
        "Taunt on non-contributing unit must NOT set taunt_redirect_unit_id"
    );
}

#[test]
fn know_your_prey_convert_preserves_banner_of_fear_deduction() {
    let (mut state, mut undo) = setup_pvp(63, (Hero::Tovak, Hero::Wolfhawk), PvpDefenderAttendance::Full, false);
    pass_to_melee(&mut state, &mut undo);
    give_unit(&mut state, 0, U_A, UNIT_FIRE_MAGES, UnitState::Ready, false); // Ranged 3F
    give_unit(&mut state, 0, U_B, UNIT_ICE_MAGES, UnitState::Ready, false); // Attack 4I
    give_unit(&mut state, 1, U_C, UNIT_PEASANTS, UnitState::Ready, false);
    state.players[1].attached_banners.push(BannerAttachment {
        banner_id: CardId::from(CARD_BANNER_OF_FEAR),
        unit_instance_id: UnitInstanceId::from(U_C),
        is_used_this_round: false,
    });
    apply(&mut state, &mut undo, 0, LegalAction::ActivateUnit { unit_instance_id: UnitInstanceId::from(U_A), ability_index: 0 }); // +3F
    apply(&mut state, &mut undo, 0, LegalAction::ActivateUnit { unit_instance_id: UnitInstanceId::from(U_B), ability_index: 0 }); // +4I
    apply(&mut state, &mut undo, 0, LegalAction::ResolveAttack); // 3F + 4I

    // Know Your Prey converts Fire -> Physical on the pending attack.
    state.players[1].skills.push(SkillId::from(SKILL_WOLFHAWK_KNOW_YOUR_PREY));
    apply(&mut state, &mut undo, 1, LegalAction::UseSkill { skill_id: SkillId::from(SKILL_WOLFHAWK_KNOW_YOUR_PREY) });
    let attack_choice_idx = match &state.players[1].pending.active {
        Some(ActivePending::Choice(c)) => match &c.resolution {
            ChoiceResolution::KnowYourPreyTarget { eligible_enemy_ids } => eligible_enemy_ids
                .iter()
                .position(|id| id == P0)
                .expect("attack target must be present"),
            other => panic!("expected KnowYourPreyTarget, got {other:?}"),
        },
        other => panic!("expected Choice pending, got {other:?}"),
    };
    apply(&mut state, &mut undo, 1, LegalAction::ResolveChoice { choice_index: attack_choice_idx });
    let convert_idx = match &state.players[1].pending.active {
        Some(ActivePending::Choice(c)) => match &c.resolution {
            ChoiceResolution::KnowYourPreyOption { options, .. } => options
                .iter()
                .position(|o| {
                    matches!(
                        o,
                        mk_types::pending::KnowYourPreyApplyOption::ConvertElement {
                            from: Element::Fire,
                            to: Element::Physical,
                            ..
                        }
                    )
                })
                .expect("Fire -> Physical conversion must be offered"),
            other => panic!("expected KnowYourPreyOption, got {other:?}"),
        },
        other => panic!("expected Choice pending, got {other:?}"),
    };
    apply(&mut state, &mut undo, 1, LegalAction::ResolveChoice { choice_index: convert_idx });
    // Now pending is 3P + 4I. Banner of Fear cancels Fire Mages -> must leave strictly 4I (0P)!
    apply(
        &mut state,
        &mut undo,
        1,
        LegalAction::UseBannerFear {
            unit_instance_id: UnitInstanceId::from(U_C),
            enemy_instance_id: CombatInstanceId::from(U_A),
            attack_index: 0,
        },
    );
    let pending = state.pvp_combat.as_ref().unwrap().pending_attack.as_ref().unwrap();
    assert_eq!(pending.elements.physical, 0, "Converted Physical contribution must be fully deducted");
    assert_eq!(pending.elements.fire, 0);
    assert_eq!(pending.elements.ice, 4, "Ice Mages contribution must remain intact");
    assert_eq!(pending.total_attack, 4);
}

#[test]
fn know_your_prey_ice_strip_unlocks_chill_fire_strip_and_red_demolish() {
    let (mut state, mut undo) = setup_pvp(64, (Hero::Tovak, Hero::Wolfhawk), PvpDefenderAttendance::Full, false);
    pass_to_melee(&mut state, &mut undo);
    give_unit(&mut state, 0, U_A, UNIT_SORCERERS, UnitState::Ready, false); // Armor 4, Fire + Ice resist
    apply(&mut state, &mut undo, 0, LegalAction::ActivateUnit { unit_instance_id: UnitInstanceId::from(U_A), ability_index: 0 });
    apply(&mut state, &mut undo, 0, LegalAction::ResolveAttack);

    // Know Your Prey strips Ice resistance from Sorcerers.
    state.players[1].skills.push(SkillId::from(SKILL_WOLFHAWK_KNOW_YOUR_PREY));
    apply(&mut state, &mut undo, 1, LegalAction::UseSkill { skill_id: SkillId::from(SKILL_WOLFHAWK_KNOW_YOUR_PREY) });
    let ice_idx = match &state.players[1].pending.active {
        Some(ActivePending::Choice(c)) => match &c.resolution {
            ChoiceResolution::KnowYourPreyOption { options, .. } => options
                .iter()
                .position(|o| {
                    matches!(
                        o,
                        mk_types::pending::KnowYourPreyApplyOption::RemoveResistance {
                            element: mk_types::enums::ResistanceElement::Ice
                        }
                    )
                })
                .expect("Ice removal must be offered on Sorcerers"),
            other => panic!("expected KnowYourPreyOption, got {other:?}"),
        },
        other => panic!("expected Choice pending, got {other:?}"),
    };
    apply(&mut state, &mut undo, 1, LegalAction::ResolveChoice { choice_index: ice_idx });

    // Now basic Chill (Blue) is eligible: it must BOTH prevent attack AND remove Fire resistance!
    give_mana(&mut state, 1, ManaColor::Blue);
    play_card_basic(&mut state, &mut undo, 1, CARD_CHILL);
    assert_eq!(state.pvp_combat.as_ref().unwrap().pending_attack.as_ref().unwrap().total_attack, 0);

    // Removing Fire resistance must unlock Red Demolish against Sorcerers (armor 4 -> 3).
    give_mana(&mut state, 1, ManaColor::Red);
    play_card_basic(&mut state, &mut undo, 1, CARD_DEMOLISH);
    assert_eq!(pvp_effective_unit_armor(&state, 0, 0), Some(3));
}

#[test]
fn possess_enemy_preserves_mana_overload_bonus_in_pvp() {
    use mk_data::skills::SKILL_TOVAK_MANA_OVERLOAD;
    let (mut state, mut undo) = setup_pvp(65, (Hero::Tovak, Hero::Arythea), PvpDefenderAttendance::Full, false);
    state.time_of_day = TimeOfDay::Night;
    pass_to_melee(&mut state, &mut undo);
    give_unit(&mut state, 0, U_A, UNIT_PEASANTS, UnitState::Ready, false); // Attack 2P
    apply(&mut state, &mut undo, 0, LegalAction::ActivateUnit { unit_instance_id: UnitInstanceId::from(U_A), ability_index: 0 });
    apply(&mut state, &mut undo, 0, LegalAction::ResolveAttack);

    // Opponent-owned White Mana Overload placement in center.
    state.interactive_skill_center.push(InteractiveSkillPlacement {
        skill_id: SkillId::from(SKILL_TOVAK_MANA_OVERLOAD),
        owner_id: PlayerId::from(P0),
        placement_turn: 1,
        payload: InteractiveSkillPayload::ManaOverload {
            marked_color: ManaColor::White,
        },
    });
    give_mana(&mut state, 1, ManaColor::White);
    give_mana(&mut state, 1, ManaColor::Black);
    play_card_powered(&mut state, &mut undo, 1, CARD_CHARM);
    assert!(
        state.interactive_skill_center.is_empty(),
        "Mana Overload placement must be consumed when powering Charm"
    );
    // Deferred Melee attack receives 2P (Peasants) + 4P (Mana Overload) = 6P.
    apply(&mut state, &mut undo, 1, LegalAction::EndCombatPhase);
    assert_eq!(state.players[1].combat_accumulator.attack.normal_elements.physical, 6);
}

#[test]
fn shapeshift_transforms_powered_cold_toughness_in_pvp_and_respects_phase_gating() {
    const MOD_SHAPESHIFT: &str = "test_shapeshift_ct";

    // 1. In PvP Melee Attack phase, Shapeshift -> Attack converts powered Cold Toughness
    //    (Scaling base Ice Block 5) into Ice Attack 5, dropping opponent-mana scaling.
    let (mut state, mut undo) = setup_pvp(66, (Hero::Braevalar, Hero::Tovak), PvpDefenderAttendance::Full, false);
    pass_to_melee(&mut state, &mut undo);
    state.active_modifiers.push(ActiveModifier {
        id: ModifierId::from(MOD_SHAPESHIFT),
        source: ModifierSource::Skill {
            skill_id: SkillId::from(mk_data::skills::SKILL_BRAEVALAR_SHAPESHIFT),
            player_id: PlayerId::from(P0),
        },
        duration: ModifierDuration::Turn,
        scope: ModifierScope::SelfScope,
        effect: ModifierEffect::ShapeshiftActive {
            target_card_id: CardId::from(CARD_TOVAK_COLD_TOUGHNESS),
            target_type: mk_types::modifier::ShapeshiftTarget::Attack,
            choice_index: None,
            combat_type: None,
            element: None,
        },
        created_at_round: 1,
        created_by_player_id: PlayerId::from(P0),
    });
    give_mana(&mut state, 0, ManaColor::Blue);
    state.players[0].hand.push(CardId::from(CARD_TOVAK_COLD_TOUGHNESS));
    let hand_index = state.players[0].hand.len() - 1;
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let play_action = LegalAction::PlayCardPowered {
        hand_index,
        card_id: CardId::from(CARD_TOVAK_COLD_TOUGHNESS),
        mana_color: Some(BasicManaColor::Blue),
    };
    assert!(
        legal.actions.contains(&play_action),
        "Shapeshift->Attack powered Cold Toughness must be legal in PvP Melee Attack"
    );
    apply(&mut state, &mut undo, 0, play_action);
    assert_eq!(state.players[0].combat_accumulator.attack.normal, 5);
    assert_eq!(state.players[0].combat_accumulator.attack.normal_elements.ice, 5);
    assert_eq!(state.players[0].combat_accumulator.block_elements.total(), 0);
    assert!(
        !state.active_modifiers.iter().any(|m| m.id.as_str() == MOD_SHAPESHIFT),
        "Shapeshift->Attack must be consumed when transforming powered Cold Toughness in PvP"
    );

    // 2. In PvP Block phase, Shapeshift -> Move on powered Cold Toughness is not legal,
    //    while Shapeshift -> Block is a no-op and stays unconsumed.
    let (mut state, mut undo) = setup_pvp(68, (Hero::Arythea, Hero::Braevalar), PvpDefenderAttendance::Full, false);
    pass_to_melee(&mut state, &mut undo);
    play_card_basic(&mut state, &mut undo, 0, CARD_RAGE);
    if state.players[0].pending.has_active() {
        apply(&mut state, &mut undo, 0, LegalAction::ResolveChoice { choice_index: 0 });
    }
    apply(&mut state, &mut undo, 0, LegalAction::ResolveAttack);

    state.players[1].hand.push(CardId::from(CARD_TOVAK_COLD_TOUGHNESS));
    give_mana(&mut state, 1, ManaColor::Blue);
    state.active_modifiers.push(ActiveModifier {
        id: ModifierId::from(MOD_SHAPESHIFT),
        source: ModifierSource::Skill {
            skill_id: SkillId::from(mk_data::skills::SKILL_BRAEVALAR_SHAPESHIFT),
            player_id: PlayerId::from(P1),
        },
        duration: ModifierDuration::Turn,
        scope: ModifierScope::SelfScope,
        effect: ModifierEffect::ShapeshiftActive {
            target_card_id: CardId::from(CARD_TOVAK_COLD_TOUGHNESS),
            target_type: mk_types::modifier::ShapeshiftTarget::Move,
            choice_index: None,
            combat_type: None,
            element: None,
        },
        created_at_round: 1,
        created_by_player_id: PlayerId::from(P1),
    });
    let legal = enumerate_legal_actions_with_undo(&state, 1, &undo);
    assert!(
        !legal.actions.iter().any(|a| matches!(
            a,
            LegalAction::PlayCardPowered { card_id, .. }
                if card_id.as_str() == CARD_TOVAK_COLD_TOUGHNESS
        )),
        "Shapeshift->Move powered Cold Toughness must not be legal in PvP Block phase"
    );

    // Switch Shapeshift target to Block: no-op on powered Cold Toughness, so modifier is NOT consumed.
    if let ModifierEffect::ShapeshiftActive { ref mut target_type, .. } =
        state.active_modifiers.last_mut().unwrap().effect
    {
        *target_type = mk_types::modifier::ShapeshiftTarget::Block;
    }
    let hand_index = state.players[1].hand.len() - 1;
    let legal = enumerate_legal_actions_with_undo(&state, 1, &undo);
    let play_block_action = LegalAction::PlayCardPowered {
        hand_index,
        card_id: CardId::from(CARD_TOVAK_COLD_TOUGHNESS),
        mana_color: Some(BasicManaColor::Blue),
    };
    assert!(
        legal.actions.contains(&play_block_action),
        "Shapeshift->Block powered Cold Toughness must be legal in PvP Block phase"
    );
    apply(&mut state, &mut undo, 1, play_block_action);
    assert_eq!(state.players[1].combat_accumulator.block_elements.ice, 5);
    assert!(
        state.active_modifiers.iter().any(|m| m.id.as_str() == MOD_SHAPESHIFT),
        "Shapeshift->Block must NOT be consumed when powered Cold Toughness is already Block"
    );
}

#[test]
fn defender_attendance_mana_spend_does_not_leak_into_attack_mana_spent() {
    let mut state = create_multiplayer_game(
        67,
        &[Hero::Tovak, Hero::Arythea],
        full_conquest_2p(),
        SCENARIO_FULL_CONQUEST_2P,
    );
    place_initial_tiles(&mut state);
    state.source.dice.clear();
    state.round_phase = RoundPhase::PlayerTurns;
    state.time_of_day = TimeOfDay::Day;
    state.current_player_index = state
        .turn_order
        .iter()
        .position(|id| id.as_str() == P0)
        .unwrap() as u32;
    for p in &mut state.players {
        p.pending = Default::default();
        p.hand = vec![CardId::from(CARD_MARCH), CardId::from(CARD_RAGE)];
        p.pure_mana.clear();
        p.crystals = Default::default();
    }
    let origin = HexCoord::new(0, 0);
    let combat_hex = HexCoord::new(1, 0);
    state.map.hexes.insert(origin.key(), make_hex(origin, Terrain::Plains, None));
    state.map.hexes.insert(combat_hex.key(), make_hex(combat_hex, Terrain::Plains, None));
    state.players[0].position = Some(combat_hex);
    state.players[0].last_move_from = Some(origin);
    state.players[0].turn_move_history = vec![origin, combat_hex];
    state.players[1].position = Some(combat_hex);

    let mut undo = UndoStack::new();
    apply(
        &mut state,
        &mut undo,
        0,
        LegalAction::InitiatePvp {
            target_player_id: PlayerId::from(P1),
        },
    );
    assert_eq!(state.pvp_combat.as_ref().unwrap().phase, PvpCombatPhase::DefenderAttendance);
    // Spend mana during DefenderAttendance (e.g. powered card / motivation spend path).
    give_mana(&mut state, 1, ManaColor::Green);
    play_card_powered(&mut state, &mut undo, 1, CARD_MARCH);
    assert_eq!(
        state.pvp_combat.as_ref().unwrap().current_attack_mana_spent,
        0,
        "Mana spent during DefenderAttendance must never count toward current_attack_mana_spent"
    );
}

#[test]
fn banner_fear_wounded_ready_unit_rejected_in_pvp() {
    let (mut state, mut undo) =
        setup_pvp(91, (Hero::Arythea, Hero::Tovak), PvpDefenderAttendance::Full, false);
    pass_to_melee(&mut state, &mut undo);
    give_unit(&mut state, 0, U_A, UNIT_PEASANTS, UnitState::Ready, false);
    // Wounded but Ready unit (e.g. after round reset) must not be usable for Banner of Fear.
    give_unit(&mut state, 1, U_B, UNIT_PEASANTS, UnitState::Ready, true);
    state.players[1].attached_banners.push(BannerAttachment {
        banner_id: CardId::from(CARD_BANNER_OF_FEAR),
        unit_instance_id: UnitInstanceId::from(U_B),
        is_used_this_round: false,
    });
    let fame_before = state.players[1].fame;

    apply(
        &mut state,
        &mut undo,
        0,
        LegalAction::ActivateUnit {
            unit_instance_id: UnitInstanceId::from(U_A),
            ability_index: 0,
        },
    );
    apply(&mut state, &mut undo, 0, LegalAction::ResolveAttack);
    let attack_before = state
        .pvp_combat
        .as_ref()
        .unwrap()
        .pending_attack
        .as_ref()
        .unwrap()
        .total_attack;
    assert!(attack_before > 0);

    let legal = enumerate_legal_actions_with_undo(&state, 1, &undo);
    assert!(
        !legal
            .actions
            .iter()
            .any(|a| matches!(a, LegalAction::UseBannerFear { .. })),
        "Wounded Ready unit must not enumerate UseBannerFear in PvP"
    );

    let epoch = state.action_epoch;
    let res = apply_legal_action(
        &mut state,
        &mut undo,
        1,
        &LegalAction::UseBannerFear {
            unit_instance_id: UnitInstanceId::from(U_B),
            enemy_instance_id: CombatInstanceId::from(U_A),
            attack_index: 0,
        },
        epoch,
    );
    assert!(
        res.is_err(),
        "Direct UseBannerFear with wounded Ready unit must return Err in PvP"
    );
    assert_eq!(state.players[1].units[0].state, UnitState::Ready);
    assert!(!state.players[1].attached_banners[0].is_used_this_round);
    assert_eq!(state.players[1].fame, fame_before);
    assert_eq!(
        state
            .pvp_combat
            .as_ref()
            .unwrap()
            .pending_attack
            .as_ref()
            .unwrap()
            .total_attack,
        attack_before
    );
}

#[test]
fn banner_of_protection_pvp_parity() {
    use mk_engine::client_state::to_client_state;
    use mk_types::enums::ResistanceElement;

    let (mut state, mut undo) =
        setup_pvp(7, (Hero::Tovak, Hero::Arythea), PvpDefenderAttendance::Full, false);
    pass_to_melee(&mut state, &mut undo);
    give_unit(&mut state, 1, U_A, UNIT_PEASANTS, UnitState::Ready, false);
    state.players[1].attached_banners.push(BannerAttachment {
        banner_id: CardId::from(CARD_BANNER_OF_PROTECTION),
        unit_instance_id: UnitInstanceId::from(U_A),
        is_used_this_round: false,
    });

    // Client PvP projection reflects Armor 3 + 1 = 4 and [Fire, Ice] resistances.
    let view = to_client_state(&state, &PlayerId::from(P0));
    let stats = view
        .pvp_combat
        .as_ref()
        .unwrap()
        .unit_stats
        .get(&UnitInstanceId::from(U_A))
        .unwrap();
    assert_eq!(stats.effective_armor, 4);
    assert_eq!(
        stats.effective_resistances,
        vec![ResistanceElement::Fire, ResistanceElement::Ice]
    );

    // Damage cost doubles for Fire, Ice, and ColdFire (4 * 2 = 8), not Physical (4).
    let fire = ElementalValues { fire: 1, ..Default::default() };
    let ice = ElementalValues { ice: 1, ..Default::default() };
    let cold_fire = ElementalValues { cold_fire: 1, ..Default::default() };
    let physical = ElementalValues { physical: 1, ..Default::default() };
    assert_eq!(pvp_unit_effective_damage_cost(&state, 1, 0, &fire), Some(8));
    assert_eq!(pvp_unit_effective_damage_cost(&state, 1, 0, &ice), Some(8));
    assert_eq!(pvp_unit_effective_damage_cost(&state, 1, 0, &cold_fire), Some(8));
    assert_eq!(pvp_unit_effective_damage_cost(&state, 1, 0, &physical), Some(4));

    // Red Demolish (blocked by Fire resistance) must not reduce armor.
    give_mana(&mut state, 0, ManaColor::Red);
    play_card_basic(&mut state, &mut undo, 0, CARD_DEMOLISH);
    assert_eq!(pvp_effective_unit_armor(&state, 1, 0), Some(4));

    // Blue card armor modifier (blocked by Ice resistance) must not reduce armor.
    let p0_id = state.players[0].id.clone();
    state.active_modifiers.push(ActiveModifier {
        id: ModifierId::from(MOD_TEST_COMBAT),
        source: ModifierSource::Card {
            card_id: CardId::from(CARD_CHILL),
            player_id: p0_id.clone(),
        },
        duration: ModifierDuration::Combat,
        scope: ModifierScope::AllEnemies,
        effect: ModifierEffect::EnemyStat {
            stat: ModEnemyStat::Armor,
            amount: -1,
            minimum: 1,
            attack_index: None,
            per_resistance: false,
            fortified_amount: None,
            exclude_resistance: None,
        },
        created_at_round: 1,
        created_by_player_id: p0_id,
    });
    assert_eq!(
        pvp_effective_unit_armor(&state, 1, 0),
        Some(4),
        "Blue card modifier must be blocked by Banner of Protection's Ice resistance"
    );

    // White Expose strips resistances -> both Red Demolish (-1) and Blue Chill (-1) unlock (4 -> 2).
    give_mana(&mut state, 0, ManaColor::White);
    play_card_basic(&mut state, &mut undo, 0, CARD_EXPOSE);
    assert_eq!(
        pvp_effective_unit_armor(&state, 1, 0),
        Some(2),
        "Stripping resistances via Expose must unlock Red and Blue armor modifiers"
    );

    // Removing the banner attachment (as in PvP artifact theft) immediately drops armor bonus
    // (3 base - 1 Demolish - 1 Chill = 1).
    state.players[1].attached_banners.clear();
    assert_eq!(
        pvp_effective_unit_armor(&state, 1, 0),
        Some(1),
        "Detaching Banner of Protection must drop armor by 1 (3 base - 1 Demolish - 1 Chill = 1)"
    );
}

