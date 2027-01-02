use mk_engine::action_pipeline::apply_legal_action;
use mk_engine::effect_queue::resolve_pending_choice;
use mk_engine::legal_actions::{enumerate_legal_actions, enumerate_legal_actions_with_undo};
use mk_engine::movement::{evaluate_move_entry, MoveBlockReason};
use mk_engine::setup::{create_solo_game, create_two_player_game};
use mk_engine::undo::UndoStack;
use mk_types::enums::{
    BasicManaColor, CombatContext, CombatPhase, Element, Hero, ManaColor, RoundPhase, Terrain,
    TimeOfDay,
};
use mk_types::hex::HexCoord;
use mk_types::ids::{CardId, CombatInstanceId, EnemyId, ModifierId, SkillId, SourceDieId};
use mk_types::legal_action::LegalAction;
use mk_types::modifier::{
    ActiveModifier, ModifierDuration, ModifierEffect, ModifierScope, ModifierSource, RuleOverride,
    TerrainOrAll,
};
use mk_types::pending::{ActivePending, ChoiceResolution};
use mk_types::state::{
    CombatEnemy, CombatState, ElementalValues, GameState, ManaToken, ManaTokenSource, SourceDie,
    StoredManaDie,
};
use mk_data::cards::{
    CARD_CHARM, CARD_MANA_BOLT, CARD_MANA_MELTDOWN, CARD_MIND_READ, CARD_OFFERING, CARD_PURE_MAGIC,
    CARD_SONG_OF_WIND, CARD_SWIFTNESS, CARD_WINGS_OF_WIND, CARD_WOUND,
};
use mk_data::enemies::{
    ENEMY_CRYSTAL_SPRITES, ENEMY_DIGGERS, ENEMY_DRAGON_SUMMONER, ENEMY_ELEMENTAL_PRIESTS,
    ENEMY_FIRE_MAGES, ENEMY_GUARDSMEN, ENEMY_HEROES, ENEMY_HYDRA, ENEMY_ICE_MAGES,
    ENEMY_LIGHTNING_DRAGON, ENEMY_MAGIC_FAMILIARS, ENEMY_ORC_STONETHROWERS, ENEMY_ORC_SUMMONERS,
    ENEMY_PROWLERS, ENEMY_SHADOW,
};
use mk_data::skills::{
    SKILL_BRAEVALAR_SECRET_WAYS, SKILL_KRANG_MANA_ENHANCEMENT, SKILL_TOVAK_MANA_OVERLOAD,
};

const ENEMY_0: &str = "enemy_0";
const ENEMY_1: &str = "enemy_1";
const ENEMY_2: &str = "enemy_2";
const MOD_BOW: &str = "bow_transform";
const MOD_COLDFIRE: &str = "altem_coldfire";
const MOD_SIEGE: &str = "altem_siege";
const MOD_DOUBLE_PHYS: &str = "double_physical";
const MOD_POSSESS_SIEGE_TEST: &str = "possess_siege_test";
const MOD_POSSESS_PENDING_TEST: &str = "possess_pending_test";
const MOD_POSSESS_SKIP_TEST: &str = "possess_skip_test";
const MOD_ALLOW_GOLD_AT_NIGHT: &str = "allow_gold_at_night";
const DIE_BLUE: &str = "die_blue";
const DIE_BLUE_STEAL: &str = "die_blue_steal";
const DIE_GOLD: &str = "die_gold";
const DIE_WHITE: &str = "die_white";

fn make_token(color: ManaColor, cannot_power_spells: bool) -> ManaToken {
    ManaToken {
        color,
        source: ManaTokenSource::Effect,
        cannot_power_spells,
    }
}

fn make_enemy(instance_id: &str, enemy_id: &str) -> CombatEnemy {
    CombatEnemy {
        instance_id: CombatInstanceId::from(instance_id),
        enemy_id: EnemyId::from(enemy_id),
        is_blocked: false,
        is_defeated: false,
        damage_assigned: false,
        is_required_for_conquest: false,
        summoned_by_instance_id: None,
        is_summoner_hidden: false,
        attacks_blocked: Vec::new(),
        attacks_damage_assigned: Vec::new(),
        attacks_cancelled: Vec::new(),
        origin: mk_types::state::CombatEnemyOrigin::default(),
    }
}

fn solo_turn_state(hand: &[&str], time_of_day: TimeOfDay) -> GameState {
    let mut state = create_solo_game(42, Hero::Arythea);
    state.round_phase = RoundPhase::PlayerTurns;
    state.time_of_day = time_of_day;
    state.source.dice.clear();
    state.players[0].hand = hand.iter().map(|id| CardId::from(*id)).collect();
    state.players[0].pure_mana.clear();
    state.players[0].crystals = Default::default();
    state
}

fn combat_block_state(hand: &[&str], enemies: Vec<CombatEnemy>) -> GameState {
    let mut state = solo_turn_state(hand, TimeOfDay::Night);
    state.combat = Some(Box::new(CombatState {
        phase: CombatPhase::Block,
        enemies,
        ..CombatState::default()
    }));
    state.players[0].pure_mana = vec![
        make_token(ManaColor::White, false),
        make_token(ManaColor::Black, false),
    ];
    state
}

fn find_powered_play(state: &GameState, card: &str) -> Option<LegalAction> {
    enumerate_legal_actions(state, 0)
        .actions
        .into_iter()
        .find(|a| matches!(a, LegalAction::PlayCardPowered { card_id, .. } if card_id.as_str() == card))
}

fn find_basic_play(state: &GameState, card: &str) -> Option<LegalAction> {
    enumerate_legal_actions(state, 0)
        .actions
        .into_iter()
        .find(|a| matches!(a, LegalAction::PlayCardBasic { card_id, .. } if card_id.as_str() == card))
}

fn apply_action(state: &mut GameState, undo: &mut UndoStack, action: &LegalAction) {
    let epoch = state.action_epoch;
    apply_legal_action(state, undo, 0, action, epoch).expect("legal action should execute");
}

fn install_self_modifier(state: &mut GameState, id: &str, effect: ModifierEffect) {
    let player_id = state.players[0].id.clone();
    state.active_modifiers.push(ActiveModifier {
        id: ModifierId::from(id),
        source: ModifierSource::Card {
            card_id: CardId::from(id),
            player_id: player_id.clone(),
        },
        duration: ModifierDuration::Combat,
        scope: ModifierScope::SelfScope,
        effect,
        created_at_round: state.round,
        created_by_player_id: player_id,
    });
}

// =========================================================================
// 1. WingsOfNight & PossessEnemy playability and execution in combat
// =========================================================================

#[test]
fn enemy_target_spells_gated_by_targetability_and_hidden_summoners_end_to_end() {
    // Only Arcane Immune enemy → neither Wings of Night nor Possess is offered.
    let state_immune = combat_block_state(&[CARD_WINGS_OF_WIND, CARD_CHARM], vec![make_enemy(ENEMY_0, ENEMY_SHADOW)]);
    assert!(find_powered_play(&state_immune, CARD_WINGS_OF_WIND).is_none());
    assert!(find_powered_play(&state_immune, CARD_CHARM).is_none());

    // Only defeated non-arcane-immune enemy → neither is offered.
    let mut defeated = make_enemy(ENEMY_0, ENEMY_ORC_STONETHROWERS);
    defeated.is_defeated = true;
    let state_defeated = combat_block_state(&[CARD_WINGS_OF_WIND, CARD_CHARM], vec![defeated]);
    assert!(find_powered_play(&state_defeated, CARD_WINGS_OF_WIND).is_none());
    assert!(find_powered_play(&state_defeated, CARD_CHARM).is_none());

    // Hidden summoner + Arcane Immune summoned monster → neither is offered.
    let mut hidden_summoner = make_enemy(ENEMY_0, ENEMY_ORC_SUMMONERS);
    hidden_summoner.is_summoner_hidden = true;
    let state_hidden_and_immune = combat_block_state(
        &[CARD_WINGS_OF_WIND, CARD_CHARM],
        vec![hidden_summoner.clone(), make_enemy(ENEMY_1, ENEMY_SHADOW)],
    );
    assert!(find_powered_play(&state_hidden_and_immune, CARD_WINGS_OF_WIND).is_none());
    assert!(find_powered_play(&state_hidden_and_immune, CARD_CHARM).is_none());

    // Hidden summoner + targetable summoned monster → Possess auto-targets only the visible monster.
    let mut state_possess = combat_block_state(
        &[CARD_CHARM],
        vec![hidden_summoner.clone(), make_enemy(ENEMY_1, ENEMY_ORC_STONETHROWERS)],
    );
    let mut undo = UndoStack::new();
    let charm_action = find_powered_play(&state_possess, CARD_CHARM).expect("Charm powered should be playable");
    apply_action(&mut state_possess, &mut undo, &charm_action);
    assert!(state_possess.players[0].pending.active.is_none(), "single visible target should auto-resolve");
    assert_eq!(state_possess.players[0].combat_accumulator.attack.normal, 0);
    assert!(state_possess.active_modifiers.iter().any(|m| {
        matches!(
            &m.effect,
            ModifierEffect::PossessPendingAttack { possessed_enemy_id, attack_amount, .. }
                if possessed_enemy_id == ENEMY_1 && *attack_amount > 0
        )
    }));
    assert!(state_possess.active_modifiers.iter().any(|m| {
        matches!(&m.effect, ModifierEffect::EnemySkipAttack)
            && matches!(&m.scope, ModifierScope::OneEnemy { enemy_id } if enemy_id == ENEMY_1)
    }));

    // Hidden summoner + targetable enemy + second Wings of Wind in hand:
    // Casting the first Wings of Night targets ENEMY_1 only; the second copy is no longer offered.
    let mut state_wings = combat_block_state(
        &[CARD_WINGS_OF_WIND, CARD_WINGS_OF_WIND],
        vec![hidden_summoner, make_enemy(ENEMY_1, ENEMY_ORC_STONETHROWERS)],
    );
    state_wings.players[0].pure_mana.push(make_token(ManaColor::White, false));
    state_wings.players[0].pure_mana.push(make_token(ManaColor::Black, false));
    let mut undo = UndoStack::new();
    let wings_action =
        find_powered_play(&state_wings, CARD_WINGS_OF_WIND).expect("first Wings of Night should be playable");
    apply_action(&mut state_wings, &mut undo, &wings_action);

    let choice_actions: Vec<LegalAction> = enumerate_legal_actions(&state_wings, 0).actions;
    assert_eq!(choice_actions, vec![LegalAction::ResolveChoice { choice_index: 0 }]);
    apply_action(&mut state_wings, &mut undo, &choice_actions[0]);
    assert!(state_wings.players[0].pending.active.is_none());
    assert!(state_wings.active_modifiers.iter().any(|m| {
        matches!(&m.effect, ModifierEffect::EnemySkipAttack)
            && matches!(&m.scope, ModifierScope::OneEnemy { enemy_id } if enemy_id == ENEMY_1)
    }));
    assert!(
        find_powered_play(&state_wings, CARD_WINGS_OF_WIND).is_none(),
        "second Wings of Night must not be offered once all targetable enemies are already skipped"
    );
}

#[test]
fn wings_of_night_phase_gating_vs_possess_enemy_end_to_end() {
    // RangedSiege & Block: Wings of Night is offered.
    for phase in [CombatPhase::RangedSiege, CombatPhase::Block] {
        let mut state = combat_block_state(
            &[CARD_WINGS_OF_WIND, CARD_CHARM],
            vec![make_enemy(ENEMY_0, ENEMY_ORC_STONETHROWERS)],
        );
        state.combat.as_mut().unwrap().phase = phase;
        assert!(
            find_powered_play(&state, CARD_WINGS_OF_WIND).is_some(),
            "Wings of Night should be playable in {:?} phase",
            phase
        );
        assert!(
            find_powered_play(&state, CARD_CHARM).is_some(),
            "Possess should be playable in {:?} phase",
            phase
        );
    }

    // Attack phase: Wings of Night is pruned, while Possess remains playable and grants melee attack.
    let mut attack_state = combat_block_state(
        &[CARD_WINGS_OF_WIND, CARD_CHARM],
        vec![make_enemy(ENEMY_0, ENEMY_ORC_STONETHROWERS)],
    );
    attack_state.combat.as_mut().unwrap().phase = CombatPhase::Attack;
    assert!(
        find_powered_play(&attack_state, CARD_WINGS_OF_WIND).is_none(),
        "Wings of Night must be pruned in Attack phase"
    );
    let possess = find_powered_play(&attack_state, CARD_CHARM)
        .expect("Possess should remain playable in Attack phase");
    let mut undo = UndoStack::new();
    apply_action(&mut attack_state, &mut undo, &possess);
    assert!(attack_state.players[0].pending.active.is_none());
    assert_eq!(
        attack_state.players[0].combat_accumulator.attack.normal, 7,
        "Possess should grant melee attack equal to target enemy's attack (7) in Attack phase"
    );
}

// =========================================================================
// 2. WingsOfNight multi-target loop (Done vs pay 1 move for 2nd target)
// =========================================================================

#[test]
fn wings_of_night_multi_target_done_and_continue_end_to_end() {
    let base_state = || {
        let mut state = combat_block_state(
            &[CARD_WINGS_OF_WIND],
            vec![
                make_enemy(ENEMY_0, ENEMY_ORC_STONETHROWERS),
                make_enemy(ENEMY_1, ENEMY_ORC_STONETHROWERS),
            ],
        );
        state.players[0].move_points = 1;
        state
    };

    // Branch A: target first enemy (cost 0), then choose Done (choice 0).
    let mut state_done = base_state();
    let mut undo = UndoStack::new();
    let cast = find_powered_play(&state_done, CARD_WINGS_OF_WIND).unwrap();
    apply_action(&mut state_done, &mut undo, &cast);
    apply_action(&mut state_done, &mut undo, &LegalAction::ResolveChoice { choice_index: 0 });
    assert_eq!(state_done.players[0].move_points, 1);

    let second_prompt = enumerate_legal_actions(&state_done, 0).actions;
    assert_eq!(
        second_prompt,
        vec![
            LegalAction::ResolveChoice { choice_index: 0 }, // Done
            LegalAction::ResolveChoice { choice_index: 1 }, // ENEMY_1 (cost 1 move)
        ]
    );
    apply_action(&mut state_done, &mut undo, &LegalAction::ResolveChoice { choice_index: 0 });
    assert!(state_done.players[0].pending.active.is_none());
    assert_eq!(state_done.players[0].move_points, 1);

    // Branch B: target first enemy (cost 0), then pay 1 move to target second enemy (choice 1).
    let mut state_both = base_state();
    let mut undo = UndoStack::new();
    let cast = find_powered_play(&state_both, CARD_WINGS_OF_WIND).unwrap();
    apply_action(&mut state_both, &mut undo, &cast);
    apply_action(&mut state_both, &mut undo, &LegalAction::ResolveChoice { choice_index: 0 });
    apply_action(&mut state_both, &mut undo, &LegalAction::ResolveChoice { choice_index: 1 });
    assert!(state_both.players[0].pending.active.is_none());
    assert_eq!(state_both.players[0].move_points, 0);
    for target in [ENEMY_0, ENEMY_1] {
        assert!(state_both.active_modifiers.iter().any(|m| {
            matches!(&m.effect, ModifierEffect::EnemySkipAttack)
                && matches!(&m.scope, ModifierScope::OneEnemy { enemy_id } if enemy_id == target)
        }));
    }
}

#[test]
fn banner_of_fear_powered_up_to_three_done_cap_and_exclusions() {
    use mk_data::cards::CARD_BANNER_OF_FEAR;

    const ENEMY_3: &str = "enemy_3";

    let skipped_by_card = |state: &GameState, target: &str, card_id: &str| {
        state.active_modifiers.iter().any(|m| {
            matches!(&m.effect, ModifierEffect::EnemySkipAttack)
                && matches!(&m.scope, ModifierScope::OneEnemy { enemy_id } if enemy_id == target)
                && matches!(&m.source, ModifierSource::Card { card_id: cid, .. } if cid.as_str() == card_id)
        })
    };

    // 1. Phase gating: rejected in Attack, offered in RangedSiege & Block.
    for phase in [CombatPhase::RangedSiege, CombatPhase::Block] {
        let mut s = combat_block_state(
            &[CARD_BANNER_OF_FEAR],
            vec![make_enemy(ENEMY_0, ENEMY_ORC_STONETHROWERS)],
        );
        s.combat.as_mut().unwrap().phase = phase;
        assert!(find_powered_play(&s, CARD_BANNER_OF_FEAR).is_some());
    }
    let mut s_attack = combat_block_state(
        &[CARD_BANNER_OF_FEAR],
        vec![make_enemy(ENEMY_0, ENEMY_ORC_STONETHROWERS)],
    );
    s_attack.combat.as_mut().unwrap().phase = CombatPhase::Attack;
    assert!(find_powered_play(&s_attack, CARD_BANNER_OF_FEAR).is_none());

    // 2. Against 4 enemies: picks 3 with 0 move cost, stops automatically after 3rd (4th still attacks).
    let four_enemies = || {
        let mut s = combat_block_state(
            &[CARD_BANNER_OF_FEAR],
            vec![
                make_enemy(ENEMY_0, ENEMY_ORC_STONETHROWERS),
                make_enemy(ENEMY_1, ENEMY_ORC_STONETHROWERS),
                make_enemy(ENEMY_2, ENEMY_ORC_STONETHROWERS),
                make_enemy(ENEMY_3, ENEMY_ORC_STONETHROWERS),
            ],
        );
        s.players[0].move_points = 0;
        s
    };

    let mut s_three = four_enemies();
    let mut undo = UndoStack::new();
    let cast = find_powered_play(&s_three, CARD_BANNER_OF_FEAR).unwrap();
    apply_action(&mut s_three, &mut undo, &cast);
    // Target 1: no Done option (4 enemies).
    assert_eq!(enumerate_legal_actions(&s_three, 0).actions.len(), 4);
    apply_action(&mut s_three, &mut undo, &LegalAction::ResolveChoice { choice_index: 0 });
    // Target 2: Done + 3 remaining.
    assert_eq!(enumerate_legal_actions(&s_three, 0).actions.len(), 4);
    apply_action(&mut s_three, &mut undo, &LegalAction::ResolveChoice { choice_index: 1 });
    // Target 3: Done + 2 remaining.
    assert_eq!(enumerate_legal_actions(&s_three, 0).actions.len(), 3);
    apply_action(&mut s_three, &mut undo, &LegalAction::ResolveChoice { choice_index: 1 });
    // Automatically stopped after 3rd target!
    assert!(s_three.players[0].pending.active.is_none());
    assert_eq!(s_three.players[0].move_points, 0);
    for target in [ENEMY_0, ENEMY_1, ENEMY_2] {
        assert!(skipped_by_card(&s_three, target, CARD_BANNER_OF_FEAR));
    }
    assert!(!skipped_by_card(&s_three, ENEMY_3, CARD_BANNER_OF_FEAR));

    // 3. Against 4 enemies: picks 1 then chooses Done (index 0); other 3 still attack.
    let mut s_early_done = four_enemies();
    let mut undo = UndoStack::new();
    let cast = find_powered_play(&s_early_done, CARD_BANNER_OF_FEAR).unwrap();
    apply_action(&mut s_early_done, &mut undo, &cast);
    apply_action(&mut s_early_done, &mut undo, &LegalAction::ResolveChoice { choice_index: 0 });
    apply_action(&mut s_early_done, &mut undo, &LegalAction::ResolveChoice { choice_index: 0 }); // Done
    assert!(s_early_done.players[0].pending.active.is_none());
    assert!(skipped_by_card(&s_early_done, ENEMY_0, CARD_BANNER_OF_FEAR));
    for target in [ENEMY_1, ENEMY_2, ENEMY_3] {
        assert!(!skipped_by_card(&s_early_done, target, CARD_BANNER_OF_FEAR));
    }

    // 4. Arcane Immune + hidden summoner + already-skipped + already-cancelled exclusions:
    //    only the single normal eligible enemy is prompted, and picking it ends immediately.
    let mut hidden_summoner = make_enemy(ENEMY_1, ENEMY_ORC_SUMMONERS);
    hidden_summoner.is_summoner_hidden = true;
    let mut cancelled = make_enemy(ENEMY_2, ENEMY_ORC_STONETHROWERS);
    cancelled.attacks_cancelled = vec![true];
    let mut s_excl = combat_block_state(
        &[CARD_BANNER_OF_FEAR],
        vec![
            make_enemy(ENEMY_0, ENEMY_SHADOW), // Arcane Immunity
            hidden_summoner,
            cancelled,
            make_enemy(ENEMY_3, ENEMY_ORC_STONETHROWERS), // Only eligible enemy
        ],
    );
    let mut undo = UndoStack::new();
    let cast = find_powered_play(&s_excl, CARD_BANNER_OF_FEAR).unwrap();
    apply_action(&mut s_excl, &mut undo, &cast);
    let first_choices = enumerate_legal_actions(&s_excl, 0).actions;
    assert_eq!(first_choices, vec![LegalAction::ResolveChoice { choice_index: 0 }]);
    apply_action(&mut s_excl, &mut undo, &first_choices[0]);
    assert!(s_excl.players[0].pending.active.is_none());
    assert!(skipped_by_card(&s_excl, ENEMY_3, CARD_BANNER_OF_FEAR));
    assert!(!skipped_by_card(&s_excl, ENEMY_0, CARD_BANNER_OF_FEAR));

    // 5. Already skipped by Wings of Night: Banner of Fear Powered is not offered.
    let mut s_won_skipped = combat_block_state(
        &[CARD_WINGS_OF_WIND, CARD_BANNER_OF_FEAR],
        vec![make_enemy(ENEMY_0, ENEMY_ORC_STONETHROWERS)],
    );
    let mut undo = UndoStack::new();
    let won = find_powered_play(&s_won_skipped, CARD_WINGS_OF_WIND).unwrap();
    apply_action(&mut s_won_skipped, &mut undo, &won);
    apply_action(&mut s_won_skipped, &mut undo, &LegalAction::ResolveChoice { choice_index: 0 });
    assert!(
        find_powered_play(&s_won_skipped, CARD_BANNER_OF_FEAR).is_none(),
        "Banner of Fear powered must not be playable when the only enemy was already skipped by Wings of Night"
    );
}

#[test]
fn resolve_summons_skips_banner_of_fear_skipped_summoner_but_not_unskipped_or_arcane_immune() {
    use mk_data::cards::CARD_BANNER_OF_FEAR;

    // 1. Orc Summoners skipped by Banner of Fear powered in RangedSiege must NOT summon at Block start.
    let mut skipped_state = combat_block_state(
        &[CARD_BANNER_OF_FEAR],
        vec![make_enemy(ENEMY_0, ENEMY_ORC_SUMMONERS)],
    );
    skipped_state.combat.as_mut().unwrap().phase = CombatPhase::RangedSiege;
    let mut undo = UndoStack::new();
    let cast = find_powered_play(&skipped_state, CARD_BANNER_OF_FEAR).unwrap();
    apply_action(&mut skipped_state, &mut undo, &cast);
    apply_action(
        &mut skipped_state,
        &mut undo,
        &LegalAction::ResolveChoice { choice_index: 0 },
    );
    assert!(
        skipped_state.players[0].pending.active.is_none(),
        "Banner of Fear powered should finish after selecting the sole summoner"
    );
    apply_action(
        &mut skipped_state,
        &mut undo,
        &LegalAction::EndCombatPhase,
    );
    let combat = skipped_state.combat.as_ref().unwrap();
    assert_eq!(combat.phase, CombatPhase::Block);
    assert!(
        !combat.enemies[0].is_summoner_hidden,
        "skipped Orc Summoners must not become hidden by summoning"
    );
    assert_eq!(
        combat.enemies.len(),
        1,
        "skipped Orc Summoners must not add summoned enemies"
    );

    // 2. Unskipped Orc Summoners still summons normally at Block start.
    let mut unskipped_state =
        combat_block_state(&[], vec![make_enemy(ENEMY_0, ENEMY_ORC_SUMMONERS)]);
    unskipped_state.combat.as_mut().unwrap().phase = CombatPhase::RangedSiege;
    let mut undo = UndoStack::new();
    apply_action(
        &mut unskipped_state,
        &mut undo,
        &LegalAction::EndCombatPhase,
    );
    let combat = unskipped_state.combat.as_ref().unwrap();
    assert_eq!(combat.phase, CombatPhase::Block);
    assert!(
        combat.enemies[0].is_summoner_hidden,
        "unskipped Orc Summoners should become hidden after summoning"
    );
    assert_eq!(
        combat.enemies.len(),
        2,
        "unskipped Orc Summoners should add 1 summoned enemy"
    );

    // 3. Arcane Immune Dragon Summoner cannot be skipped by Banner of Fear and still summons.
    let mut arcane_state =
        combat_block_state(&[CARD_BANNER_OF_FEAR], vec![make_enemy(ENEMY_0, ENEMY_DRAGON_SUMMONER)]);
    arcane_state.combat.as_mut().unwrap().phase = CombatPhase::RangedSiege;
    assert!(
        find_powered_play(&arcane_state, CARD_BANNER_OF_FEAR).is_none(),
        "Banner of Fear powered must not target Arcane Immune Dragon Summoner"
    );
    let mut undo = UndoStack::new();
    apply_action(&mut arcane_state, &mut undo, &LegalAction::EndCombatPhase);
    let combat = arcane_state.combat.as_ref().unwrap();
    assert_eq!(combat.phase, CombatPhase::Block);
    assert!(
        combat.enemies[0].is_summoner_hidden,
        "Arcane Immune Dragon Summoner must still summon at Block start"
    );
    assert_eq!(
        combat.enemies.len(),
        3,
        "Arcane Immune Dragon Summoner should summon 2 enemies"
    );
}

// =========================================================================
// 3. MindRead basic & powered end-to-end with maxed crystal color
// =========================================================================

#[test]
fn mind_read_basic_and_powered_respect_eligible_color_order_end_to_end() {
    // Basic: red maxed → all 4 choices [Red, Blue, Green, White]; index 0 overflows to Red token.
    let mut basic_state = solo_turn_state(&[CARD_MIND_READ], TimeOfDay::Day);
    basic_state.players[0].crystals.red = 3;
    basic_state.players[0].pure_mana = vec![make_token(ManaColor::White, false)];
    let mut undo = UndoStack::new();
    let play_basic = find_basic_play(&basic_state, CARD_MIND_READ).expect("Mind Read basic playable");
    apply_action(&mut basic_state, &mut undo, &play_basic);
    let choices = enumerate_legal_actions(&basic_state, 0).actions;
    assert_eq!(choices.len(), 4);
    apply_action(&mut basic_state, &mut undo, &LegalAction::ResolveChoice { choice_index: 0 });
    assert_eq!(basic_state.players[0].crystals.red, 3);
    assert_eq!(basic_state.players[0].pure_mana.len(), 1);
    assert_eq!(basic_state.players[0].pure_mana[0].color, ManaColor::Red);

    // Powered: red maxed → index 3 gains White with no overflow tokens.
    let mut powered_state = solo_turn_state(&[CARD_MIND_READ], TimeOfDay::Night);
    powered_state.players[0].crystals.red = 3;
    powered_state.players[0].pure_mana = vec![
        make_token(ManaColor::White, false),
        make_token(ManaColor::Black, false),
    ];
    let mut undo = UndoStack::new();
    let play_powered =
        find_powered_play(&powered_state, CARD_MIND_READ).expect("Mind Read powered playable");
    apply_action(&mut powered_state, &mut undo, &play_powered);
    let choices = enumerate_legal_actions(&powered_state, 0).actions;
    assert_eq!(choices.len(), 4);
    apply_action(&mut powered_state, &mut undo, &LegalAction::ResolveChoice { choice_index: 3 });
    assert_eq!(powered_state.players[0].crystals.white, 1);
    assert!(powered_state.players[0].pure_mana.is_empty());
}

// =========================================================================
// 4. ManaMeltdown (2p basic) & ManaRadiance (powered) end-to-end
// =========================================================================

#[test]
fn mana_meltdown_multiplayer_and_mana_radiance_end_to_end() {
    // Multiplayer basic: steals 1 random crystal from opponent and auto-gains it when only 1 color is lost.
    let mut mp_state = create_two_player_game(42, Hero::Arythea, Hero::Tovak);
    mp_state.round_phase = RoundPhase::PlayerTurns;
    mp_state.source.dice.clear();
    mp_state.players[0].hand = vec![CardId::from(CARD_MANA_MELTDOWN)];
    mp_state.players[0].pure_mana = vec![make_token(ManaColor::Red, false)];
    mp_state.players[0].crystals.red = 3;
    mp_state.players[0].crystals.blue = 1;
    mp_state.players[1].crystals.red = 2;
    mp_state.players[1].crystals.blue = 1;
    mp_state.players[1].crystals.green = 1;

    let mut mp_undo = UndoStack::new();
    let play_basic = enumerate_legal_actions(&mp_state, 0)
        .actions
        .into_iter()
        .find(|a| {
            matches!(
                a,
                LegalAction::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_MANA_MELTDOWN
            )
        })
        .expect("Mana Meltdown basic must be enumerable in multiplayer");
    let mp_epoch = mp_state.action_epoch;
    apply_legal_action(&mut mp_state, &mut mp_undo, 0, &play_basic, mp_epoch)
        .expect("Mana Meltdown basic must succeed");
    // Both Red token and Red crystal can pay basic cost; pick index 0 (Red token).
    if matches!(
        mp_state.players[0].pending.active,
        Some(ActivePending::Choice(ref c)) if matches!(c.resolution, ChoiceResolution::ManaSourceSelect { .. })
    ) {
        let pay_epoch = mp_state.action_epoch;
        apply_legal_action(
            &mut mp_state,
            &mut mp_undo,
            0,
            &LegalAction::ResolveChoice { choice_index: 0 },
            pay_epoch,
        )
        .expect("selecting Red token payment must succeed");
    }
    let p1_lost_red = 2 - mp_state.players[1].crystals.red;
    let p1_lost_blue = 1 - mp_state.players[1].crystals.blue;
    let p1_lost_green = 1 - mp_state.players[1].crystals.green;
    assert_eq!(p1_lost_red + p1_lost_blue + p1_lost_green, 1);
    assert_eq!(mp_state.players[0].crystals.red, 3, "caster red capped at 3");
    assert_eq!(mp_state.players[0].crystals.blue, 1 + p1_lost_blue);
    assert_eq!(mp_state.players[0].crystals.green, p1_lost_green);
    if p1_lost_red == 1 {
        assert_eq!(mp_state.players[0].pure_mana.len(), 1, "capped red overflows to token");
        assert_eq!(mp_state.players[0].pure_mana[0].color, ManaColor::Red);
    }
    assert!(!mp_undo.can_undo(), "random crystal selection must checkpoint undo");

    // Powered (Mana Radiance) end-to-end: 2 red + 1 blue crystals + red/black tokens.
    // Because both Red token and Red crystal can pay for Red, PlayCardPowered prompts
    // ManaSourceSelect first (index 0 = pay Red token + Black token), then ManaMeltdownColorSelect (4 colors).
    let mut solo = solo_turn_state(&[CARD_MANA_MELTDOWN], TimeOfDay::Night);
    solo.players[0].pure_mana = vec![
        make_token(ManaColor::Red, false),
        make_token(ManaColor::Black, false),
    ];
    solo.players[0].crystals.red = 2;
    solo.players[0].crystals.blue = 1;
    let mut undo = UndoStack::new();
    let play_radiance =
        find_powered_play(&solo, CARD_MANA_MELTDOWN).expect("Mana Radiance should be playable");
    apply_action(&mut solo, &mut undo, &play_radiance);
    assert!(matches!(
        solo.players[0].pending.active,
        Some(ActivePending::Choice(ref c)) if matches!(c.resolution, ChoiceResolution::ManaSourceSelect { .. })
    ));
    apply_action(&mut solo, &mut undo, &LegalAction::ResolveChoice { choice_index: 0 });
    assert!(matches!(
        solo.players[0].pending.active,
        Some(ActivePending::Choice(ref c)) if matches!(c.resolution, ChoiceResolution::ManaMeltdownColorSelect { .. })
    ));
    let color_choices = enumerate_legal_actions(&solo, 0).actions;
    assert_eq!(color_choices.len(), 4);
    apply_action(&mut solo, &mut undo, &LegalAction::ResolveChoice { choice_index: 0 });
    assert_eq!(solo.players[0].crystals.red, 3);
    assert_eq!(
        solo.players[0].hand.iter().filter(|c| c.as_str() == CARD_WOUND).count(),
        2
    );
    assert_eq!(solo.players[0].pure_mana.len(), 1, "capped red crystal overflows to token");
    assert_eq!(solo.players[0].pure_mana[0].color, ManaColor::Red);
}

#[test]
fn mana_meltdown_basic_multiplayer_enumerates_and_steals_one_random_crystal() {
    let mut state = create_two_player_game(42, Hero::Arythea, Hero::Tovak);
    state.round_phase = RoundPhase::PlayerTurns;
    state.source.dice.clear();
    state.players[0].hand = vec![CardId::from(CARD_MANA_MELTDOWN)];
    state.players[0].pure_mana = vec![make_token(ManaColor::Red, false)];
    state.players[1].crystals.red = 3;
    state.players[1].crystals.blue = 1;

    let legal = enumerate_legal_actions(&state, 0).actions;
    let play_basic = legal
        .into_iter()
        .find(|a| {
            matches!(
                a,
                LegalAction::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_MANA_MELTDOWN
            )
        })
        .expect("Mana Meltdown basic must be enumerable in multiplayer");

    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &play_basic, epoch)
        .expect("Mana Meltdown basic must apply");
    let p1_total = state.players[1].crystals.red
        + state.players[1].crystals.blue
        + state.players[1].crystals.green
        + state.players[1].crystals.white;
    assert_eq!(p1_total, 3, "rival must lose exactly 1 random crystal");
    assert!(!undo.can_undo(), "random crystal selection must checkpoint undo");
}

#[test]
fn mana_meltdown_4p_mix_weighted_rng_optional_choice_and_undo_policy() {
    use mk_data::scenarios::{full_conquest_4p, SCENARIO_FULL_CONQUEST_4P};
    use mk_engine::setup::create_multiplayer_game;

    let heroes = [Hero::Arythea, Hero::Tovak, Hero::Goldyx, Hero::Norowas];
    let build_4p = |seed: u32| {
        let mut state = create_multiplayer_game(
            seed,
            &heroes,
            full_conquest_4p(),
            SCENARIO_FULL_CONQUEST_4P,
        );
        state.round_phase = RoundPhase::PlayerTurns;
        state.source.dice.clear();
        state.wound_pile_count = Some(10);
        state.players[0].hand = vec![CardId::from(CARD_MANA_MELTDOWN)];
        state.players[0].pure_mana = vec![make_token(ManaColor::Red, false)];
        state.players[0].crystals = Default::default();
        // P1: 3 Red + 1 Blue (weighted 75% Red / 25% Blue)
        state.players[1].crystals = Default::default();
        state.players[1].crystals.red = 3;
        state.players[1].crystals.blue = 1;
        // P2: 1 Green (deterministic)
        state.players[2].crystals = Default::default();
        state.players[2].crystals.green = 1;
        // P3: 0 crystals (takes 1 Wound)
        state.players[3].crystals = Default::default();
        state
    };

    // Weighted token sampling across 200 seeds: Red should strongly dominate Blue.
    let mut red_losses = 0usize;
    let mut blue_losses = 0usize;
    for seed in 1..=200 {
        let mut state = build_4p(seed);
        let mut undo = UndoStack::new();
        let play_basic = LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(CARD_MANA_MELTDOWN),
        };
        let epoch = state.action_epoch;
        apply_legal_action(&mut state, &mut undo, 0, &play_basic, epoch).unwrap();
        assert_eq!(state.players[2].crystals.green, 0);
        assert_eq!(
            state.players[3].hand.iter().filter(|c| c.as_str() == CARD_WOUND).count(),
            1
        );
        assert_eq!(state.players[3].wounds_received_this_turn.hand, 1);
        assert_eq!(state.wound_pile_count, Some(9));
        assert!(!undo.can_undo(), "RNG crystal pick must checkpoint undo");
        if state.players[1].crystals.red == 2 {
            red_losses += 1;
        } else if state.players[1].crystals.blue == 0 {
            blue_losses += 1;
        } else {
            panic!("P1 must lose either 1 Red or 1 Blue");
        }
    }
    assert!(
        red_losses > 110 && blue_losses > 20,
        "expected ~75/25 weighted split, got red={red_losses} blue={blue_losses}"
    );

    // Optional choice: pick 1 lost color OR Skip (index 2).
    let mut pick_state = build_4p(7);
    let mut undo = UndoStack::new();
    let epoch = pick_state.action_epoch;
    apply_legal_action(
        &mut pick_state,
        &mut undo,
        0,
        &LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(CARD_MANA_MELTDOWN),
        },
        epoch,
    )
    .unwrap();
    let Some(ActivePending::Choice(ref choice)) = pick_state.players[0].pending.active else {
        panic!("expected ManaMeltdownGainCrystal choice");
    };
    let ChoiceResolution::ManaMeltdownGainCrystal {
        ref lost_colors,
        optional,
    } = choice.resolution
    else {
        panic!("expected ManaMeltdownGainCrystal");
    };
    assert!(optional);
    assert_eq!(lost_colors.len(), 2);
    assert_eq!(choice.options.len(), 3);
    let chosen_color = lost_colors[0];

    // Pick first lost color -> gains strictly 1 crystal.
    let mut skip_state = pick_state.clone();
    let mut skip_undo = UndoStack::new();
    let epoch = pick_state.action_epoch;
    apply_legal_action(
        &mut pick_state,
        &mut undo,
        0,
        &LegalAction::ResolveChoice { choice_index: 0 },
        epoch,
    )
    .unwrap();
    let caster_total = pick_state.players[0].crystals.red
        + pick_state.players[0].crystals.blue
        + pick_state.players[0].crystals.green
        + pick_state.players[0].crystals.white;
    assert_eq!(caster_total, 1);
    assert_eq!(
        match chosen_color {
            BasicManaColor::Red => pick_state.players[0].crystals.red,
            BasicManaColor::Blue => pick_state.players[0].crystals.blue,
            BasicManaColor::Green => pick_state.players[0].crystals.green,
            BasicManaColor::White => pick_state.players[0].crystals.white,
        },
        1
    );

    // Pick Skip (index 2) -> gains 0 crystals.
    let skip_epoch = skip_state.action_epoch;
    apply_legal_action(
        &mut skip_state,
        &mut skip_undo,
        0,
        &LegalAction::ResolveChoice { choice_index: 2 },
        skip_epoch,
    )
    .unwrap();
    assert_eq!(skip_state.players[0].crystals, Default::default());

    // Deterministic case (rival holds only 1 distinct crystal color): undo remains available.
    let mut det_state = create_two_player_game(42, Hero::Arythea, Hero::Tovak);
    det_state.round_phase = RoundPhase::PlayerTurns;
    det_state.source.dice.clear();
    det_state.players[0].hand = vec![CardId::from(CARD_MANA_MELTDOWN)];
    det_state.players[0].pure_mana = vec![make_token(ManaColor::Red, false)];
    det_state.players[0].crystals = Default::default();
    det_state.players[1].crystals = Default::default();
    det_state.players[1].crystals.green = 2;
    let rng_before = det_state.rng.clone();
    let mut det_undo = UndoStack::new();
    let det_epoch = det_state.action_epoch;
    apply_legal_action(
        &mut det_state,
        &mut det_undo,
        0,
        &LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(CARD_MANA_MELTDOWN),
        },
        det_epoch,
    )
    .unwrap();
    assert_eq!(det_state.rng, rng_before, "single-color rival must not consume RNG");
    assert!(det_undo.can_undo(), "deterministic Mana Meltdown must preserve undo");
    assert_eq!(det_state.players[1].crystals.green, 1);
    assert_eq!(det_state.players[0].crystals.green, 1);
}

#[test]
fn mana_meltdown_processes_rivals_in_cyclic_turn_order() {
    use mk_data::scenarios::{full_conquest_4p, SCENARIO_FULL_CONQUEST_4P};
    use mk_engine::setup::create_multiplayer_game;

    let heroes = [Hero::Arythea, Hero::Tovak, Hero::Goldyx, Hero::Norowas];
    // Find a deterministic seed where cyclic order [P3, P1] produces a strictly different
    // crystal-loss outcome from ascending order [P1, P3] (P3 has 3R+1B, P1 has 1R+1B).
    let (seed, expected_p3_red, expected_p1_red) = (1u32..=100)
        .find_map(|seed| {
            let base = create_multiplayer_game(
                seed,
                &heroes,
                full_conquest_4p(),
                SCENARIO_FULL_CONQUEST_4P,
            );
            let mut cyc_rng = base.rng.clone();
            let cyc_p3 = cyc_rng.random_index(4).unwrap();
            let cyc_p1 = cyc_rng.random_index(2).unwrap();
            let mut asc_rng = base.rng.clone();
            let asc_p1 = asc_rng.random_index(2).unwrap();
            let asc_p3 = asc_rng.random_index(4).unwrap();
            let cyc_p3_red = if cyc_p3 < 3 { 2 } else { 3 };
            let cyc_p1_red = if cyc_p1 == 0 { 0 } else { 1 };
            let asc_p3_red = if asc_p3 < 3 { 2 } else { 3 };
            let asc_p1_red = if asc_p1 == 0 { 0 } else { 1 };
            (cyc_p3_red != asc_p3_red || cyc_p1_red != asc_p1_red)
                .then_some((seed, cyc_p3_red, cyc_p1_red))
        })
        .expect("must find a seed distinguishing cyclic vs ascending RNG draw order");

    let mut state = create_multiplayer_game(
        seed,
        &heroes,
        full_conquest_4p(),
        SCENARIO_FULL_CONQUEST_4P,
    );
    state.round_phase = RoundPhase::PlayerTurns;
    state.source.dice.clear();
    state.turn_order = vec![
        state.players[0].id.clone(),
        state.players[1].id.clone(),
        state.players[2].id.clone(),
        state.players[3].id.clone(),
    ];
    // Caster is P2: cyclic order after P2 is [P3, P0, P1] (NOT ascending [P0, P1, P3]).
    state.current_player_index = 2;
    state.players[2].hand = vec![CardId::from(CARD_MANA_MELTDOWN)];
    state.players[2].pure_mana = vec![make_token(ManaColor::Red, false)];
    state.players[2].crystals = Default::default();
    state.players[0].crystals = Default::default();
    state.players[1].crystals = Default::default();
    state.players[1].crystals.red = 1;
    state.players[1].crystals.blue = 1;
    state.players[3].crystals = Default::default();
    state.players[3].crystals.red = 3;
    state.players[3].crystals.blue = 1;

    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        2,
        &LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(CARD_MANA_MELTDOWN),
        },
        epoch,
    )
    .expect("Mana Meltdown basic by P2 must succeed");

    assert_eq!(
        state.players[3].crystals.red, expected_p3_red,
        "P3 must receive the FIRST RNG draw (cyclic order after P2)"
    );
    assert_eq!(
        state.players[1].crystals.red, expected_p1_red,
        "P1 must receive the SECOND RNG draw (cyclic order after P2)"
    );
    assert_eq!(
        state.players[0].hand.iter().filter(|c| c.as_str() == CARD_WOUND).count(),
        1
    );
}

#[test]
fn mana_radiance_multiplayer_zero_crystals_hits_all_active_players_and_emits_events() {
    use mk_data::scenarios::{full_conquest_3p, SCENARIO_FULL_CONQUEST_3P};
    use mk_engine::setup::create_multiplayer_game;
    use mk_types::events::GameEvent;

    let heroes = [Hero::Arythea, Hero::Tovak, Hero::Goldyx];
    let mut state = create_multiplayer_game(
        42,
        &heroes,
        full_conquest_3p(),
        SCENARIO_FULL_CONQUEST_3P,
    );
    state.round_phase = RoundPhase::PlayerTurns;
    state.time_of_day = TimeOfDay::Night;
    state.source.dice.clear();
    state.players[0].hand = vec![CardId::from(CARD_MANA_MELTDOWN)];
    // Caster pays their last crystal (Red) + Black token -> 0 crystals remaining!
    state.players[0].crystals = Default::default();
    state.players[0].crystals.red = 1;
    state.players[0].pure_mana = vec![make_token(ManaColor::Black, false)];
    // Rivals hold Blue crystals (2 and 3)
    state.players[1].crystals = Default::default();
    state.players[1].crystals.blue = 2;
    state.players[2].crystals = Default::default();
    state.players[2].crystals.blue = 3;

    let mut undo = UndoStack::new();
    let play_radiance = find_powered_play(&state, CARD_MANA_MELTDOWN)
        .expect("Mana Radiance must be playable even when payment consumes last crystal");
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &play_radiance, epoch).unwrap();
    assert!(matches!(
        state.players[0].pending.active,
        Some(ActivePending::Choice(ref c))
            if matches!(&c.resolution, ChoiceResolution::ManaMeltdownColorSelect { available_colors } if available_colors.len() == 4)
    ));
    // Index 1 is Blue in ALL_BASIC_MANA_COLORS.
    let epoch = state.action_epoch;
    let res = apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ResolveChoice { choice_index: 1 },
        epoch,
    )
    .unwrap();
    assert_eq!(state.players[0].hand.iter().filter(|c| c.as_str() == CARD_WOUND).count(), 0);
    assert_eq!(state.players[0].crystals.blue, 2);
    assert_eq!(state.players[1].hand.iter().filter(|c| c.as_str() == CARD_WOUND).count(), 2);
    assert_eq!(state.players[2].hand.iter().filter(|c| c.as_str() == CARD_WOUND).count(), 3);
    let wound_events = res
        .events
        .iter()
        .filter(|e| matches!(e, GameEvent::WoundTaken { .. }))
        .count();
    assert_eq!(wound_events, 5, "expected WoundTaken event for each rival wound");

    // Pre-gain wound count check: caster owning 1 Red takes 1 wound (NOT 3), ends with 3 Red.
    let mut pre_gain = create_two_player_game(42, Hero::Arythea, Hero::Tovak);
    pre_gain.round_phase = RoundPhase::PlayerTurns;
    pre_gain.time_of_day = TimeOfDay::Night;
    pre_gain.source.dice.clear();
    pre_gain.players[0].hand = vec![CardId::from(CARD_MANA_MELTDOWN)];
    pre_gain.players[0].crystals = Default::default();
    pre_gain.players[0].crystals.red = 1;
    pre_gain.players[0].pure_mana = vec![
        make_token(ManaColor::Red, false),
        make_token(ManaColor::Black, false),
    ];
    pre_gain.players[1].crystals = Default::default();
    let mut pg_undo = UndoStack::new();
    let play = find_powered_play(&pre_gain, CARD_MANA_MELTDOWN).unwrap();
    apply_action(&mut pre_gain, &mut pg_undo, &play);
    // Pay Red token + Black token (keeps Red crystal).
    apply_action(&mut pre_gain, &mut pg_undo, &LegalAction::ResolveChoice { choice_index: 0 });
    // Choose Red (index 0).
    apply_action(&mut pre_gain, &mut pg_undo, &LegalAction::ResolveChoice { choice_index: 0 });
    assert_eq!(
        pre_gain.players[0].hand.iter().filter(|c| c.as_str() == CARD_WOUND).count(),
        1,
        "wounds must be counted before gaining +2 crystals"
    );
    assert_eq!(pre_gain.players[0].crystals.red, 3);
}

#[test]
fn mana_meltdown_and_radiance_solo_vs_multiplayer_enumeration_gate() {
    let mut solo = solo_turn_state(&[CARD_MANA_MELTDOWN], TimeOfDay::Night);
    solo.players[0].crystals = Default::default();
    solo.players[0].pure_mana = vec![
        make_token(ManaColor::Red, false),
        make_token(ManaColor::Black, false),
    ];
    let solo_actions = enumerate_legal_actions(&solo, 0).actions;
    assert!(
        !solo_actions.iter().any(|a| matches!(a, LegalAction::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_MANA_MELTDOWN)),
        "solo must omit Mana Meltdown basic"
    );
    assert!(
        solo_actions.iter().any(|a| matches!(a, LegalAction::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_MANA_MELTDOWN)),
        "solo must allow Mana Radiance with 0 crystals"
    );

    let mut mp = create_two_player_game(42, Hero::Arythea, Hero::Tovak);
    mp.round_phase = RoundPhase::PlayerTurns;
    mp.time_of_day = TimeOfDay::Night;
    mp.source.dice.clear();
    mp.players[0].hand = vec![CardId::from(CARD_MANA_MELTDOWN)];
    mp.players[0].crystals = Default::default();
    mp.players[0].pure_mana = vec![
        make_token(ManaColor::Red, false),
        make_token(ManaColor::Black, false),
    ];
    let mp_actions = enumerate_legal_actions(&mp, 0).actions;
    assert!(
        mp_actions.iter().any(|a| matches!(a, LegalAction::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_MANA_MELTDOWN)),
        "multiplayer must include Mana Meltdown basic"
    );
    assert!(
        mp_actions.iter().any(|a| matches!(a, LegalAction::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_MANA_MELTDOWN)),
        "multiplayer must include Mana Radiance with 0 crystals"
    );
}

// =========================================================================
// 5. SecretWaysLake accept, decline, and stale-payment rollback
// =========================================================================

#[test]
fn lake_payment_decline_accept_and_stale_rollback_end_to_end() {
    let build_lake_skill_state = || {
        let mut state = solo_turn_state(&[], TimeOfDay::Day);
        state.players[0].skills = vec![SkillId::from(SKILL_BRAEVALAR_SECRET_WAYS)];
        state.players[0].pure_mana = vec![make_token(ManaColor::Blue, false)];
        state
    };

    // Decline (choice 0): blue token preserved, no lake modifiers added.
    let mut decline_state = build_lake_skill_state();
    let mut undo = UndoStack::new();
    let use_skill = LegalAction::UseSkill {
        skill_id: SkillId::from(SKILL_BRAEVALAR_SECRET_WAYS),
    };
    apply_action(&mut decline_state, &mut undo, &use_skill);
    assert!(matches!(
        decline_state.players[0].pending.active,
        Some(ActivePending::Choice(ref c)) if matches!(c.resolution, ChoiceResolution::SecretWaysLake)
    ));
    apply_action(&mut decline_state, &mut undo, &LegalAction::ResolveChoice { choice_index: 0 });
    assert_eq!(decline_state.players[0].pure_mana.len(), 1);
    assert!(!decline_state.active_modifiers.iter().any(|m| matches!(
        &m.effect,
        ModifierEffect::TerrainCost { terrain: TerrainOrAll::Specific(Terrain::Lake), .. }
    )));

    // Accept (choice 1): consumes blue token and installs Lake cost=2 + Lake safe.
    let mut accept_state = build_lake_skill_state();
    let mut undo = UndoStack::new();
    apply_action(&mut accept_state, &mut undo, &use_skill);
    apply_action(&mut accept_state, &mut undo, &LegalAction::ResolveChoice { choice_index: 1 });
    assert!(accept_state.players[0].pure_mana.is_empty());
    assert!(accept_state.active_modifiers.iter().any(|m| matches!(
        &m.effect,
        ModifierEffect::TerrainCost {
            terrain: TerrainOrAll::Specific(Terrain::Lake),
            replace_cost: Some(2),
            ..
        }
    )));
    assert!(accept_state.active_modifiers.iter().any(|m| matches!(
        &m.effect,
        ModifierEffect::TerrainSafe { terrain: TerrainOrAll::Specific(Terrain::Lake) }
    )));

    // Stale payment: clear blue mana while choice is pending → returns Err and preserves pending.
    let mut stale_state = build_lake_skill_state();
    let mut undo = UndoStack::new();
    apply_action(&mut stale_state, &mut undo, &use_skill);
    stale_state.players[0].pure_mana.clear();
    assert!(resolve_pending_choice(&mut stale_state, 0, 1).is_err());
    assert!(matches!(
        stale_state.players[0].pending.active,
        Some(ActivePending::Choice(ref c)) if matches!(c.resolution, ChoiceResolution::SecretWaysLake)
    ));
}

fn has_lake_zero_modifier(state: &GameState) -> bool {
    state.active_modifiers.iter().any(|m| {
        matches!(
            &m.effect,
            ModifierEffect::TerrainCost {
                terrain: TerrainOrAll::Specific(Terrain::Lake),
                replace_cost: Some(0),
                ..
            }
        )
    })
}

#[test]
fn song_of_wind_powered_lake_decline_accept_and_stale_rollback_end_to_end() {
    // 1. Decline (choice 0): Blue token preserved, no Lake modifier added.
    let mut decline_state = solo_turn_state(&[CARD_SONG_OF_WIND], TimeOfDay::Day);
    decline_state.players[0].pure_mana = vec![
        make_token(ManaColor::White, false),
        make_token(ManaColor::Blue, false),
    ];
    let mut undo = UndoStack::new();
    let play_song = find_powered_play(&decline_state, CARD_SONG_OF_WIND)
        .expect("Song of Wind powered should be playable with White mana");
    apply_action(&mut decline_state, &mut undo, &play_song);
    assert_eq!(decline_state.players[0].move_points, 2);
    assert!(matches!(
        decline_state.players[0].pending.active,
        Some(ActivePending::Choice(ref c)) if matches!(c.resolution, ChoiceResolution::SongOfWindLake)
    ));
    apply_action(&mut decline_state, &mut undo, &LegalAction::ResolveChoice { choice_index: 0 });
    assert_eq!(decline_state.players[0].pure_mana.len(), 1);
    assert_eq!(decline_state.players[0].pure_mana[0].color, ManaColor::Blue);
    assert!(!has_lake_zero_modifier(&decline_state));

    // 2. Accept with Blue token (choice 1): consumes Blue token and installs Lake cost=0.
    let mut token_state = solo_turn_state(&[CARD_SONG_OF_WIND], TimeOfDay::Day);
    token_state.players[0].pure_mana = vec![
        make_token(ManaColor::White, false),
        make_token(ManaColor::Blue, false),
    ];
    let mut undo = UndoStack::new();
    let play_song = find_powered_play(&token_state, CARD_SONG_OF_WIND).unwrap();
    apply_action(&mut token_state, &mut undo, &play_song);
    apply_action(&mut token_state, &mut undo, &LegalAction::ResolveChoice { choice_index: 1 });
    assert!(token_state.players[0].pure_mana.is_empty());
    assert!(has_lake_zero_modifier(&token_state));

    // 3. Accept with Blue crystal (choice 1): consumes Blue crystal and installs Lake cost=0.
    let mut crystal_state = solo_turn_state(&[CARD_SONG_OF_WIND], TimeOfDay::Day);
    crystal_state.players[0].pure_mana = vec![make_token(ManaColor::White, false)];
    crystal_state.players[0].crystals.blue = 1;
    let mut undo = UndoStack::new();
    let play_song = find_powered_play(&crystal_state, CARD_SONG_OF_WIND).unwrap();
    apply_action(&mut crystal_state, &mut undo, &play_song);
    assert!(matches!(
        crystal_state.players[0].pending.active,
        Some(ActivePending::Choice(ref c)) if matches!(c.resolution, ChoiceResolution::SongOfWindLake)
    ));
    apply_action(&mut crystal_state, &mut undo, &LegalAction::ResolveChoice { choice_index: 1 });
    assert_eq!(crystal_state.players[0].crystals.blue, 0);
    assert_eq!(crystal_state.players[0].spent_crystals_this_turn.blue, 1);
    assert!(has_lake_zero_modifier(&crystal_state));

    // 4. Accept with Blue source die (choice 1): consumes Blue die and installs Lake cost=0.
    let mut die_state = solo_turn_state(&[CARD_SONG_OF_WIND], TimeOfDay::Day);
    die_state.players[0].pure_mana = vec![make_token(ManaColor::White, false)];
    die_state.source.dice.push(SourceDie {
        id: SourceDieId::from(DIE_BLUE),
        color: ManaColor::Blue,
        is_depleted: false,
        taken_by_player_id: None,
    });
    let mut undo = UndoStack::new();
    let play_song = find_powered_play(&die_state, CARD_SONG_OF_WIND).unwrap();
    apply_action(&mut die_state, &mut undo, &play_song);
    assert!(matches!(
        die_state.players[0].pending.active,
        Some(ActivePending::Choice(ref c)) if matches!(c.resolution, ChoiceResolution::SongOfWindLake)
    ));
    apply_action(&mut die_state, &mut undo, &LegalAction::ResolveChoice { choice_index: 1 });
    assert_eq!(
        die_state.source.dice[0].taken_by_player_id.as_ref(),
        Some(&die_state.players[0].id)
    );
    assert!(die_state.players[0].used_die_ids.contains(&SourceDieId::from(DIE_BLUE)));
    assert!(has_lake_zero_modifier(&die_state));

    // 5. Stale payment: clear Blue mana while choice is pending -> returns Err and restores pending.
    let mut stale_state = solo_turn_state(&[CARD_SONG_OF_WIND], TimeOfDay::Day);
    stale_state.players[0].pure_mana = vec![
        make_token(ManaColor::White, false),
        make_token(ManaColor::Blue, false),
    ];
    let mut undo = UndoStack::new();
    let play_song = find_powered_play(&stale_state, CARD_SONG_OF_WIND).unwrap();
    apply_action(&mut stale_state, &mut undo, &play_song);
    stale_state.players[0].pure_mana.clear();
    assert!(resolve_pending_choice(&mut stale_state, 0, 1).is_err());
    assert!(matches!(
        stale_state.players[0].pending.active,
        Some(ActivePending::Choice(ref c)) if matches!(c.resolution, ChoiceResolution::SongOfWindLake)
    ));
    assert!(!has_lake_zero_modifier(&stale_state));
}

#[test]
fn lake_payment_gold_mana_source_priority_and_mana_enhancement_end_to_end() {
    let has_lake_modifier = |state: &GameState, expected_cost: u32| {
        state.active_modifiers.iter().any(|m| {
            matches!(
                &m.effect,
                ModifierEffect::TerrainCost {
                    terrain: TerrainOrAll::Specific(Terrain::Lake),
                    replace_cost: Some(cost),
                    ..
                } if *cost == expected_cost
            )
        })
    };

    // 1. Gold token during Day pays for SongOfWindLake and SecretWaysLake.
    // With White + Gold tokens, ManaSourceSelect prompts first (0 = White token, 1 = Gold token);
    // choosing 0 spends White for Song of Wind and leaves Gold for SongOfWindLake.
    let mut song_gold_token = solo_turn_state(&[CARD_SONG_OF_WIND], TimeOfDay::Day);
    song_gold_token.players[0].pure_mana = vec![
        make_token(ManaColor::White, false),
        make_token(ManaColor::Gold, false),
    ];
    let mut undo = UndoStack::new();
    let play_song = find_powered_play(&song_gold_token, CARD_SONG_OF_WIND).unwrap();
    apply_action(&mut song_gold_token, &mut undo, &play_song);
    apply_action(&mut song_gold_token, &mut undo, &LegalAction::ResolveChoice { choice_index: 0 });
    assert!(matches!(
        song_gold_token.players[0].pending.active,
        Some(ActivePending::Choice(ref c)) if matches!(c.resolution, ChoiceResolution::SongOfWindLake)
    ));
    apply_action(&mut song_gold_token, &mut undo, &LegalAction::ResolveChoice { choice_index: 1 });
    assert!(song_gold_token.players[0].pure_mana.is_empty());
    assert!(has_lake_modifier(&song_gold_token, 0));

    let mut skill_gold_token = solo_turn_state(&[], TimeOfDay::Day);
    skill_gold_token.players[0].skills = vec![SkillId::from(SKILL_BRAEVALAR_SECRET_WAYS)];
    skill_gold_token.players[0].pure_mana = vec![make_token(ManaColor::Gold, false)];
    let mut undo = UndoStack::new();
    apply_action(
        &mut skill_gold_token,
        &mut undo,
        &LegalAction::UseSkill {
            skill_id: SkillId::from(SKILL_BRAEVALAR_SECRET_WAYS),
        },
    );
    assert!(matches!(
        skill_gold_token.players[0].pending.active,
        Some(ActivePending::Choice(ref c)) if matches!(c.resolution, ChoiceResolution::SecretWaysLake)
    ));
    apply_action(&mut skill_gold_token, &mut undo, &LegalAction::ResolveChoice { choice_index: 1 });
    assert!(skill_gold_token.players[0].pure_mana.is_empty());
    assert!(has_lake_modifier(&skill_gold_token, 2));

    // 2. Depleted Gold source die at Night with AllowGoldAtNight pays for SecretWaysLake
    //    ahead of a permanent Blue crystal.
    let mut night_override = solo_turn_state(&[], TimeOfDay::Night);
    night_override.players[0].skills = vec![SkillId::from(SKILL_BRAEVALAR_SECRET_WAYS)];
    night_override.players[0].crystals.blue = 1;
    night_override.source.dice.push(SourceDie {
        id: SourceDieId::from(DIE_GOLD),
        color: ManaColor::Gold,
        is_depleted: true,
        taken_by_player_id: None,
    });
    install_self_modifier(
        &mut night_override,
        MOD_ALLOW_GOLD_AT_NIGHT,
        ModifierEffect::RuleOverride {
            rule: RuleOverride::AllowGoldAtNight,
        },
    );
    let mut undo = UndoStack::new();
    apply_action(
        &mut night_override,
        &mut undo,
        &LegalAction::UseSkill {
            skill_id: SkillId::from(SKILL_BRAEVALAR_SECRET_WAYS),
        },
    );
    apply_action(&mut night_override, &mut undo, &LegalAction::ResolveChoice { choice_index: 1 });
    assert_eq!(
        night_override.players[0].crystals.blue, 1,
        "permanent Blue crystal must not be burned ahead of available Gold source die"
    );
    assert!(night_override.players[0].used_die_ids.contains(&SourceDieId::from(DIE_GOLD)));
    assert!(has_lake_modifier(&night_override, 2));

    // 3. Blue source die is spent ahead of permanent Blue crystal, and triggers ManaEnhancement
    //    after Song of Wind was powered with Gold mana.
    let mut krang_state = solo_turn_state(&[CARD_SONG_OF_WIND], TimeOfDay::Day);
    krang_state.players[0].hero = Hero::Krang;
    krang_state.players[0].skills = vec![SkillId::from(SKILL_KRANG_MANA_ENHANCEMENT)];
    krang_state.players[0].pure_mana = vec![make_token(ManaColor::Gold, false)];
    krang_state.players[0].crystals.blue = 1;
    krang_state.source.dice.push(SourceDie {
        id: SourceDieId::from(DIE_BLUE),
        color: ManaColor::Blue,
        is_depleted: false,
        taken_by_player_id: None,
    });
    let mut undo = UndoStack::new();
    let play_song = find_powered_play(&krang_state, CARD_SONG_OF_WIND).unwrap();
    apply_action(&mut krang_state, &mut undo, &play_song);
    assert!(
        krang_state.interactive_skill_center.is_empty(),
        "Gold mana powering Song of Wind should not trigger ManaEnhancement"
    );
    apply_action(&mut krang_state, &mut undo, &LegalAction::ResolveChoice { choice_index: 1 });
    assert!(krang_state.players[0].used_die_ids.contains(&SourceDieId::from(DIE_BLUE)));
    assert_eq!(
        krang_state.players[0].crystals.blue, 2,
        "Blue die spent instead of crystal (still 1) + 1 Blue crystal gained from ManaEnhancement"
    );
    assert_eq!(
        krang_state.interactive_skill_center.iter().find_map(|p| match p.payload {
            mk_types::state::InteractiveSkillPayload::ManaEnhancement { marked_color } => {
                Some(marked_color)
            }
            _ => None,
        }),
        Some(BasicManaColor::Blue)
    );
}

#[test]
fn lake_payment_night_rejection_priority_ordering_and_enhancement_guards() {
    // 1. At Night without AllowGoldAtNight, Gold tokens and Gold source dice are rejected
    //    for both SongOfWindLake and SecretWaysLake.
    let mut night_song = solo_turn_state(&[CARD_SONG_OF_WIND], TimeOfDay::Night);
    night_song.players[0].pure_mana = vec![
        make_token(ManaColor::White, false),
        make_token(ManaColor::Gold, false),
    ];
    night_song.source.dice.push(SourceDie {
        id: SourceDieId::from(DIE_GOLD),
        color: ManaColor::Gold,
        is_depleted: true,
        taken_by_player_id: None,
    });
    let mut undo = UndoStack::new();
    let play_song = find_powered_play(&night_song, CARD_SONG_OF_WIND).unwrap();
    apply_action(&mut night_song, &mut undo, &play_song);
    if matches!(
        night_song.players[0].pending.active,
        Some(ActivePending::Choice(ref c)) if matches!(c.resolution, ChoiceResolution::ManaSourceSelect { .. })
    ) {
        apply_action(&mut night_song, &mut undo, &LegalAction::ResolveChoice { choice_index: 0 });
    }
    assert!(
        night_song.players[0].pending.active.is_none(),
        "Gold token/die must not offer SongOfWindLake at Night without AllowGoldAtNight"
    );
    assert_eq!(night_song.players[0].pure_mana.len(), 1);
    assert_eq!(night_song.players[0].pure_mana[0].color, ManaColor::Gold);

    // Dungeon/Tomb night_mana_rules during Day rejects Gold (both offer-time and resolution-time)
    // unless AllowGoldAtNight is active, even when DIE_GOLD has is_depleted=false.
    let mut dungeon_offer = solo_turn_state(&[], TimeOfDay::Day);
    dungeon_offer.players[0].pure_mana = vec![make_token(ManaColor::Gold, false)];
    dungeon_offer.source.dice.push(SourceDie {
        id: SourceDieId::from(DIE_GOLD),
        color: ManaColor::Gold,
        is_depleted: false,
        taken_by_player_id: None,
    });
    dungeon_offer.combat = Some(Box::new(CombatState {
        night_mana_rules: true,
        ..CombatState::default()
    }));
    let mut queue = mk_engine::effect_queue::EffectQueue::new();
    queue.push(
        mk_types::effect::CardEffect::SongOfWindPowered { move_boost: 0 },
        None,
    );
    assert!(
        matches!(
            queue.drain(&mut dungeon_offer, 0),
            mk_engine::effect_queue::DrainResult::Complete
        ),
        "can_pay_blue_lake_mana must reject Gold token and undepleted Gold die under night_mana_rules"
    );
    install_self_modifier(
        &mut dungeon_offer,
        MOD_ALLOW_GOLD_AT_NIGHT,
        ModifierEffect::RuleOverride {
            rule: RuleOverride::AllowGoldAtNight,
        },
    );
    let mut queue_with_override = mk_engine::effect_queue::EffectQueue::new();
    queue_with_override.push(
        mk_types::effect::CardEffect::SongOfWindPowered { move_boost: 0 },
        None,
    );
    assert!(
        matches!(
            queue_with_override.drain(&mut dungeon_offer, 0),
            mk_engine::effect_queue::DrainResult::NeedsChoice {
                resolution: ChoiceResolution::SongOfWindLake,
                ..
            }
        ),
        "AllowGoldAtNight should re-enable Gold payment under night_mana_rules"
    );

    // Resolution-time stale check if night_mana_rules activates after SecretWaysLake is offered.
    let mut dungeon_day = solo_turn_state(&[], TimeOfDay::Day);
    dungeon_day.players[0].skills = vec![SkillId::from(SKILL_BRAEVALAR_SECRET_WAYS)];
    dungeon_day.players[0].pure_mana = vec![make_token(ManaColor::Gold, false)];
    dungeon_day.source.dice.push(SourceDie {
        id: SourceDieId::from(DIE_GOLD),
        color: ManaColor::Gold,
        is_depleted: false,
        taken_by_player_id: None,
    });
    let mut undo = UndoStack::new();
    apply_action(
        &mut dungeon_day,
        &mut undo,
        &LegalAction::UseSkill {
            skill_id: SkillId::from(SKILL_BRAEVALAR_SECRET_WAYS),
        },
    );
    dungeon_day.combat = Some(Box::new(CombatState {
        night_mana_rules: true,
        ..CombatState::default()
    }));
    assert!(
        resolve_pending_choice(&mut dungeon_day, 0, 1).is_err(),
        "Gold token/die must be rejected under night_mana_rules without AllowGoldAtNight"
    );
    assert!(matches!(
        dungeon_day.players[0].pending.active,
        Some(ActivePending::Choice(ref c)) if matches!(c.resolution, ChoiceResolution::SecretWaysLake)
    ));

    let mut night_skill = solo_turn_state(&[], TimeOfDay::Night);
    night_skill.players[0].skills = vec![SkillId::from(SKILL_BRAEVALAR_SECRET_WAYS)];
    night_skill.players[0].pure_mana = vec![make_token(ManaColor::Gold, false)];
    night_skill.source.dice.push(SourceDie {
        id: SourceDieId::from(DIE_GOLD),
        color: ManaColor::Gold,
        is_depleted: false,
        taken_by_player_id: None,
    });
    let mut undo = UndoStack::new();
    apply_action(
        &mut night_skill,
        &mut undo,
        &LegalAction::UseSkill {
            skill_id: SkillId::from(SKILL_BRAEVALAR_SECRET_WAYS),
        },
    );
    assert!(
        night_skill.players[0].pending.active.is_none(),
        "Gold token/die must not offer SecretWaysLake at Night without AllowGoldAtNight"
    );
    assert_eq!(night_skill.players[0].pure_mana.len(), 1);
    assert!(night_skill.players[0].used_die_ids.is_empty());

    // 2. Priority chain: restricted Blue token -> unrestricted Blue token -> Gold token
    //    -> Blue source die -> Gold source die -> Blue crystal.
    //    Verify restricted Blue token is spent before unrestricted Blue + Gold tokens.
    let mut token_prio = solo_turn_state(&[], TimeOfDay::Day);
    token_prio.players[0].skills = vec![SkillId::from(SKILL_BRAEVALAR_SECRET_WAYS)];
    token_prio.players[0].pure_mana = vec![
        make_token(ManaColor::Gold, false),
        make_token(ManaColor::Blue, false),
        make_token(ManaColor::Blue, true),
    ];
    token_prio.players[0].crystals.blue = 1;
    token_prio.source.dice.push(SourceDie {
        id: SourceDieId::from(DIE_BLUE),
        color: ManaColor::Blue,
        is_depleted: false,
        taken_by_player_id: None,
    });
    let mut undo = UndoStack::new();
    apply_action(
        &mut token_prio,
        &mut undo,
        &LegalAction::UseSkill {
            skill_id: SkillId::from(SKILL_BRAEVALAR_SECRET_WAYS),
        },
    );
    apply_action(&mut token_prio, &mut undo, &LegalAction::ResolveChoice { choice_index: 1 });
    assert_eq!(token_prio.players[0].pure_mana.len(), 2);
    assert!(
        token_prio.players[0].pure_mana.iter().all(|t| !t.cannot_power_spells),
        "restricted Blue token should be spent ahead of unrestricted Blue and Gold tokens"
    );
    assert_eq!(token_prio.players[0].crystals.blue, 1);
    assert!(token_prio.players[0].used_die_ids.is_empty());

    //    Verify unrestricted Blue token is spent ahead of wild Gold token.
    let mut blue_over_gold = solo_turn_state(&[], TimeOfDay::Day);
    blue_over_gold.players[0].skills = vec![SkillId::from(SKILL_BRAEVALAR_SECRET_WAYS)];
    blue_over_gold.players[0].pure_mana = vec![
        make_token(ManaColor::Gold, false),
        make_token(ManaColor::Blue, false),
    ];
    let mut undo = UndoStack::new();
    apply_action(
        &mut blue_over_gold,
        &mut undo,
        &LegalAction::UseSkill {
            skill_id: SkillId::from(SKILL_BRAEVALAR_SECRET_WAYS),
        },
    );
    apply_action(&mut blue_over_gold, &mut undo, &LegalAction::ResolveChoice { choice_index: 1 });
    assert_eq!(blue_over_gold.players[0].pure_mana.len(), 1);
    assert_eq!(blue_over_gold.players[0].pure_mana[0].color, ManaColor::Gold);

    //    Verify shared Source die is spent ahead of round-persistent stored Mana Steal die
    //    even when the stored Mana Steal die sits at index 0 in state.source.dice.
    let mut steal_vs_shared = solo_turn_state(&[], TimeOfDay::Day);
    let player_id = steal_vs_shared.players[0].id.clone();
    steal_vs_shared.players[0].skills = vec![SkillId::from(SKILL_BRAEVALAR_SECRET_WAYS)];
    steal_vs_shared.players[0].tactic_state.stored_mana_die = Some(StoredManaDie {
        die_id: SourceDieId::from(DIE_BLUE_STEAL),
        color: ManaColor::Blue,
    });
    steal_vs_shared.source.dice = vec![
        SourceDie {
            id: SourceDieId::from(DIE_BLUE_STEAL),
            color: ManaColor::Blue,
            is_depleted: false,
            taken_by_player_id: Some(player_id),
        },
        SourceDie {
            id: SourceDieId::from(DIE_BLUE),
            color: ManaColor::Blue,
            is_depleted: false,
            taken_by_player_id: None,
        },
    ];
    let mut undo = UndoStack::new();
    apply_action(
        &mut steal_vs_shared,
        &mut undo,
        &LegalAction::UseSkill {
            skill_id: SkillId::from(SKILL_BRAEVALAR_SECRET_WAYS),
        },
    );
    apply_action(&mut steal_vs_shared, &mut undo, &LegalAction::ResolveChoice { choice_index: 1 });
    assert_eq!(steal_vs_shared.players[0].used_die_ids, vec![SourceDieId::from(DIE_BLUE)]);
    assert!(!steal_vs_shared.players[0].tactic_state.mana_steal_used_this_turn);

    //    Verify normal Day Gold source die pays for SongOfWindLake ahead of Blue crystal.
    let mut day_gold_die = solo_turn_state(&[CARD_SONG_OF_WIND], TimeOfDay::Day);
    day_gold_die.players[0].pure_mana = vec![make_token(ManaColor::White, false)];
    day_gold_die.players[0].crystals.blue = 1;
    day_gold_die.source.dice.push(SourceDie {
        id: SourceDieId::from(DIE_GOLD),
        color: ManaColor::Gold,
        is_depleted: false,
        taken_by_player_id: None,
    });
    let mut undo = UndoStack::new();
    let play_song = find_powered_play(&day_gold_die, CARD_SONG_OF_WIND).unwrap();
    apply_action(&mut day_gold_die, &mut undo, &play_song);
    if matches!(
        day_gold_die.players[0].pending.active,
        Some(ActivePending::Choice(ref c)) if matches!(c.resolution, ChoiceResolution::ManaSourceSelect { .. })
    ) {
        apply_action(&mut day_gold_die, &mut undo, &LegalAction::ResolveChoice { choice_index: 0 });
    }
    apply_action(&mut day_gold_die, &mut undo, &LegalAction::ResolveChoice { choice_index: 1 });
    assert_eq!(day_gold_die.players[0].used_die_ids, vec![SourceDieId::from(DIE_GOLD)]);
    assert_eq!(day_gold_die.players[0].crystals.blue, 1);

    //    Verify 1-per-turn Source die budget exhaustion: powering Song of Wind with a White
    //    source die leaves no remaining Source die allowance for an untaken Blue/Gold die.
    let mut die_exhausted = solo_turn_state(&[CARD_SONG_OF_WIND], TimeOfDay::Day);
    die_exhausted.source.dice = vec![
        SourceDie {
            id: SourceDieId::from(DIE_WHITE),
            color: ManaColor::White,
            is_depleted: false,
            taken_by_player_id: None,
        },
        SourceDie {
            id: SourceDieId::from(DIE_BLUE),
            color: ManaColor::Blue,
            is_depleted: false,
            taken_by_player_id: None,
        },
    ];
    let mut undo = UndoStack::new();
    let play_song = find_powered_play(&die_exhausted, CARD_SONG_OF_WIND).unwrap();
    apply_action(&mut die_exhausted, &mut undo, &play_song);
    assert!(
        die_exhausted.players[0].pending.active.is_none(),
        "SongOfWindLake must not offer a second Source die without ExtraSourceDie/ManaSteal"
    );
    assert_eq!(die_exhausted.players[0].used_die_ids, vec![SourceDieId::from(DIE_WHITE)]);

    //    Verify Blue source die is spent ahead of Gold source die and Blue crystal.
    let mut die_prio = solo_turn_state(&[], TimeOfDay::Day);
    die_prio.players[0].skills = vec![SkillId::from(SKILL_BRAEVALAR_SECRET_WAYS)];
    die_prio.players[0].crystals.blue = 1;
    die_prio.source.dice = vec![
        SourceDie {
            id: SourceDieId::from(DIE_GOLD),
            color: ManaColor::Gold,
            is_depleted: false,
            taken_by_player_id: None,
        },
        SourceDie {
            id: SourceDieId::from(DIE_BLUE),
            color: ManaColor::Blue,
            is_depleted: false,
            taken_by_player_id: None,
        },
    ];
    let mut undo = UndoStack::new();
    apply_action(
        &mut die_prio,
        &mut undo,
        &LegalAction::UseSkill {
            skill_id: SkillId::from(SKILL_BRAEVALAR_SECRET_WAYS),
        },
    );
    apply_action(&mut die_prio, &mut undo, &LegalAction::ResolveChoice { choice_index: 1 });
    assert_eq!(die_prio.players[0].used_die_ids, vec![SourceDieId::from(DIE_BLUE)]);
    assert_eq!(die_prio.players[0].crystals.blue, 1);

    // 3. ManaEnhancement guards:
    //    a) Paying Gold mana for SecretWaysLake does NOT trigger ManaEnhancement.
    let mut gold_no_enhance = solo_turn_state(&[], TimeOfDay::Day);
    gold_no_enhance.players[0].hero = Hero::Krang;
    gold_no_enhance.players[0].skills = vec![
        SkillId::from(SKILL_BRAEVALAR_SECRET_WAYS),
        SkillId::from(SKILL_KRANG_MANA_ENHANCEMENT),
    ];
    gold_no_enhance.players[0].pure_mana = vec![make_token(ManaColor::Gold, false)];
    let mut undo = UndoStack::new();
    apply_action(
        &mut gold_no_enhance,
        &mut undo,
        &LegalAction::UseSkill {
            skill_id: SkillId::from(SKILL_BRAEVALAR_SECRET_WAYS),
        },
    );
    apply_action(&mut gold_no_enhance, &mut undo, &LegalAction::ResolveChoice { choice_index: 1 });
    assert!(gold_no_enhance.interactive_skill_center.is_empty());
    assert_eq!(gold_no_enhance.players[0].crystals, Default::default());

    //    b) Powering Song of Wind with White triggers ManaEnhancement (White), and subsequent
    //       Blue lake payment respects cooldown (does not grant a second crystal or overwrite center).
    let mut white_then_blue = solo_turn_state(&[CARD_SONG_OF_WIND], TimeOfDay::Day);
    white_then_blue.players[0].hero = Hero::Krang;
    white_then_blue.players[0].skills = vec![SkillId::from(SKILL_KRANG_MANA_ENHANCEMENT)];
    white_then_blue.players[0].pure_mana = vec![
        make_token(ManaColor::White, false),
        make_token(ManaColor::Blue, false),
    ];
    let mut undo = UndoStack::new();
    let play_song = find_powered_play(&white_then_blue, CARD_SONG_OF_WIND).unwrap();
    apply_action(&mut white_then_blue, &mut undo, &play_song);
    assert_eq!(white_then_blue.players[0].crystals.white, 1);
    assert_eq!(
        white_then_blue.interactive_skill_center.iter().find_map(|p| match p.payload {
            mk_types::state::InteractiveSkillPayload::ManaEnhancement { marked_color } => {
                Some(marked_color)
            }
            _ => None,
        }),
        Some(BasicManaColor::White)
    );
    apply_action(&mut white_then_blue, &mut undo, &LegalAction::ResolveChoice { choice_index: 1 });
    assert_eq!(white_then_blue.players[0].crystals.white, 1);
    assert_eq!(white_then_blue.players[0].crystals.blue, 0);
    assert_eq!(
        white_then_blue.interactive_skill_center.iter().find_map(|p| match p.payload {
            mk_types::state::InteractiveSkillPayload::ManaEnhancement { marked_color } => {
                Some(marked_color)
            }
            _ => None,
        }),
        Some(BasicManaColor::White)
    );

    //    c) SecretWaysLake paid via Blue crystal triggers ManaEnhancement and tracks spent crystal.
    let mut lake_skill_crystal_enhance = solo_turn_state(&[], TimeOfDay::Day);
    lake_skill_crystal_enhance.players[0].hero = Hero::Krang;
    lake_skill_crystal_enhance.players[0].skills = vec![
        SkillId::from(SKILL_BRAEVALAR_SECRET_WAYS),
        SkillId::from(SKILL_KRANG_MANA_ENHANCEMENT),
    ];
    lake_skill_crystal_enhance.players[0].crystals.blue = 1;
    let mut undo = UndoStack::new();
    apply_action(
        &mut lake_skill_crystal_enhance,
        &mut undo,
        &LegalAction::UseSkill {
            skill_id: SkillId::from(SKILL_BRAEVALAR_SECRET_WAYS),
        },
    );
    apply_action(
        &mut lake_skill_crystal_enhance,
        &mut undo,
        &LegalAction::ResolveChoice { choice_index: 1 },
    );
    assert_eq!(lake_skill_crystal_enhance.players[0].spent_crystals_this_turn.blue, 1);
    assert_eq!(
        lake_skill_crystal_enhance.players[0].crystals.blue, 1,
        "spent 1 Blue crystal and gained 1 Blue crystal from ManaEnhancement"
    );
    assert_eq!(
        lake_skill_crystal_enhance
            .interactive_skill_center
            .iter()
            .find_map(|p| match p.payload {
                mk_types::state::InteractiveSkillPayload::ManaEnhancement { marked_color } => {
                    Some(marked_color)
                }
                _ => None,
            }),
        Some(BasicManaColor::Blue)
    );
}

#[test]
fn song_of_wind_powered_with_white_source_die_does_not_offer_blue_die_lake_choice() {
    let mut state = solo_turn_state(&[CARD_SONG_OF_WIND], TimeOfDay::Day);
    state.source.dice = vec![
        SourceDie {
            id: SourceDieId::from(DIE_WHITE),
            color: ManaColor::White,
            is_depleted: false,
            taken_by_player_id: None,
        },
        SourceDie {
            id: SourceDieId::from(DIE_BLUE),
            color: ManaColor::Blue,
            is_depleted: false,
            taken_by_player_id: None,
        },
    ];
    let mut undo = UndoStack::new();

    let play_song = find_powered_play(&state, CARD_SONG_OF_WIND)
        .expect("Song of Wind powered should be playable with White source die");
    apply_action(&mut state, &mut undo, &play_song);

    assert!(state.players[0].pending.active.is_none());
    assert_eq!(state.players[0].move_points, 2);
    assert_eq!(state.players[0].used_die_ids, vec![SourceDieId::from(DIE_WHITE)]);
    assert_eq!(
        state.source.dice[0].taken_by_player_id.as_ref(),
        Some(&state.players[0].id)
    );
    assert!(state.source.dice[1].taken_by_player_id.is_none());
    assert!(!has_lake_zero_modifier(&state));
}

#[test]
fn song_of_wind_powered_lake_accept_succeeds_with_cannot_power_spells_blue_token() {
    let mut state = solo_turn_state(&[CARD_SONG_OF_WIND], TimeOfDay::Day);
    state.players[0].pure_mana = vec![
        make_token(ManaColor::White, false),
        make_token(ManaColor::Blue, true),
    ];
    let mut undo = UndoStack::new();

    let play_song = find_powered_play(&state, CARD_SONG_OF_WIND)
        .expect("Song of Wind powered should be playable with White token");
    apply_action(&mut state, &mut undo, &play_song);
    assert!(matches!(
        state.players[0].pending.active,
        Some(ActivePending::Choice(ref c)) if matches!(c.resolution, ChoiceResolution::SongOfWindLake)
    ));

    apply_action(&mut state, &mut undo, &LegalAction::ResolveChoice { choice_index: 1 });
    assert!(state.players[0].pending.active.is_none());
    assert!(state.players[0].pure_mana.is_empty());
    assert!(has_lake_zero_modifier(&state));
}

#[test]
fn song_of_wind_powered_lake_accept_undo_restores_mana_and_removes_modifier() {
    // 1. Token payment undo
    let mut token_state = solo_turn_state(&[CARD_SONG_OF_WIND], TimeOfDay::Day);
    token_state.players[0].pure_mana = vec![
        make_token(ManaColor::White, false),
        make_token(ManaColor::Blue, false),
    ];
    let mut undo = UndoStack::new();
    let play_song = find_powered_play(&token_state, CARD_SONG_OF_WIND).unwrap();
    apply_action(&mut token_state, &mut undo, &play_song);
    apply_action(&mut token_state, &mut undo, &LegalAction::ResolveChoice { choice_index: 1 });
    assert!(token_state.players[0].pure_mana.is_empty());
    assert!(has_lake_zero_modifier(&token_state));
    assert!(enumerate_legal_actions_with_undo(&token_state, 0, &undo)
        .actions
        .iter()
        .any(|a| matches!(a, LegalAction::Undo)));

    apply_action(&mut token_state, &mut undo, &LegalAction::Undo);
    assert!(matches!(
        token_state.players[0].pending.active,
        Some(ActivePending::Choice(ref c)) if matches!(c.resolution, ChoiceResolution::SongOfWindLake)
    ));
    assert_eq!(token_state.players[0].pure_mana.len(), 1);
    assert_eq!(token_state.players[0].pure_mana[0].color, ManaColor::Blue);
    assert!(!has_lake_zero_modifier(&token_state));

    // 2. Source die payment undo
    let mut die_state = solo_turn_state(&[CARD_SONG_OF_WIND], TimeOfDay::Day);
    die_state.players[0].pure_mana = vec![make_token(ManaColor::White, false)];
    die_state.source.dice.push(SourceDie {
        id: SourceDieId::from(DIE_BLUE),
        color: ManaColor::Blue,
        is_depleted: false,
        taken_by_player_id: None,
    });
    let mut undo = UndoStack::new();
    let play_song = find_powered_play(&die_state, CARD_SONG_OF_WIND).unwrap();
    apply_action(&mut die_state, &mut undo, &play_song);
    apply_action(&mut die_state, &mut undo, &LegalAction::ResolveChoice { choice_index: 1 });
    assert_eq!(
        die_state.source.dice[0].taken_by_player_id.as_ref(),
        Some(&die_state.players[0].id)
    );
    assert!(die_state.players[0].used_die_ids.contains(&SourceDieId::from(DIE_BLUE)));
    assert!(has_lake_zero_modifier(&die_state));

    apply_action(&mut die_state, &mut undo, &LegalAction::Undo);
    assert!(matches!(
        die_state.players[0].pending.active,
        Some(ActivePending::Choice(ref c)) if matches!(c.resolution, ChoiceResolution::SongOfWindLake)
    ));
    assert!(die_state.source.dice[0].taken_by_player_id.is_none());
    assert!(die_state.players[0].used_die_ids.is_empty());
    assert!(!has_lake_zero_modifier(&die_state));
}

#[test]
fn song_of_wind_powered_lake_movement_succeeds_at_cost_0_after_accept_and_impassable_after_decline() {
    let lake_hex = HexCoord::new(-1, 0);
    let ocean_hex = HexCoord::new(-1, 1);

    // 1. Accept: Lake hex becomes passable at cost 0, while Ocean coastline stays impassable.
    let mut accept_state = solo_turn_state(&[CARD_SONG_OF_WIND], TimeOfDay::Day);
    assert_eq!(accept_state.players[0].position, Some(HexCoord::new(0, 0)));
    assert_eq!(
        accept_state.map.hexes.get(&ocean_hex.key()).unwrap().terrain,
        Terrain::Ocean
    );
    accept_state.map.hexes.get_mut(&lake_hex.key()).unwrap().terrain = Terrain::Lake;
    accept_state.players[0].pure_mana = vec![
        make_token(ManaColor::White, false),
        make_token(ManaColor::Blue, false),
    ];
    let mut undo = UndoStack::new();
    let play_song = find_powered_play(&accept_state, CARD_SONG_OF_WIND).unwrap();
    apply_action(&mut accept_state, &mut undo, &play_song);
    apply_action(&mut accept_state, &mut undo, &LegalAction::ResolveChoice { choice_index: 1 });
    assert_eq!(accept_state.players[0].move_points, 2);

    let ocean_entry = evaluate_move_entry(&accept_state, 0, ocean_hex);
    assert_eq!(ocean_entry.cost, None);
    assert_eq!(ocean_entry.block_reason, Some(MoveBlockReason::Impassable));

    let move_to_lake = enumerate_legal_actions(&accept_state, 0)
        .actions
        .into_iter()
        .find(|a| matches!(a, LegalAction::Move { target, .. } if *target == lake_hex))
        .expect("Lake hex should be a legal move target after accepting SongOfWindLake");
    assert!(matches!(move_to_lake, LegalAction::Move { cost: 0, .. }));
    apply_action(&mut accept_state, &mut undo, &move_to_lake);
    assert_eq!(accept_state.players[0].position, Some(lake_hex));
    assert_eq!(accept_state.players[0].move_points, 2);

    // 2. Decline: Lake hex remains impassable.
    let mut decline_state = solo_turn_state(&[CARD_SONG_OF_WIND], TimeOfDay::Day);
    decline_state.map.hexes.get_mut(&lake_hex.key()).unwrap().terrain = Terrain::Lake;
    decline_state.players[0].pure_mana = vec![
        make_token(ManaColor::White, false),
        make_token(ManaColor::Blue, false),
    ];
    let mut undo = UndoStack::new();
    let play_song = find_powered_play(&decline_state, CARD_SONG_OF_WIND).unwrap();
    apply_action(&mut decline_state, &mut undo, &play_song);
    apply_action(&mut decline_state, &mut undo, &LegalAction::ResolveChoice { choice_index: 0 });
    assert_eq!(decline_state.players[0].move_points, 2);

    assert!(!enumerate_legal_actions(&decline_state, 0)
        .actions
        .iter()
        .any(|a| matches!(a, LegalAction::Move { target, .. } if *target == lake_hex)));
    let entry = evaluate_move_entry(&decline_state, 0, lake_hex);
    assert_eq!(entry.cost, None);
    assert_eq!(entry.block_reason, Some(MoveBlockReason::Impassable));
}

// =========================================================================
// 6. GainAttack & GainAttackBowResolved with Altem Mages modifiers
// =========================================================================

#[test]
fn attack_and_bow_resolved_share_coldfire_and_siege_mirror_end_to_end() {
    let mut state = solo_turn_state(&[CARD_SWIFTNESS], TimeOfDay::Day);
    state.combat = Some(Box::new(CombatState {
        phase: CombatPhase::RangedSiege,
        enemies: vec![make_enemy(ENEMY_0, ENEMY_ORC_STONETHROWERS)],
        ..CombatState::default()
    }));
    state.players[0].pure_mana = vec![make_token(ManaColor::White, false)];
    install_self_modifier(&mut state, MOD_BOW, ModifierEffect::BowAttackTransformation);
    install_self_modifier(&mut state, MOD_COLDFIRE, ModifierEffect::TransformAttacksColdFire);
    install_self_modifier(&mut state, MOD_SIEGE, ModifierEffect::AddSiegeToAttacks);

    let mut undo = UndoStack::new();
    let play_swiftness =
        find_powered_play(&state, CARD_SWIFTNESS).expect("Swiftness powered should be playable");
    apply_action(&mut state, &mut undo, &play_swiftness);

    // Choice 0 = doubled Ranged (6), transformed to ColdFire and routed directly to Siege (6).
    let mut branch_ranged = state.clone();
    let mut undo_ranged = undo.clone();
    apply_action(
        &mut branch_ranged,
        &mut undo_ranged,
        &LegalAction::ResolveChoice { choice_index: 0 },
    );
    let atk = &branch_ranged.players[0].combat_accumulator.attack;
    assert_eq!(atk.ranged, 0);
    assert_eq!(atk.ranged_elements.cold_fire, 0);
    assert_eq!(atk.siege, 6);
    assert_eq!(atk.siege_elements.cold_fire, 6);

    // Choice 1 = Siege (3), transformed to ColdFire; AddSiegeToAttacks does not double-count Siege.
    let mut branch_siege = state;
    apply_action(
        &mut branch_siege,
        &mut undo,
        &LegalAction::ResolveChoice { choice_index: 1 },
    );
    let atk = &branch_siege.players[0].combat_accumulator.attack;
    assert_eq!(atk.ranged, 0);
    assert_eq!(atk.siege, 3);
    assert_eq!(atk.siege_elements.cold_fire, 3);
}

// =========================================================================
// 7. PureMagic & ManaBolt with mixed Basic + Gold + Black + restricted tokens
// =========================================================================

#[test]
fn pure_magic_and_mana_bolt_share_basic_token_filtering_end_to_end() {
    // Pure Magic in combat with Black (ignored), Green (cannot_power_spells=true), and Gold:
    // Pending choice has one option per payable basic color, in basic color order
    // [Red=Attack (Gold), Blue=Block (Gold), Green=Move (Green), White=Influence (Gold)];
    // Attack phase enumeration prunes non-attack options down to the single Attack choice (index 0).
    let mut pm_state = solo_turn_state(&[CARD_PURE_MAGIC], TimeOfDay::Day);
    pm_state.combat = Some(Box::new(CombatState {
        phase: CombatPhase::Attack,
        enemies: vec![make_enemy(ENEMY_0, ENEMY_ORC_STONETHROWERS)],
        ..CombatState::default()
    }));
    pm_state.players[0].pure_mana = vec![
        make_token(ManaColor::Black, false),
        make_token(ManaColor::Green, true),
        make_token(ManaColor::Gold, false),
    ];
    let mut undo = UndoStack::new();
    let play_pm = find_basic_play(&pm_state, CARD_PURE_MAGIC).expect("Pure Magic basic playable");
    apply_action(&mut pm_state, &mut undo, &play_pm);
    assert!(matches!(
        pm_state.players[0].pending.active,
        Some(ActivePending::Choice(ref c))
            if matches!(
                &c.resolution,
                ChoiceResolution::PureMagicConsume { token_colors }
                    if token_colors == &[ManaColor::Red, ManaColor::Blue, ManaColor::Green, ManaColor::White]
            )
    ));
    let pm_choices = enumerate_legal_actions(&pm_state, 0).actions;
    assert_eq!(pm_choices, vec![LegalAction::ResolveChoice { choice_index: 0 }]);
    apply_action(&mut pm_state, &mut undo, &pm_choices[0]);
    assert_eq!(pm_state.players[0].combat_accumulator.attack.normal, 4);
    assert_eq!(pm_state.players[0].pure_mana.len(), 2, "Gold token consumed, Black + Green remain");

    // Out of combat: Green (cannot_power_spells=true) is usable for Pure Magic Move 4.
    let mut pm_move = solo_turn_state(&[CARD_PURE_MAGIC], TimeOfDay::Day);
    pm_move.players[0].pure_mana = vec![
        make_token(ManaColor::Black, false),
        make_token(ManaColor::Green, true),
    ];
    let mut undo = UndoStack::new();
    let play_pm_move = find_basic_play(&pm_move, CARD_PURE_MAGIC).expect("Pure Magic basic playable");
    apply_action(&mut pm_move, &mut undo, &play_pm_move);
    assert_eq!(pm_move.players[0].move_points, 4);
    assert_eq!(pm_move.players[0].pure_mana.len(), 1, "Green token consumed, Black remains");

    // Mana Bolt in combat: both Gold token (index 0) and Blue crystal (index 1) can pay Blue
    // at Day, so ManaSourceSelect prompts first. Paying the Blue crystal (index 1) leaves
    // Black (ignored), Red (cannot_power_spells=true), and Gold → 4 ManaBoltTokenSelect choices.
    let mut mb_state = solo_turn_state(&[CARD_MANA_BOLT], TimeOfDay::Day);
    mb_state.combat = Some(Box::new(CombatState {
        phase: CombatPhase::Attack,
        enemies: vec![make_enemy(ENEMY_0, ENEMY_ORC_STONETHROWERS)],
        ..CombatState::default()
    }));
    mb_state.players[0].crystals.blue = 1;
    mb_state.players[0].pure_mana = vec![
        make_token(ManaColor::Black, false),
        make_token(ManaColor::Red, true),
        make_token(ManaColor::Gold, false),
    ];
    let mut undo = UndoStack::new();
    let play_mb = find_basic_play(&mb_state, CARD_MANA_BOLT).expect("Mana Bolt basic playable");
    apply_action(&mut mb_state, &mut undo, &play_mb);
    assert!(matches!(
        mb_state.players[0].pending.active,
        Some(ActivePending::Choice(ref c)) if matches!(c.resolution, ChoiceResolution::ManaSourceSelect { .. })
    ));
    // Pay via Blue crystal so Gold + Red + Black remain for Mana Bolt's token choice.
    apply_action(&mut mb_state, &mut undo, &LegalAction::ResolveChoice { choice_index: 1 });
    assert!(matches!(
        mb_state.players[0].pending.active,
        Some(ActivePending::Choice(ref c)) if matches!(c.resolution, ChoiceResolution::ManaBoltTokenSelect { .. })
    ));
    let mb_choices = enumerate_legal_actions(&mb_state, 0).actions;
    assert_eq!(mb_choices.len(), 4);
    // Index 0 consumes Red token (ColdFire Attack 7 in Attack phase).
    apply_action(&mut mb_state, &mut undo, &LegalAction::ResolveChoice { choice_index: 0 });
    assert_eq!(mb_state.players[0].combat_accumulator.attack.normal, 7);
    assert_eq!(mb_state.players[0].combat_accumulator.attack.normal_elements.cold_fire, 7);
    assert_eq!(mb_state.players[0].pure_mana.len(), 2, "Red token consumed, Black + Gold remain");
}

// =========================================================================
// 8. Offering basic (optional DiscardForCrystal) with wound-only remaining hand
// =========================================================================

#[test]
fn offering_basic_completes_cleanly_with_wound_only_remaining_hand() {
    let mut state = solo_turn_state(&[CARD_OFFERING, CARD_WOUND], TimeOfDay::Day);
    state.players[0].pure_mana = vec![make_token(ManaColor::Red, false)];
    let mut undo = UndoStack::new();

    let play_offering =
        find_basic_play(&state, CARD_OFFERING).expect("Offering basic should be playable");
    apply_action(&mut state, &mut undo, &play_offering);
    assert!(state.players[0].pending.active.is_none());
    assert_eq!(state.players[0].crystals.red, 1);
    assert_eq!(state.players[0].hand, vec![CardId::from(CARD_WOUND)]);
}

// =========================================================================
// 9. PossessAttackRestriction enforcement (#1508)
// =========================================================================

fn declare_targets(state: &mut GameState, undo: &mut UndoStack, player_idx: usize, indices: &[usize]) {
    for &idx in indices {
        let epoch = state.action_epoch;
        apply_legal_action(state, undo, player_idx, &LegalAction::SubsetSelect { index: idx }, epoch)
            .expect("SubsetSelect should execute");
    }
    if state.players[player_idx].pending.active.is_some() {
        let epoch = state.action_epoch;
        apply_legal_action(state, undo, player_idx, &LegalAction::SubsetConfirm, epoch)
            .expect("SubsetConfirm should execute");
    }
    assert!(
        state.combat.as_ref().unwrap().declared_attack_targets.is_some(),
        "declared_attack_targets must be set after declare_targets"
    );
}

fn has_resolve_attack(state: &GameState, player_idx: usize) -> bool {
    enumerate_legal_actions(state, player_idx)
        .actions
        .iter()
        .any(|a| matches!(a, LegalAction::ResolveAttack))
}

#[test]
fn possess_attack_cannot_target_possessed_enemy_solo_or_grouped() {
    let mut state = combat_block_state(
        &[CARD_CHARM],
        vec![
            make_enemy(ENEMY_0, ENEMY_PROWLERS),
            make_enemy(ENEMY_1, ENEMY_DIGGERS),
        ],
    );
    state.combat.as_mut().unwrap().phase = CombatPhase::Attack;
    let mut undo = UndoStack::new();

    let possess = find_powered_play(&state, CARD_CHARM).expect("Charm powered should be playable");
    apply_action(&mut state, &mut undo, &possess);
    // Choose Prowlers (index 0: attack 4 Physical, armor 3).
    apply_action(&mut state, &mut undo, &LegalAction::ResolveChoice { choice_index: 0 });
    assert_eq!(state.players[0].combat_accumulator.attack.normal, 4);

    // Solo against possessed Prowlers (armor 3): Possess's 4 Physical must not apply.
    let mut solo_possessed = state.clone();
    let mut solo_undo = undo.clone();
    declare_targets(&mut solo_possessed, &mut solo_undo, 0, &[0]);
    assert!(
        !has_resolve_attack(&solo_possessed, 0),
        "Possess attack must not be usable against the possessed enemy alone"
    );

    // Group [Prowlers, Diggers] (armor 6): add 3 unrestricted Physical so ignoring
    // Prowlers' restriction leaves 7 >= 6 (exposing a regression), while enforcing leaves 3 < 6.
    let mut group = state.clone();
    let mut group_undo = undo.clone();
    group.players[0].combat_accumulator.attack.normal += 3;
    group.players[0].combat_accumulator.attack.normal_elements.physical += 3;
    declare_targets(&mut group, &mut group_undo, 0, &[0, 1]);
    assert!(
        !has_resolve_attack(&group, 0),
        "Possess attack must not be usable against a group containing the possessed enemy"
    );

    // Solo against other enemy Diggers (armor 3): Possess's 4 Physical IS usable.
    declare_targets(&mut state, &mut undo, 0, &[1]);
    assert!(
        has_resolve_attack(&state, 0),
        "Possess attack must be usable against another enemy"
    );
}

fn possess_restriction_count(state: &GameState) -> usize {
    state
        .active_modifiers
        .iter()
        .filter(|m| matches!(&m.effect, ModifierEffect::PossessAttackRestriction { .. }))
        .count()
}

#[test]
fn possess_split_attack_preserves_restricted_pool_and_clears_after_spend() {
    let mut state = combat_block_state(
        &[CARD_CHARM],
        vec![
            make_enemy(ENEMY_0, ENEMY_GUARDSMEN), // attack 3 Physical, armor 7
            make_enemy(ENEMY_1, ENEMY_DIGGERS),   // attack 3 Physical, armor 3
        ],
    );
    state.combat.as_mut().unwrap().phase = CombatPhase::Attack;
    let mut undo = UndoStack::new();

    let possess = find_powered_play(&state, CARD_CHARM).unwrap();
    apply_action(&mut state, &mut undo, &possess);
    apply_action(&mut state, &mut undo, &LegalAction::ResolveChoice { choice_index: 0 });
    assert_eq!(state.players[0].combat_accumulator.attack.normal, 3);
    assert_eq!(possess_restriction_count(&state), 1);

    // Split attack: add 4 unrestricted Fire alongside Possess's 3 Physical (armor 7 on enemy_0).
    state.players[0].combat_accumulator.attack.normal += 4;
    state.players[0].combat_accumulator.attack.normal_elements.fire += 4;

    // Resolving enemy_1 (Diggers, armor 3) consumes Possess's restriction (no phantom subtraction later).
    let mut after_other = state.clone();
    let mut other_undo = undo.clone();
    declare_targets(&mut after_other, &mut other_undo, 0, &[1]);
    assert!(has_resolve_attack(&after_other, 0));
    apply_action(&mut after_other, &mut other_undo, &LegalAction::ResolveAttack);
    assert!(after_other.combat.as_ref().unwrap().enemies[1].is_defeated);
    assert_eq!(possess_restriction_count(&after_other), 0);

    // Fresh 7 Physical against surviving enemy_0 (armor 7) must not be reduced by the spent restriction.
    after_other.players[0].combat_accumulator.attack.normal += 7;
    after_other.players[0].combat_accumulator.attack.normal_elements.physical += 7;
    declare_targets(&mut after_other, &mut other_undo, 0, &[0]);
    assert!(
        has_resolve_attack(&after_other, 0),
        "spent Possess restriction must not subtract from later unrestricted attack"
    );
    apply_action(&mut after_other, &mut other_undo, &LegalAction::ResolveAttack);
    assert!(after_other.combat.as_ref().unwrap().enemies[0].is_defeated);

    // Resolving enemy_0 with unrestricted attack only preserves Possess's 3 Physical for enemy_1.
    state.players[0].combat_accumulator.attack.normal += 3;
    state.players[0].combat_accumulator.attack.normal_elements.fire += 3;
    declare_targets(&mut state, &mut undo, 0, &[0]);
    assert!(has_resolve_attack(&state, 0));
    apply_action(&mut state, &mut undo, &LegalAction::ResolveAttack);
    assert!(state.combat.as_ref().unwrap().enemies[0].is_defeated);
    assert_eq!(
        state.players[0].combat_accumulator.assigned_attack.normal_elements,
        ElementalValues {
            physical: 0,
            fire: 7,
            ice: 0,
            cold_fire: 0,
        }
    );
    assert_eq!(possess_restriction_count(&state), 1);

    // Remaining 3 Physical from Possess defeats enemy_1 (armor 3) and removes the restriction.
    declare_targets(&mut state, &mut undo, 0, &[0]);
    assert!(has_resolve_attack(&state, 0));
    apply_action(&mut state, &mut undo, &LegalAction::ResolveAttack);
    assert!(state.combat.as_ref().unwrap().enemies[1].is_defeated);
    assert_eq!(possess_restriction_count(&state), 0);
}

#[test]
fn possess_element_fidelity_and_transform_cold_fire() {
    // 1. Fire attack copied from Fire Mages (6 Fire, armor 5) hits Ice Mages (armor 6)
    //    and is excluded against Fire Mages even with 4 unrestricted Physical (4 < 5).
    let mut state = combat_block_state(
        &[CARD_CHARM],
        vec![
            make_enemy(ENEMY_0, ENEMY_FIRE_MAGES),
            make_enemy(ENEMY_1, ENEMY_ICE_MAGES),
        ],
    );
    state.combat.as_mut().unwrap().phase = CombatPhase::Attack;
    let mut undo = UndoStack::new();
    let possess = find_powered_play(&state, CARD_CHARM).unwrap();
    apply_action(&mut state, &mut undo, &possess);
    apply_action(&mut state, &mut undo, &LegalAction::ResolveChoice { choice_index: 0 });
    assert_eq!(state.players[0].combat_accumulator.attack.normal_elements.fire, 6);

    let mut vs_ice = state.clone();
    let mut ice_undo = undo.clone();
    declare_targets(&mut vs_ice, &mut ice_undo, 0, &[1]);
    assert!(has_resolve_attack(&vs_ice, 0), "6 Fire should defeat Ice Mages (armor 6)");

    state.players[0].combat_accumulator.attack.normal += 4;
    state.players[0].combat_accumulator.attack.normal_elements.physical += 4;
    declare_targets(&mut state, &mut undo, 0, &[0]);
    assert!(!has_resolve_attack(&state, 0), "4 Physical alone must not defeat Fire Mages (armor 5)");

    // 2. TransformAttacksColdFire: exclusion tracks ColdFire, not the printed Physical element.
    let mut cf_state = combat_block_state(
        &[CARD_CHARM],
        vec![
            make_enemy(ENEMY_0, ENEMY_PROWLERS), // attack 4 Physical, armor 3
            make_enemy(ENEMY_1, ENEMY_DIGGERS),  // armor 3
        ],
    );
    cf_state.combat.as_mut().unwrap().phase = CombatPhase::Attack;
    install_self_modifier(&mut cf_state, MOD_COLDFIRE, ModifierEffect::TransformAttacksColdFire);
    let mut cf_undo = UndoStack::new();
    let possess = find_powered_play(&cf_state, CARD_CHARM).unwrap();
    apply_action(&mut cf_state, &mut cf_undo, &possess);
    apply_action(&mut cf_state, &mut cf_undo, &LegalAction::ResolveChoice { choice_index: 0 });
    assert_eq!(cf_state.players[0].combat_accumulator.attack.normal_elements.cold_fire, 4);

    // 4 unrestricted Physical IS usable against Prowlers because the exclusion is ColdFire.
    let mut with_phys = cf_state.clone();
    let mut phys_undo = cf_undo.clone();
    with_phys.players[0].combat_accumulator.attack.normal += 4;
    with_phys.players[0].combat_accumulator.attack.normal_elements.physical += 4;
    declare_targets(&mut with_phys, &mut phys_undo, 0, &[0]);
    assert!(has_resolve_attack(&with_phys, 0));
    apply_action(&mut with_phys, &mut phys_undo, &LegalAction::ResolveAttack);
    assert_eq!(
        with_phys.players[0].combat_accumulator.assigned_attack.normal_elements,
        ElementalValues {
            physical: 4,
            fire: 0,
            ice: 0,
            cold_fire: 0,
        }
    );

    // Without unrestricted attack, ColdFire from Possess cannot hit Prowlers, but defeats Diggers.
    let mut vs_prowlers = cf_state.clone();
    let mut prowlers_undo = cf_undo.clone();
    declare_targets(&mut vs_prowlers, &mut prowlers_undo, 0, &[0]);
    assert!(!has_resolve_attack(&vs_prowlers, 0));

    declare_targets(&mut cf_state, &mut cf_undo, 0, &[1]);
    assert!(has_resolve_attack(&cf_state, 0));
}

#[test]
fn possess_add_siege_to_attacks_defers_from_ranged_siege_and_blocks_in_attack() {
    // 1. Cast in RangedSiege with AddSiegeToAttacks: no premature Siege/Melee grant in RangedSiege;
    //    granted on entering Attack phase (with also_siege: true).
    let mut deferred = combat_block_state(
        &[CARD_CHARM],
        vec![
            make_enemy(ENEMY_0, ENEMY_PROWLERS), // attack 4 Physical, armor 3
            make_enemy(ENEMY_1, ENEMY_DIGGERS),  // Fortified, armor 3
        ],
    );
    deferred.combat.as_mut().unwrap().phase = CombatPhase::RangedSiege;
    install_self_modifier(&mut deferred, MOD_SIEGE, ModifierEffect::AddSiegeToAttacks);
    let mut deferred_undo = UndoStack::new();

    let possess = find_powered_play(&deferred, CARD_CHARM).unwrap();
    apply_action(&mut deferred, &mut deferred_undo, &possess);
    apply_action(
        &mut deferred,
        &mut deferred_undo,
        &LegalAction::ResolveChoice { choice_index: 0 },
    );
    assert_eq!(deferred.players[0].combat_accumulator.attack.normal, 0);
    assert_eq!(
        deferred.players[0].combat_accumulator.attack.siege_elements.physical,
        0
    );
    assert_eq!(possess_restriction_count(&deferred), 0);

    while deferred.combat.as_ref().unwrap().phase != CombatPhase::Attack {
        apply_action(&mut deferred, &mut deferred_undo, &LegalAction::EndCombatPhase);
    }
    assert_eq!(deferred.players[0].combat_accumulator.attack.normal, 0);
    assert_eq!(
        deferred.players[0].combat_accumulator.attack.siege_elements.physical,
        4
    );
    assert!(deferred.active_modifiers.iter().any(|m| matches!(
        &m.effect,
        ModifierEffect::PossessAttackRestriction {
            also_siege: true,
            element: Element::Physical,
            ..
        }
    )));

    // 2. Active Siege exclusion & preservation when AddSiegeToAttacks is active during RangedSiege.
    let mut state = combat_block_state(
        &[CARD_CHARM],
        vec![
            make_enemy(ENEMY_0, ENEMY_PROWLERS), // attack 4 Physical, armor 3
            make_enemy(ENEMY_1, ENEMY_DIGGERS),  // Fortified, armor 3
        ],
    );
    state.combat.as_mut().unwrap().phase = CombatPhase::RangedSiege;
    install_self_modifier(&mut state, MOD_SIEGE, ModifierEffect::AddSiegeToAttacks);
    // Simulate a siege-routed Possess restriction directly inside RangedSiege to exercise
    // the Siege pool exclusion, preservation, and complete consumption path.
    let pid = state.players[0].id.clone();
    state.players[0].combat_accumulator.attack.siege = 4;
    state.players[0].combat_accumulator.attack.siege_elements.physical = 4;
    state.active_modifiers.push(ActiveModifier {
        id: ModifierId::from(MOD_POSSESS_SIEGE_TEST),
        source: ModifierSource::Card {
            card_id: CardId::from(CARD_CHARM),
            player_id: pid.clone(),
        },
        duration: ModifierDuration::Combat,
        scope: ModifierScope::SelfScope,
        effect: ModifierEffect::PossessAttackRestriction {
            possessed_enemy_id: ENEMY_0.to_string(),
            attack_amount: 4,
            element: Element::Physical,
            elements: None,
            also_siege: true,
        },
        created_at_round: 1,
        created_by_player_id: pid,
    });
    let mut undo = UndoStack::new();

    // Possess's siege pool must not defeat enemy_0 alone or in a group.
    let mut solo = state.clone();
    let mut solo_undo = undo.clone();
    declare_targets(&mut solo, &mut solo_undo, 0, &[0]);
    assert!(!has_resolve_attack(&solo, 0));

    // Add 3 unrestricted Siege so ignoring Prowlers' restriction on [enemy_0, enemy_1]
    // (armor 6) leaves 7 >= 6, while enforcing leaves 3 < 6.
    let mut group = state.clone();
    let mut group_undo = undo.clone();
    group.players[0].combat_accumulator.attack.siege += 3;
    group.players[0].combat_accumulator.attack.siege_elements.physical += 3;
    declare_targets(&mut group, &mut group_undo, 0, &[0, 1]);
    assert!(!has_resolve_attack(&group, 0));

    // Add 3 unrestricted Siege and resolve enemy_0: consumes only the 3 unrestricted Siege.
    state.players[0].combat_accumulator.attack.siege += 3;
    state.players[0].combat_accumulator.attack.siege_elements.physical += 3;
    declare_targets(&mut state, &mut undo, 0, &[0]);
    assert!(has_resolve_attack(&state, 0));
    apply_action(&mut state, &mut undo, &LegalAction::ResolveAttack);
    assert!(state.combat.as_ref().unwrap().enemies[0].is_defeated);
    assert_eq!(state.players[0].combat_accumulator.assigned_attack.siege_elements.physical, 3);
    assert!(state.active_modifiers.iter().any(|m| matches!(
        &m.effect,
        ModifierEffect::PossessAttackRestriction { also_siege: true, .. }
    )));

    // Preserved 4 Physical Siege defeats fortified enemy_1 and consumes the restriction completely.
    declare_targets(&mut state, &mut undo, 0, &[0]);
    assert!(has_resolve_attack(&state, 0));
    apply_action(&mut state, &mut undo, &LegalAction::ResolveAttack);
    assert!(state.combat.as_ref().unwrap().enemies[1].is_defeated);
    assert_eq!(possess_restriction_count(&state), 0);
}

#[test]
fn possess_double_physical_attacks_only_doubles_usable_physical() {
    let mut state = combat_block_state(
        &[CARD_CHARM],
        vec![
            make_enemy(ENEMY_0, ENEMY_PROWLERS),  // attack 4 Physical, armor 3
            make_enemy(ENEMY_1, ENEMY_GUARDSMEN), // armor 7
        ],
    );
    state.combat.as_mut().unwrap().phase = CombatPhase::Attack;
    install_self_modifier(&mut state, MOD_DOUBLE_PHYS, ModifierEffect::DoublePhysicalAttacks);
    let mut undo = UndoStack::new();

    let possess = find_powered_play(&state, CARD_CHARM).unwrap();
    apply_action(&mut state, &mut undo, &possess);
    apply_action(&mut state, &mut undo, &LegalAction::ResolveChoice { choice_index: 0 });

    // Targeting enemy_0 with no unrestricted attack must stay at 0 even when doubled.
    let mut solo = state.clone();
    let mut solo_undo = undo.clone();
    declare_targets(&mut solo, &mut solo_undo, 0, &[0]);
    assert!(!has_resolve_attack(&solo, 0));

    // Adding 2 unrestricted Physical doubles 2 -> 4 >= 3 on enemy_0, leaving Possess's 4 intact.
    state.players[0].combat_accumulator.attack.normal += 2;
    state.players[0].combat_accumulator.attack.normal_elements.physical += 2;
    declare_targets(&mut state, &mut undo, 0, &[0]);
    assert!(has_resolve_attack(&state, 0));
    apply_action(&mut state, &mut undo, &LegalAction::ResolveAttack);
    assert_eq!(state.players[0].combat_accumulator.assigned_attack.normal_elements.physical, 2);

    // Remaining 4 Physical doubles to 8 >= 7 against enemy_1.
    declare_targets(&mut state, &mut undo, 0, &[0]);
    assert!(has_resolve_attack(&state, 0));
    apply_action(&mut state, &mut undo, &LegalAction::ResolveAttack);
    assert!(state.combat.as_ref().unwrap().enemies[1].is_defeated);
}

#[test]
fn possess_two_casts_in_three_enemy_combat_and_zero_attack_skip() {
    // Two Possess casts in a 3-enemy combat: A (4), B (3), C (armor 7).
    let mut state = combat_block_state(
        &[CARD_CHARM, CARD_CHARM],
        vec![
            make_enemy(ENEMY_0, ENEMY_PROWLERS),  // 4 Physical, armor 3
            make_enemy(ENEMY_1, ENEMY_DIGGERS),   // 3 Physical, armor 3
            make_enemy(ENEMY_2, ENEMY_GUARDSMEN), // armor 7
        ],
    );
    state.combat.as_mut().unwrap().phase = CombatPhase::Attack;
    state.players[0].pure_mana.push(make_token(ManaColor::White, false));
    state.players[0].pure_mana.push(make_token(ManaColor::Black, false));
    let mut undo = UndoStack::new();

    for target_choice in [0, 1] {
        let possess = find_powered_play(&state, CARD_CHARM).unwrap();
        apply_action(&mut state, &mut undo, &possess);
        apply_action(
            &mut state,
            &mut undo,
            &LegalAction::ResolveChoice {
                choice_index: target_choice,
            },
        );
    }
    assert_eq!(state.players[0].combat_accumulator.attack.normal, 7);
    assert_eq!(possess_restriction_count(&state), 2);

    // [A, B] (armor 6) with 3 unrestricted Physical added: excluding only A leaves 6 >= 6,
    // excluding only B leaves 7 >= 6, while excluding both leaves 3 < 6.
    let mut ab = state.clone();
    let mut ab_undo = undo.clone();
    ab.players[0].combat_accumulator.attack.normal += 3;
    ab.players[0].combat_accumulator.attack.normal_elements.physical += 3;
    declare_targets(&mut ab, &mut ab_undo, 0, &[0, 1]);
    assert!(!has_resolve_attack(&ab, 0));

    // [C] uses and consumes both (7 >= 7).
    let mut c = state.clone();
    let mut c_undo = undo.clone();
    declare_targets(&mut c, &mut c_undo, 0, &[2]);
    assert!(has_resolve_attack(&c, 0));
    apply_action(&mut c, &mut c_undo, &LegalAction::ResolveAttack);
    assert_eq!(possess_restriction_count(&c), 0);

    // [A] retains B's 3 Physical (defeats A, armor 3), consumes B's restriction, keeps A's 4.
    declare_targets(&mut state, &mut undo, 0, &[0]);
    assert!(has_resolve_attack(&state, 0));
    apply_action(&mut state, &mut undo, &LegalAction::ResolveAttack);
    assert_eq!(state.players[0].combat_accumulator.assigned_attack.normal_elements.physical, 3);
    assert_eq!(possess_restriction_count(&state), 1);
    assert!(state.active_modifiers.iter().any(|m| matches!(
        &m.effect,
        ModifierEffect::PossessAttackRestriction { possessed_enemy_id, .. } if possessed_enemy_id == ENEMY_0
    )));

    // Zero base attack (Orc Summoners): pushes EnemySkipAttack and NO PossessAttackRestriction.
    let mut summoner_state = combat_block_state(
        &[CARD_CHARM],
        vec![make_enemy(ENEMY_0, ENEMY_ORC_SUMMONERS)],
    );
    summoner_state.combat.as_mut().unwrap().phase = CombatPhase::Attack;
    let mut summoner_undo = UndoStack::new();
    let possess = find_powered_play(&summoner_state, CARD_CHARM).unwrap();
    apply_action(&mut summoner_state, &mut summoner_undo, &possess);
    assert!(summoner_state.active_modifiers.iter().any(|m| matches!(
        &m.effect,
        ModifierEffect::EnemySkipAttack
    )));
    assert_eq!(possess_restriction_count(&summoner_state), 0);
}

#[test]
fn possess_undo_and_coop_scoping() {
    // 1. Undo after casting Possess and after resolving an attack restores state and modifiers.
    let mut state = combat_block_state(
        &[CARD_CHARM],
        vec![
            make_enemy(ENEMY_0, ENEMY_PROWLERS),
            make_enemy(ENEMY_1, ENEMY_DIGGERS),
        ],
    );
    state.combat.as_mut().unwrap().phase = CombatPhase::Attack;
    let mut undo = UndoStack::new();

    let possess = find_powered_play(&state, CARD_CHARM).unwrap();
    apply_action(&mut state, &mut undo, &possess);
    apply_action(&mut state, &mut undo, &LegalAction::ResolveChoice { choice_index: 0 });
    assert_eq!(possess_restriction_count(&state), 1);

    declare_targets(&mut state, &mut undo, 0, &[1]);
    apply_action(&mut state, &mut undo, &LegalAction::ResolveAttack);
    assert_eq!(possess_restriction_count(&state), 0);
    assert_eq!(state.players[0].combat_accumulator.assigned_attack.normal_elements.physical, 4);

    // Undo ResolveAttack -> restores restriction and unspends attack.
    apply_action(&mut state, &mut undo, &LegalAction::Undo);
    assert_eq!(possess_restriction_count(&state), 1);
    assert_eq!(state.players[0].combat_accumulator.assigned_attack.normal_elements.physical, 0);

    // Undo SubsetSelect + ResolveChoice + PlayCardPowered -> restores no restriction.
    for _ in 0..3 {
        if !enumerate_legal_actions_with_undo(&state, 0, &undo)
            .actions
            .iter()
            .any(|a| matches!(a, LegalAction::Undo))
        {
            break;
        }
        apply_action(&mut state, &mut undo, &LegalAction::Undo);
    }
    assert_eq!(possess_restriction_count(&state), 0);

    // 2. Co-op assault: Player 1's Possess restriction must not affect Player 0.
    let mut coop = create_two_player_game(42, Hero::Arythea, Hero::Tovak);
    coop.round_phase = RoundPhase::PlayerTurns;
    coop.time_of_day = TimeOfDay::Night;
    coop.current_player_index = 1;
    coop.source.dice.clear();
    coop.players[1].hand = vec![CardId::from(CARD_CHARM)];
    coop.players[1].pure_mana = vec![
        make_token(ManaColor::White, false),
        make_token(ManaColor::Black, false),
    ];
    let p0_id = coop.players[0].id.to_string();
    let p1_id = coop.players[1].id.to_string();
    coop.combat = Some(Box::new(CombatState {
        phase: CombatPhase::Attack,
        combat_context: CombatContext::CooperativeAssault,
        enemies: vec![
            make_enemy(ENEMY_0, ENEMY_PROWLERS),
            make_enemy(ENEMY_1, ENEMY_DIGGERS),
        ],
        enemy_assignments: Some(
            [
                (p0_id, vec![ENEMY_0.to_string(), ENEMY_1.to_string()]),
                (p1_id, vec![ENEMY_0.to_string(), ENEMY_1.to_string()]),
            ]
            .into_iter()
            .collect(),
        ),
        ..CombatState::default()
    }));
    let mut coop_undo = UndoStack::new();
    let possess = enumerate_legal_actions(&coop, 1)
        .actions
        .into_iter()
        .find(|a| matches!(a, LegalAction::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_CHARM))
        .unwrap();
    let epoch = coop.action_epoch;
    apply_legal_action(&mut coop, &mut coop_undo, 1, &possess, epoch).unwrap();
    let epoch = coop.action_epoch;
    apply_legal_action(&mut coop, &mut coop_undo, 1, &LegalAction::ResolveChoice { choice_index: 0 }, epoch).unwrap();
    assert_eq!(possess_restriction_count(&coop), 1);

    // Player 0 attacks enemy_0 with 4 Physical -> unaffected by Player 1's restriction.
    coop.current_player_index = 0;
    coop.players[0].combat_accumulator.attack.normal = 4;
    coop.players[0].combat_accumulator.attack.normal_elements.physical = 4;
    let mut p0_vs_0 = coop.clone();
    let mut p0_undo = coop_undo.clone();
    declare_targets(&mut p0_vs_0, &mut p0_undo, 0, &[0]);
    assert!(has_resolve_attack(&p0_vs_0, 0));

    // Player 0 resolving enemy_1 must NOT remove Player 1's restriction.
    coop.players[0].combat_accumulator.attack.normal = 4;
    coop.players[0].combat_accumulator.attack.normal_elements.physical = 4;
    declare_targets(&mut coop, &mut coop_undo, 0, &[1]);
    assert!(has_resolve_attack(&coop, 0));
    let epoch = coop.action_epoch;
    apply_legal_action(&mut coop, &mut coop_undo, 0, &LegalAction::ResolveAttack, epoch).unwrap();
    assert_eq!(possess_restriction_count(&coop), 1);
}

#[test]
fn possess_attack_restriction_deserializes_legacy_and_multi_element_json() {
    let legacy_2 = serde_json::json!({
        "type": "possess_attack_restriction",
        "possessed_enemy_id": ENEMY_0,
        "attack_amount": 4
    });
    let parsed_2: ModifierEffect =
        serde_json::from_value(legacy_2).expect("legacy 2-field JSON should parse");
    assert_eq!(
        parsed_2,
        ModifierEffect::PossessAttackRestriction {
            possessed_enemy_id: ENEMY_0.to_string(),
            attack_amount: 4,
            element: Element::Physical,
            elements: None,
            also_siege: false,
        }
    );

    let legacy_4 = serde_json::json!({
        "type": "possess_attack_restriction",
        "possessed_enemy_id": ENEMY_0,
        "attack_amount": 6,
        "element": "fire",
        "also_siege": true
    });
    let parsed_4: ModifierEffect =
        serde_json::from_value(legacy_4).expect("legacy 4-field JSON should parse");
    assert_eq!(
        parsed_4,
        ModifierEffect::PossessAttackRestriction {
            possessed_enemy_id: ENEMY_0.to_string(),
            attack_amount: 6,
            element: Element::Fire,
            elements: None,
            also_siege: true,
        }
    );

    let multi = ModifierEffect::PossessAttackRestriction {
        possessed_enemy_id: ENEMY_0.to_string(),
        attack_amount: 6,
        element: Element::Fire,
        elements: Some(ElementalValues {
            physical: 0,
            fire: 3,
            ice: 3,
            cold_fire: 0,
        }),
        also_siege: false,
    };
    let encoded = serde_json::to_value(&multi).expect("multi-element should serialize");
    let decoded: ModifierEffect =
        serde_json::from_value(encoded).expect("multi-element should deserialize");
    assert_eq!(decoded, multi);
}

fn possess_pending_count(state: &GameState) -> usize {
    state
        .active_modifiers
        .iter()
        .filter(|m| matches!(&m.effect, ModifierEffect::PossessPendingAttack { .. }))
        .count()
}

#[test]
fn possess_cast_in_ranged_siege_grants_attack_in_attack_phase() {
    let mut state = combat_block_state(
        &[CARD_CHARM],
        vec![
            make_enemy(ENEMY_0, ENEMY_PROWLERS), // attack 4 Physical, armor 3
            make_enemy(ENEMY_1, ENEMY_DIGGERS),  // attack 3 Physical, armor 3
        ],
    );
    state.combat.as_mut().unwrap().phase = CombatPhase::RangedSiege;
    let mut undo = UndoStack::new();

    let possess = find_powered_play(&state, CARD_CHARM).unwrap();
    apply_action(&mut state, &mut undo, &possess);
    apply_action(&mut state, &mut undo, &LegalAction::ResolveChoice { choice_index: 0 });
    assert_eq!(state.players[0].combat_accumulator.attack.normal, 0);
    assert_eq!(possess_pending_count(&state), 1);
    assert_eq!(possess_restriction_count(&state), 0);

    // Transition RangedSiege -> Block: pending grant survives; enemy_0 does not attack.
    apply_action(&mut state, &mut undo, &LegalAction::EndCombatPhase);
    assert_eq!(state.combat.as_ref().unwrap().phase, CombatPhase::Block);
    assert_eq!(state.players[0].combat_accumulator.attack.normal, 0);
    assert_eq!(possess_pending_count(&state), 1);
    assert!(state.active_modifiers.iter().any(|m| matches!(
        (&m.scope, &m.effect),
        (ModifierScope::OneEnemy { enemy_id }, ModifierEffect::EnemySkipAttack) if enemy_id == ENEMY_0
    )));

    // Block -> AssignDamage -> Attack grants 4 Physical Melee and activates restriction.
    while state.combat.as_ref().unwrap().phase != CombatPhase::Attack {
        apply_action(&mut state, &mut undo, &LegalAction::EndCombatPhase);
    }
    assert_eq!(state.players[0].combat_accumulator.attack.normal, 4);
    assert_eq!(
        state.players[0].combat_accumulator.attack.normal_elements.physical,
        4
    );
    assert_eq!(possess_pending_count(&state), 0);
    assert_eq!(possess_restriction_count(&state), 1);

    // Possessed attack cannot target enemy_0 solo or grouped.
    let mut solo = state.clone();
    let mut solo_undo = undo.clone();
    declare_targets(&mut solo, &mut solo_undo, 0, &[0]);
    assert!(!has_resolve_attack(&solo, 0));

    let mut group = state.clone();
    let mut group_undo = undo.clone();
    group.players[0].combat_accumulator.attack.normal += 3;
    group.players[0].combat_accumulator.attack.normal_elements.physical += 3;
    declare_targets(&mut group, &mut group_undo, 0, &[0, 1]);
    assert!(!has_resolve_attack(&group, 0));

    // Possessed attack CAN defeat enemy_1 (armor 3).
    declare_targets(&mut state, &mut undo, 0, &[1]);
    assert!(has_resolve_attack(&state, 0));
    apply_action(&mut state, &mut undo, &LegalAction::ResolveAttack);
    assert!(state.combat.as_ref().unwrap().enemies[1].is_defeated);
    assert_eq!(possess_restriction_count(&state), 0);
}

#[test]
fn possess_cast_in_block_phase_defers_until_attack_phase() {
    let mut state = combat_block_state(
        &[CARD_CHARM],
        vec![
            make_enemy(ENEMY_0, ENEMY_PROWLERS), // attack 4 Physical, armor 3
            make_enemy(ENEMY_1, ENEMY_DIGGERS),  // attack 3 Physical, armor 3
        ],
    );
    state.combat.as_mut().unwrap().phase = CombatPhase::Block;
    let mut undo = UndoStack::new();

    let possess = find_powered_play(&state, CARD_CHARM).unwrap();
    apply_action(&mut state, &mut undo, &possess);
    apply_action(&mut state, &mut undo, &LegalAction::ResolveChoice { choice_index: 0 });
    assert_eq!(state.players[0].combat_accumulator.attack.normal, 0);
    assert_eq!(possess_pending_count(&state), 1);

    // Block -> AssignDamage: still deferred.
    apply_action(&mut state, &mut undo, &LegalAction::EndCombatPhase);
    assert_eq!(state.combat.as_ref().unwrap().phase, CombatPhase::AssignDamage);
    assert_eq!(state.players[0].combat_accumulator.attack.normal, 0);
    assert_eq!(possess_pending_count(&state), 1);

    // AssignDamage -> Attack: granted now.
    apply_action(&mut state, &mut undo, &LegalAction::EndCombatPhase);
    assert_eq!(state.combat.as_ref().unwrap().phase, CombatPhase::Attack);
    assert_eq!(state.players[0].combat_accumulator.attack.normal, 4);
    assert_eq!(possess_pending_count(&state), 0);
    assert_eq!(possess_restriction_count(&state), 1);
}

#[test]
fn possess_forfeits_deferred_attack_if_enemy_defeated_before_attack_phase() {
    let mut state = combat_block_state(
        &[CARD_CHARM],
        vec![
            make_enemy(ENEMY_0, ENEMY_PROWLERS), // attack 4 Physical, armor 3
            make_enemy(ENEMY_1, ENEMY_DIGGERS),  // armor 3
        ],
    );
    state.combat.as_mut().unwrap().phase = CombatPhase::RangedSiege;
    state.interactive_skill_center.push(mk_types::state::InteractiveSkillPlacement {
        skill_id: SkillId::from(SKILL_TOVAK_MANA_OVERLOAD),
        owner_id: state.players[0].id.clone(),
        placement_turn: 1,
        payload: mk_types::state::InteractiveSkillPayload::ManaOverload {
            marked_color: ManaColor::White,
        },
    });
    state.turn_number = 2;
    let mut undo = UndoStack::new();

    let possess = find_powered_play(&state, CARD_CHARM).unwrap();
    apply_action(&mut state, &mut undo, &possess);
    apply_action(&mut state, &mut undo, &LegalAction::ResolveChoice { choice_index: 0 });
    assert_eq!(possess_pending_count(&state), 1);
    assert!(state.interactive_skill_center.is_empty());

    // Defeat possessed enemy_0 in RangedSiege with 3 Ranged Physical.
    state.players[0].combat_accumulator.attack.ranged = 3;
    state.players[0].combat_accumulator.attack.ranged_elements.physical = 3;
    declare_targets(&mut state, &mut undo, 0, &[0]);
    apply_action(&mut state, &mut undo, &LegalAction::ResolveAttack);
    assert!(state.combat.as_ref().unwrap().enemies[0].is_defeated);

    // Advance to Attack: deferred grant (and attached Overload bonus) is forfeited.
    while state.combat.as_ref().unwrap().phase != CombatPhase::Attack {
        apply_action(&mut state, &mut undo, &LegalAction::EndCombatPhase);
    }
    assert_eq!(state.players[0].combat_accumulator.attack.normal, 0);
    assert_eq!(possess_pending_count(&state), 0);
    assert_eq!(possess_restriction_count(&state), 0);
}

#[test]
fn possess_deferred_grant_applies_transform_cold_fire_at_attack_phase() {
    let mut state = combat_block_state(
        &[CARD_CHARM],
        vec![
            make_enemy(ENEMY_0, ENEMY_PROWLERS), // attack 4 Physical, armor 3
            make_enemy(ENEMY_1, ENEMY_DIGGERS),  // armor 3
        ],
    );
    state.combat.as_mut().unwrap().phase = CombatPhase::RangedSiege;
    let mut undo = UndoStack::new();

    let possess = find_powered_play(&state, CARD_CHARM).unwrap();
    apply_action(&mut state, &mut undo, &possess);
    apply_action(&mut state, &mut undo, &LegalAction::ResolveChoice { choice_index: 0 });

    // Transition to Block, then install TransformAttacksColdFire before Attack phase.
    apply_action(&mut state, &mut undo, &LegalAction::EndCombatPhase);
    assert_eq!(state.combat.as_ref().unwrap().phase, CombatPhase::Block);
    install_self_modifier(&mut state, MOD_COLDFIRE, ModifierEffect::TransformAttacksColdFire);

    while state.combat.as_ref().unwrap().phase != CombatPhase::Attack {
        apply_action(&mut state, &mut undo, &LegalAction::EndCombatPhase);
    }
    assert_eq!(
        state.players[0].combat_accumulator.attack.normal_elements,
        ElementalValues {
            physical: 0,
            fire: 0,
            ice: 0,
            cold_fire: 4,
        }
    );
    assert!(state.active_modifiers.iter().any(|m| matches!(
        &m.effect,
        ModifierEffect::PossessAttackRestriction {
            element: Element::ColdFire,
            ..
        }
    )));
}

#[test]
fn possess_deferred_undo_and_coop_grant_to_owner() {
    // 1. Undo across AssignDamage -> Attack restores PossessPendingAttack.
    //    Undo across cast in RangedSiege removes PossessPendingAttack and restores Mana Overload.
    let mut state = combat_block_state(
        &[CARD_CHARM],
        vec![
            make_enemy(ENEMY_0, ENEMY_PROWLERS),
            make_enemy(ENEMY_1, ENEMY_DIGGERS),
        ],
    );
    state.combat.as_mut().unwrap().phase = CombatPhase::RangedSiege;
    state.turn_number = 2;
    let owner_id = state.players[0].id.clone();
    state.interactive_skill_center.push(mk_types::state::InteractiveSkillPlacement {
        skill_id: SkillId::from(SKILL_TOVAK_MANA_OVERLOAD),
        owner_id,
        placement_turn: 1,
        payload: mk_types::state::InteractiveSkillPayload::ManaOverload {
            marked_color: ManaColor::White,
        },
    });
    let mut undo = UndoStack::new();

    let possess = find_powered_play(&state, CARD_CHARM).unwrap();
    apply_action(&mut state, &mut undo, &possess);
    apply_action(&mut state, &mut undo, &LegalAction::ResolveChoice { choice_index: 0 });
    assert_eq!(possess_pending_count(&state), 1);
    assert!(state.interactive_skill_center.is_empty());

    // Undo choice + play restores Mana Overload placement and removes pending modifier.
    for _ in 0..2 {
        apply_action(&mut state, &mut undo, &LegalAction::Undo);
    }
    assert_eq!(possess_pending_count(&state), 0);
    assert_eq!(state.interactive_skill_center.len(), 1);

    // Re-cast and advance to Attack, then undo the AssignDamage -> Attack transition.
    let possess = find_powered_play(&state, CARD_CHARM).unwrap();
    apply_action(&mut state, &mut undo, &possess);
    apply_action(&mut state, &mut undo, &LegalAction::ResolveChoice { choice_index: 0 });
    while state.combat.as_ref().unwrap().phase != CombatPhase::Attack {
        apply_action(&mut state, &mut undo, &LegalAction::EndCombatPhase);
    }
    assert_eq!(state.players[0].combat_accumulator.attack.normal, 8);
    assert_eq!(possess_restriction_count(&state), 1);

    apply_action(&mut state, &mut undo, &LegalAction::Undo);
    assert_eq!(state.combat.as_ref().unwrap().phase, CombatPhase::AssignDamage);
    assert_eq!(state.players[0].combat_accumulator.attack.normal, 0);
    assert_eq!(possess_pending_count(&state), 1);
    assert_eq!(possess_restriction_count(&state), 0);

    // 2. Co-op assault: Player 1 casts Possess in Block; Player 0 ends AssignDamage -> Attack.
    //    Player 1 receives the deferred attack and restriction; Player 0 gets 0.
    let mut coop = create_two_player_game(42, Hero::Arythea, Hero::Tovak);
    coop.round_phase = RoundPhase::PlayerTurns;
    coop.time_of_day = TimeOfDay::Night;
    coop.current_player_index = 1;
    coop.source.dice.clear();
    coop.players[1].hand = vec![CardId::from(CARD_CHARM)];
    coop.players[1].pure_mana = vec![
        make_token(ManaColor::White, false),
        make_token(ManaColor::Black, false),
    ];
    let p0_id = coop.players[0].id.to_string();
    let p1_id = coop.players[1].id.to_string();
    coop.combat = Some(Box::new(CombatState {
        phase: CombatPhase::Block,
        combat_context: CombatContext::CooperativeAssault,
        enemies: vec![
            make_enemy(ENEMY_0, ENEMY_PROWLERS),
            make_enemy(ENEMY_1, ENEMY_DIGGERS),
        ],
        enemy_assignments: Some(
            [
                (p0_id, vec![ENEMY_0.to_string(), ENEMY_1.to_string()]),
                (p1_id, vec![ENEMY_0.to_string(), ENEMY_1.to_string()]),
            ]
            .into_iter()
            .collect(),
        ),
        ..CombatState::default()
    }));
    let mut coop_undo = UndoStack::new();
    let possess = enumerate_legal_actions(&coop, 1)
        .actions
        .into_iter()
        .find(|a| matches!(a, LegalAction::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_CHARM))
        .unwrap();
    let epoch = coop.action_epoch;
    apply_legal_action(&mut coop, &mut coop_undo, 1, &possess, epoch).unwrap();
    let epoch = coop.action_epoch;
    apply_legal_action(&mut coop, &mut coop_undo, 1, &LegalAction::ResolveChoice { choice_index: 0 }, epoch).unwrap();
    assert_eq!(possess_pending_count(&coop), 1);

    // Player 0 ends Block -> AssignDamage -> Attack.
    coop.current_player_index = 0;
    while coop.combat.as_ref().unwrap().phase != CombatPhase::Attack {
        let epoch = coop.action_epoch;
        apply_legal_action(&mut coop, &mut coop_undo, 0, &LegalAction::EndCombatPhase, epoch).unwrap();
    }
    assert_eq!(coop.players[0].combat_accumulator.attack.normal, 0);
    assert_eq!(coop.players[1].combat_accumulator.attack.normal, 4);
    assert_eq!(possess_pending_count(&coop), 0);
    assert_eq!(possess_restriction_count(&coop), 1);
    assert!(coop.active_modifiers.iter().any(|m| {
        m.created_by_player_id == coop.players[1].id
            && matches!(&m.effect, ModifierEffect::PossessAttackRestriction { .. })
    }));
}

#[test]
fn possess_pending_attack_transposition_key_and_combat_search_soundness() {
    use mk_engine::combat_search::{
        combat_transposition_key, search_combat, CombatSearchConfig,
    };

    let base = combat_block_state(
        &[],
        vec![
            make_enemy(ENEMY_0, ENEMY_PROWLERS), // attack 4 Physical, armor 3
            make_enemy(ENEMY_1, ENEMY_DIGGERS),  // armor 3
        ],
    );
    let mut base_assign = base;
    base_assign.combat.as_mut().unwrap().phase = CombatPhase::AssignDamage;
    let pid = base_assign.players[0].id.clone();
    let skip_modifier = ActiveModifier {
        id: ModifierId::from(MOD_POSSESS_SKIP_TEST),
        source: ModifierSource::Card {
            card_id: CardId::from(CARD_CHARM),
            player_id: pid.clone(),
        },
        duration: ModifierDuration::Combat,
        scope: ModifierScope::OneEnemy {
            enemy_id: ENEMY_0.to_string(),
        },
        effect: ModifierEffect::EnemySkipAttack,
        created_at_round: 1,
        created_by_player_id: pid.clone(),
    };
    base_assign.active_modifiers.push(skip_modifier.clone());

    let mut with_pending = base_assign.clone();
    with_pending.active_modifiers.push(ActiveModifier {
        id: ModifierId::from(MOD_POSSESS_PENDING_TEST),
        source: ModifierSource::Card {
            card_id: CardId::from(CARD_CHARM),
            player_id: pid.clone(),
        },
        duration: ModifierDuration::Combat,
        scope: ModifierScope::SelfScope,
        effect: ModifierEffect::PossessPendingAttack {
            possessed_enemy_id: ENEMY_0.to_string(),
            attack_amount: 4,
            element: Element::Physical,
            elements: None,
            mana_overload_bonus: 0,
        },
        created_at_round: 1,
        created_by_player_id: pid,
    });

    assert_ne!(
        combat_transposition_key(&base_assign),
        combat_transposition_key(&with_pending),
        "transposition key must distinguish PossessPendingAttack"
    );

    // Search must not prune the pending Possess attack via upper_bound and must defeat enemy_1.
    let result = search_combat(
        &with_pending,
        &CombatSearchConfig {
            node_limit: 5_000,
            seed_rollouts: 0,
            ..CombatSearchConfig::default()
        },
    );
    assert!(
        result.fame_gained > 0,
        "combat_search must find the kill from a deferred PossessPendingAttack"
    );
}

#[test]
fn possess_summoned_enemy_retains_deferred_attack_after_summon_cleanup() {
    let mut summoner = make_enemy(ENEMY_0, ENEMY_ORC_SUMMONERS);
    summoner.is_summoner_hidden = true;
    let mut summoned = make_enemy(ENEMY_1, ENEMY_PROWLERS); // attack 4 Physical
    summoned.origin = mk_types::state::CombatEnemyOrigin::Summoned {
        token_id: mk_types::ids::EnemyTokenId::from(format!("{ENEMY_PROWLERS}_1")),
        color: mk_types::enums::EnemyColor::Brown,
    };
    summoned.summoned_by_instance_id = Some(CombatInstanceId::from(ENEMY_0));

    let mut state = combat_block_state(&[CARD_CHARM], vec![summoner, summoned]);
    let mut undo = UndoStack::new();

    // Only the visible summoned monster is targetable -> auto-resolves.
    let possess = find_powered_play(&state, CARD_CHARM).unwrap();
    apply_action(&mut state, &mut undo, &possess);
    assert_eq!(state.players[0].combat_accumulator.attack.normal, 0);
    assert_eq!(possess_pending_count(&state), 1);

    // Block -> AssignDamage -> Attack removes the undefeated summoned enemy
    // while still granting its deferred 4 Physical Melee attack and restriction.
    while state.combat.as_ref().unwrap().phase != CombatPhase::Attack {
        apply_action(&mut state, &mut undo, &LegalAction::EndCombatPhase);
    }
    assert!(
        !state
            .combat
            .as_ref()
            .unwrap()
            .enemies
            .iter()
            .any(|e| e.instance_id.as_str() == ENEMY_1),
        "undefeated summoned enemy must be removed at AssignDamage -> Attack"
    );
    assert_eq!(state.players[0].combat_accumulator.attack.normal, 4);
    assert_eq!(
        state.players[0].combat_accumulator.attack.normal_elements.physical,
        4
    );
    assert_eq!(possess_pending_count(&state), 0);
    assert_eq!(possess_restriction_count(&state), 1);
    assert!(
        state.active_modifiers.iter().any(|m| matches!(
            &m.effect,
            ModifierEffect::PossessAttackRestriction {
                possessed_enemy_id,
                attack_amount: 4,
                ..
            } if possessed_enemy_id == ENEMY_0
        )),
        "PossessAttackRestriction must map to the returning Summoner (ENEMY_0), not the removed summon"
    );

    // Returning Orc Summoners (Armor 4) cannot be targeted by its own possessed summon's 4 Physical attack.
    declare_targets(&mut state, &mut undo, 0, &[0]);
    assert!(
        !has_resolve_attack(&state, 0),
        "possessed summoned attack must not allow defeating its own returning Summoner"
    );
}

#[test]
fn possess_copies_multi_attack_and_blue_city_defender_bonuses() {
    // 1. Hydra (attacks: [2 Physical, 2 Physical, 2 Physical], def.attack == 0) -> 6 Physical.
    let mut hydra = combat_block_state(&[CARD_CHARM], vec![make_enemy(ENEMY_0, ENEMY_HYDRA)]);
    hydra.combat.as_mut().unwrap().phase = CombatPhase::Attack;
    let mut undo = UndoStack::new();
    let possess = find_powered_play(&hydra, CARD_CHARM).unwrap();
    apply_action(&mut hydra, &mut undo, &possess);
    assert_eq!(hydra.players[0].combat_accumulator.attack.normal_elements.physical, 6);

    // 2. Blue City Fire Mages defender (6 Fire + 2 city bonus) -> 8 Fire.
    let mut defender = make_enemy(ENEMY_0, ENEMY_FIRE_MAGES);
    defender.is_required_for_conquest = true;
    let mut city = combat_block_state(&[CARD_CHARM], vec![defender]);
    {
        let combat = city.combat.as_mut().unwrap();
        combat.phase = CombatPhase::Attack;
        combat.city_color = Some(BasicManaColor::Blue);
    }
    let mut city_undo = UndoStack::new();
    let possess = find_powered_play(&city, CARD_CHARM).unwrap();
    apply_action(&mut city, &mut city_undo, &possess);
    assert_eq!(city.players[0].combat_accumulator.attack.normal_elements.fire, 8);
}

#[test]
fn possess_multi_attack_same_element_enemies_sum_all_attacks_and_ignore_abilities() {
    // Hydra: 3 x 2 Physical = 6 Physical (def.attack == 0).
    let mut hydra = combat_block_state(&[CARD_CHARM], vec![make_enemy(ENEMY_0, ENEMY_HYDRA)]);
    hydra.combat.as_mut().unwrap().phase = CombatPhase::Attack;
    let mut undo = UndoStack::new();
    let possess = find_powered_play(&hydra, CARD_CHARM).unwrap();
    apply_action(&mut hydra, &mut undo, &possess);
    assert_eq!(
        hydra.players[0].combat_accumulator.attack.normal_elements,
        ElementalValues {
            physical: 6,
            fire: 0,
            ice: 0,
            cold_fire: 0,
        }
    );
    assert!(hydra.active_modifiers.iter().any(|m| matches!(
        &m.effect,
        ModifierEffect::PossessAttackRestriction {
            attack_amount: 6,
            elements: Some(ElementalValues { physical: 6, fire: 0, ice: 0, cold_fire: 0 }),
            ..
        }
    )));

    // Heroes: attacks [5, 3] = 8 Physical (must NOT stop at def.attack == 5).
    let mut heroes = combat_block_state(&[CARD_CHARM], vec![make_enemy(ENEMY_0, ENEMY_HEROES)]);
    heroes.combat.as_mut().unwrap().phase = CombatPhase::Attack;
    let mut heroes_undo = UndoStack::new();
    let possess = find_powered_play(&heroes, CARD_CHARM).unwrap();
    apply_action(&mut heroes, &mut heroes_undo, &possess);
    assert_eq!(heroes.players[0].combat_accumulator.attack.normal_elements.physical, 8);

    // Crystal Sprites: 2 x 1 Ice = 2 Ice.
    let mut sprites =
        combat_block_state(&[CARD_CHARM], vec![make_enemy(ENEMY_0, ENEMY_CRYSTAL_SPRITES)]);
    sprites.combat.as_mut().unwrap().phase = CombatPhase::Attack;
    let mut sprites_undo = UndoStack::new();
    let possess = find_powered_play(&sprites, CARD_CHARM).unwrap();
    apply_action(&mut sprites, &mut sprites_undo, &possess);
    assert_eq!(sprites.players[0].combat_accumulator.attack.normal_elements.ice, 2);

    // Magic Familiars: 2 x 3 Physical = 6 Physical (Brutal is ignored).
    let mut familiars =
        combat_block_state(&[CARD_CHARM], vec![make_enemy(ENEMY_0, ENEMY_MAGIC_FAMILIARS)]);
    familiars.combat.as_mut().unwrap().phase = CombatPhase::Attack;
    let mut familiars_undo = UndoStack::new();
    let possess = find_powered_play(&familiars, CARD_CHARM).unwrap();
    apply_action(&mut familiars, &mut familiars_undo, &possess);
    assert_eq!(
        familiars.players[0].combat_accumulator.attack.normal_elements.physical,
        6
    );
}

#[test]
fn possess_mixed_element_multi_attack_restriction_coldfire_and_mana_overload() {
    // 1. Elemental Priests (3 Fire + 3 Ice) -> grants 3 Fire + 3 Ice, restricts both.
    let mut state = combat_block_state(
        &[CARD_CHARM],
        vec![
            make_enemy(ENEMY_0, ENEMY_ELEMENTAL_PRIESTS), // armor 4, Fire+Ice resist
            make_enemy(ENEMY_1, ENEMY_GUARDSMEN),         // armor 7
        ],
    );
    state.combat.as_mut().unwrap().phase = CombatPhase::Attack;
    let mut undo = UndoStack::new();
    let possess = find_powered_play(&state, CARD_CHARM).unwrap();
    apply_action(&mut state, &mut undo, &possess);
    apply_action(&mut state, &mut undo, &LegalAction::ResolveChoice { choice_index: 0 });
    assert_eq!(
        state.players[0].combat_accumulator.attack.normal_elements,
        ElementalValues {
            physical: 0,
            fire: 3,
            ice: 3,
            cold_fire: 0,
        }
    );

    // Solo against Elemental Priests (armor 4, Fire+Ice resist) with 3 unrestricted Physical:
    // excluding both 3 Fire and 3 Ice leaves 3 < 4, whereas leaking either adds 3/2 = 1 -> 4 >= 4.
    let mut solo = state.clone();
    let mut solo_undo = undo.clone();
    solo.players[0].combat_accumulator.attack.normal += 3;
    solo.players[0].combat_accumulator.attack.normal_elements.physical += 3;
    declare_targets(&mut solo, &mut solo_undo, 0, &[0]);
    assert!(!has_resolve_attack(&solo, 0));

    // Defeating Elemental Priests with 4 unrestricted Physical preserves both 3 Fire and 3 Ice
    // and their restriction, leaving 3 Fire + 3 Ice + 1 Physical = 7 >= 7 for Guardsmen.
    let mut split = state.clone();
    let mut split_undo = undo.clone();
    split.players[0].combat_accumulator.attack.normal += 4;
    split.players[0].combat_accumulator.attack.normal_elements.physical += 4;
    declare_targets(&mut split, &mut split_undo, 0, &[0]);
    assert!(has_resolve_attack(&split, 0));
    apply_action(&mut split, &mut split_undo, &LegalAction::ResolveAttack);
    assert!(split.combat.as_ref().unwrap().enemies[0].is_defeated);
    assert_eq!(
        split.players[0].combat_accumulator.assigned_attack.normal_elements,
        ElementalValues {
            physical: 4,
            fire: 0,
            ice: 0,
            cold_fire: 0,
        }
    );
    assert_eq!(possess_restriction_count(&split), 1);
    split.players[0].combat_accumulator.attack.normal += 1;
    split.players[0].combat_accumulator.attack.normal_elements.physical += 1;
    declare_targets(&mut split, &mut split_undo, 0, &[0]);
    assert!(has_resolve_attack(&split, 0));
    apply_action(&mut split, &mut split_undo, &LegalAction::ResolveAttack);
    assert!(split.combat.as_ref().unwrap().enemies[1].is_defeated);
    assert_eq!(possess_restriction_count(&split), 0);

    // Against Guardsmen (armor 7, no resist): 3 Fire + 3 Ice = 6 < 7; +1 Physical = 7 >= 7.
    let mut vs_other = state.clone();
    let mut other_undo = undo.clone();
    declare_targets(&mut vs_other, &mut other_undo, 0, &[1]);
    assert!(!has_resolve_attack(&vs_other, 0));
    vs_other.players[0].combat_accumulator.attack.normal += 1;
    vs_other.players[0].combat_accumulator.attack.normal_elements.physical += 1;
    assert!(has_resolve_attack(&vs_other, 0));
    apply_action(&mut vs_other, &mut other_undo, &LegalAction::ResolveAttack);
    assert!(vs_other.combat.as_ref().unwrap().enemies[1].is_defeated);
    assert_eq!(possess_restriction_count(&vs_other), 0);

    // 2. TransformAttacksColdFire converts both components to 6 ColdFire and restricts 6 ColdFire.
    let mut cf_state = combat_block_state(
        &[CARD_CHARM],
        vec![
            make_enemy(ENEMY_0, ENEMY_ELEMENTAL_PRIESTS),
            make_enemy(ENEMY_1, ENEMY_GUARDSMEN),
        ],
    );
    cf_state.combat.as_mut().unwrap().phase = CombatPhase::Attack;
    install_self_modifier(&mut cf_state, MOD_COLDFIRE, ModifierEffect::TransformAttacksColdFire);
    let mut cf_undo = UndoStack::new();
    let possess = find_powered_play(&cf_state, CARD_CHARM).unwrap();
    apply_action(&mut cf_state, &mut cf_undo, &possess);
    apply_action(&mut cf_state, &mut cf_undo, &LegalAction::ResolveChoice { choice_index: 0 });
    assert_eq!(
        cf_state.players[0].combat_accumulator.attack.normal_elements,
        ElementalValues {
            physical: 0,
            fire: 0,
            ice: 0,
            cold_fire: 6,
        }
    );
    assert!(cf_state.active_modifiers.iter().any(|m| matches!(
        &m.effect,
        ModifierEffect::PossessAttackRestriction {
            attack_amount: 6,
            elements: Some(ElementalValues { physical: 0, fire: 0, ice: 0, cold_fire: 6 }),
            ..
        }
    )));

    // 3. Mana Overload on mixed-element Elemental Priests presents 2-option choice (Fire vs Ice).
    let mut mo_state = combat_block_state(
        &[CARD_CHARM],
        vec![make_enemy(ENEMY_0, ENEMY_ELEMENTAL_PRIESTS)],
    );
    mo_state.combat.as_mut().unwrap().phase = CombatPhase::Attack;
    mo_state.turn_number = 2;
    let owner_id = mo_state.players[0].id.clone();
    mo_state.interactive_skill_center.push(mk_types::state::InteractiveSkillPlacement {
        skill_id: SkillId::from(SKILL_TOVAK_MANA_OVERLOAD),
        owner_id,
        placement_turn: 1,
        payload: mk_types::state::InteractiveSkillPayload::ManaOverload {
            marked_color: ManaColor::White,
        },
    });
    let mut mo_undo = UndoStack::new();
    let possess = find_powered_play(&mo_state, CARD_CHARM).unwrap();
    apply_action(&mut mo_state, &mut mo_undo, &possess);
    assert!(matches!(
        mo_state.players[0].pending.active,
        Some(ActivePending::Choice(ref choice))
            if matches!(
                choice.resolution,
                ChoiceResolution::ManaOverloadBonusSelect { ref targets, .. } if targets.len() == 2
            )
    ));
    // Choose Fire (+4 Fire -> 7 Fire + 3 Ice).
    apply_action(&mut mo_state, &mut mo_undo, &LegalAction::ResolveChoice { choice_index: 0 });
    assert_eq!(
        mo_state.players[0].combat_accumulator.attack.normal_elements,
        ElementalValues {
            physical: 0,
            fire: 7,
            ice: 3,
            cold_fire: 0,
        }
    );

    // 4. With TransformAttacksColdFire + Mana Overload, both components deduplicate to 1 ColdFire
    //    target and auto-apply +4 ColdFire (total 10 ColdFire).
    let mut mo_cf = combat_block_state(
        &[CARD_CHARM],
        vec![make_enemy(ENEMY_0, ENEMY_ELEMENTAL_PRIESTS)],
    );
    mo_cf.combat.as_mut().unwrap().phase = CombatPhase::Attack;
    mo_cf.turn_number = 2;
    let owner_id = mo_cf.players[0].id.clone();
    mo_cf.interactive_skill_center.push(mk_types::state::InteractiveSkillPlacement {
        skill_id: SkillId::from(SKILL_TOVAK_MANA_OVERLOAD),
        owner_id,
        placement_turn: 1,
        payload: mk_types::state::InteractiveSkillPayload::ManaOverload {
            marked_color: ManaColor::White,
        },
    });
    install_self_modifier(&mut mo_cf, MOD_COLDFIRE, ModifierEffect::TransformAttacksColdFire);
    let mut mo_cf_undo = UndoStack::new();
    let possess = find_powered_play(&mo_cf, CARD_CHARM).unwrap();
    apply_action(&mut mo_cf, &mut mo_cf_undo, &possess);
    assert!(mo_cf.players[0].pending.active.is_none());
    assert_eq!(
        mo_cf.players[0].combat_accumulator.attack.normal_elements,
        ElementalValues {
            physical: 0,
            fire: 0,
            ice: 0,
            cold_fire: 10,
        }
    );
}

#[test]
fn possess_city_bonuses_respect_defender_summon_rampager_and_ignore_abilities() {
    let run_city_possess = |city_color: BasicManaColor, enemies: Vec<CombatEnemy>, choice: usize| {
        let mut state = combat_block_state(&[CARD_CHARM], enemies);
        {
            let combat = state.combat.as_mut().unwrap();
            combat.phase = CombatPhase::Attack;
            combat.city_color = Some(city_color);
        }
        let mut undo = UndoStack::new();
        let possess = find_powered_play(&state, CARD_CHARM).unwrap();
        apply_action(&mut state, &mut undo, &possess);
        if state.players[0].pending.active.is_some() {
            apply_action(&mut state, &mut undo, &LegalAction::ResolveChoice { choice_index: choice });
        }
        state
    };

    // Blue City Fire Mages defender: 6 + 2 = 8 Fire, restriction excludes 8 Fire.
    let mut fire_def = make_enemy(ENEMY_0, ENEMY_FIRE_MAGES);
    fire_def.is_required_for_conquest = true;
    let s = run_city_possess(BasicManaColor::Blue, vec![fire_def], 0);
    assert_eq!(s.players[0].combat_accumulator.attack.normal_elements.fire, 8);
    assert!(s.active_modifiers.iter().any(|m| matches!(
        &m.effect,
        ModifierEffect::PossessAttackRestriction {
            attack_amount: 8,
            elements: Some(ElementalValues { physical: 0, fire: 8, ice: 0, cold_fire: 0 }),
            ..
        }
    )));

    // Blue City Ice Mages defender: 5 + 2 = 7 Ice.
    let mut ice_def = make_enemy(ENEMY_0, ENEMY_ICE_MAGES);
    ice_def.is_required_for_conquest = true;
    let s = run_city_possess(BasicManaColor::Blue, vec![ice_def], 0);
    assert_eq!(s.players[0].combat_accumulator.attack.normal_elements.ice, 7);

    // Blue City Lightning Dragon defender: 6 + 1 = 7 ColdFire.
    let mut cf_def = make_enemy(ENEMY_0, ENEMY_LIGHTNING_DRAGON);
    cf_def.is_required_for_conquest = true;
    let s = run_city_possess(BasicManaColor::Blue, vec![cf_def], 0);
    assert_eq!(s.players[0].combat_accumulator.attack.normal_elements.cold_fire, 7);

    // Blue City multi-attack Crystal Sprites defender: 2 x (1 + 2) = 6 Ice.
    let mut sprite_def = make_enemy(ENEMY_0, ENEMY_CRYSTAL_SPRITES);
    sprite_def.is_required_for_conquest = true;
    let s = run_city_possess(BasicManaColor::Blue, vec![sprite_def], 0);
    assert_eq!(s.players[0].combat_accumulator.attack.normal_elements.ice, 6);

    // Blue City provoked rampager (not required for conquest): NO city bonus (6 Fire).
    let rampager = make_enemy(ENEMY_0, ENEMY_FIRE_MAGES);
    let s = run_city_possess(BasicManaColor::Blue, vec![rampager], 0);
    assert_eq!(s.players[0].combat_accumulator.attack.normal_elements.fire, 6);

    // Enemy summoned by a Blue City defender DOES receive city bonus (6 + 2 = 8 Fire).
    let mut summoner = make_enemy(ENEMY_0, ENEMY_ORC_SUMMONERS);
    summoner.is_required_for_conquest = true;
    summoner.is_summoner_hidden = true;
    let mut summoned = make_enemy(ENEMY_1, ENEMY_FIRE_MAGES);
    summoned.summoned_by_instance_id = Some(CombatInstanceId::from(ENEMY_0));
    let s = run_city_possess(BasicManaColor::Blue, vec![summoner, summoned], 0);
    assert_eq!(s.players[0].combat_accumulator.attack.normal_elements.fire, 8);

    // Blue City zero-attack Summoner receives NO city bonus (0 attack, no restriction).
    let mut zero_def = make_enemy(ENEMY_0, ENEMY_ORC_SUMMONERS);
    zero_def.is_required_for_conquest = true;
    let s = run_city_possess(BasicManaColor::Blue, vec![zero_def], 0);
    assert_eq!(s.players[0].combat_accumulator.attack.normal, 0);
    assert_eq!(possess_restriction_count(&s), 0);

    // Red City / Green City physical defender: Brutal/Poison ignored (4 Physical).
    let mut red_def = make_enemy(ENEMY_0, ENEMY_PROWLERS);
    red_def.is_required_for_conquest = true;
    let s_red = run_city_possess(BasicManaColor::Red, vec![red_def.clone()], 0);
    assert_eq!(s_red.players[0].combat_accumulator.attack.normal_elements.physical, 4);
    let s_green = run_city_possess(BasicManaColor::Green, vec![red_def], 0);
    assert_eq!(s_green.players[0].combat_accumulator.attack.normal_elements.physical, 4);
}

#[test]
fn possess_deferred_multi_element_and_blue_city_bonuses_survive_to_attack() {
    // 1. Cast Possess in RangedSiege on Elemental Priests (3 Fire + 3 Ice) ->
    //    deferred PossessPendingAttack preserves both elements into Attack phase.
    let mut mixed = combat_block_state(
        &[CARD_CHARM],
        vec![
            make_enemy(ENEMY_0, ENEMY_ELEMENTAL_PRIESTS), // armor 4, Fire+Ice resist
            make_enemy(ENEMY_1, ENEMY_GUARDSMEN),         // armor 7
        ],
    );
    mixed.combat.as_mut().unwrap().phase = CombatPhase::RangedSiege;
    let mut mixed_undo = UndoStack::new();
    let possess = find_powered_play(&mixed, CARD_CHARM).unwrap();
    apply_action(&mut mixed, &mut mixed_undo, &possess);
    apply_action(&mut mixed, &mut mixed_undo, &LegalAction::ResolveChoice { choice_index: 0 });
    assert_eq!(mixed.players[0].combat_accumulator.attack.normal, 0);
    assert_eq!(possess_pending_count(&mixed), 1);

    while mixed.combat.as_ref().unwrap().phase != CombatPhase::Attack {
        apply_action(&mut mixed, &mut mixed_undo, &LegalAction::EndCombatPhase);
    }
    assert_eq!(
        mixed.players[0].combat_accumulator.attack.normal_elements,
        ElementalValues {
            physical: 0,
            fire: 3,
            ice: 3,
            cold_fire: 0,
        }
    );
    assert!(mixed.active_modifiers.iter().any(|m| matches!(
        &m.effect,
        ModifierEffect::PossessAttackRestriction {
            attack_amount: 6,
            elements: Some(ElementalValues { physical: 0, fire: 3, ice: 3, cold_fire: 0 }),
            ..
        }
    )));
    // Solo against Priests with 3 unrestricted Physical still fails (neither element leaks).
    mixed.players[0].combat_accumulator.attack.normal += 3;
    mixed.players[0].combat_accumulator.attack.normal_elements.physical += 3;
    declare_targets(&mut mixed, &mut mixed_undo, 0, &[0]);
    assert!(!has_resolve_attack(&mixed, 0));

    // 2. Cast Possess in Block on a Blue City Fire Mages defender (6 + 2 = 8 Fire) ->
    //    deferred grant applies full 8 Fire and restricts 8 Fire in Attack phase.
    let mut defender = make_enemy(ENEMY_0, ENEMY_FIRE_MAGES);
    defender.is_required_for_conquest = true;
    let mut city = combat_block_state(&[CARD_CHARM], vec![defender]);
    city.combat.as_mut().unwrap().city_color = Some(BasicManaColor::Blue);
    let mut city_undo = UndoStack::new();
    let possess = find_powered_play(&city, CARD_CHARM).unwrap();
    apply_action(&mut city, &mut city_undo, &possess);
    assert_eq!(city.players[0].combat_accumulator.attack.normal, 0);
    assert_eq!(possess_pending_count(&city), 1);

    while city.combat.as_ref().unwrap().phase != CombatPhase::Attack {
        apply_action(&mut city, &mut city_undo, &LegalAction::EndCombatPhase);
    }
    assert_eq!(
        city.players[0].combat_accumulator.attack.normal_elements.fire,
        8
    );
    assert!(city.active_modifiers.iter().any(|m| matches!(
        &m.effect,
        ModifierEffect::PossessAttackRestriction {
            attack_amount: 8,
            elements: Some(ElementalValues { physical: 0, fire: 8, ice: 0, cold_fire: 0 }),
            ..
        }
    )));
}

#[test]
fn possess_add_siege_leaves_preexisting_normal_untouched_and_consumes_in_ranged_siege() {
    // Pre-existing unrestricted normal 3 Physical (added before AddSiegeToAttacks) must NOT be
    // subtracted by a Possess restriction created while AddSiegeToAttacks is active.
    let mut state = combat_block_state(
        &[CARD_CHARM],
        vec![
            make_enemy(ENEMY_0, ENEMY_PROWLERS), // attack 4 Physical, armor 3
            make_enemy(ENEMY_1, ENEMY_DIGGERS),  // Fortified, armor 3
        ],
    );
    state.combat.as_mut().unwrap().phase = CombatPhase::Attack;
    state.players[0].combat_accumulator.attack.normal = 3;
    state.players[0].combat_accumulator.attack.normal_elements.physical = 3;
    install_self_modifier(&mut state, MOD_SIEGE, ModifierEffect::AddSiegeToAttacks);
    let mut undo = UndoStack::new();

    let possess = find_powered_play(&state, CARD_CHARM).unwrap();
    apply_action(&mut state, &mut undo, &possess);
    apply_action(
        &mut state,
        &mut undo,
        &LegalAction::ResolveChoice { choice_index: 0 },
    );
    assert_eq!(state.players[0].combat_accumulator.attack.normal, 3);
    assert_eq!(state.players[0].combat_accumulator.attack.siege, 4);

    // Pre-existing normal 3 defeats possessed enemy_0 while keeping Possess's siege 4 reserved.
    declare_targets(&mut state, &mut undo, 0, &[0]);
    assert!(has_resolve_attack(&state, 0));
    apply_action(&mut state, &mut undo, &LegalAction::ResolveAttack);
    assert!(state.combat.as_ref().unwrap().enemies[0].is_defeated);
    let unspent = mk_engine::combat_resolution::unspent_attack(&state.players[0].combat_accumulator);
    assert_eq!(unspent.normal, 0);
    assert_eq!(unspent.siege, 4);

    // In RangedSiege, spending the siege-routed Possess attack against enemy_1 consumes the
    // restriction completely instead of leaving a stale normal-pool restriction.
    let mut rs = combat_block_state(
        &[CARD_CHARM],
        vec![
            make_enemy(ENEMY_0, ENEMY_PROWLERS), // attack 4 Physical, armor 3
            make_enemy(ENEMY_1, ENEMY_DIGGERS),  // Fortified, armor 3
        ],
    );
    rs.combat.as_mut().unwrap().phase = CombatPhase::RangedSiege;
    install_self_modifier(&mut rs, MOD_SIEGE, ModifierEffect::AddSiegeToAttacks);
    let pid = rs.players[0].id.clone();
    rs.players[0].combat_accumulator.attack.siege = 4;
    rs.players[0].combat_accumulator.attack.siege_elements.physical = 4;
    rs.active_modifiers.push(ActiveModifier {
        id: ModifierId::from(MOD_POSSESS_SIEGE_TEST),
        source: ModifierSource::Card {
            card_id: CardId::from(CARD_CHARM),
            player_id: pid.clone(),
        },
        duration: ModifierDuration::Combat,
        scope: ModifierScope::SelfScope,
        effect: ModifierEffect::PossessAttackRestriction {
            possessed_enemy_id: ENEMY_0.to_string(),
            attack_amount: 4,
            element: Element::Physical,
            elements: None,
            also_siege: true,
        },
        created_at_round: 1,
        created_by_player_id: pid,
    });
    let mut rs_undo = UndoStack::new();
    declare_targets(&mut rs, &mut rs_undo, 0, &[1]);
    assert!(has_resolve_attack(&rs, 0));
    apply_action(&mut rs, &mut rs_undo, &LegalAction::ResolveAttack);
    assert!(rs.combat.as_ref().unwrap().enemies[1].is_defeated);
    assert_eq!(
        possess_restriction_count(&rs),
        0,
        "spending siege-routed Possess attack in RangedSiege must consume restriction completely"
    );
}
