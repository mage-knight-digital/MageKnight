use mk_engine::action_pipeline::apply_legal_action;
use mk_engine::effect_queue::resolve_pending_choice;
use mk_engine::legal_actions::enumerate_legal_actions;
use mk_engine::setup::{create_solo_game, create_two_player_game};
use mk_engine::undo::UndoStack;
use mk_types::enums::{
    CombatPhase, Hero, ManaColor, RoundPhase, Terrain, TimeOfDay,
};
use mk_types::ids::{CardId, CombatInstanceId, EnemyId, ModifierId, SkillId, SourceDieId};
use mk_types::legal_action::LegalAction;
use mk_types::modifier::{
    ActiveModifier, ModifierDuration, ModifierEffect, ModifierScope, ModifierSource, TerrainOrAll,
};
use mk_types::pending::{ActivePending, ChoiceResolution};
use mk_types::state::{
    CombatEnemy, CombatState, GameState, ManaToken, ManaTokenSource, SourceDie,
};

const WINGS_OF_WIND: &str = "wings_of_wind";
const CHARM: &str = "charm";
const MIND_READ: &str = "mind_read";
const MANA_MELTDOWN: &str = "mana_meltdown";
const MANA_BOLT: &str = "mana_bolt";
const PURE_MAGIC: &str = "pure_magic";
const OFFERING: &str = "offering";
const SWIFTNESS: &str = "swiftness";
const SONG_OF_WIND: &str = "song_of_wind";
const WOUND: &str = "wound";
const BRAEVALAR_LAKE_SKILL: &str = "braevalar_secret_ways";
const SHADOW: &str = "shadow";
const ORC_STONETHROWERS: &str = "orc_stonethrowers";
const ORC_SUMMONERS: &str = "orc_summoners";
const ENEMY_0: &str = "enemy_0";
const ENEMY_1: &str = "enemy_1";
const MOD_BOW: &str = "bow_transform";
const MOD_COLDFIRE: &str = "altem_coldfire";
const MOD_SIEGE: &str = "altem_siege";
const DIE_BLUE: &str = "die_blue";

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
    let state_immune = combat_block_state(&[WINGS_OF_WIND, CHARM], vec![make_enemy(ENEMY_0, SHADOW)]);
    assert!(find_powered_play(&state_immune, WINGS_OF_WIND).is_none());
    assert!(find_powered_play(&state_immune, CHARM).is_none());

    // Only defeated non-arcane-immune enemy → neither is offered.
    let mut defeated = make_enemy(ENEMY_0, ORC_STONETHROWERS);
    defeated.is_defeated = true;
    let state_defeated = combat_block_state(&[WINGS_OF_WIND, CHARM], vec![defeated]);
    assert!(find_powered_play(&state_defeated, WINGS_OF_WIND).is_none());
    assert!(find_powered_play(&state_defeated, CHARM).is_none());

    // Hidden summoner + Arcane Immune summoned monster → neither is offered.
    let mut hidden_summoner = make_enemy(ENEMY_0, ORC_SUMMONERS);
    hidden_summoner.is_summoner_hidden = true;
    let state_hidden_and_immune = combat_block_state(
        &[WINGS_OF_WIND, CHARM],
        vec![hidden_summoner.clone(), make_enemy(ENEMY_1, SHADOW)],
    );
    assert!(find_powered_play(&state_hidden_and_immune, WINGS_OF_WIND).is_none());
    assert!(find_powered_play(&state_hidden_and_immune, CHARM).is_none());

    // Hidden summoner + targetable summoned monster → Possess auto-targets only the visible monster.
    let mut state_possess = combat_block_state(
        &[CHARM],
        vec![hidden_summoner.clone(), make_enemy(ENEMY_1, ORC_STONETHROWERS)],
    );
    let mut undo = UndoStack::new();
    let charm_action = find_powered_play(&state_possess, CHARM).expect("Charm powered should be playable");
    apply_action(&mut state_possess, &mut undo, &charm_action);
    assert!(state_possess.players[0].pending.active.is_none(), "single visible target should auto-resolve");
    assert!(state_possess.players[0].combat_accumulator.attack.normal > 0);
    assert!(state_possess.active_modifiers.iter().any(|m| {
        matches!(&m.effect, ModifierEffect::EnemySkipAttack)
            && matches!(&m.scope, ModifierScope::OneEnemy { enemy_id } if enemy_id == ENEMY_1)
    }));

    // Hidden summoner + targetable enemy + second Wings of Wind in hand:
    // Casting the first Wings of Night targets ENEMY_1 only; the second copy is no longer offered.
    let mut state_wings = combat_block_state(
        &[WINGS_OF_WIND, WINGS_OF_WIND],
        vec![hidden_summoner, make_enemy(ENEMY_1, ORC_STONETHROWERS)],
    );
    state_wings.players[0].pure_mana.push(make_token(ManaColor::White, false));
    state_wings.players[0].pure_mana.push(make_token(ManaColor::Black, false));
    let mut undo = UndoStack::new();
    let wings_action =
        find_powered_play(&state_wings, WINGS_OF_WIND).expect("first Wings of Night should be playable");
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
        find_powered_play(&state_wings, WINGS_OF_WIND).is_none(),
        "second Wings of Night must not be offered once all targetable enemies are already skipped"
    );
}

#[test]
fn wings_of_night_phase_gating_vs_possess_enemy_end_to_end() {
    // RangedSiege & Block: Wings of Night is offered.
    for phase in [CombatPhase::RangedSiege, CombatPhase::Block] {
        let mut state = combat_block_state(
            &[WINGS_OF_WIND, CHARM],
            vec![make_enemy(ENEMY_0, ORC_STONETHROWERS)],
        );
        state.combat.as_mut().unwrap().phase = phase;
        assert!(
            find_powered_play(&state, WINGS_OF_WIND).is_some(),
            "Wings of Night should be playable in {:?} phase",
            phase
        );
        assert!(
            find_powered_play(&state, CHARM).is_some(),
            "Possess should be playable in {:?} phase",
            phase
        );
    }

    // Attack phase: Wings of Night is pruned, while Possess remains playable and grants melee attack.
    let mut attack_state = combat_block_state(
        &[WINGS_OF_WIND, CHARM],
        vec![make_enemy(ENEMY_0, ORC_STONETHROWERS)],
    );
    attack_state.combat.as_mut().unwrap().phase = CombatPhase::Attack;
    assert!(
        find_powered_play(&attack_state, WINGS_OF_WIND).is_none(),
        "Wings of Night must be pruned in Attack phase"
    );
    let possess = find_powered_play(&attack_state, CHARM)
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
            &[WINGS_OF_WIND],
            vec![
                make_enemy(ENEMY_0, ORC_STONETHROWERS),
                make_enemy(ENEMY_1, ORC_STONETHROWERS),
            ],
        );
        state.players[0].move_points = 1;
        state
    };

    // Branch A: target first enemy (cost 0), then choose Done (choice 0).
    let mut state_done = base_state();
    let mut undo = UndoStack::new();
    let cast = find_powered_play(&state_done, WINGS_OF_WIND).unwrap();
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
    let cast = find_powered_play(&state_both, WINGS_OF_WIND).unwrap();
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

// =========================================================================
// 3. MindRead basic & powered end-to-end with maxed crystal color
// =========================================================================

#[test]
fn mind_read_basic_and_powered_respect_eligible_color_order_end_to_end() {
    // Basic: red maxed → 3 choices [Blue, Green, White]; index 0 gains Blue.
    let mut basic_state = solo_turn_state(&[MIND_READ], TimeOfDay::Day);
    basic_state.players[0].crystals.red = 3;
    basic_state.players[0].pure_mana = vec![make_token(ManaColor::White, false)];
    let mut undo = UndoStack::new();
    let play_basic = find_basic_play(&basic_state, MIND_READ).expect("Mind Read basic playable");
    apply_action(&mut basic_state, &mut undo, &play_basic);
    let choices = enumerate_legal_actions(&basic_state, 0).actions;
    assert_eq!(choices.len(), 3);
    apply_action(&mut basic_state, &mut undo, &LegalAction::ResolveChoice { choice_index: 0 });
    assert_eq!(basic_state.players[0].crystals.blue, 1);
    assert!(basic_state.players[0].pure_mana.is_empty());

    // Powered: red maxed → index 2 gains White with no overflow tokens.
    let mut powered_state = solo_turn_state(&[MIND_READ], TimeOfDay::Night);
    powered_state.players[0].crystals.red = 3;
    powered_state.players[0].pure_mana = vec![
        make_token(ManaColor::White, false),
        make_token(ManaColor::Black, false),
    ];
    let mut undo = UndoStack::new();
    let play_powered =
        find_powered_play(&powered_state, MIND_READ).expect("Mind Read powered playable");
    apply_action(&mut powered_state, &mut undo, &play_powered);
    let choices = enumerate_legal_actions(&powered_state, 0).actions;
    assert_eq!(choices.len(), 3);
    apply_action(&mut powered_state, &mut undo, &LegalAction::ResolveChoice { choice_index: 2 });
    assert_eq!(powered_state.players[0].crystals.white, 1);
    assert!(powered_state.players[0].pure_mana.is_empty());
}

// =========================================================================
// 4. ManaMeltdown (2p basic) & ManaRadiance (powered) end-to-end
// =========================================================================

#[test]
fn mana_meltdown_multiplayer_and_mana_radiance_end_to_end() {
    // Multiplayer basic: steals 1 crystal of each color from opponent, capped at 3 on caster.
    let mut mp_state = create_two_player_game(42, Hero::Arythea, Hero::Tovak);
    mp_state.round_phase = RoundPhase::PlayerTurns;
    mp_state.source.dice.clear();
    mp_state.players[0].hand = vec![CardId::from(MANA_MELTDOWN)];
    mp_state.players[0].pure_mana = vec![make_token(ManaColor::Red, false)];
    mp_state.players[0].crystals.red = 3;
    mp_state.players[0].crystals.blue = 1;
    mp_state.players[1].crystals.red = 2;
    mp_state.players[1].crystals.blue = 1;
    mp_state.players[1].crystals.green = 1;

    // Note: is_resolvable for ManaMeltdown basic returns false in solo simplification;
    // execute directly via EffectQueue to verify the multiplayer crystal-steal helper path.
    let mut queue = mk_engine::effect_queue::EffectQueue::new();
    queue.push(mk_types::effect::CardEffect::ManaMeltdown { powered: false }, None);
    queue.drain(&mut mp_state, 0);
    assert_eq!(mp_state.players[1].crystals.red, 1);
    assert_eq!(mp_state.players[1].crystals.blue, 0);
    assert_eq!(mp_state.players[1].crystals.green, 0);
    assert_eq!(mp_state.players[0].crystals.red, 3, "caster red capped at 3");
    assert_eq!(mp_state.players[0].crystals.blue, 2);
    assert_eq!(mp_state.players[0].crystals.green, 1);

    // Powered (Mana Radiance) end-to-end: 2 red + 1 blue crystals + red/black tokens.
    // Because both Red token and Red crystal can pay for Red, PlayCardPowered prompts
    // ManaSourceSelect first (index 0 = pay Red token + Black token), then ManaMeltdownColorSelect.
    let mut solo = solo_turn_state(&[MANA_MELTDOWN], TimeOfDay::Night);
    solo.players[0].pure_mana = vec![
        make_token(ManaColor::Red, false),
        make_token(ManaColor::Black, false),
    ];
    solo.players[0].crystals.red = 2;
    solo.players[0].crystals.blue = 1;
    let mut undo = UndoStack::new();
    let play_radiance =
        find_powered_play(&solo, MANA_MELTDOWN).expect("Mana Radiance should be playable");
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
    assert_eq!(color_choices.len(), 2);
    apply_action(&mut solo, &mut undo, &LegalAction::ResolveChoice { choice_index: 0 });
    assert_eq!(solo.players[0].crystals.red, 3);
    assert_eq!(
        solo.players[0].hand.iter().filter(|c| c.as_str() == WOUND).count(),
        2
    );
    assert!(solo.players[0].pure_mana.is_empty(), "capped crystal must not overflow to token");
}

// =========================================================================
// 5. SecretWaysLake accept, decline, and stale-payment rollback
// =========================================================================

#[test]
fn lake_payment_decline_accept_and_stale_rollback_end_to_end() {
    let build_lake_skill_state = || {
        let mut state = solo_turn_state(&[], TimeOfDay::Day);
        state.players[0].skills = vec![SkillId::from(BRAEVALAR_LAKE_SKILL)];
        state.players[0].pure_mana = vec![make_token(ManaColor::Blue, false)];
        state
    };

    // Decline (choice 0): blue token preserved, no lake modifiers added.
    let mut decline_state = build_lake_skill_state();
    let mut undo = UndoStack::new();
    let use_skill = LegalAction::UseSkill {
        skill_id: SkillId::from(BRAEVALAR_LAKE_SKILL),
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

#[test]
fn song_of_wind_powered_lake_decline_accept_and_stale_rollback_end_to_end() {
    let has_lake_zero_modifier = |state: &GameState| {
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
    };

    // 1. Decline (choice 0): Blue token preserved, no Lake modifier added.
    let mut decline_state = solo_turn_state(&[SONG_OF_WIND], TimeOfDay::Day);
    decline_state.players[0].pure_mana = vec![
        make_token(ManaColor::White, false),
        make_token(ManaColor::Blue, false),
    ];
    let mut undo = UndoStack::new();
    let play_song = find_powered_play(&decline_state, SONG_OF_WIND)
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
    let mut token_state = solo_turn_state(&[SONG_OF_WIND], TimeOfDay::Day);
    token_state.players[0].pure_mana = vec![
        make_token(ManaColor::White, false),
        make_token(ManaColor::Blue, false),
    ];
    let mut undo = UndoStack::new();
    let play_song = find_powered_play(&token_state, SONG_OF_WIND).unwrap();
    apply_action(&mut token_state, &mut undo, &play_song);
    apply_action(&mut token_state, &mut undo, &LegalAction::ResolveChoice { choice_index: 1 });
    assert!(token_state.players[0].pure_mana.is_empty());
    assert!(has_lake_zero_modifier(&token_state));

    // 3. Accept with Blue crystal (choice 1): consumes Blue crystal and installs Lake cost=0.
    let mut crystal_state = solo_turn_state(&[SONG_OF_WIND], TimeOfDay::Day);
    crystal_state.players[0].pure_mana = vec![make_token(ManaColor::White, false)];
    crystal_state.players[0].crystals.blue = 1;
    let mut undo = UndoStack::new();
    let play_song = find_powered_play(&crystal_state, SONG_OF_WIND).unwrap();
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
    let mut die_state = solo_turn_state(&[SONG_OF_WIND], TimeOfDay::Day);
    die_state.players[0].pure_mana = vec![make_token(ManaColor::White, false)];
    die_state.source.dice.push(SourceDie {
        id: SourceDieId::from(DIE_BLUE),
        color: ManaColor::Blue,
        is_depleted: false,
        taken_by_player_id: None,
    });
    let mut undo = UndoStack::new();
    let play_song = find_powered_play(&die_state, SONG_OF_WIND).unwrap();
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
    let mut stale_state = solo_turn_state(&[SONG_OF_WIND], TimeOfDay::Day);
    stale_state.players[0].pure_mana = vec![
        make_token(ManaColor::White, false),
        make_token(ManaColor::Blue, false),
    ];
    let mut undo = UndoStack::new();
    let play_song = find_powered_play(&stale_state, SONG_OF_WIND).unwrap();
    apply_action(&mut stale_state, &mut undo, &play_song);
    stale_state.players[0].pure_mana.clear();
    assert!(resolve_pending_choice(&mut stale_state, 0, 1).is_err());
    assert!(matches!(
        stale_state.players[0].pending.active,
        Some(ActivePending::Choice(ref c)) if matches!(c.resolution, ChoiceResolution::SongOfWindLake)
    ));
    assert!(!has_lake_zero_modifier(&stale_state));
}

// =========================================================================
// 6. GainAttack & GainAttackBowResolved with Altem Mages modifiers
// =========================================================================

#[test]
fn attack_and_bow_resolved_share_coldfire_and_siege_mirror_end_to_end() {
    let mut state = solo_turn_state(&[SWIFTNESS], TimeOfDay::Day);
    state.combat = Some(Box::new(CombatState {
        phase: CombatPhase::RangedSiege,
        enemies: vec![make_enemy(ENEMY_0, ORC_STONETHROWERS)],
        ..CombatState::default()
    }));
    state.players[0].pure_mana = vec![make_token(ManaColor::White, false)];
    install_self_modifier(&mut state, MOD_BOW, ModifierEffect::BowAttackTransformation);
    install_self_modifier(&mut state, MOD_COLDFIRE, ModifierEffect::TransformAttacksColdFire);
    install_self_modifier(&mut state, MOD_SIEGE, ModifierEffect::AddSiegeToAttacks);

    let mut undo = UndoStack::new();
    let play_swiftness =
        find_powered_play(&state, SWIFTNESS).expect("Swiftness powered should be playable");
    apply_action(&mut state, &mut undo, &play_swiftness);

    // Choice 0 = doubled Ranged (6), transformed to ColdFire + mirrored as Siege ColdFire (6).
    let mut branch_ranged = state.clone();
    let mut undo_ranged = undo.clone();
    apply_action(
        &mut branch_ranged,
        &mut undo_ranged,
        &LegalAction::ResolveChoice { choice_index: 0 },
    );
    let atk = &branch_ranged.players[0].combat_accumulator.attack;
    assert_eq!(atk.ranged, 6);
    assert_eq!(atk.ranged_elements.cold_fire, 6);
    assert_eq!(atk.siege, 6);
    assert_eq!(atk.siege_elements.cold_fire, 6);

    // Choice 1 = Siege (3), transformed to ColdFire + mirrored as Siege ColdFire (6 total siege).
    let mut branch_siege = state;
    apply_action(
        &mut branch_siege,
        &mut undo,
        &LegalAction::ResolveChoice { choice_index: 1 },
    );
    let atk = &branch_siege.players[0].combat_accumulator.attack;
    assert_eq!(atk.ranged, 0);
    assert_eq!(atk.siege, 6);
    assert_eq!(atk.siege_elements.cold_fire, 6);
}

// =========================================================================
// 7. PureMagic & ManaBolt with mixed Basic + Gold + Black + restricted tokens
// =========================================================================

#[test]
fn pure_magic_and_mana_bolt_share_basic_token_filtering_end_to_end() {
    // Pure Magic in combat with Black (ignored), Green (cannot_power_spells=true), and Gold:
    // Pending choice has 4 options [Green(Move), Gold(Red=Attack), Gold(Blue=Block), Gold(White=Influence)];
    // Attack phase enumeration prunes non-attack options down to the single Attack choice (index 1).
    let mut pm_state = solo_turn_state(&[PURE_MAGIC], TimeOfDay::Day);
    pm_state.combat = Some(Box::new(CombatState {
        phase: CombatPhase::Attack,
        enemies: vec![make_enemy(ENEMY_0, ORC_STONETHROWERS)],
        ..CombatState::default()
    }));
    pm_state.players[0].pure_mana = vec![
        make_token(ManaColor::Black, false),
        make_token(ManaColor::Green, true),
        make_token(ManaColor::Gold, false),
    ];
    let mut undo = UndoStack::new();
    let play_pm = find_basic_play(&pm_state, PURE_MAGIC).expect("Pure Magic basic playable");
    apply_action(&mut pm_state, &mut undo, &play_pm);
    assert!(matches!(
        pm_state.players[0].pending.active,
        Some(ActivePending::Choice(ref c))
            if matches!(
                &c.resolution,
                ChoiceResolution::PureMagicConsume { token_colors }
                    if token_colors == &[ManaColor::Green, ManaColor::Gold, ManaColor::Gold, ManaColor::Gold]
            )
    ));
    let pm_choices = enumerate_legal_actions(&pm_state, 0).actions;
    assert_eq!(pm_choices, vec![LegalAction::ResolveChoice { choice_index: 1 }]);
    apply_action(&mut pm_state, &mut undo, &pm_choices[0]);
    assert_eq!(pm_state.players[0].combat_accumulator.attack.normal, 4);
    assert_eq!(pm_state.players[0].pure_mana.len(), 2, "Gold token consumed, Black + Green remain");

    // Out of combat: Green (cannot_power_spells=true) is usable for Pure Magic Move 4.
    let mut pm_move = solo_turn_state(&[PURE_MAGIC], TimeOfDay::Day);
    pm_move.players[0].pure_mana = vec![
        make_token(ManaColor::Black, false),
        make_token(ManaColor::Green, true),
    ];
    let mut undo = UndoStack::new();
    let play_pm_move = find_basic_play(&pm_move, PURE_MAGIC).expect("Pure Magic basic playable");
    apply_action(&mut pm_move, &mut undo, &play_pm_move);
    assert_eq!(pm_move.players[0].move_points, 4);
    assert_eq!(pm_move.players[0].pure_mana.len(), 1, "Green token consumed, Black remains");

    // Mana Bolt in combat: both Gold token (index 0) and Blue crystal (index 1) can pay Blue
    // at Day, so ManaSourceSelect prompts first. Paying the Blue crystal (index 1) leaves
    // Black (ignored), Red (cannot_power_spells=true), and Gold → 4 ManaBoltTokenSelect choices.
    let mut mb_state = solo_turn_state(&[MANA_BOLT], TimeOfDay::Day);
    mb_state.combat = Some(Box::new(CombatState {
        phase: CombatPhase::Attack,
        enemies: vec![make_enemy(ENEMY_0, ORC_STONETHROWERS)],
        ..CombatState::default()
    }));
    mb_state.players[0].crystals.blue = 1;
    mb_state.players[0].pure_mana = vec![
        make_token(ManaColor::Black, false),
        make_token(ManaColor::Red, true),
        make_token(ManaColor::Gold, false),
    ];
    let mut undo = UndoStack::new();
    let play_mb = find_basic_play(&mb_state, MANA_BOLT).expect("Mana Bolt basic playable");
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
    let mut state = solo_turn_state(&[OFFERING, WOUND], TimeOfDay::Day);
    state.players[0].pure_mana = vec![make_token(ManaColor::Red, false)];
    let mut undo = UndoStack::new();

    let play_offering =
        find_basic_play(&state, OFFERING).expect("Offering basic should be playable");
    apply_action(&mut state, &mut undo, &play_offering);
    assert!(state.players[0].pending.active.is_none());
    assert_eq!(state.players[0].crystals.red, 1);
    assert_eq!(state.players[0].hand, vec![CardId::from(WOUND)]);
}
