//! Integration and behavioral tests for General Volkare Combat Core Mechanics (#487).

use arrayvec::ArrayVec;
use mk_data::cards::{
    CARD_BANNER_OF_FEAR, CARD_BURNING_SHIELD, CARD_CHARM, CARD_CHILLING_STARE, CARD_CURE,
    CARD_DEMOLISH, CARD_FLAME_WALL, CARD_MARCH, CARD_SHIELD_BASH, CARD_WHIRLWIND,
    CARD_WINGS_OF_WIND, CARD_WOUND,
};
use mk_data::enemies::{
    ENEMY_DIGGERS, ENEMY_GRIM_LEGIONNARIES, ENEMY_ORC_WAR_BEASTS, ENEMY_PROWLERS, ENEMY_SHADOW,
};
use mk_data::enemy_piles::format_enemy_token_id;
use mk_data::skills::{
    SKILL_BRAEVALAR_FORKED_LIGHTNING, SKILL_BRAEVALAR_NATURES_VENGEANCE, SKILL_KRANG_CURSE,
    SKILL_WOLFHAWK_DUELING, SKILL_WOLFHAWK_KNOW_YOUR_PREY, SKILL_WOLFHAWK_WOLFS_HOWL,
};
use mk_data::units::{UNIT_PEASANTS, UNIT_SHOCKTROOPS, UNIT_THUGS, UNIT_UTEM_CROSSBOWMEN};
use mk_data::volkare_attack::{get_volkare_attack_def, ENEMY_VOLKARE};
use mk_engine::action_pipeline::{
    apply_legal_action, apply_select_enemy_effects_pub, ApplyError,
};
use mk_engine::choice_description::{
    describe_pending_choice_option_semantics, ChoiceEnemyAction, ChoiceResolutionOptionSemantics,
    PendingChoiceOptionSemantics,
};
use mk_engine::client_state::to_client_state;
use mk_engine::combat::{
    execute_enter_volkare_combat, CombatEnemyEntry, CombatError, VolkareCombatOptions,
};
use mk_engine::combat_resolution;
use mk_engine::combat_search::{search_combat, CombatSearchConfig};
use mk_engine::effect_queue::EffectQueue;
use mk_engine::legal_actions::combat::eligible_attack_targets;
use mk_engine::legal_actions::{enumerate_legal_actions, enumerate_legal_actions_with_undo};
use mk_engine::setup::create_solo_game;
use mk_engine::undo::UndoStack;
use mk_engine::volkare::spawn_volkare;
use mk_types::effect::{CardEffect, ScalingFactor};
use mk_types::enums::{
    CombatContext, CombatPhase, CombatType, Element, EnemyAbilityType, EnemyColor,
    Hero, ManaColor, RampagingEnemyType, RoundPhase, SiteType, Terrain, TileId, TimeOfDay,
    UnitState,
};
use mk_types::events::GameEvent;
use mk_types::hex::HexCoord;
use mk_types::ids::{
    CardId, CombatInstanceId, EnemyTokenId, ModifierId, SkillId, UnitId, UnitInstanceId,
};
use mk_types::legal_action::LegalAction;
use mk_types::modifier::{
    ActiveModifier, BurningShieldMode, EnemyStat, ModifierDuration, ModifierEffect, ModifierScope,
    ModifierSource, RuleOverride,
};
use mk_types::pending::SelectEnemyTemplate;
use mk_types::state::{
    BannerAttachment, CombatEnemyOrigin, GameState, HexEnemy, HexState, InteractiveSkillPayload,
    InteractiveSkillPlacement, ManaToken, ManaTokenSource, PlayerUnit, Site, VolkareArmyState,
    VolkareCombatOutcome, VolkareMovementMode, VOLKARE_COMBAT_INSTANCE_ID,
};

const TEST_UNIT_PEASANTS: &str = "unit_peasants_0";
const TEST_UNIT_THUGS: &str = "unit_thugs_0";
const TEST_UNIT_SHOCKTROOPS: &str = "unit_shocktroops_0";
const TEST_UNIT_CROSSBOWMEN: &str = "unit_crossbowmen_0";
const TEST_ENEMY_0: &str = "enemy_0";
const TEST_ENEMY_1: &str = "enemy_1";
const TEST_ENEMY_2: &str = "enemy_2";
const TEST_ENEMY_3: &str = "enemy_3";
const TEST_NONEXISTENT_ENEMY: &str = "nonexistent_enemy_1";
const TEST_MOD_ID: &str = "test_volkare_mod";
const TEST_MOD_KYP_FORT: &str = "kyp_fort";
const TEST_MOD_IGNORE_FORT: &str = "ignore_fort";
const TEST_MOD_CHILLING_ALL: &str = "chilling_all";
const TEST_MOD_SKIP_ALL: &str = "skip_all";
const TEST_MOD_CUMB_ALL: &str = "cumb_all";
const TEST_MOD_BS_DESTROY: &str = "bs_destroy";
const TEST_MOD_SB_ARMOR: &str = "sb_armor";
const TEST_MOD_DEFEAT_IF_BLOCKED: &str = "defeat_if_blocked";
const TEST_MOD_BS_ATTACK: &str = "bs_attack";

fn token_id(enemy_id: &str, copy: u32) -> EnemyTokenId {
    EnemyTokenId::from(format_enemy_token_id(enemy_id, copy))
}

fn hex_enemy(enemy_id: &str, copy: u32, color: EnemyColor, is_revealed: bool) -> HexEnemy {
    HexEnemy {
        token_id: token_id(enemy_id, copy),
        color,
        is_revealed,
    }
}

fn setup_volkare_state(
    seed: u32,
    army_tokens: Vec<HexEnemy>,
    volkare_coord: HexCoord,
) -> GameState {
    let mut state = create_solo_game(seed, Hero::Arythea);
    state.round_phase = RoundPhase::PlayerTurns;
    state.time_of_day = TimeOfDay::Night;
    state.players[0].hand = vec![CardId::from(CARD_MARCH), CardId::from(CARD_MARCH)];
    state.players[0].position = Some(HexCoord::new(0, 0));
    state.players[0].healing_points = 3;
    spawn_volkare(&mut state, Some(volkare_coord), VolkareMovementMode::Moving);
    state.volkare.as_mut().unwrap().army = Some(VolkareArmyState {
        level: 4,
        tokens: army_tokens,
    });
    state
}

fn insert_hex(state: &mut GameState, coord: HexCoord, site: Option<Site>) {
    state.map.hexes.insert(
        coord.key(),
        HexState {
            coord,
            terrain: Terrain::Plains,
            tile_id: TileId::StartingA,
            site,
            rampaging_enemies: ArrayVec::new(),
            enemies: ArrayVec::new(),
            ruins_token: None,
            shield_tokens: Vec::new(),
        },
    );
}

fn add_unit(state: &mut GameState, instance_id: &str, unit_id: &str, level: u8) {
    state.players[0].units.push(PlayerUnit {
        instance_id: UnitInstanceId::from(instance_id),
        unit_id: UnitId::from(unit_id),
        level,
        state: UnitState::Ready,
        wounded: false,
        poisoned: false,
        used_resistance_this_combat: false,
        used_ability_indices: Vec::new(),
        mana_token: None,
    });
}

fn add_mana_token(state: &mut GameState, color: ManaColor) {
    state.players[0].pure_mana.push(ManaToken {
        color,
        source: ManaTokenSource::Effect,
        cannot_power_spells: false,
    });
}

fn apply(state: &mut GameState, undo: &mut UndoStack, action: LegalAction) -> Vec<GameEvent> {
    let epoch = state.action_epoch;
    apply_legal_action(state, undo, 0, &action, epoch)
        .unwrap_or_else(|e| panic!("action {action:?} failed: {e:?}"))
        .events
}

fn declare_and_resolve_single(state: &mut GameState, undo: &mut UndoStack, target_index: usize) {
    apply(state, undo, LegalAction::SubsetSelect { index: target_index });
    if state.players[0].pending.active.is_some() {
        apply(state, undo, LegalAction::SubsetConfirm);
    }
    apply(state, undo, LegalAction::ResolveAttack);
}

// =============================================================================
// 1. Entry validation, mana die resolution, reveal, and client projection
// =============================================================================

#[test]
fn volkare_combat_entry_validation_die_roll_reveal_and_client_projection() {
    let volkare_coord = HexCoord::new(1, 0);
    let mut state = create_solo_game(42, Hero::Arythea);
    state.round_phase = RoundPhase::PlayerTurns;

    // No Volkare on state -> VolkareNotActive
    assert_eq!(
        execute_enter_volkare_combat(
            &mut state,
            0,
            VolkareCombatOptions {
                troop_token_ids: vec![token_id(ENEMY_PROWLERS, 1)],
                units_allowed: true,
                ..VolkareCombatOptions::default()
            }
        ),
        Err(CombatError::VolkareNotActive)
    );

    // Spawn Volkare without an army yet: empty troop list -> NoEnemies; non-empty without army -> VolkareNotActive
    spawn_volkare(&mut state, Some(volkare_coord), VolkareMovementMode::Moving);
    assert_eq!(
        execute_enter_volkare_combat(
            &mut state,
            0,
            VolkareCombatOptions {
                troop_token_ids: vec![],
                units_allowed: true,
                ..VolkareCombatOptions::default()
            }
        ),
        Err(CombatError::NoEnemies)
    );
    assert_eq!(
        execute_enter_volkare_combat(
            &mut state,
            0,
            VolkareCombatOptions {
                troop_token_ids: vec![token_id(ENEMY_PROWLERS, 1)],
                units_allowed: true,
                ..VolkareCombatOptions::default()
            }
        ),
        Err(CombatError::VolkareNotActive)
    );

    // Attach face-down army, verify UnknownEnemy fails WITHOUT mutating RNG, mana die, reveal state, or healing
    let t0 = token_id(ENEMY_PROWLERS, 1);
    state.volkare.as_mut().unwrap().army = Some(VolkareArmyState {
        level: 4,
        tokens: vec![hex_enemy(ENEMY_PROWLERS, 1, EnemyColor::Green, false)],
    });
    state.players[0].healing_points = 4;
    let rng_before = state.rng;
    let die_before = state.volkare.as_ref().unwrap().mana_die;
    assert!(matches!(
        execute_enter_volkare_combat(
            &mut state,
            0,
            VolkareCombatOptions {
                troop_token_ids: vec![EnemyTokenId::from(TEST_NONEXISTENT_ENEMY)],
                pre_rolled_die: None,
                units_allowed: true,
                ..VolkareCombatOptions::default()
            }
        ),
        Err(CombatError::UnknownEnemy(_))
    ));
    assert_eq!(state.rng, rng_before, "failed entry must not consume RNG");
    assert_eq!(
        state.volkare.as_ref().unwrap().mana_die,
        die_before,
        "failed entry must not overwrite mana_die"
    );
    assert!(
        !state.volkare.as_ref().unwrap().army.as_ref().unwrap().tokens[0].is_revealed,
        "failed entry must not reveal hidden troop tokens"
    );
    assert_eq!(
        state.players[0].healing_points, 4,
        "failed entry must not clear healing points"
    );
    assert!(state.combat.is_none());

    // Defeated Volkare -> VolkareNotActive
    state.volkare.as_mut().unwrap().is_defeated = true;
    assert_eq!(
        execute_enter_volkare_combat(
            &mut state,
            0,
            VolkareCombatOptions {
                troop_token_ids: vec![t0.clone()],
                units_allowed: true,
                ..VolkareCombatOptions::default()
            }
        ),
        Err(CombatError::VolkareNotActive)
    );
    state.volkare.as_mut().unwrap().is_defeated = false;

    // Successful entry with pre_rolled_die: Gold (3 ColdFire), 1 troop + 1 provoked rampager
    let ramp_coord = HexCoord::new(0, 1);
    let ramp_token = token_id(ENEMY_DIGGERS, 1);
    let rng_before = state.rng;
    let rolled = execute_enter_volkare_combat(
        &mut state,
        0,
        VolkareCombatOptions {
            troop_token_ids: vec![t0.clone()],
            provoked_entries: vec![CombatEnemyEntry::map_token(
                ramp_coord,
                ramp_token.clone(),
                false,
            )],
            pre_rolled_die: Some(ManaColor::Gold),
            combat_hex_coord: Some(volkare_coord),
            units_allowed: true,
            ..VolkareCombatOptions::default()
        },
    )
    .unwrap();
    assert_eq!(rolled, ManaColor::Gold);
    assert_eq!(state.rng, rng_before, "pre_rolled_die must not consume RNG");
    assert_eq!(state.volkare.as_ref().unwrap().mana_die, ManaColor::Gold);
    assert_eq!(state.players[0].healing_points, 0);
    assert!(
        state.volkare.as_ref().unwrap().army.as_ref().unwrap().tokens[0].is_revealed,
        "entering Volkare combat must reveal army tokens"
    );

    let combat = state.combat.as_ref().unwrap();
    assert!(combat.is_volkare_combat());
    assert_eq!(combat.combat_context, CombatContext::Volkare);
    assert_eq!(combat.phase, CombatPhase::RangedSiege);
    assert_eq!(combat.enemies.len(), 3);
    assert!(combat.enemies[0].is_volkare_troop());
    assert!(combat.enemies[0].is_required_for_conquest);
    assert_eq!(combat.enemies[0].token_id(), Some(&t0));
    assert!(!combat.enemies[1].is_volkare_troop());
    assert!(!combat.enemies[1].is_volkare());
    assert!(!combat.enemies[1].is_required_for_conquest);
    assert!(combat.enemies[2].is_volkare());
    assert_eq!(combat.enemies[2].instance_id.as_str(), VOLKARE_COMBAT_INSTANCE_ID);
    assert_eq!(combat.enemies[2].enemy_id.as_str(), ENEMY_VOLKARE);
    assert_eq!(combat.enemies[2].token_id(), None);
    assert!(!combat.enemies[2].is_required_for_conquest);

    // Client projection hydrates Volkare's die-rolled stats and excludes Volkare from eligible_attack_targets
    let client = to_client_state(&state, &state.players[0].id);
    let client_combat = client.combat.expect("client combat must be projected");
    let client_volkare = client_combat
        .enemies
        .iter()
        .find(|e| e.instance_id.as_str() == VOLKARE_COMBAT_INSTANCE_ID)
        .expect("Volkare participant must appear in client combat");
    let expected_gold = get_volkare_attack_def(ManaColor::Gold);
    assert!(client_volkare.is_volkare);
    assert_eq!(client_volkare.name, "General Volkare");
    assert_eq!(client_volkare.attack, expected_gold.attack);
    assert_eq!(client_volkare.attack_element, expected_gold.attack_element);
    assert_eq!(client_volkare.abilities, expected_gold.abilities);
    assert_eq!(client_volkare.armor, 0);
    assert_eq!(client_volkare.effective_armor, 0);
    assert_eq!(client_volkare.fame, 0);
    assert!(!client_combat.enemies[0].is_volkare);
    let eligible_ids = client_combat
        .eligible_attack_targets
        .expect("eligible_attack_targets should be present in RangedSiege");
    assert!(
        !eligible_ids
            .iter()
            .any(|id| id.as_str() == VOLKARE_COMBAT_INSTANCE_ID),
        "client eligible_attack_targets must exclude General Volkare"
    );

    // Fresh RNG roll when pre_rolled_die is None advances RNG and matches volkare.mana_die
    let mut state_roll = setup_volkare_state(
        99,
        vec![hex_enemy(ENEMY_PROWLERS, 1, EnemyColor::Green, false)],
        volkare_coord,
    );
    let rng_initial = state_roll.rng;
    let rolled_die = execute_enter_volkare_combat(
        &mut state_roll,
        0,
        VolkareCombatOptions {
            troop_token_ids: vec![token_id(ENEMY_PROWLERS, 1)],
            pre_rolled_die: None,
            units_allowed: true,
            ..VolkareCombatOptions::default()
        },
    )
    .unwrap();
    assert_ne!(state_roll.rng, rng_initial);
    assert_eq!(state_roll.volkare.as_ref().unwrap().mana_die, rolled_die);
    assert_eq!(
        state_roll.combat.as_ref().unwrap().enemies.last().unwrap().origin,
        CombatEnemyOrigin::VolkarePersonal {
            die_color: rolled_die
        }
    );
}

// =============================================================================
// 2. Fortification rules (default unfortified, site, wall, triple, Unfortified, provoked)
// =============================================================================

#[test]
fn volkare_troops_not_fortified_by_default_and_fortify_on_site_or_wall() {
    let volkare_coord = HexCoord::new(1, 0);
    let ramp_coord = HexCoord::new(0, 1);
    let prowlers_tok = token_id(ENEMY_PROWLERS, 1); // armor 3, no fortification
    let diggers_tok = token_id(ENEMY_DIGGERS, 1); // armor 3, printed Fortified
    let grim_tok = token_id(ENEMY_GRIM_LEGIONNARIES, 1); // armor 10, Unfortified + ArcaneImmunity
    let provoked_tok = token_id(ENEMY_PROWLERS, 2); // provoked rampager (is_required_for_conquest == false)

    let make_combat = |is_at_fortified_site: bool, is_wall_fortified: bool| {
        let mut state = setup_volkare_state(
            7,
            vec![
                hex_enemy(ENEMY_PROWLERS, 1, EnemyColor::Green, true),
                hex_enemy(ENEMY_DIGGERS, 1, EnemyColor::Green, true),
                hex_enemy(ENEMY_GRIM_LEGIONNARIES, 1, EnemyColor::White, true),
            ],
            volkare_coord,
        );
        execute_enter_volkare_combat(
            &mut state,
            0,
            VolkareCombatOptions {
                troop_token_ids: vec![
                    prowlers_tok.clone(),
                    diggers_tok.clone(),
                    grim_tok.clone(),
                ],
                provoked_entries: vec![CombatEnemyEntry::map_token(
                    ramp_coord,
                    provoked_tok.clone(),
                    false,
                )],
                pre_rolled_die: Some(ManaColor::Red),
                is_at_fortified_site,
                is_wall_fortified,
                assault_origin: None, // verify Volkare scoping even without assault_origin
                combat_hex_coord: Some(volkare_coord),
                units_allowed: true,
                ..VolkareCombatOptions::default()
            },
        )
        .unwrap();
        state
    };

    // Case A: Default (no site, no wall) — Prowlers + Grim + provoked allow Ranged+Siege; Diggers Siege-only.
    let mut state = make_combat(false, false);
    let pid = state.players[0].id.clone();
    {
        let combat = state.combat.as_ref().unwrap();
        let ranged = eligible_attack_targets(combat, CombatType::Ranged, &state.active_modifiers, Some(pid.as_str()));
        let siege = eligible_attack_targets(combat, CombatType::Siege, &state.active_modifiers, Some(pid.as_str()));
        assert_eq!(ranged.len(), 3, "Prowlers, Grim Legionnaries, and provoked rampager are Ranged-hittable");
        assert!(ranged.contains(&CombatInstanceId::from(TEST_ENEMY_0)));
        assert!(!ranged.contains(&CombatInstanceId::from(TEST_ENEMY_1)), "printed Fortified Diggers require Siege");
        assert!(ranged.contains(&CombatInstanceId::from(TEST_ENEMY_2)));
        assert!(ranged.contains(&CombatInstanceId::from(TEST_ENEMY_3)));
        assert_eq!(siege.len(), 4, "all 4 non-Volkare enemies are Siege-hittable by default");
    }
    // Verify combined Ranged (2) + Siege (1) = 3 defeats non-fortified Volkare troop (Prowlers, armor 3).
    state.players[0].combat_accumulator.attack.ranged = 2;
    state.players[0].combat_accumulator.attack.ranged_elements.physical = 2;
    state.players[0].combat_accumulator.attack.siege = 1;
    state.players[0].combat_accumulator.attack.siege_elements.physical = 1;
    let mut undo = UndoStack::new();
    declare_and_resolve_single(&mut state, &mut undo, 0);
    assert!(state.combat.as_ref().unwrap().enemies[0].is_defeated);

    // Case B: Fortified site only (true, false) and Wall only (false, true) behave identically:
    //   - Prowlers (VolkareTroop): Single (Siege-only, Ranged excluded)
    //   - Diggers (printed Fortified + site/wall): Double (blocked in RangedSiege completely)
    //   - Grim Legionnaries (Unfortified): None (Ranged+Siege allowed)
    //   - Provoked rampager (is_required_for_conquest == false): None (stays unfortified)
    for (is_site, is_wall) in [(true, false), (false, true)] {
        let mut s = make_combat(is_site, is_wall);
        let pid = s.players[0].id.clone();
        let combat = s.combat.as_ref().unwrap();
        let ranged = eligible_attack_targets(combat, CombatType::Ranged, &s.active_modifiers, Some(pid.as_str()));
        let siege = eligible_attack_targets(combat, CombatType::Siege, &s.active_modifiers, Some(pid.as_str()));
        assert!(!ranged.contains(&CombatInstanceId::from(TEST_ENEMY_0)), "Prowlers fortified by site/wall");
        assert!(siege.contains(&CombatInstanceId::from(TEST_ENEMY_0)), "Prowlers still Siege-hittable");
        assert!(!siege.contains(&CombatInstanceId::from(TEST_ENEMY_1)), "Diggers double-fortified");
        assert!(ranged.contains(&CombatInstanceId::from(TEST_ENEMY_2)), "Unfortified troop stays unfortified");
        assert!(ranged.contains(&CombatInstanceId::from(TEST_ENEMY_3)), "Provoked rampager stays unfortified");

        // Verify Know Your Prey genuinely strips printed Fortified when only 1 positional layer applies:
        // Diggers go from Siege-ineligible (Double) to Siege-eligible (Single), staying Ranged-ineligible.
        let mut kyp_single = s.clone();
        kyp_single.active_modifiers.push(ActiveModifier {
            id: ModifierId::from(TEST_MOD_KYP_FORT),
            source: ModifierSource::Skill {
                skill_id: SkillId::from(SKILL_WOLFHAWK_KNOW_YOUR_PREY),
                player_id: pid.clone(),
            },
            duration: ModifierDuration::Combat,
            scope: ModifierScope::OneEnemy {
                enemy_id: TEST_ENEMY_1.to_string(),
            },
            effect: ModifierEffect::AbilityNullifier {
                ability: Some(EnemyAbilityType::Fortified),
                ignore_arcane_immunity: false,
            },
            created_at_round: 1,
            created_by_player_id: pid.clone(),
        });
        let kyp_combat = kyp_single.combat.as_ref().unwrap();
        let kyp_ranged = eligible_attack_targets(
            kyp_combat,
            CombatType::Ranged,
            &kyp_single.active_modifiers,
            Some(pid.as_str()),
        );
        let kyp_siege = eligible_attack_targets(
            kyp_combat,
            CombatType::Siege,
            &kyp_single.active_modifiers,
            Some(pid.as_str()),
        );
        assert!(
            kyp_siege.contains(&CombatInstanceId::from(TEST_ENEMY_1)),
            "Know Your Prey stripping printed Fortified with 1 positional layer must drop Diggers to Single (Siege-eligible)"
        );
        assert!(
            !kyp_ranged.contains(&CombatInstanceId::from(TEST_ENEMY_1)),
            "1 positional layer must still block Ranged against Diggers after Know Your Prey"
        );

        // Ranged 3 cannot defeat Single-fortified Prowlers, while Siege 3 can.
        s.players[0].combat_accumulator.attack.ranged = 3;
        s.players[0].combat_accumulator.attack.ranged_elements.physical = 3;
        let mut undo = UndoStack::new();
        apply(&mut s, &mut undo, LegalAction::SubsetSelect { index: 0 }); // enemy_0 is index 0 in Siege eligible list
        apply(&mut s, &mut undo, LegalAction::SubsetConfirm);
        let legal = enumerate_legal_actions(&s, 0);
        assert!(
            !legal.actions.contains(&LegalAction::ResolveAttack),
            "Ranged attack must not count against Single-fortified Volkare troop"
        );
        s.players[0].combat_accumulator.attack.siege = 3;
        s.players[0].combat_accumulator.attack.siege_elements.physical = 3;
        apply(&mut s, &mut undo, LegalAction::ResolveAttack);
        assert!(s.combat.as_ref().unwrap().enemies[0].is_defeated);
    }

    // Case C: Fortified site + Wall (true, true):
    //   - Prowlers: Double (site + wall -> blocked in RangedSiege)
    //   - Diggers: Triple (printed + site + wall -> blocked even after Know Your Prey strips printed Fortified)
    //   - Grim Legionnaries (Unfortified): still None
    //   - Provoked rampager: still None
    let mut both = make_combat(true, true);
    let pid = both.players[0].id.clone();
    {
        let combat = both.combat.as_ref().unwrap();
        let siege = eligible_attack_targets(combat, CombatType::Siege, &both.active_modifiers, Some(pid.as_str()));
        assert!(!siege.contains(&CombatInstanceId::from(TEST_ENEMY_0)), "Prowlers Double-fortified by site+wall");
        assert!(!siege.contains(&CombatInstanceId::from(TEST_ENEMY_1)), "Diggers Triple-fortified by printed+site+wall");
        assert!(siege.contains(&CombatInstanceId::from(TEST_ENEMY_2)), "Unfortified Grim stays targetable");
        assert!(siege.contains(&CombatInstanceId::from(TEST_ENEMY_3)), "Provoked rampager stays targetable");
    }
    // Strip printed Fortified on Diggers via Know Your Prey -> Triple drops to Double (still blocked in RangedSiege!).
    both.active_modifiers.push(ActiveModifier {
        id: ModifierId::from(TEST_MOD_KYP_FORT),
        source: ModifierSource::Skill {
            skill_id: SkillId::from(SKILL_WOLFHAWK_KNOW_YOUR_PREY),
            player_id: pid.clone(),
        },
        duration: ModifierDuration::Combat,
        scope: ModifierScope::OneEnemy {
            enemy_id: TEST_ENEMY_1.to_string(),
        },
        effect: ModifierEffect::AbilityNullifier {
            ability: Some(EnemyAbilityType::Fortified),
            ignore_arcane_immunity: false,
        },
        created_at_round: 1,
        created_by_player_id: pid.clone(),
    });
    assert!(
        !eligible_attack_targets(
            both.combat.as_ref().unwrap(),
            CombatType::Siege,
            &both.active_modifiers,
            Some(pid.as_str()),
        )
        .contains(&CombatInstanceId::from(TEST_ENEMY_1)),
        "Triple-fortified troop with printed Fortified stripped still has Double fortification (site+wall)"
    );
    // RuleOverride::IgnoreFortification (Demolish / Underground Attack) suppresses site + wall:
    //   - Prowlers drops 2x -> 0x (Ranged-hittable)
    //   - Diggers (with KYP removed) drops 3x -> 1x (Siege-hittable, not Ranged)
    both.active_modifiers.clear();
    both.active_modifiers.push(ActiveModifier {
        id: ModifierId::from(TEST_MOD_IGNORE_FORT),
        source: ModifierSource::Card {
            card_id: CardId::from(CARD_DEMOLISH),
            player_id: pid.clone(),
        },
        duration: ModifierDuration::Combat,
        scope: ModifierScope::SelfScope,
        effect: ModifierEffect::RuleOverride {
            rule: RuleOverride::IgnoreFortification,
        },
        created_at_round: 1,
        created_by_player_id: pid.clone(),
    });
    let combat = both.combat.as_ref().unwrap();
    let ranged = eligible_attack_targets(combat, CombatType::Ranged, &both.active_modifiers, Some(pid.as_str()));
    let siege = eligible_attack_targets(combat, CombatType::Siege, &both.active_modifiers, Some(pid.as_str()));
    assert!(ranged.contains(&CombatInstanceId::from(TEST_ENEMY_0)));
    assert!(!ranged.contains(&CombatInstanceId::from(TEST_ENEMY_1)));
    assert!(siege.contains(&CombatInstanceId::from(TEST_ENEMY_1)));
}

// =============================================================================
// 3. Personal attack enforces Assassination, Brutal, Poison, Paralyze, and Swift
// =============================================================================

#[test]
fn volkare_personal_attack_enforces_assassination_and_brutal() {
    let volkare_coord = HexCoord::new(1, 0);
    let mut state = setup_volkare_state(
        11,
        vec![hex_enemy(ENEMY_PROWLERS, 1, EnemyColor::Green, true)],
        volkare_coord,
    );
    // Give player BOTH a ready regular unit (Peasants) and ready paid Thugs + influence.
    add_unit(&mut state, TEST_UNIT_PEASANTS, UNIT_PEASANTS, 1);
    add_unit(&mut state, TEST_UNIT_THUGS, UNIT_THUGS, 1);
    state.players[0].influence_points = 6;
    state.players[0].armor = 2;
    state.players[0].hand = vec![CardId::from(CARD_MARCH), CardId::from(CARD_MARCH)];

    // Enter combat with Red die (3 Fire, Brutal + Assassination).
    execute_enter_volkare_combat(
        &mut state,
        0,
        VolkareCombatOptions {
            troop_token_ids: vec![token_id(ENEMY_PROWLERS, 1)],
            pre_rolled_die: Some(ManaColor::Red),
            units_allowed: true,
            ..VolkareCombatOptions::default()
        },
    )
    .unwrap();
    let mut undo = UndoStack::new();
    // Advance RangedSiege -> Block
    apply(&mut state, &mut undo, LegalAction::EndCombatPhase);
    assert_eq!(state.combat.as_ref().unwrap().phase, CombatPhase::Block);

    // Block troop 0 (Prowlers, 4 Physical) so ONLY Volkare's personal attack (enemy index 1) is unblocked.
    state.players[0].combat_accumulator.block = 4;
    state.players[0].combat_accumulator.block_elements.physical = 4;
    apply(
        &mut state,
        &mut undo,
        LegalAction::DeclareBlock {
            enemy_instance_id: CombatInstanceId::from(TEST_ENEMY_0),
            attack_index: 0,
        },
    );

    // Verify manual AssignDamage checks by putting combat into AssignDamage directly before auto-assign,
    // AND also verifying Block -> AssignDamage auto-assigns to Hero because no unit can absorb Assassination!
    {
        let mut manual_state = state.clone();
        manual_state.combat.as_mut().unwrap().phase = CombatPhase::AssignDamage;

        // Before recording payment, unpaid Thugs must NOT be offered PayThugsDamageInfluence
        // because Volkare's Assassination prevents unit damage absorption.
        let legal_unpaid = enumerate_legal_actions(&manual_state, 0);
        assert!(
            !legal_unpaid
                .actions
                .iter()
                .any(|a| matches!(a, LegalAction::PayThugsDamageInfluence { .. })),
            "PayThugsDamageInfluence must not be offered for unpaid Thugs when only Volkare's Assassination attack remains"
        );

        let pid = manual_state.players[0].id.clone();
        manual_state
            .combat
            .as_mut()
            .unwrap()
            .record_thugs_damage_influence_payment(&pid, &UnitInstanceId::from(TEST_UNIT_THUGS));
        let legal = enumerate_legal_actions(&manual_state, 0);
        assert!(
            legal.actions.contains(&LegalAction::AssignDamageToHero {
                enemy_index: 1,
                attack_index: 0,
            }),
            "Hero must be able to take Volkare's Assassination damage"
        );
        assert!(
            !legal
                .actions
                .iter()
                .any(|a| matches!(a, LegalAction::AssignDamageToUnit { .. })),
            "Assassination must prevent AssignDamageToUnit even with ready Peasants and paid Thugs"
        );

        // Direct AssignDamageToUnit attempt against Volkare must be rejected.
        let epoch = manual_state.action_epoch;
        let mut u = UndoStack::new();
        assert!(matches!(
            apply_legal_action(
                &mut manual_state,
                &mut u,
                0,
                &LegalAction::AssignDamageToUnit {
                    enemy_index: 1,
                    attack_index: 0,
                    unit_instance_id: UnitInstanceId::from(TEST_UNIT_PEASANTS),
                },
                epoch,
            ),
            Err(ApplyError::InternalError(_))
        ));
    }

    // Ending Block phase with only Volkare's Assassination attack unblocked auto-assigns 3 * 2 = 6 Brutal damage
    // to Hero (armor 2 -> 3 wounds to hand) and leaves both units completely unwounded.
    let hand_wounds_before = state.players[0]
        .hand
        .iter()
        .filter(|c| c.as_str() == CARD_WOUND)
        .count();
    apply(&mut state, &mut undo, LegalAction::EndCombatPhase);
    assert_eq!(
        state.combat.as_ref().unwrap().phase,
        CombatPhase::AssignDamage
    );
    let hand_wounds_after = state.players[0]
        .hand
        .iter()
        .filter(|c| c.as_str() == CARD_WOUND)
        .count();
    assert_eq!(
        hand_wounds_after - hand_wounds_before,
        3,
        "Red die (3 Fire, Brutal) deals 6 damage -> ceil(6/2) = 3 wounds to hand"
    );
    assert!(
        state.players[0].units.iter().all(|u| !u.wounded),
        "Units must remain unwounded under Volkare's Assassination"
    );

    // Also verify die-face abilities: Green (4 Phys + Brutal + Poison), White (3 Phys + Swift), Black (3 Phys + Paralyze).
    // Green: 4 * 2 = 8 damage vs armor 4 -> 2 hand wounds + 2 discard wounds (Poison).
    let mut green_state = setup_volkare_state(
        12,
        vec![hex_enemy(ENEMY_PROWLERS, 1, EnemyColor::Green, true)],
        volkare_coord,
    );
    green_state.players[0].armor = 4;
    green_state.players[0].hand = vec![CardId::from(CARD_MARCH)];
    green_state.players[0].discard.clear();
    execute_enter_volkare_combat(
        &mut green_state,
        0,
        VolkareCombatOptions {
            troop_token_ids: vec![token_id(ENEMY_PROWLERS, 1)],
            pre_rolled_die: Some(ManaColor::Green),
            units_allowed: true,
            ..VolkareCombatOptions::default()
        },
    )
    .unwrap();
    green_state.combat.as_mut().unwrap().enemies[0].is_defeated = true;
    green_state.combat.as_mut().unwrap().phase = CombatPhase::AssignDamage;
    let mut u = UndoStack::new();
    apply(
        &mut green_state,
        &mut u,
        LegalAction::AssignDamageToHero {
            enemy_index: 1,
            attack_index: 0,
        },
    );
    assert_eq!(
        green_state.players[0]
            .hand
            .iter()
            .filter(|c| c.as_str() == CARD_WOUND)
            .count(),
        2
    );
    assert_eq!(
        green_state.players[0]
            .discard
            .iter()
            .filter(|c| c.as_str() == CARD_WOUND)
            .count(),
        2,
        "Green die Poison must add matching wounds to discard"
    );

    // Black: 3 * 2 = 6 damage vs armor 3 -> 2 hand wounds + Paralyze discards non-wounds from hand on phase end.
    let mut black_state = setup_volkare_state(
        13,
        vec![hex_enemy(ENEMY_PROWLERS, 1, EnemyColor::Green, true)],
        volkare_coord,
    );
    black_state.players[0].armor = 3;
    black_state.players[0].hand = vec![CardId::from(CARD_MARCH), CardId::from(CARD_MARCH)];
    black_state.players[0].discard.clear();
    execute_enter_volkare_combat(
        &mut black_state,
        0,
        VolkareCombatOptions {
            troop_token_ids: vec![token_id(ENEMY_PROWLERS, 1)],
            pre_rolled_die: Some(ManaColor::Black),
            units_allowed: true,
            ..VolkareCombatOptions::default()
        },
    )
    .unwrap();
    black_state.combat.as_mut().unwrap().enemies[0].is_defeated = true;
    black_state.combat.as_mut().unwrap().phase = CombatPhase::AssignDamage;
    apply(
        &mut black_state,
        &mut u,
        LegalAction::AssignDamageToHero {
            enemy_index: 1,
            attack_index: 0,
        },
    );
    apply(&mut black_state, &mut u, LegalAction::EndCombatPhase);
    assert_eq!(
        black_state.players[0].hand.len(),
        2,
        "Black die (3*2=6 vs armor 3) must add 2 wounds to hand"
    );
    assert!(
        black_state.players[0]
            .hand
            .iter()
            .all(|c| c.as_str() == CARD_WOUND),
        "Black die Paralyze must discard all non-wound cards from hand"
    );
    assert_eq!(black_state.players[0].discard.len(), 2);
    assert!(
        black_state.players[0]
            .discard
            .iter()
            .all(|c| c.as_str() == CARD_MARCH),
        "Black die Paralyze must discard the 2 non-wound March cards"
    );

    // White: 3 Physical + Swift -> 5 Physical block is insufficient; 6 Physical block succeeds.
    let mut white_state = setup_volkare_state(
        14,
        vec![hex_enemy(ENEMY_PROWLERS, 1, EnemyColor::Green, true)],
        volkare_coord,
    );
    execute_enter_volkare_combat(
        &mut white_state,
        0,
        VolkareCombatOptions {
            troop_token_ids: vec![token_id(ENEMY_PROWLERS, 1)],
            pre_rolled_die: Some(ManaColor::White),
            units_allowed: true,
            ..VolkareCombatOptions::default()
        },
    )
    .unwrap();
    white_state.combat.as_mut().unwrap().phase = CombatPhase::Block;
    white_state.players[0].combat_accumulator.block = 5;
    white_state.players[0].combat_accumulator.block_elements.physical = 5;
    let legal_5 = enumerate_legal_actions(&white_state, 0);
    assert!(
        !legal_5.actions.contains(&LegalAction::DeclareBlock {
            enemy_instance_id: CombatInstanceId::from(VOLKARE_COMBAT_INSTANCE_ID),
            attack_index: 0,
        }),
        "White die Swift requires 6 block, not 5"
    );
    white_state.players[0].combat_accumulator.block = 6;
    white_state.players[0].combat_accumulator.block_elements.physical = 6;
    let legal_6 = enumerate_legal_actions(&white_state, 0);
    assert!(
        legal_6.actions.contains(&LegalAction::DeclareBlock {
            enemy_instance_id: CombatInstanceId::from(VOLKARE_COMBAT_INSTANCE_ID),
            attack_index: 0,
        }),
        "6 Physical block must suffice to block White die (3 Physical + Swift)"
    );
}

// =============================================================================
// 4. Untargetability & Stronger Arcane Immunity (all special effects & bypasses)
// =============================================================================

#[test]
fn volkare_cannot_be_targeted_and_is_immune_to_all_special_effects() {
    let volkare_coord = HexCoord::new(1, 0);
    // Include Shadow (base-game ArcaneImmunity) as a troop to contrast base ArcaneImmunity vs Volkare's stronger immunity.
    let shadow_tok = token_id(ENEMY_SHADOW, 1);

    let make_only_volkare_standing = |phase: CombatPhase, die: ManaColor| {
        let mut s = setup_volkare_state(
            21,
            vec![hex_enemy(ENEMY_SHADOW, 1, EnemyColor::Brown, true)],
            volkare_coord,
        );
        execute_enter_volkare_combat(
            &mut s,
            0,
            VolkareCombatOptions {
                troop_token_ids: vec![shadow_tok.clone()],
                pre_rolled_die: Some(die),
                units_allowed: true,
                ..VolkareCombatOptions::default()
            },
        )
        .unwrap();
        // Mark the troop defeated so ONLY VolkarePersonal remains undefeated in combat.
        s.combat.as_mut().unwrap().enemies[0].is_defeated = true;
        s.combat.as_mut().unwrap().phase = phase;
        s
    };

    // --- A. Direct attack targeting (eligible_attack_targets, SubsetSelect, ResolveAttack) ---
    for phase in [CombatPhase::RangedSiege, CombatPhase::Attack] {
        let mut s = make_only_volkare_standing(phase, ManaColor::Red);
        let pid = s.players[0].id.clone();
        s.players[0].combat_accumulator.attack.normal = 20;
        s.players[0].combat_accumulator.attack.normal_elements.physical = 20;
        s.players[0].combat_accumulator.attack.siege = 20;
        s.players[0].combat_accumulator.attack.siege_elements.physical = 20;

        let combat = s.combat.as_ref().unwrap();
        assert!(eligible_attack_targets(combat, CombatType::Ranged, &s.active_modifiers, Some(pid.as_str())).is_empty());
        assert!(eligible_attack_targets(combat, CombatType::Siege, &s.active_modifiers, Some(pid.as_str())).is_empty());
        assert!(eligible_attack_targets(combat, CombatType::Melee, &s.active_modifiers, Some(pid.as_str())).is_empty());

        let legal = enumerate_legal_actions(&s, 0);
        assert!(
            !legal.actions.iter().any(|a| matches!(a, LegalAction::SubsetSelect { .. })),
            "SubsetSelect must not target Volkare in {phase:?}"
        );
        // Forcing declared_attack_targets to VOLKARE_COMBAT_INSTANCE_ID must fail ResolveAttack.
        s.combat.as_mut().unwrap().declared_attack_targets =
            Some(vec![CombatInstanceId::from(VOLKARE_COMBAT_INSTANCE_ID)]);
        s.combat.as_mut().unwrap().declared_attack_type = Some(CombatType::Melee);
        let mut u = UndoStack::new();
        let epoch = s.action_epoch;
        assert!(
            apply_legal_action(&mut s, &mut u, 0, &LegalAction::ResolveAttack, epoch).is_err(),
            "ResolveAttack targeting Volkare must be rejected"
        );
        assert!(!s.combat.as_ref().unwrap().enemies[1].is_defeated);
    }

    // --- B. The 4 base-game ArcaneImmunity bypasses (defeat/Disintegrate, Weaken, Chilling Stare, Taunt) ---
    // 1. Direct defeat (`CARD_WHIRLWIND` powered = `SelectCombatEnemy { defeat: true }` without
    //    `exclude_arcane_immune`, plus Disintegrate): defeats base-game `Shadow` (ArcaneImmunity),
    //    while completely excluding/ignoring General Volkare.
    {
        let mut s = setup_volkare_state(
            22,
            vec![hex_enemy(ENEMY_SHADOW, 1, EnemyColor::Brown, true)],
            volkare_coord,
        );
        s.source.dice.clear();
        execute_enter_volkare_combat(
            &mut s,
            0,
            VolkareCombatOptions {
                troop_token_ids: vec![shadow_tok.clone()],
                pre_rolled_die: Some(ManaColor::Red),
                units_allowed: true,
                ..VolkareCombatOptions::default()
            },
        )
        .unwrap();
        s.players[0].hand = vec![CardId::from(CARD_WHIRLWIND), CardId::from(CARD_DEMOLISH)];
        add_mana_token(&mut s, ManaColor::White);
        add_mana_token(&mut s, ManaColor::Black);
        let mut u = UndoStack::new();
        // Playing Whirlwind powered (`defeat: true`, bypasses base ArcaneImmunity) auto-targets
        // the ONLY eligible enemy (Shadow, enemy_0) — never offers Volkare.
        apply(
            &mut s,
            &mut u,
            LegalAction::PlayCardPowered {
                hand_index: 0,
                card_id: CardId::from(CARD_WHIRLWIND),
                mana_color: None,
            },
        );
        assert!(s.players[0].pending.active.is_none(), "Shadow should be auto-targeted (Volkare excluded)");
        assert!(s.combat.as_ref().unwrap().enemies[0].is_defeated, "defeat:true defeats base-game ArcaneImmunity Shadow");
        assert!(!s.combat.as_ref().unwrap().enemies[1].is_defeated, "Volkare must remain undefeated");

        // Disintegrate (`CARD_DEMOLISH` powered) with only Volkare standing must not defeat Volkare.
        add_mana_token(&mut s, ManaColor::Red);
        add_mana_token(&mut s, ManaColor::Black);
        apply(
            &mut s,
            &mut u,
            LegalAction::PlayCardPowered {
                hand_index: 0,
                card_id: CardId::from(CARD_DEMOLISH),
                mana_color: None,
            },
        );
        assert!(s.players[0].pending.active.is_none(), "Disintegrate must not offer Volkare");
        assert!(!s.combat.as_ref().unwrap().enemies[1].is_defeated, "Disintegrate must not defeat Volkare");

        // Even calling apply_select_enemy_effects_pub directly with defeat=true on volkare_0 does nothing!
        let fame_before = s.players[0].fame;
        let defeat_tpl = SelectEnemyTemplate {
            defeat: true,
            ..SelectEnemyTemplate::default()
        };
        apply_select_enemy_effects_pub(
            &mut s,
            0,
            &None,
            VOLKARE_COMBAT_INSTANCE_ID,
            &defeat_tpl,
            Some(&mut u),
        )
        .unwrap();
        assert!(!s.combat.as_ref().unwrap().enemies[1].is_defeated);
        assert_eq!(s.players[0].fame, fame_before);
    }

    // 2. Shocktroops Weaken & Taunt: not usable when only Volkare stands, and direct/modifier bypasses ignored.
    {
        let mut s = make_only_volkare_standing(CombatPhase::Block, ManaColor::Red);
        add_unit(&mut s, TEST_UNIT_SHOCKTROOPS, UNIT_SHOCKTROOPS, 2);
        let legal = enumerate_legal_actions(&s, 0);
        // Ability 1 = Weaken, Ability 2 = Taunt; neither may be offered when only Volkare stands.
        assert!(
            !legal.actions.iter().any(|a| matches!(
                a,
                LegalAction::ActivateUnit { ability_index: 1 | 2, .. }
            )),
            "Weaken and Taunt must not target Volkare"
        );

        // Direct Weaken and Taunt calls on volkare_0 push zero modifiers and zero redirects.
        let weaken_tpl = SelectEnemyTemplate {
            attack_change: -3,
            armor_change: -3,
            ..SelectEnemyTemplate::default()
        };
        let taunt_tpl = SelectEnemyTemplate {
            damage_redirect_from_unit: true,
            ..SelectEnemyTemplate::default()
        };
        let unit_id = Some(UnitInstanceId::from(TEST_UNIT_SHOCKTROOPS));
        apply_select_enemy_effects_pub(&mut s, 0, &unit_id, VOLKARE_COMBAT_INSTANCE_ID, &weaken_tpl, None).unwrap();
        apply_select_enemy_effects_pub(&mut s, 0, &unit_id, VOLKARE_COMBAT_INSTANCE_ID, &taunt_tpl, None).unwrap();
        assert!(s.active_modifiers.is_empty());
        assert!(s.combat.as_ref().unwrap().damage_redirects.is_empty());

        // Even if an AllEnemies Attack -3 modifier AND a manual damage_redirect exist, Volkare ignores both!
        let pid = s.players[0].id.clone();
        s.active_modifiers.push(ActiveModifier {
            id: ModifierId::from(TEST_MOD_ID),
            source: ModifierSource::Card {
                card_id: CardId::from(CARD_CHILLING_STARE),
                player_id: pid.clone(),
            },
            duration: ModifierDuration::Combat,
            scope: ModifierScope::AllEnemies,
            effect: ModifierEffect::EnemyStat {
                stat: EnemyStat::Attack,
                amount: -3,
                minimum: 0,
                attack_index: None,
                per_resistance: false,
                fortified_amount: None,
                exclude_resistance: None,
            },
            created_at_round: 1,
            created_by_player_id: pid.clone(),
        });
        s.combat.as_mut().unwrap().damage_redirects.insert(
            VOLKARE_COMBAT_INSTANCE_ID.to_string(),
            TEST_UNIT_SHOCKTROOPS.to_string(),
        );
        // Also push AllEnemies AbilityNullifier(ignore_arcane_immunity: true) (Chilling Stare).
        s.active_modifiers.push(ActiveModifier {
            id: ModifierId::from(TEST_MOD_CHILLING_ALL),
            source: ModifierSource::Card {
                card_id: CardId::from(CARD_CHILLING_STARE),
                player_id: pid.clone(),
            },
            duration: ModifierDuration::Combat,
            scope: ModifierScope::AllEnemies,
            effect: ModifierEffect::AbilityNullifier {
                ability: None,
                ignore_arcane_immunity: true,
            },
            created_at_round: 1,
            created_by_player_id: pid.clone(),
        });
        // Also push AllEnemies EnemySkipAttack and GrantEnemyAbility(Cumbersome).
        s.active_modifiers.push(ActiveModifier {
            id: ModifierId::from(TEST_MOD_SKIP_ALL),
            source: ModifierSource::Card {
                card_id: CardId::from(CARD_WINGS_OF_WIND),
                player_id: pid.clone(),
            },
            duration: ModifierDuration::Combat,
            scope: ModifierScope::AllEnemies,
            effect: ModifierEffect::EnemySkipAttack,
            created_at_round: 1,
            created_by_player_id: pid.clone(),
        });
        s.active_modifiers.push(ActiveModifier {
            id: ModifierId::from(TEST_MOD_CUMB_ALL),
            source: ModifierSource::Skill {
                skill_id: SkillId::from(SKILL_BRAEVALAR_NATURES_VENGEANCE),
                player_id: pid.clone(),
            },
            duration: ModifierDuration::Combat,
            scope: ModifierScope::AllEnemies,
            effect: ModifierEffect::GrantEnemyAbility {
                ability: EnemyAbilityType::Cumbersome,
            },
            created_at_round: 1,
            created_by_player_id: pid.clone(),
        });

        // Verify Volkare is NOT skipped, NOT Cumbersome, keeps full 3 Fire + Brutal + Assassination, and ignores Taunt!
        s.players[0].move_points = 5;
        let legal_block = enumerate_legal_actions(&s, 0);
        assert!(
            !legal_block
                .actions
                .iter()
                .any(|a| matches!(a, LegalAction::SpendMoveOnCumbersome { .. })),
            "Volkare cannot be made Cumbersome"
        );
        s.players[0].combat_accumulator.block = 2;
        s.players[0].combat_accumulator.block_elements.ice = 2; // 2 Ice < 3 Fire (would have blocked if Attack -3 applied!)
        let legal_low_block = enumerate_legal_actions(&s, 0);
        assert!(
            !legal_low_block.actions.contains(&LegalAction::DeclareBlock {
                enemy_instance_id: CombatInstanceId::from(VOLKARE_COMBAT_INSTANCE_ID),
                attack_index: 0,
            }),
            "EnemyStat(Attack) modifier must NOT reduce Volkare's attack"
        );

        // Enter AssignDamage: Volkare must still deal full 3*2=6 Brutal Assassination damage to Hero (ignoring SkipAttack, Chilling Stare, Taunt).
        s.combat.as_mut().unwrap().phase = CombatPhase::AssignDamage;
        let legal_dmg = enumerate_legal_actions(&s, 0);
        assert!(legal_dmg.actions.contains(&LegalAction::AssignDamageToHero {
            enemy_index: 1,
            attack_index: 0,
        }));
        assert!(
            !legal_dmg
                .actions
                .iter()
                .any(|a| matches!(a, LegalAction::AssignDamageToUnit { .. })),
            "Chilling Stare and Taunt must NOT allow unit damage assignment for Volkare"
        );
        s.players[0].armor = 2;
        let wounds_before = s.players[0]
            .hand
            .iter()
            .filter(|c| c.as_str() == CARD_WOUND)
            .count();
        let mut u = UndoStack::new();
        apply(
            &mut s,
            &mut u,
            LegalAction::AssignDamageToHero {
                enemy_index: 1,
                attack_index: 0,
            },
        );
        let wounds_after = s.players[0]
            .hand
            .iter()
            .filter(|c| c.as_str() == CARD_WOUND)
            .count();
        assert_eq!(wounds_after - wounds_before, 3, "Brutal 3*2=6 -> 3 wounds intact despite Chilling Stare + Weaken");
    }

    // --- C. Spells: Chilling Stare, Wings of Night, Possess, Disease ---
    {
        // Chilling Stare (SelectCombatEnemy), Wings of Night, Possess cannot target Volkare.
        let mut s = make_only_volkare_standing(CombatPhase::Block, ManaColor::Red);
        s.players[0].hand = vec![
            CardId::from(CARD_CHILLING_STARE),
            CardId::from(CARD_WINGS_OF_WIND),
            CardId::from(CARD_BANNER_OF_FEAR),
            CardId::from(CARD_CHARM),
        ];
        add_mana_token(&mut s, ManaColor::Blue);
        add_mana_token(&mut s, ManaColor::White);
        add_mana_token(&mut s, ManaColor::Black);
        add_mana_token(&mut s, ManaColor::Black);
        let legal = enumerate_legal_actions(&s, 0);
        // Wings of Night (powered Wings of Wind), Banner of Fear powered, and Possess (powered Charm)
        // require a spell-targetable enemy.
        assert!(
            !legal.actions.iter().any(|a| matches!(
                a,
                LegalAction::PlayCardPowered { card_id, .. }
                    if card_id.as_str() == CARD_WINGS_OF_WIND
                        || card_id.as_str() == CARD_BANNER_OF_FEAR
                        || card_id.as_str() == CARD_CHARM
            )),
            "Wings of Night, Banner of Fear powered, and Possess must not be playable with only Volkare standing"
        );

        // Chilling Stare powered (`nullify_all_attack_abilities: true`): playing it with only Volkare produces no choice & no modifier.
        let mut s_cs = make_only_volkare_standing(CombatPhase::Block, ManaColor::Red);
        let cs_tpl = SelectEnemyTemplate {
            nullify_all_attack_abilities: true,
            ..SelectEnemyTemplate::default()
        };
        let mut q = EffectQueue::new();
        q.push(CardEffect::SelectCombatEnemy { template: cs_tpl }, None);
        let res = q.drain(&mut s_cs, 0);
        assert!(matches!(res, mk_engine::effect_queue::DrainResult::Complete));
        assert!(s_cs.active_modifiers.is_empty(), "Chilling Stare must ignore Volkare");

        // Disease: blocking Volkare and casting Disease pushes NO armor modifier on Volkare.
        let mut s_dis = make_only_volkare_standing(CombatPhase::Attack, ManaColor::Red);
        s_dis.combat.as_mut().unwrap().enemies[1].is_blocked = true;
        s_dis.players[0].hand = vec![CardId::from(CARD_CURE)];
        add_mana_token(&mut s_dis, ManaColor::Green);
        add_mana_token(&mut s_dis, ManaColor::Black);
        let mut q = EffectQueue::new();
        q.push(CardEffect::Disease, Some(CardId::from(CARD_CURE)));
        let _ = q.drain(&mut s_dis, 0);
        assert!(
            s_dis.active_modifiers.is_empty(),
            "Disease must not apply armor modifier to blocked Volkare"
        );
    }

    // --- D. Skills: Curse, Forked Lightning, Know Your Prey, Dueling, Nature's Vengeance ---
    {
        let mut s = make_only_volkare_standing(CombatPhase::Block, ManaColor::Green);
        s.players[0].skills = vec![
            SkillId::from(SKILL_KRANG_CURSE),
            SkillId::from(SKILL_BRAEVALAR_FORKED_LIGHTNING),
            SkillId::from(SKILL_WOLFHAWK_KNOW_YOUR_PREY),
            SkillId::from(SKILL_WOLFHAWK_DUELING),
            SkillId::from(SKILL_BRAEVALAR_NATURES_VENGEANCE),
        ];
        let legal = enumerate_legal_actions(&s, 0);
        for skill_id in &s.players[0].skills {
            assert!(
                !legal.actions.contains(&LegalAction::UseSkill {
                    skill_id: skill_id.clone(),
                }),
                "Skill {} must not be usable when only Volkare remains",
                skill_id.as_str()
            );
        }

        // Nature's Vengeance center return must be gated out and rejected when only Volkare remains.
        let pid = s.players[0].id.clone();
        s.turn_number = 2;
        s.interactive_skill_center.push(InteractiveSkillPlacement {
            skill_id: SkillId::from(SKILL_BRAEVALAR_NATURES_VENGEANCE),
            owner_id: pid,
            placement_turn: 1,
            payload: InteractiveSkillPayload::NaturesVengeance,
        });
        let return_nv = LegalAction::ReturnInteractiveSkill {
            skill_id: SkillId::from(SKILL_BRAEVALAR_NATURES_VENGEANCE),
        };
        let legal_nv = enumerate_legal_actions(&s, 0);
        assert!(
            !legal_nv.actions.contains(&return_nv),
            "ReturnInteractiveSkill for Nature's Vengeance must not be enumerated when only Volkare remains"
        );
        let mut u = UndoStack::new();
        u.save(&s);
        let epoch = s.action_epoch;
        assert!(
            apply_legal_action(&mut s, &mut u, 0, &return_nv, epoch).is_err(),
            "Direct ReturnInteractiveSkill for Nature's Vengeance with only Volkare must return Err"
        );
        assert!(
            s.active_modifiers.is_empty(),
            "Rejected Nature's Vengeance return must not apply modifiers"
        );
        assert_eq!(
            s.interactive_skill_center.len(),
            1,
            "Rejected Nature's Vengeance return must leave center placement untouched"
        );
        assert_eq!(
            s.action_epoch, epoch,
            "Rejected Nature's Vengeance return must not advance action_epoch"
        );
        assert_eq!(
            u.depth(),
            1,
            "Rejected Nature's Vengeance return must preserve existing undo snapshots"
        );
        assert!(
            !u.is_checkpoint_active(),
            "Rejected Nature's Vengeance return must not set an undo checkpoint"
        );
        s.interactive_skill_center.clear();

        s.interactive_skill_center.push(InteractiveSkillPlacement {
            skill_id: SkillId::from(SKILL_WOLFHAWK_WOLFS_HOWL),
            owner_id: s.players[0].id.clone(),
            placement_turn: 1,
            payload: InteractiveSkillPayload::WolfsHowl,
        });
        apply(
            &mut s,
            &mut u,
            LegalAction::ReturnInteractiveSkill {
                skill_id: SkillId::from(SKILL_WOLFHAWK_WOLFS_HOWL),
            },
        );
        assert!(
            s.active_modifiers.is_empty(),
            "Returning Wolf's Howl with only Volkare must fizzle without applying modifiers"
        );
    }

    // --- E. Banner of Fear, Burning Shield (Destroy & Attack), Shield Bash, DefeatIfBlocked, PerEnemy ---
    {
        // Banner of Fear
        let mut s = make_only_volkare_standing(CombatPhase::Block, ManaColor::Red);
        add_unit(&mut s, TEST_UNIT_PEASANTS, UNIT_PEASANTS, 1);
        s.players[0].attached_banners.push(BannerAttachment {
            banner_id: CardId::from(CARD_BANNER_OF_FEAR),
            unit_instance_id: UnitInstanceId::from(TEST_UNIT_PEASANTS),
            is_used_this_round: false,
        });
        let legal = enumerate_legal_actions(&s, 0);
        assert!(
            !legal
                .actions
                .iter()
                .any(|a| matches!(a, LegalAction::UseBannerFear { .. })),
            "Banner of Fear must not enumerate Volkare as a target"
        );
        let mut u = UndoStack::new();
        let epoch = s.action_epoch;
        assert!(
            apply_legal_action(
                &mut s,
                &mut u,
                0,
                &LegalAction::UseBannerFear {
                    unit_instance_id: UnitInstanceId::from(TEST_UNIT_PEASANTS),
                    enemy_instance_id: CombatInstanceId::from(VOLKARE_COMBAT_INSTANCE_ID),
                    attack_index: 0,
                },
                epoch,
            )
            .is_err(),
            "Direct UseBannerFear on Volkare must return Err"
        );
        assert_eq!(s.players[0].units[0].state, UnitState::Ready, "Rejected UseBannerFear must not spend unit");
        assert!(!s.players[0].attached_banners[0].is_used_this_round, "Rejected UseBannerFear must not consume banner");

        // Banner of Fear against non-Volkare ArcaneImmunity enemy (Shadow): must be excluded from
        // legal actions and rejected atomically without spending unit or banner.
        let mut s_ai = make_only_volkare_standing(CombatPhase::Block, ManaColor::Red);
        s_ai.combat.as_mut().unwrap().enemies[0].is_defeated = false; // Shadow (ArcaneImmunity) alive
        add_unit(&mut s_ai, TEST_UNIT_PEASANTS, UNIT_PEASANTS, 1);
        s_ai.players[0].attached_banners.push(BannerAttachment {
            banner_id: CardId::from(CARD_BANNER_OF_FEAR),
            unit_instance_id: UnitInstanceId::from(TEST_UNIT_PEASANTS),
            is_used_this_round: false,
        });
        let legal_ai = enumerate_legal_actions(&s_ai, 0);
        assert!(
            !legal_ai
                .actions
                .iter()
                .any(|a| matches!(a, LegalAction::UseBannerFear { .. })),
            "Banner of Fear must not enumerate non-Volkare ArcaneImmunity enemy (Shadow)"
        );
        let ai_epoch = s_ai.action_epoch;
        assert!(
            apply_legal_action(
                &mut s_ai,
                &mut u,
                0,
                &LegalAction::UseBannerFear {
                    unit_instance_id: UnitInstanceId::from(TEST_UNIT_PEASANTS),
                    enemy_instance_id: CombatInstanceId::from(TEST_ENEMY_0),
                    attack_index: 0,
                },
                ai_epoch,
            )
            .is_err(),
            "Direct UseBannerFear on non-Volkare ArcaneImmunity enemy must return Err"
        );
        assert_eq!(
            s_ai.players[0].units[0].state,
            UnitState::Ready,
            "Rejected UseBannerFear against ArcaneImmunity enemy must keep unit Ready"
        );
        assert!(
            !s_ai.players[0].attached_banners[0].is_used_this_round,
            "Rejected UseBannerFear against ArcaneImmunity enemy must keep banner unused"
        );

        // Burning Shield (Destroy) + Shield Bash + DefeatIfBlocked when blocking Volkare
        let mut s_bs = make_only_volkare_standing(CombatPhase::Block, ManaColor::Red);
        let pid = s_bs.players[0].id.clone();
        s_bs.active_modifiers.push(ActiveModifier {
            id: ModifierId::from(TEST_MOD_BS_DESTROY),
            source: ModifierSource::Card {
                card_id: CardId::from(CARD_BURNING_SHIELD),
                player_id: pid.clone(),
            },
            duration: ModifierDuration::Combat,
            scope: ModifierScope::SelfScope,
            effect: ModifierEffect::BurningShieldActive {
                mode: BurningShieldMode::Destroy,
                block_value: 2,
                attack_value: 4,
            },
            created_at_round: 1,
            created_by_player_id: pid.clone(),
        });
        s_bs.active_modifiers.push(ActiveModifier {
            id: ModifierId::from(TEST_MOD_SB_ARMOR),
            source: ModifierSource::Card {
                card_id: CardId::from(CARD_SHIELD_BASH),
                player_id: pid.clone(),
            },
            duration: ModifierDuration::Combat,
            scope: ModifierScope::SelfScope,
            effect: ModifierEffect::ShieldBashArmorReduction,
            created_at_round: 1,
            created_by_player_id: pid.clone(),
        });
        s_bs.active_modifiers.push(ActiveModifier {
            id: ModifierId::from(TEST_MOD_DEFEAT_IF_BLOCKED),
            source: ModifierSource::Card {
                card_id: CardId::from(CARD_BURNING_SHIELD),
                player_id: pid.clone(),
            },
            duration: ModifierDuration::Combat,
            scope: ModifierScope::AllEnemies,
            effect: ModifierEffect::DefeatIfBlocked,
            created_at_round: 1,
            created_by_player_id: pid.clone(),
        });
        s_bs.players[0].combat_accumulator.block = 6;
        s_bs.players[0].combat_accumulator.block_elements.ice = 6; // excess = 3 over 3 Fire
        apply(
            &mut s_bs,
            &mut u,
            LegalAction::DeclareBlock {
                enemy_instance_id: CombatInstanceId::from(VOLKARE_COMBAT_INSTANCE_ID),
                attack_index: 0,
            },
        );
        assert!(s_bs.combat.as_ref().unwrap().enemies[1].is_blocked);
        assert!(
            !s_bs.combat.as_ref().unwrap().enemies[1].is_defeated,
            "Burning Shield (Destroy) must not defeat Volkare"
        );
        assert!(
            !s_bs.active_modifiers.iter().any(|m| matches!(
                m.effect,
                ModifierEffect::EnemyStat {
                    stat: EnemyStat::Armor,
                    ..
                }
            )),
            "Shield Bash must not push an armor modifier onto Volkare"
        );
        // End Block phase: DefeatIfBlocked must also NOT defeat Volkare (combat collapses cleanly
        // because the troop was already defeated and Volkare's attack is blocked).
        let fame_before_end = s_bs.players[0].fame;
        apply(&mut s_bs, &mut u, LegalAction::EndCombatPhase);
        assert!(s_bs.combat.is_none(), "Won Volkare Block phase must collapse on EndCombatPhase");
        assert_eq!(
            s_bs.players[0].fame, fame_before_end,
            "DefeatIfBlocked must not defeat Volkare or award extra fame"
        );
        assert_eq!(
            s_bs.completed_combat.as_ref().unwrap().enemies_defeated,
            1,
            "DefeatIfBlocked must not count Volkare among defeated enemies"
        );

        // Burning Shield (Attack mode) IS a player self-buff and still grants Fire Attack when blocking Volkare!
        let mut s_ba = make_only_volkare_standing(CombatPhase::Block, ManaColor::Red);
        let pid = s_ba.players[0].id.clone();
        s_ba.active_modifiers.push(ActiveModifier {
            id: ModifierId::from(TEST_MOD_BS_ATTACK),
            source: ModifierSource::Card {
                card_id: CardId::from(CARD_BURNING_SHIELD),
                player_id: pid.clone(),
            },
            duration: ModifierDuration::Combat,
            scope: ModifierScope::SelfScope,
            effect: ModifierEffect::BurningShieldActive {
                mode: BurningShieldMode::Attack,
                block_value: 2,
                attack_value: 4,
            },
            created_at_round: 1,
            created_by_player_id: pid,
        });
        s_ba.players[0].combat_accumulator.block = 3;
        s_ba.players[0].combat_accumulator.block_elements.ice = 3;
        apply(
            &mut s_ba,
            &mut u,
            LegalAction::DeclareBlock {
                enemy_instance_id: CombatInstanceId::from(VOLKARE_COMBAT_INSTANCE_ID),
                attack_index: 0,
            },
        );
        assert_eq!(s_ba.players[0].combat_accumulator.attack.normal_elements.fire, 4);

        // ScalingFactor::PerEnemy excludes VolkarePersonal (1 troop alive + Volkare -> count == 1).
        let mut s_scale = setup_volkare_state(
            25,
            vec![hex_enemy(ENEMY_PROWLERS, 1, EnemyColor::Green, true)],
            volkare_coord,
        );
        execute_enter_volkare_combat(
            &mut s_scale,
            0,
            VolkareCombatOptions {
                troop_token_ids: vec![token_id(ENEMY_PROWLERS, 1)],
                pre_rolled_die: Some(ManaColor::Red),
                units_allowed: true,
                ..VolkareCombatOptions::default()
            },
        )
        .unwrap();
        let mut q = EffectQueue::new();
        q.push(
            CardEffect::Scaling {
                factor: ScalingFactor::PerEnemy,
                base_effect: Box::new(CardEffect::GainBlock {
                    amount: 0,
                    element: Element::Physical,
                }),
                bonus_per_count: Some(2),
                maximum: None,
            },
            None,
        );
        let _ = q.drain(&mut s_scale, 0);
        assert_eq!(
            s_scale.players[0].combat_accumulator.block, 2,
            "ScalingFactor::PerEnemy must count only the 1 troop and exclude VolkarePersonal"
        );

        // Flame Wave powered in Volkare combat: 2 troops + VolkarePersonal -> N = 2 -> 9 Fire Attack / 11 Fire Block.
        // (Using 2 troops distinguishes PerEnemy scaling from the old hardcoded 7/9 values.)
        let mut s_fw = setup_volkare_state(
            26,
            vec![
                hex_enemy(ENEMY_PROWLERS, 1, EnemyColor::Green, true),
                hex_enemy(ENEMY_PROWLERS, 2, EnemyColor::Green, true),
            ],
            volkare_coord,
        );
        execute_enter_volkare_combat(
            &mut s_fw,
            0,
            VolkareCombatOptions {
                troop_token_ids: vec![token_id(ENEMY_PROWLERS, 1), token_id(ENEMY_PROWLERS, 2)],
                pre_rolled_die: Some(ManaColor::Red),
                units_allowed: true,
                ..VolkareCombatOptions::default()
            },
        )
        .unwrap();
        s_fw.time_of_day = TimeOfDay::Night;
        s_fw.combat.as_mut().unwrap().phase = CombatPhase::Attack;
        s_fw.source.dice.clear();
        s_fw.players[0].hand = vec![CardId::from(CARD_FLAME_WALL)];
        s_fw.players[0].pure_mana.push(mk_types::state::ManaToken {
            color: ManaColor::Red,
            source: mk_types::state::ManaTokenSource::Effect,
            cannot_power_spells: false,
        });
        s_fw.players[0].pure_mana.push(mk_types::state::ManaToken {
            color: ManaColor::Black,
            source: mk_types::state::ManaTokenSource::Effect,
            cannot_power_spells: false,
        });
        let mut undo_fw = UndoStack::new();
        let epoch = s_fw.action_epoch;
        apply_legal_action(
            &mut s_fw,
            &mut undo_fw,
            0,
            &LegalAction::PlayCardPowered {
                hand_index: 0,
                card_id: CardId::from(CARD_FLAME_WALL),
                mana_color: Some(mk_types::enums::BasicManaColor::Red),
            },
            epoch,
        )
        .unwrap();
        match s_fw.players[0].pending.active.as_ref() {
            Some(mk_types::pending::ActivePending::Choice(choice)) => {
                assert!(matches!(
                    choice.options.as_slice(),
                    [
                        CardEffect::GainAttack {
                            amount: 9,
                            combat_type: CombatType::Melee,
                            element: Element::Fire,
                        },
                        CardEffect::GainBlock {
                            amount: 11,
                            element: Element::Fire,
                        },
                    ]
                ));
            }
            other => panic!("Expected scaled Flame Wave choice, got {other:?}"),
        }
    }
}

// =============================================================================
// 5. Ranged/Siege wipeout short-circuit & undo checkpoint
// =============================================================================

#[test]
fn volkare_ranged_siege_wipeout_ends_combat_and_skips_volkare_attack() {
    let volkare_coord = HexCoord::new(1, 0);
    let t0 = token_id(ENEMY_PROWLERS, 1);
    let t1 = token_id(ENEMY_PROWLERS, 2);
    let mut state = setup_volkare_state(
        31,
        vec![
            hex_enemy(ENEMY_PROWLERS, 1, EnemyColor::Green, true),
            hex_enemy(ENEMY_PROWLERS, 2, EnemyColor::Green, true),
        ],
        volkare_coord,
    );
    execute_enter_volkare_combat(
        &mut state,
        0,
        VolkareCombatOptions {
            troop_token_ids: vec![t0.clone(), t1.clone()],
            pre_rolled_die: Some(ManaColor::Green), // 4 Phys Brutal + Poison — must be skipped!
            combat_hex_coord: Some(volkare_coord),
            units_allowed: true,
            ..VolkareCombatOptions::default()
        },
    )
    .unwrap();

    let mut undo = UndoStack::new();
    // Defeat both troops in RangedSiege (armor 3 + 3 = 6).
    state.players[0].combat_accumulator.attack.ranged = 6;
    state.players[0].combat_accumulator.attack.ranged_elements.physical = 6;
    apply(&mut state, &mut undo, LegalAction::SubsetSelect { index: 0 });
    apply(&mut state, &mut undo, LegalAction::SubsetSelect { index: 1 });
    apply(&mut state, &mut undo, LegalAction::ResolveAttack);
    assert!(undo.can_undo(), "Undo should be available before exiting RangedSiege");

    // End RangedSiege -> skips Volkare's attack, ends combat immediately, and sets irreversible checkpoint!
    let events = apply(&mut state, &mut undo, LegalAction::EndCombatPhase);
    assert!(state.combat.is_none(), "Combat must end immediately after RangedSiege wipeout");
    assert!(
        !undo.can_undo(),
        "Undo must be cleared (Checkpoint) so player cannot undo past completed Volkare defeat"
    );
    let legal_after = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(!legal_after.actions.contains(&LegalAction::Undo));

    // Hero took 0 wounds, Volkare defeated and removed from map, tokens discarded.
    assert_eq!(state.players[0].wounds_received_this_turn.hand, 0);
    let volkare = state.volkare.as_ref().unwrap();
    assert!(volkare.is_defeated);
    assert_eq!(volkare.position, None);
    assert!(volkare.army.as_ref().unwrap().is_defeated());
    assert!(state.enemy_tokens.green_discard.contains(&t0));
    assert!(state.enemy_tokens.green_discard.contains(&t1));

    // CompletedCombat records victory and exact VolkareCombatOutcome, and CombatEnded event fired.
    let completed = state
        .completed_combat
        .as_ref()
        .expect("completed_combat must be retained after EndCombatPhase");
    assert!(completed.victory);
    assert_eq!(completed.enemies_defeated, 2);
    assert_eq!(
        completed.volkare_outcome,
        Some(VolkareCombatOutcome {
            troops_defeated: vec![(t0, EnemyColor::Green), (t1, EnemyColor::Green)],
            all_troops_in_combat_defeated: true,
            volkare_army_defeated: true,
        })
    );
    assert!(events.iter().any(|e| matches!(
        e,
        GameEvent::CombatEnded {
            victory: Some(true),
            enemies_defeated: Some(2),
            ..
        }
    )));
}

#[test]
fn volkare_ranged_siege_wipeout_with_surviving_provoked_rampager_cancels_volkare_and_runs_block() {
    let volkare_coord = HexCoord::new(1, 0);
    let ramp_coord = HexCoord::new(0, 1);
    let troop_tok = token_id(ENEMY_PROWLERS, 1);
    let ramp_tok = token_id(ENEMY_PROWLERS, 2);

    let mut state = setup_volkare_state(
        32,
        vec![hex_enemy(ENEMY_PROWLERS, 1, EnemyColor::Green, true)],
        volkare_coord,
    );
    insert_hex(&mut state, ramp_coord, None);
    {
        let h = state.map.hexes.get_mut(&ramp_coord.key()).unwrap();
        h.rampaging_enemies.push(RampagingEnemyType::OrcMarauder);
        h.enemies.push(hex_enemy(ENEMY_PROWLERS, 2, EnemyColor::Green, true));
    }

    execute_enter_volkare_combat(
        &mut state,
        0,
        VolkareCombatOptions {
            troop_token_ids: vec![troop_tok.clone()],
            provoked_entries: vec![CombatEnemyEntry::map_token(ramp_coord, ramp_tok.clone(), false)],
            pre_rolled_die: Some(ManaColor::Red), // 3 Fire
            assault_origin: Some(HexCoord::new(0, 0)),
            combat_hex_coord: Some(volkare_coord),
            units_allowed: true,
            ..VolkareCombatOptions::default()
        },
    )
    .unwrap();

    let mut undo = UndoStack::new();
    // Kill ONLY the Volkare troop in RangedSiege; leave the provoked rampager alive!
    state.players[0].combat_accumulator.attack.ranged = 3;
    state.players[0].combat_accumulator.attack.ranged_elements.physical = 3;
    declare_and_resolve_single(&mut state, &mut undo, 0);
    assert!(state.combat.as_ref().unwrap().all_volkare_troops_defeated());
    assert!(!state.combat.as_ref().unwrap().enemies[1].is_defeated);

    // End RangedSiege -> must enter Block (NOT end combat early) with Volkare's attack cancelled.
    apply(&mut state, &mut undo, LegalAction::EndCombatPhase);
    let combat = state
        .combat
        .as_ref()
        .expect("Combat must continue into Block for surviving provoked rampager");
    assert_eq!(combat.phase, CombatPhase::Block);
    assert_eq!(
        combat.enemies[2].attacks_cancelled,
        vec![true],
        "Volkare's personal attack must be cancelled once all Volkare troops are defeated"
    );

    // Give 4 Ice block (sufficient for BOTH provoked Prowlers' 4 Physical AND Volkare's 3 Fire)
    // so Block enumeration truly proves `attacks_cancelled` excludes Volkare while offering the rampager.
    state.players[0].combat_accumulator.block = 4;
    state.players[0].combat_accumulator.block_elements.ice = 4;
    let legal = enumerate_legal_actions(&state, 0);
    assert!(
        legal.actions.contains(&LegalAction::DeclareBlock {
            enemy_instance_id: CombatInstanceId::from(TEST_ENEMY_1),
            attack_index: 0,
        }),
        "Surviving provoked rampager must be offered for blocking"
    );
    assert!(
        !legal.actions.contains(&LegalAction::DeclareBlock {
            enemy_instance_id: CombatInstanceId::from(VOLKARE_COMBAT_INSTANCE_ID),
            attack_index: 0,
        }),
        "Cancelled Volkare attack must not be offered for blocking even with sufficient Ice block"
    );

    // Also verify engine-computed `is_combat_won` projection on Ranged/Siege wipeout + powered
    // Disintegrate defeating the surviving provoked Prowler during Block: Volkare's personal attack
    // is cancelled (`is_blocked == false`), so `is_combat_won` flips from false -> true.
    {
        let mut disintegrate_state = state.clone();
        assert!(
            !to_client_state(&disintegrate_state, &disintegrate_state.players[0].id)
                .combat
                .as_ref()
                .unwrap()
                .is_combat_won,
            "is_combat_won must be false while the provoked Prowler is still alive"
        );
        disintegrate_state.source.dice.clear();
        disintegrate_state.players[0].hand = vec![CardId::from(CARD_DEMOLISH)];
        add_mana_token(&mut disintegrate_state, ManaColor::Red);
        add_mana_token(&mut disintegrate_state, ManaColor::Black);
        let mut du = UndoStack::new();
        apply(
            &mut disintegrate_state,
            &mut du,
            LegalAction::PlayCardPowered {
                hand_index: 0,
                card_id: CardId::from(CARD_DEMOLISH),
                mana_color: None,
            },
        );
        assert!(disintegrate_state.players[0].pending.active.is_none());
        assert!(
            disintegrate_state.combat.as_ref().unwrap().enemies[1].is_defeated,
            "Powered Disintegrate must auto-target and defeat the surviving provoked Prowler"
        );
        let client_after = to_client_state(&disintegrate_state, &disintegrate_state.players[0].id);
        let client_combat = client_after.combat.as_ref().unwrap();
        let client_volkare = client_combat
            .enemies
            .iter()
            .find(|e| e.is_volkare)
            .expect("Volkare must remain in client combat state");
        assert!(!client_volkare.is_blocked);
        assert!(
            client_combat.is_combat_won,
            "Client combat projection must report is_combat_won=true once all non-Volkare enemies are defeated and Volkare's attack is cancelled"
        );
    }

    apply(
        &mut state,
        &mut undo,
        LegalAction::DeclareBlock {
            enemy_instance_id: CombatInstanceId::from(TEST_ENEMY_1),
            attack_index: 0,
        },
    );

    // End Block -> AssignDamage: 0 wounds (Volkare cancelled, rampager blocked), all_damage_blocked_this_phase == true!
    apply(&mut state, &mut undo, LegalAction::EndCombatPhase);
    assert!(state.combat.as_ref().unwrap().all_damage_blocked_this_phase);
    assert_eq!(state.players[0].wounds_received_this_turn.hand, 0);

    // End AssignDamage -> Attack -> EndCombatPhase (leave rampager undefeated).
    apply(&mut state, &mut undo, LegalAction::EndCombatPhase);
    apply(&mut state, &mut undo, LegalAction::EndCombatPhase);
    assert!(state.combat.is_none());
    assert!(state.volkare.as_ref().unwrap().is_defeated);
    assert_eq!(state.volkare.as_ref().unwrap().position, None);
    assert_eq!(
        state.map.hexes[&ramp_coord.key()].enemies.len(),
        1,
        "Undefeated provoked rampager remains on its hex"
    );
    assert_eq!(
        state.completed_combat.as_ref().unwrap().volkare_outcome,
        Some(VolkareCombatOutcome {
            troops_defeated: vec![(troop_tok, EnemyColor::Green)],
            all_troops_in_combat_defeated: true,
            volkare_army_defeated: true,
        })
    );
}

// =============================================================================
// 6. Full 4-phase combat integration + non-conquest of site on combat hex
// =============================================================================

#[test]
fn volkare_full_four_phase_combat_integration() {
    let volkare_coord = HexCoord::new(1, 0);
    let t0 = token_id(ENEMY_PROWLERS, 1); // armor 3, attack 4 Phys
    let t1 = token_id(ENEMY_DIGGERS, 1); // armor 3, attack 3 Phys, Fortified

    let mut state = setup_volkare_state(
        41,
        vec![
            hex_enemy(ENEMY_PROWLERS, 1, EnemyColor::Green, false),
            hex_enemy(ENEMY_DIGGERS, 1, EnemyColor::Green, false),
        ],
        volkare_coord,
    );
    // Place an unconquered Keep on Volkare's hex to confirm Volkare combat NEVER conquers sites.
    insert_hex(
        &mut state,
        volkare_coord,
        Some(Site {
            site_type: SiteType::Keep,
            owner: None,
            is_conquered: false,
            is_burned: false,
            is_secret: false,
            city_color: None,
            mine_color: None,
            deep_mine_colors: None,
        }),
    );
    state.players[0].armor = 3;

    let die = execute_enter_volkare_combat(
        &mut state,
        0,
        VolkareCombatOptions {
            troop_token_ids: vec![t0.clone(), t1.clone()],
            pre_rolled_die: Some(ManaColor::Red), // 3 Fire
            is_at_fortified_site: false,
            combat_hex_coord: Some(volkare_coord),
            units_allowed: true,
            ..VolkareCombatOptions::default()
        },
    )
    .unwrap();
    assert_eq!(die, ManaColor::Red);
    let mut undo = UndoStack::new();

    // Phase 1 (RangedSiege): eliminate troop 0 (Prowlers) with Ranged 3.
    state.players[0].combat_accumulator.attack.ranged = 3;
    state.players[0].combat_accumulator.attack.ranged_elements.physical = 3;
    declare_and_resolve_single(&mut state, &mut undo, 0);
    assert!(state.combat.as_ref().unwrap().enemies[0].is_defeated);
    apply(&mut state, &mut undo, LegalAction::EndCombatPhase);
    assert_eq!(state.combat.as_ref().unwrap().phase, CombatPhase::Block);

    // Phase 2 (Block): verify arbitrary order — both troop 1 (Diggers) and Volkare are blockable;
    // block Volkare FIRST with 3 Ice, leave troop 1 unblocked.
    state.players[0].combat_accumulator.block = 3;
    state.players[0].combat_accumulator.block_elements.ice = 3;
    let legal_block = enumerate_legal_actions(&state, 0);
    assert!(legal_block.actions.contains(&LegalAction::DeclareBlock {
        enemy_instance_id: CombatInstanceId::from(TEST_ENEMY_1),
        attack_index: 0,
    }));
    assert!(legal_block.actions.contains(&LegalAction::DeclareBlock {
        enemy_instance_id: CombatInstanceId::from(VOLKARE_COMBAT_INSTANCE_ID),
        attack_index: 0,
    }));
    apply(
        &mut state,
        &mut undo,
        LegalAction::DeclareBlock {
            enemy_instance_id: CombatInstanceId::from(VOLKARE_COMBAT_INSTANCE_ID),
            attack_index: 0,
        },
    );
    assert!(state.combat.as_ref().unwrap().enemies[2].is_blocked);

    // Phase 3 (AssignDamage): ending Block auto-assigns unblocked troop 1's 3 Phys damage -> 1 wound (armor 3).
    apply(&mut state, &mut undo, LegalAction::EndCombatPhase);
    assert_eq!(state.combat.as_ref().unwrap().phase, CombatPhase::AssignDamage);
    assert_eq!(state.players[0].wounds_received_this_turn.hand, 1);

    // Phase 4 (Attack): defeat troop 1 (Diggers, armor 3) with Melee 3, then end combat.
    apply(&mut state, &mut undo, LegalAction::EndCombatPhase);
    assert_eq!(state.combat.as_ref().unwrap().phase, CombatPhase::Attack);
    state.players[0].combat_accumulator.attack.normal = 3;
    state.players[0].combat_accumulator.attack.normal_elements.physical = 3;
    declare_and_resolve_single(&mut state, &mut undo, 0);
    assert!(state.combat.as_ref().unwrap().enemies[1].is_defeated);

    apply(&mut state, &mut undo, LegalAction::EndCombatPhase);
    assert!(state.combat.is_none());

    // All tokens removed from Volkare's army, Volkare marked defeated and removed from map, Keep unconquered!
    let volkare = state.volkare.as_ref().unwrap();
    assert!(volkare.is_defeated);
    assert_eq!(volkare.position, None);
    assert!(volkare.army.as_ref().unwrap().is_defeated());
    assert!(state.enemy_tokens.green_discard.contains(&t0));
    assert!(state.enemy_tokens.green_discard.contains(&t1));

    let keep_hex = &state.map.hexes[&volkare_coord.key()];
    let keep = keep_hex.site.as_ref().unwrap();
    assert!(!keep.is_conquered, "Volkare combat must never conquer a site on combat_hex_coord");
    assert_eq!(keep.owner, None);
    assert!(keep_hex.shield_tokens.is_empty());

    let completed = state.completed_combat.as_ref().unwrap();
    assert!(completed.victory);
    assert_eq!(completed.enemies_defeated, 2);
    assert_eq!(
        completed.volkare_outcome,
        Some(VolkareCombatOutcome {
            troops_defeated: vec![(t0, EnemyColor::Green), (t1, EnemyColor::Green)],
            all_troops_in_combat_defeated: true,
            volkare_army_defeated: true,
        })
    );
}

// =============================================================================
// 7. Partial defeat withdrawal on open Plains & sequential coop legs (#490/#491)
// =============================================================================

#[test]
fn volkare_partial_defeat_withdraws_on_open_plains_and_supports_sequential_coop_legs() {
    let origin = HexCoord::new(0, 0);
    let volkare_coord = HexCoord::new(1, 0);
    let t0 = token_id(ENEMY_PROWLERS, 1);
    let t1 = token_id(ENEMY_PROWLERS, 2);
    let t2 = token_id(ENEMY_DIGGERS, 1);

    let mut state = setup_volkare_state(
        51,
        vec![
            hex_enemy(ENEMY_PROWLERS, 1, EnemyColor::Green, true),
            hex_enemy(ENEMY_PROWLERS, 2, EnemyColor::Green, true),
            hex_enemy(ENEMY_DIGGERS, 1, EnemyColor::Green, true),
        ],
        volkare_coord,
    );
    insert_hex(&mut state, origin, None);
    insert_hex(
        &mut state,
        volkare_coord,
        Some(Site {
            site_type: SiteType::VolkaresCamp,
            owner: None,
            is_conquered: false,
            is_burned: false,
            is_secret: false,
            city_color: None,
            mine_color: None,
            deep_mine_colors: None,
        }),
    );
    state.players[0].position = Some(volkare_coord);

    // Part A: Failed #490 assault on open Plains (is_at_fortified_site == false, assault_origin == Some(origin)).
    execute_enter_volkare_combat(
        &mut state,
        0,
        VolkareCombatOptions {
            troop_token_ids: vec![t0.clone(), t1.clone(), t2.clone()],
            pre_rolled_die: Some(ManaColor::Blue),
            is_at_fortified_site: false,
            assault_origin: Some(origin),
            combat_hex_coord: Some(volkare_coord),
            units_allowed: true,
            ..VolkareCombatOptions::default()
        },
    )
    .unwrap();
    let mut undo = UndoStack::new();
    // Defeat only t0 in RangedSiege, then skip through Block/AssignDamage/Attack without defeating t1 or t2.
    state.players[0].combat_accumulator.attack.ranged = 3;
    state.players[0].combat_accumulator.attack.ranged_elements.physical = 3;
    declare_and_resolve_single(&mut state, &mut undo, 0);
    apply(&mut state, &mut undo, LegalAction::EndCombatPhase); // -> Block
    apply(&mut state, &mut undo, LegalAction::EndCombatPhase); // -> AssignDamage (auto-assign)
    apply(&mut state, &mut undo, LegalAction::EndCombatPhase); // -> Attack
    apply(&mut state, &mut undo, LegalAction::EndCombatPhase); // -> End combat

    assert!(state.combat.is_none());
    assert_eq!(
        state.players[0].position,
        Some(origin),
        "Failed Volkare assault must withdraw to assault_origin even when is_at_fortified_site == false"
    );
    assert!(!state.volkare.as_ref().unwrap().is_defeated);
    assert_eq!(state.volkare.as_ref().unwrap().position, Some(volkare_coord));
    assert_eq!(
        state.volkare.as_ref().unwrap().army.as_ref().unwrap().remaining_count(),
        2,
        "Defeated troop t0 must be permanently removed while t1 and t2 remain"
    );
    assert!(state.enemy_tokens.green_discard.contains(&t0));
    assert!(!state.map.hexes[&volkare_coord.key()].site.as_ref().unwrap().is_conquered);
    assert_eq!(
        state.completed_combat.as_ref().unwrap().volkare_outcome,
        Some(VolkareCombatOutcome {
            troops_defeated: vec![(t0, EnemyColor::Green)],
            all_troops_in_combat_defeated: false,
            volkare_army_defeated: false,
        })
    );

    // Part B: Sequential #491 coop legs sharing pre_rolled_die = Blue.
    // Leg 1: fight ONLY t1, defeat it -> all_troops_in_combat_defeated == true, volkare_army_defeated == false.
    state.players[0].position = Some(volkare_coord);
    execute_enter_volkare_combat(
        &mut state,
        0,
        VolkareCombatOptions {
            troop_token_ids: vec![t1.clone()],
            pre_rolled_die: Some(ManaColor::Blue),
            assault_origin: Some(origin),
            combat_hex_coord: Some(volkare_coord),
            units_allowed: true,
            ..VolkareCombatOptions::default()
        },
    )
    .unwrap();
    assert!(
        state.completed_combat.is_none(),
        "Entering a new combat clears prior completed_combat"
    );
    state.players[0].combat_accumulator.attack.ranged = 3;
    state.players[0].combat_accumulator.attack.ranged_elements.physical = 3;
    declare_and_resolve_single(&mut state, &mut undo, 0);
    apply(&mut state, &mut undo, LegalAction::EndCombatPhase); // RangedSiege wipeout of leg 1

    assert!(state.combat.is_none());
    assert_eq!(
        state.players[0].position,
        Some(volkare_coord),
        "Winning a coop leg must not withdraw the player"
    );
    assert!(!state.volkare.as_ref().unwrap().is_defeated);
    assert_eq!(
        state.volkare.as_ref().unwrap().army.as_ref().unwrap().remaining_count(),
        1
    );
    assert_eq!(
        state.completed_combat.as_ref().unwrap().volkare_outcome,
        Some(VolkareCombatOutcome {
            troops_defeated: vec![(t1, EnemyColor::Green)],
            all_troops_in_combat_defeated: true,
            volkare_army_defeated: false,
        })
    );

    // Leg 2: fight final remaining troop t2, defeat it -> volkare_army_defeated == true, Volkare removed from map!
    execute_enter_volkare_combat(
        &mut state,
        0,
        VolkareCombatOptions {
            troop_token_ids: vec![t2.clone()],
            pre_rolled_die: Some(ManaColor::Blue),
            assault_origin: Some(origin),
            combat_hex_coord: Some(volkare_coord),
            units_allowed: true,
            ..VolkareCombatOptions::default()
        },
    )
    .unwrap();
    state.players[0].combat_accumulator.attack.siege = 3;
    state.players[0].combat_accumulator.attack.siege_elements.physical = 3;
    declare_and_resolve_single(&mut state, &mut undo, 0);
    apply(&mut state, &mut undo, LegalAction::EndCombatPhase);

    assert!(state.volkare.as_ref().unwrap().is_defeated);
    assert_eq!(state.volkare.as_ref().unwrap().position, None);
    assert!(state.volkare.as_ref().unwrap().army.as_ref().unwrap().is_defeated());
    assert_eq!(
        state.completed_combat.as_ref().unwrap().volkare_outcome,
        Some(VolkareCombatOutcome {
            troops_defeated: vec![(t2, EnemyColor::Green)],
            all_troops_in_combat_defeated: true,
            volkare_army_defeated: true,
        })
    );
}

// =============================================================================
// 8. Combat oracle / combat_search & enemy_definition sanity
// =============================================================================

#[test]
fn volkare_combat_works_with_combat_search_and_enemy_definition() {
    let volkare_coord = HexCoord::new(1, 0);
    let mut state = setup_volkare_state(
        61,
        vec![hex_enemy(ENEMY_PROWLERS, 1, EnemyColor::Green, true)],
        volkare_coord,
    );
    execute_enter_volkare_combat(
        &mut state,
        0,
        VolkareCombatOptions {
            troop_token_ids: vec![token_id(ENEMY_PROWLERS, 1)],
            pre_rolled_die: Some(ManaColor::Red),
            units_allowed: true,
            ..VolkareCombatOptions::default()
        },
    )
    .unwrap();
    let volkare_enemy = state.combat.as_ref().unwrap().enemies.last().unwrap();
    let def = combat_resolution::enemy_definition(volkare_enemy)
        .expect("enemy_definition must resolve VolkarePersonal");
    assert_eq!(def.id, ENEMY_VOLKARE);
    assert_eq!(def.attack, 3);
    assert_eq!(def.attack_element, Element::Fire);

    // Running combat_search over a Volkare combat must succeed and produce a winning plan.
    state.players[0].combat_accumulator.attack.ranged = 3;
    state.players[0].combat_accumulator.attack.ranged_elements.physical = 3;
    let result = search_combat(
        &state,
        &CombatSearchConfig {
            node_limit: 500,
            seed_rollouts: 2,
            ..CombatSearchConfig::default()
        },
    );
    assert!(!result.actions.is_empty(), "combat_search should find winning sequence");
    assert_eq!(result.fame_gained, 2);
    assert_eq!(result.wounds_taken, 0);

    // Replay the returned actions on a copy and close out any trailing EndCombatPhase to verify victory.
    let mut replayed = state.clone();
    let mut replay_undo = UndoStack::new();
    for action in &result.actions {
        let epoch = replayed.action_epoch;
        apply_legal_action(&mut replayed, &mut replay_undo, 0, action, epoch)
            .expect("replayed combat_search action must succeed");
    }
    while replayed.combat.is_some() {
        let epoch = replayed.action_epoch;
        apply_legal_action(
            &mut replayed,
            &mut replay_undo,
            0,
            &LegalAction::EndCombatPhase,
            epoch,
        )
        .expect("trailing EndCombatPhase must close Volkare combat");
    }
    let completed = replayed
        .completed_combat
        .as_ref()
        .expect("completed_combat must be populated after replaying combat_search plan");
    assert!(completed.victory, "replayed combat_search plan must win Volkare combat");
    assert_eq!(completed.fame_gained, 2);
    assert!(
        completed
            .volkare_outcome
            .as_ref()
            .expect("volkare_outcome must be present")
            .volkare_army_defeated
    );
}

#[test]
fn volkare_combat_search_does_not_skip_unblocked_volkare_in_block_phase() {
    let volkare_coord = HexCoord::new(1, 0);
    // Case 1: Troop already defeated in Block phase, player has 3 Ice block -> search must
    // block Volkare's Red die (3 Fire + Brutal + Assassination) instead of returning empty actions.
    let mut blockable = setup_volkare_state(
        62,
        vec![hex_enemy(ENEMY_PROWLERS, 1, EnemyColor::Green, true)],
        volkare_coord,
    );
    blockable.players[0].hand.clear();
    execute_enter_volkare_combat(
        &mut blockable,
        0,
        VolkareCombatOptions {
            troop_token_ids: vec![token_id(ENEMY_PROWLERS, 1)],
            pre_rolled_die: Some(ManaColor::Red),
            ..VolkareCombatOptions::default()
        },
    )
    .unwrap();
    blockable.combat.as_mut().unwrap().enemies[0].is_defeated = true;
    blockable.combat.as_mut().unwrap().phase = CombatPhase::Block;
    blockable.players[0].combat_accumulator.block = 3;
    blockable.players[0].combat_accumulator.block_elements.ice = 3;
    assert!(
        !to_client_state(&blockable, &blockable.players[0].id)
            .combat
            .as_ref()
            .unwrap()
            .is_combat_won,
        "Block phase must report is_combat_won=false while Volkare's attack is unblocked"
    );

    let block_result = search_combat(
        &blockable,
        &CombatSearchConfig {
            node_limit: 500,
            seed_rollouts: 2,
            ..CombatSearchConfig::default()
        },
    );
    let expected_block = LegalAction::DeclareBlock {
        enemy_instance_id: CombatInstanceId::from(VOLKARE_COMBAT_INSTANCE_ID),
        attack_index: 0,
    };
    assert!(
        block_result.actions.contains(&expected_block),
        "combat_search must declare block against Volkare instead of terminating early in Block: {:?}",
        block_result.actions
    );
    assert_eq!(block_result.wounds_taken, 0);
    let mut after_block = blockable.clone();
    let mut bu = UndoStack::new();
    apply(&mut after_block, &mut bu, expected_block);
    assert!(
        to_client_state(&after_block, &after_block.players[0].id)
            .combat
            .as_ref()
            .unwrap()
            .is_combat_won,
        "Block phase must report is_combat_won=true once Volkare's attack is blocked"
    );
    let end_events = apply(&mut after_block, &mut bu, LegalAction::EndCombatPhase);
    assert!(
        after_block.combat.is_none(),
        "EndCombatPhase from won Volkare Block phase must collapse directly to end_combat"
    );
    assert!(
        !end_events
            .iter()
            .any(|e| matches!(e, mk_types::events::GameEvent::CombatPhaseChanged { .. })),
        "Direct collapse from Volkare Block must not emit CombatPhaseChanged"
    );

    // Case 2: Same state with 0 block -> search must advance out of Block so auto-assigned
    // Assassination+Brutal damage (3*2=6 vs Arythea armor 2 -> 3 wounds) is charged, not 0.
    let mut unblockable = blockable.clone();
    unblockable.players[0].combat_accumulator.block = 0;
    unblockable.players[0].combat_accumulator.block_elements.ice = 0;
    let unblockable_result = search_combat(
        &unblockable,
        &CombatSearchConfig {
            node_limit: 500,
            seed_rollouts: 2,
            ..CombatSearchConfig::default()
        },
    );
    assert_eq!(
        unblockable_result.wounds_taken, 3,
        "combat_search must account for Volkare's unblocked 3*2 Brutal damage (3 wounds vs armor 2)"
    );
    assert_eq!(
        unblockable_result.actions,
        vec![LegalAction::EndCombatPhase],
        "unblockable Volkare search must advance past Block to apply Assassination damage"
    );

    // Case 3: AssignDamage phase with Black die (Brutal + Paralyze) and non-wounds in hand:
    // search must neither stop before assigning damage nor stop before Paralyze discards hand.
    let mut paralyze_state = setup_volkare_state(
        68,
        vec![hex_enemy(ENEMY_PROWLERS, 1, EnemyColor::Green, true)],
        volkare_coord,
    );
    paralyze_state.players[0].armor = 3;
    paralyze_state.players[0].hand = vec![CardId::from(CARD_MARCH), CardId::from(CARD_MARCH)];
    execute_enter_volkare_combat(
        &mut paralyze_state,
        0,
        VolkareCombatOptions {
            troop_token_ids: vec![token_id(ENEMY_PROWLERS, 1)],
            pre_rolled_die: Some(ManaColor::Black),
            ..VolkareCombatOptions::default()
        },
    )
    .unwrap();
    paralyze_state.combat.as_mut().unwrap().enemies[0].is_defeated = true;
    paralyze_state.combat.as_mut().unwrap().phase = CombatPhase::AssignDamage;
    let paralyze_result = search_combat(
        &paralyze_state,
        &CombatSearchConfig {
            node_limit: 500,
            seed_rollouts: 2,
            ..CombatSearchConfig::default()
        },
    );
    assert_eq!(
        paralyze_result.wounds_taken, 2,
        "Black die AssignDamage search must apply 3*2=6 vs armor 3 -> 2 wounds"
    );
    assert_eq!(
        paralyze_result.cards_remaining, 0,
        "Black die Paralyze must discard both non-wound March cards on EndCombatPhase"
    );
    assert!(
        paralyze_result
            .actions
            .contains(&LegalAction::AssignDamageToHero {
                enemy_index: 1,
                attack_index: 0,
            }),
        "AssignDamage search must explicitly assign Volkare's damage: {:?}",
        paralyze_result.actions
    );
    assert!(
        paralyze_result.actions.contains(&LegalAction::EndCombatPhase),
        "AssignDamage search must advance past Paralyze hand discard: {:?}",
        paralyze_result.actions
    );
}

#[test]
fn volkare_forked_lightning_choice_descriptions_exclude_volkare_and_label_done() {
    let volkare_coord = HexCoord::new(1, 0);
    let t1 = token_id(ENEMY_PROWLERS, 1);
    let t2 = token_id(ENEMY_PROWLERS, 2);
    let mut state = setup_volkare_state(
        63,
        vec![
            hex_enemy(ENEMY_PROWLERS, 1, EnemyColor::Green, true),
            hex_enemy(ENEMY_PROWLERS, 2, EnemyColor::Green, true),
        ],
        volkare_coord,
    );
    state.players[0]
        .skills
        .push(SkillId::from(SKILL_BRAEVALAR_FORKED_LIGHTNING));
    execute_enter_volkare_combat(
        &mut state,
        0,
        VolkareCombatOptions {
            troop_token_ids: vec![t1, t2],
            pre_rolled_die: Some(ManaColor::Red),
            ..VolkareCombatOptions::default()
        },
    )
    .unwrap();

    let mut undo = UndoStack::new();
    apply(
        &mut state,
        &mut undo,
        LegalAction::UseSkill {
            skill_id: SkillId::from(SKILL_BRAEVALAR_FORKED_LIGHTNING),
        },
    );
    // First target selection: 2 troops only (Volkare excluded).
    let active_1 = state.players[0]
        .pending
        .active
        .as_ref()
        .expect("Forked Lightning choice must be active");
    assert!(matches!(
        describe_pending_choice_option_semantics(active_1, &state, 0, 0),
        Some(PendingChoiceOptionSemantics::ChoiceResolution(
            ChoiceResolutionOptionSemantics::EnemyTarget {
                ref instance_id,
                enemy_id: Some(ref eid),
                action: ChoiceEnemyAction::Target,
            }
        )) if instance_id == TEST_ENEMY_0 && eid.as_str() == ENEMY_PROWLERS
    ));
    assert!(matches!(
        describe_pending_choice_option_semantics(active_1, &state, 0, 1),
        Some(PendingChoiceOptionSemantics::ChoiceResolution(
            ChoiceResolutionOptionSemantics::EnemyTarget {
                ref instance_id,
                enemy_id: Some(ref eid),
                action: ChoiceEnemyAction::Target,
            }
        )) if instance_id == TEST_ENEMY_1 && eid.as_str() == ENEMY_PROWLERS
    ));
    assert!(describe_pending_choice_option_semantics(active_1, &state, 0, 2).is_none());

    // Pick first troop -> second pick offers enemy_1 at index 0 and Done at index 1 (never volkare_0).
    apply(&mut state, &mut undo, LegalAction::ResolveChoice { choice_index: 0 });
    let active_2 = state.players[0]
        .pending
        .active
        .as_ref()
        .expect("second Forked Lightning choice must be active");
    assert!(matches!(
        describe_pending_choice_option_semantics(active_2, &state, 0, 0),
        Some(PendingChoiceOptionSemantics::ChoiceResolution(
            ChoiceResolutionOptionSemantics::EnemyTarget {
                ref instance_id,
                enemy_id: Some(ref eid),
                action: ChoiceEnemyAction::Target,
            }
        )) if instance_id == TEST_ENEMY_1 && eid.as_str() == ENEMY_PROWLERS
    ));
    assert!(matches!(
        describe_pending_choice_option_semantics(active_2, &state, 0, 1),
        Some(PendingChoiceOptionSemantics::ChoiceResolution(
            ChoiceResolutionOptionSemantics::Done
        ))
    ));
    assert!(describe_pending_choice_option_semantics(active_2, &state, 0, 2).is_none());
}

#[test]
fn volkare_ranged_wipeout_bow_fame_tracking_is_not_double_counted() {
    let volkare_coord = HexCoord::new(1, 0);
    let mut state = setup_volkare_state(
        64,
        vec![hex_enemy(ENEMY_PROWLERS, 1, EnemyColor::Green, true)],
        volkare_coord,
    );
    execute_enter_volkare_combat(
        &mut state,
        0,
        VolkareCombatOptions {
            troop_token_ids: vec![token_id(ENEMY_PROWLERS, 1)],
            pre_rolled_die: Some(ManaColor::Red),
            ..VolkareCombatOptions::default()
        },
    )
    .unwrap();
    let pre_fame = state.players[0].fame;
    let player_id = state.players[0].id.clone();
    state.active_modifiers.push(ActiveModifier {
        id: ModifierId::from(TEST_MOD_ID),
        source: ModifierSource::Card {
            card_id: CardId::from(CARD_MARCH),
            player_id: player_id.clone(),
        },
        duration: ModifierDuration::Combat,
        scope: ModifierScope::SelfScope,
        effect: ModifierEffect::BowPhaseFameTracking { fame_per_enemy: 1 },
        created_at_round: state.round,
        created_by_player_id: player_id,
    });
    state.players[0].combat_accumulator.attack.ranged = 3;
    state.players[0].combat_accumulator.attack.ranged_elements.physical = 3;

    // combat_search must also advance through EndCombatPhase so BowPhaseFameTracking is scored.
    let search_result = search_combat(
        &state,
        &CombatSearchConfig {
            node_limit: 500,
            seed_rollouts: 2,
            ..CombatSearchConfig::default()
        },
    );
    assert_eq!(
        search_result.fame_gained, 3,
        "combat_search must execute EndCombatPhase to score BowPhaseFameTracking (+1) on Volkare ranged wipeout"
    );
    assert!(
        search_result.actions.contains(&LegalAction::EndCombatPhase),
        "combat_search must include EndCombatPhase when BowPhaseFameTracking is active: {:?}",
        search_result.actions
    );

    let mut undo = UndoStack::new();
    declare_and_resolve_single(&mut state, &mut undo, 0);
    let epoch = state.action_epoch;
    let end_result = apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndCombatPhase, epoch)
        .expect("EndCombatPhase should conclude Volkare ranged wipeout");

    // Prowlers base fame = 2 + BowPhaseFameTracking (+1) = 3 total (never double-counted to 4).
    assert_eq!(state.players[0].fame, pre_fame + 3);
    assert_eq!(state.completed_combat.as_ref().unwrap().fame_gained, 3);
    let combat_ended_fame = end_result.events.iter().find_map(|event| match event {
        GameEvent::CombatEnded {
            total_fame_gained, ..
        } => *total_fame_gained,
        _ => None,
    });
    assert_eq!(
        combat_ended_fame,
        Some(3),
        "CombatEnded event must report exact fame gained without double-counting BowPhaseFameTracking"
    );
}

#[test]
fn volkare_unit_ranged_attack_respects_wall_fortification_and_overrides() {
    let volkare_coord = HexCoord::new(1, 0);
    let crossbowmen_ranged_action = LegalAction::ActivateUnit {
        unit_instance_id: UnitInstanceId::from(TEST_UNIT_CROSSBOWMEN),
        ability_index: 2,
    };

    // Subcase A: Wall-fortified Volkare combat with regular troop blocks unit RangedAttack in RangedSiege.
    let mut state = setup_volkare_state(
        65,
        vec![hex_enemy(ENEMY_PROWLERS, 1, EnemyColor::Green, true)],
        volkare_coord,
    );
    state.players[0].units.push(PlayerUnit {
        instance_id: UnitInstanceId::from(TEST_UNIT_CROSSBOWMEN),
        unit_id: UnitId::from(UNIT_UTEM_CROSSBOWMEN),
        level: 2,
        state: UnitState::Ready,
        wounded: false,
        poisoned: false,
        used_resistance_this_combat: false,
        used_ability_indices: Vec::new(),
        mana_token: None,
    });
    execute_enter_volkare_combat(
        &mut state,
        0,
        VolkareCombatOptions {
            troop_token_ids: vec![token_id(ENEMY_PROWLERS, 1)],
            pre_rolled_die: Some(ManaColor::Red),
            is_wall_fortified: true,
            ..VolkareCombatOptions::default()
        },
    )
    .unwrap();
    let legal_wall_blocked = enumerate_legal_actions(&state, 0);
    assert!(
        !legal_wall_blocked.actions.contains(&crossbowmen_ranged_action),
        "Unit RangedAttack must be blocked when all troops are wall-fortified in RangedSiege"
    );

    // Subcase B: RuleOverride::IgnoreFortification unlocks unit RangedAttack across walls.
    let player_id = state.players[0].id.clone();
    state.active_modifiers.push(ActiveModifier {
        id: ModifierId::from(TEST_MOD_ID),
        source: ModifierSource::Card {
            card_id: CardId::from(CARD_MARCH),
            player_id: player_id.clone(),
        },
        duration: ModifierDuration::Combat,
        scope: ModifierScope::SelfScope,
        effect: ModifierEffect::RuleOverride {
            rule: RuleOverride::IgnoreFortification,
        },
        created_at_round: state.round,
        created_by_player_id: player_id,
    });
    let legal_ignore_fort = enumerate_legal_actions(&state, 0);
    assert!(
        legal_ignore_fort.actions.contains(&crossbowmen_ranged_action),
        "RuleOverride::IgnoreFortification must re-enable unit RangedAttack in wall-fortified Volkare combat"
    );

    // Subcase C: At a fortified site with an Unfortified troop (Orc War Beasts), unit RangedAttack IS legal.
    let mut unfort_state = setup_volkare_state(
        66,
        vec![hex_enemy(ENEMY_ORC_WAR_BEASTS, 1, EnemyColor::Green, true)],
        volkare_coord,
    );
    unfort_state.players[0].units.push(PlayerUnit {
        instance_id: UnitInstanceId::from(TEST_UNIT_CROSSBOWMEN),
        unit_id: UnitId::from(UNIT_UTEM_CROSSBOWMEN),
        level: 2,
        state: UnitState::Ready,
        wounded: false,
        poisoned: false,
        used_resistance_this_combat: false,
        used_ability_indices: Vec::new(),
        mana_token: None,
    });
    execute_enter_volkare_combat(
        &mut unfort_state,
        0,
        VolkareCombatOptions {
            troop_token_ids: vec![token_id(ENEMY_ORC_WAR_BEASTS, 1)],
            pre_rolled_die: Some(ManaColor::Red),
            is_at_fortified_site: true,
            ..VolkareCombatOptions::default()
        },
    )
    .unwrap();
    let legal_unfort = enumerate_legal_actions(&unfort_state, 0);
    assert!(
        legal_unfort.actions.contains(&crossbowmen_ranged_action),
        "Unit RangedAttack must remain legal at a fortified site when an Unfortified troop is targetable"
    );

    // Subcase D: Fortified Volkare troop + unfortified provoked rampager:
    // before declaration Crossbowmen RangedAttack IS legal (rampager is Ranged-eligible),
    // but once the fortified troop is declared as target, Crossbowmen RangedAttack is blocked.
    let ramp_coord = HexCoord::new(0, 1);
    let troop_tok = token_id(ENEMY_PROWLERS, 1);
    let ramp_tok = token_id(ENEMY_PROWLERS, 2);
    let mut mixed_state = setup_volkare_state(
        71,
        vec![hex_enemy(ENEMY_PROWLERS, 1, EnemyColor::Green, true)],
        volkare_coord,
    );
    mixed_state.players[0].units.push(PlayerUnit {
        instance_id: UnitInstanceId::from(TEST_UNIT_CROSSBOWMEN),
        unit_id: UnitId::from(UNIT_UTEM_CROSSBOWMEN),
        level: 2,
        state: UnitState::Ready,
        wounded: false,
        poisoned: false,
        used_resistance_this_combat: false,
        used_ability_indices: Vec::new(),
        mana_token: None,
    });
    execute_enter_volkare_combat(
        &mut mixed_state,
        0,
        VolkareCombatOptions {
            troop_token_ids: vec![troop_tok],
            provoked_entries: vec![CombatEnemyEntry::map_token(ramp_coord, ramp_tok, false)],
            pre_rolled_die: Some(ManaColor::Red),
            is_at_fortified_site: true,
            ..VolkareCombatOptions::default()
        },
    )
    .unwrap();
    assert!(
        enumerate_legal_actions(&mixed_state, 0)
            .actions
            .contains(&crossbowmen_ranged_action),
        "Before target declaration, Crossbowmen RangedAttack must remain available for the unfortified provoked rampager"
    );
    // Declare the fortified Volkare troop (enemy_0, index 0 in Siege eligible list) as target.
    let mut mixed_undo = UndoStack::new();
    apply(&mut mixed_state, &mut mixed_undo, LegalAction::SubsetSelect { index: 0 });
    apply(&mut mixed_state, &mut mixed_undo, LegalAction::SubsetConfirm);
    assert_eq!(
        mixed_state.combat.as_ref().unwrap().declared_attack_targets.as_deref(),
        Some(&[CombatInstanceId::from(TEST_ENEMY_0)][..])
    );
    assert!(
        !enumerate_legal_actions(&mixed_state, 0)
            .actions
            .contains(&crossbowmen_ranged_action),
        "After declaring the fortified troop as target, Crossbowmen RangedAttack must be blocked even though an unrelated rampager is unfortified"
    );
}

#[test]
fn volkare_combat_entry_defaults_and_troop_validation_are_atomic() {
    assert!(
        VolkareCombatOptions::default().units_allowed,
        "VolkareCombatOptions::default() must allow units by default"
    );

    let volkare_coord = HexCoord::new(1, 0);
    let t1 = token_id(ENEMY_PROWLERS, 1);
    let stale_tok = token_id(ENEMY_DIGGERS, 1);
    let mut state = setup_volkare_state(
        67,
        vec![hex_enemy(ENEMY_PROWLERS, 1, EnemyColor::Green, false)],
        volkare_coord,
    );
    let pre_rng = state.rng;
    let pre_die = state.volkare.as_ref().unwrap().mana_die;

    // 1. Stale troop token not in Volkare's army must fail with zero state mutation.
    let err_stale = execute_enter_volkare_combat(
        &mut state,
        0,
        VolkareCombatOptions {
            troop_token_ids: vec![stale_tok.clone()],
            ..VolkareCombatOptions::default()
        },
    )
    .unwrap_err();
    assert_eq!(err_stale, CombatError::InvalidVolkareTroop(stale_tok));
    assert!(state.combat.is_none());
    assert_eq!(state.rng, pre_rng);
    assert_eq!(state.volkare.as_ref().unwrap().mana_die, pre_die);
    assert!(!state.volkare.as_ref().unwrap().army.as_ref().unwrap().tokens[0].is_revealed);
    assert_eq!(state.players[0].healing_points, 3);

    // 2. Duplicate troop token exceeding army multiplicity must also fail atomically.
    let err_dup = execute_enter_volkare_combat(
        &mut state,
        0,
        VolkareCombatOptions {
            troop_token_ids: vec![t1.clone(), t1.clone()],
            ..VolkareCombatOptions::default()
        },
    )
    .unwrap_err();
    assert_eq!(err_dup, CombatError::InvalidVolkareTroop(t1));
    assert!(state.combat.is_none());
    assert_eq!(state.rng, pre_rng);
    assert_eq!(state.volkare.as_ref().unwrap().mana_die, pre_die);
    assert!(!state.volkare.as_ref().unwrap().army.as_ref().unwrap().tokens[0].is_revealed);
    assert_eq!(state.players[0].healing_points, 3);
}

#[test]
fn volkare_curse_respects_wall_fortification_and_preserves_absorbed_damage() {
    let volkare_coord = HexCoord::new(1, 0);
    let use_curse = LegalAction::UseSkill {
        skill_id: SkillId::from(SKILL_KRANG_CURSE),
    };

    // 1. Curse cannot target wall-fortified Volkare troops in RangedSiege.
    let mut state = setup_volkare_state(
        69,
        vec![hex_enemy(ENEMY_PROWLERS, 1, EnemyColor::Green, true)],
        volkare_coord,
    );
    state.players[0].skills.push(SkillId::from(SKILL_KRANG_CURSE));
    execute_enter_volkare_combat(
        &mut state,
        0,
        VolkareCombatOptions {
            troop_token_ids: vec![token_id(ENEMY_PROWLERS, 1)],
            pre_rolled_die: Some(ManaColor::Red),
            is_wall_fortified: true,
            ..VolkareCombatOptions::default()
        },
    )
    .unwrap();
    let legal_wall = enumerate_legal_actions(&state, 0);
    assert!(
        !legal_wall.actions.contains(&use_curse),
        "Curse must not be offered in RangedSiege when all Volkare troops are wall-fortified"
    );
    let mut undo = UndoStack::new();
    let mut wall_attempt = state.clone();
    let wall_epoch = wall_attempt.action_epoch;
    assert!(
        apply_legal_action(&mut wall_attempt, &mut undo, 0, &use_curse, wall_epoch).is_err(),
        "Direct Curse activation must fail against wall-fortified troops in RangedSiege"
    );

    // Once IgnoreFortification is active (or after RangedSiege ends), Curse becomes legal again.
    let player_id = state.players[0].id.clone();
    state.active_modifiers.push(ActiveModifier {
        id: ModifierId::from(TEST_MOD_ID),
        source: ModifierSource::Card {
            card_id: CardId::from(CARD_MARCH),
            player_id: player_id.clone(),
        },
        duration: ModifierDuration::Combat,
        scope: ModifierScope::SelfScope,
        effect: ModifierEffect::RuleOverride {
            rule: RuleOverride::IgnoreFortification,
        },
        created_at_round: state.round,
        created_by_player_id: player_id,
    });
    let legal_unblocked = enumerate_legal_actions(&state, 0);
    assert!(
        legal_unblocked.actions.contains(&use_curse),
        "Curse must be offered once wall fortification is ignored"
    );
    apply(&mut state, &mut undo, use_curse);
    assert!(
        state.players[0].pending.has_active(),
        "Curse should enter mode selection against the unfortified troop"
    );

    // 2. Recorded attack_damage_absorbed on Volkare's personal attack is respected in client readout and hero damage.
    let mut absorb_state = setup_volkare_state(
        70,
        vec![hex_enemy(ENEMY_PROWLERS, 1, EnemyColor::Green, true)],
        volkare_coord,
    );
    absorb_state.players[0].armor = 2;
    absorb_state.players[0].hand.clear();
    execute_enter_volkare_combat(
        &mut absorb_state,
        0,
        VolkareCombatOptions {
            troop_token_ids: vec![token_id(ENEMY_PROWLERS, 1)],
            pre_rolled_die: Some(ManaColor::Red),
            ..VolkareCombatOptions::default()
        },
    )
    .unwrap();
    {
        let combat = absorb_state.combat.as_mut().unwrap();
        combat.enemies[0].is_defeated = true;
        combat.phase = CombatPhase::AssignDamage;
        combat
            .attack_damage_absorbed
            .entry(VOLKARE_COMBAT_INSTANCE_ID.to_string())
            .or_default()
            .insert(0, 2);
    }
    let client_state = to_client_state(&absorb_state, &absorb_state.players[0].id);
    assert!(
        !client_state.combat.as_ref().unwrap().is_combat_won,
        "AssignDamage must report is_combat_won=false while Volkare's damage awaits assignment"
    );
    let client_volkare = client_state
        .combat
        .as_ref()
        .unwrap()
        .enemies
        .iter()
        .find(|e| e.is_volkare)
        .expect("Volkare must appear in client combat enemies");
    let dmg = client_volkare
        .attacks_damage_remaining
        .first()
        .expect("Volkare remaining damage readout must be populated in AssignDamage");
    assert_eq!(dmg.total_damage, 6);
    assert_eq!(
        dmg.remaining_damage, 4,
        "client remaining damage must subtract recorded absorbed_damage on Volkare"
    );

    apply(
        &mut absorb_state,
        &mut undo,
        LegalAction::AssignDamageToHero {
            enemy_index: 1,
            attack_index: 0,
        },
    );
    assert!(
        to_client_state(&absorb_state, &absorb_state.players[0].id)
            .combat
            .as_ref()
            .unwrap()
            .is_combat_won,
        "AssignDamage must report is_combat_won=true once Volkare's damage has been assigned"
    );
    assert_eq!(
        absorb_state
            .players[0]
            .hand
            .iter()
            .filter(|c| c.as_str() == CARD_WOUND)
            .count(),
        2,
        "4 remaining damage vs armor 2 must deal 2 wounds (not 3 from unreduced 6)"
    );
}

#[test]
fn volkare_combat_search_handles_large_army_without_exponential_bound_blowup() {
    let volkare_coord = HexCoord::new(1, 0);
    // 32 surviving troops would overflow `1u32 << 32` (and explode exponentially at 2^31)
    // in `combat_search::upper_bound` if subset enumeration were unbounded.
    let army_tokens: Vec<HexEnemy> = (1..=32)
        .map(|copy| hex_enemy(ENEMY_PROWLERS, copy, EnemyColor::Green, true))
        .collect();
    let troop_ids: Vec<EnemyTokenId> = (1..=32)
        .map(|copy| token_id(ENEMY_PROWLERS, copy))
        .collect();
    let mut state = setup_volkare_state(72, army_tokens, volkare_coord);
    state.players[0].hand.clear();
    execute_enter_volkare_combat(
        &mut state,
        0,
        VolkareCombatOptions {
            troop_token_ids: troop_ids,
            pre_rolled_die: Some(ManaColor::Red),
            ..VolkareCombatOptions::default()
        },
    )
    .unwrap();

    let result = search_combat(
        &state,
        &CombatSearchConfig {
            node_limit: 50,
            seed_rollouts: 1,
            ..CombatSearchConfig::default()
        },
    );
    assert!(
        result.nodes_visited <= 50,
        "Large Volkare army search must stay within node_limit without overflowing upper_bound"
    );
}
