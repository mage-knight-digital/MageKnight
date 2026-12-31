//! Behavioral regression tests for Tovak's Cold Toughness:
//! - Basic effect: Attack 2 (Physical) or Ice Block 3 (including elemental efficiency)
//! - Powered PvE scaling: Ice Block 5 + 1 per printed enemy ability, resistance,
//!   and distinct non-physical attack color (negated by Arcane Immunity)
//! - Summoned monsters, site/wall/city/Interactive Combat exclusions
//! - Single-block consumption, Block-phase exit cleanup, Concentration, Maximal Effect,
//!   Shield Bash excess, Undo restoration, Shapeshift Move conversion, and phase gating.

use mk_data::cards::{
    CARD_CONCENTRATION, CARD_MAXIMAL_EFFECT, CARD_RAGE, CARD_SHIELD_BASH,
    CARD_TOVAK_COLD_TOUGHNESS,
};
use mk_data::enemies::{
    get_enemy, ENEMY_CRYSTAL_SPRITES, ENEMY_DELPHANA_MASTERS, ENEMY_DRAGON_SUMMONER,
    ENEMY_EARTH_ELEMENTAL, ENEMY_ELEMENTAL_PRIESTS, ENEMY_FIRE_GOLEMS, ENEMY_HIGH_DRAGON,
    ENEMY_ICE_GOLEMS, ENEMY_ICE_MAGES, ENEMY_ORC_SUMMONERS, ENEMY_PROWLERS, ENEMY_SHADOW,
    ENEMY_SKELETAL_WARRIORS, ENEMY_STORM_DRAGON, ENEMY_SWAMP_DRAGON,
};
use mk_data::faction_leaders::{
    get_faction_leader_enemy_def, ENEMY_DARK_CRUSADER_LEADER, ENEMY_ELEMENTALIST_LEADER,
};
use mk_data::faction_tokens::FIRE_GEM;
use mk_data::skills::SKILL_BRAEVALAR_SHAPESHIFT;
use mk_data::volkare_attack::{get_volkare_attack_def, ENEMY_VOLKARE};
use mk_engine::{
    action_pipeline::apply_legal_action,
    combat::execute_enter_combat,
    combat_resolution::cold_toughness_bonus_for_enemy,
    legal_actions::enumerate_legal_actions_with_undo,
    setup::create_solo_game,
    undo::UndoStack,
};
use mk_types::{
    enums::{
        BasicManaColor, CombatPhase, Element, Faction, Hero, ManaColor, RoundPhase, TimeOfDay,
    },
    events::GameEvent,
    ids::{
        CardId, CombatInstanceId, EnemyId, EnemyTokenId, FactionTokenId, ModifierId, PlayerId,
        SkillId,
    },
    legal_action::LegalAction,
    modifier::{
        ActiveModifier, ModifierDuration, ModifierEffect, ModifierScope, ModifierSource,
        ShapeshiftTarget,
    },
    pending::{ActivePending, ChoiceResolution},
    scoring::ExpansionId,
    state::{
        CombatEnemy, CombatEnemyOrigin, CombatState, GameState, InteractiveCombatRevealStatus,
        InteractiveCombatState, OwnedFactionToken, PlayerFlags, VOLKARE_COMBAT_INSTANCE_ID,
    },
};

const TEST_LEADER_INSTANCE_ID: &str = "leader_0";
const TEST_OVERSEER_ID: &str = "player_1";
const TEST_SHAPESHIFT_MOD_ID: &str = "test_shapeshift_ct_move";

fn setup_combat(enemy_ids: &[&str], phase: CombatPhase) -> (GameState, UndoStack) {
    let mut state = create_solo_game(42, Hero::Tovak);
    state.round_phase = RoundPhase::PlayerTurns;
    state.time_of_day = TimeOfDay::Day;
    state.source.dice.clear();
    state.players[0].hand = vec![CardId::from(CARD_TOVAK_COLD_TOUGHNESS)];
    state.players[0].crystals.blue = 1;

    let tokens: Vec<EnemyTokenId> = enemy_ids
        .iter()
        .enumerate()
        .map(|(i, id)| EnemyTokenId::from(format!("{id}_{}", i + 1)))
        .collect();
    execute_enter_combat(&mut state, 0, &tokens, false, None, Default::default()).unwrap();
    state.combat.as_mut().unwrap().phase = phase;

    (state, UndoStack::new())
}

fn apply_checked(state: &mut GameState, undo: &mut UndoStack, action: LegalAction) -> Vec<GameEvent> {
    let legal = enumerate_legal_actions_with_undo(state, 0, undo);
    assert!(
        legal.actions.contains(&action),
        "expected action {action:?} to be legal; legal actions: {:?}",
        legal.actions
    );
    apply_legal_action(state, undo, 0, &action, legal.epoch)
        .unwrap()
        .events
}

fn find_block_declared(events: &[GameEvent]) -> (u32, u32, bool) {
    events
        .iter()
        .find_map(|e| match e {
            GameEvent::BlockDeclared {
                block_used,
                required_block,
                success,
                ..
            } => Some((*block_used, *required_block, *success)),
            _ => None,
        })
        .expect("expected BlockDeclared event")
}

fn cold_toughness_modifier_count(state: &GameState) -> usize {
    state
        .active_modifiers
        .iter()
        .filter(|m| matches!(m.effect, ModifierEffect::ColdToughnessBlock { .. }))
        .count()
}

#[test]
fn cold_toughness_basic_grants_physical_attack_2_or_ice_block_3_with_elemental_efficiency() {
    // Attack phase: basic Cold Toughness -> choice 0 = Physical Attack 2.
    let (mut state, mut undo) = setup_combat(&[ENEMY_CRYSTAL_SPRITES], CombatPhase::Attack);
    apply_checked(
        &mut state,
        &mut undo,
        LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(CARD_TOVAK_COLD_TOUGHNESS),
        },
    );
    apply_checked(&mut state, &mut undo, LegalAction::ResolveChoice { choice_index: 0 });
    assert_eq!(state.players[0].combat_accumulator.attack.normal_elements.physical, 2);
    assert_eq!(state.players[0].combat_accumulator.attack.normal_elements.ice, 0);

    // Physical Attack 2 + 1 more Physical = 3, efficient vs Ice-resistant Crystal Sprites
    // (effective armor 3 = unblocked Elusive Armor 2 + self Defend 1). If option 0 were Ice,
    // it would halve to 1 (total 2 < 3) and could not defeat it.
    state.players[0].combat_accumulator.attack.normal += 1;
    state.players[0].combat_accumulator.attack.normal_elements.physical += 1;
    apply_checked(&mut state, &mut undo, LegalAction::SubsetSelect { index: 0 });
    apply_checked(&mut state, &mut undo, LegalAction::ResolveAttack);
    assert!(
        state.combat.as_ref().unwrap().enemies[0].is_defeated,
        "2 Physical + 1 Physical (total 3) must defeat Ice-resistant Crystal Sprites (Armor 2 + Defend 1)"
    );

    // Physical Attack 2 + 3 more Physical = 5, inefficient (halved to 2 < 5) vs
    // Physical-only resistant Earth Elemental (Armor 5).
    let (mut state, mut undo) = setup_combat(&[ENEMY_EARTH_ELEMENTAL], CombatPhase::Attack);
    apply_checked(
        &mut state,
        &mut undo,
        LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(CARD_TOVAK_COLD_TOUGHNESS),
        },
    );
    apply_checked(&mut state, &mut undo, LegalAction::ResolveChoice { choice_index: 0 });
    state.players[0].combat_accumulator.attack.normal += 3;
    state.players[0].combat_accumulator.attack.normal_elements.physical += 3;
    apply_checked(&mut state, &mut undo, LegalAction::SubsetSelect { index: 0 });
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(
        !legal.actions.contains(&LegalAction::ResolveAttack),
        "5 Physical Attack halved to 2 must not defeat Physical-resistant Armor 5"
    );

    // Physical Attack 2 + 2 more Physical = 4, efficient vs Fire-resistant Skeletal Warriors (Armor 4).
    let (mut state, mut undo) = setup_combat(&[ENEMY_SKELETAL_WARRIORS], CombatPhase::Attack);
    apply_checked(
        &mut state,
        &mut undo,
        LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(CARD_TOVAK_COLD_TOUGHNESS),
        },
    );
    apply_checked(&mut state, &mut undo, LegalAction::ResolveChoice { choice_index: 0 });
    state.players[0].combat_accumulator.attack.normal += 2;
    state.players[0].combat_accumulator.attack.normal_elements.physical += 2;
    apply_checked(&mut state, &mut undo, LegalAction::SubsetSelect { index: 0 });
    apply_checked(&mut state, &mut undo, LegalAction::ResolveAttack);
    assert!(
        state.combat.as_ref().unwrap().enemies[0].is_defeated,
        "4 Physical Attack must defeat Fire-resistant Armor 4"
    );

    // Block phase: basic Cold Toughness -> choice 1 = Ice Block 3.
    // Efficient against Fire Golems (Fire Attack 3): blocks with 3 effective block.
    let (mut state, mut undo) = setup_combat(&[ENEMY_FIRE_GOLEMS], CombatPhase::Block);
    apply_checked(
        &mut state,
        &mut undo,
        LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(CARD_TOVAK_COLD_TOUGHNESS),
        },
    );
    apply_checked(&mut state, &mut undo, LegalAction::ResolveChoice { choice_index: 1 });
    assert_eq!(state.players[0].combat_accumulator.block_elements.ice, 3);
    assert_eq!(state.players[0].combat_accumulator.block_elements.physical, 0);
    let golems_id = state.combat.as_ref().unwrap().enemies[0].instance_id.clone();
    let events = apply_checked(
        &mut state,
        &mut undo,
        LegalAction::DeclareBlock {
            enemy_instance_id: golems_id,
            attack_index: 0,
        },
    );
    assert_eq!(find_block_declared(&events), (3, 3, true));

    // Inefficient against Ice Golems (Ice Attack 2): floor(3 / 2) = 1 < 2 -> cannot block.
    let (mut state, mut undo) = setup_combat(&[ENEMY_ICE_GOLEMS], CombatPhase::Block);
    apply_checked(
        &mut state,
        &mut undo,
        LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(CARD_TOVAK_COLD_TOUGHNESS),
        },
    );
    apply_checked(&mut state, &mut undo, LegalAction::ResolveChoice { choice_index: 1 });
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(
        !legal
            .actions
            .iter()
            .any(|a| matches!(a, LegalAction::DeclareBlock { .. })),
        "Ice Block 3 (halved to 1 vs Ice Attack 2) must not block Ice Golems"
    );
}

#[test]
fn cold_toughness_bonus_matches_all_faq_enemy_examples() {
    assert_eq!(cold_toughness_bonus_for_enemy(get_enemy(ENEMY_HIGH_DRAGON).unwrap()), 5);
    assert_eq!(cold_toughness_bonus_for_enemy(get_enemy(ENEMY_DELPHANA_MASTERS).unwrap()), 6);
    assert_eq!(cold_toughness_bonus_for_enemy(get_enemy(ENEMY_ELEMENTAL_PRIESTS).unwrap()), 4);
    assert_eq!(cold_toughness_bonus_for_enemy(get_enemy(ENEMY_CRYSTAL_SPRITES).unwrap()), 4);
    assert_eq!(cold_toughness_bonus_for_enemy(get_enemy(ENEMY_PROWLERS).unwrap()), 0);
    // FAQ S3: Ice Resistance is counted.
    assert_eq!(cold_toughness_bonus_for_enemy(get_enemy(ENEMY_ICE_MAGES).unwrap()), 2);
    // Arcane Immunity negates the bonus completely.
    assert_eq!(cold_toughness_bonus_for_enemy(get_enemy(ENEMY_SHADOW).unwrap()), 0);
    for die_color in mk_types::enums::ALL_MANA_COLORS {
        assert_eq!(cold_toughness_bonus_for_enemy(get_volkare_attack_def(die_color)), 0);
    }
    for level in 1..=mk_data::faction_leaders::MAX_LEVEL {
        assert_eq!(
            cold_toughness_bonus_for_enemy(
                get_faction_leader_enemy_def(ENEMY_ELEMENTALIST_LEADER, level).unwrap()
            ),
            0
        );
        assert_eq!(
            cold_toughness_bonus_for_enemy(
                get_faction_leader_enemy_def(ENEMY_DARK_CRUSADER_LEADER, level).unwrap()
            ),
            0
        );
    }
}

#[test]
fn cold_toughness_powered_pve_scales_across_faq_enemies_in_combat() {
    // High Dragon (ColdFire 6, +5 -> 10 Ice Block): alone floor(10/2)=5 < 6; +2 Ice -> 12/2=6 blocks.
    let (mut state, mut undo) = setup_combat(&[ENEMY_HIGH_DRAGON], CombatPhase::Block);
    apply_checked(
        &mut state,
        &mut undo,
        LegalAction::PlayCardPowered {
            hand_index: 0,
            card_id: CardId::from(CARD_TOVAK_COLD_TOUGHNESS),
            mana_color: Some(BasicManaColor::Blue),
        },
    );
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(
        !legal
            .actions
            .iter()
            .any(|a| matches!(a, LegalAction::DeclareBlock { .. })),
        "10 Ice Block (5 effective vs ColdFire 6) must not solo-block High Dragon"
    );
    state.players[0].combat_accumulator.block += 2;
    state.players[0].combat_accumulator.block_elements.ice += 2;
    let dragon_id = state.combat.as_ref().unwrap().enemies[0].instance_id.clone();
    let events = apply_checked(
        &mut state,
        &mut undo,
        LegalAction::DeclareBlock {
            enemy_instance_id: dragon_id,
            attack_index: 0,
        },
    );
    assert_eq!(find_block_declared(&events), (6, 6, true));

    // Delphana Masters (ColdFire 5, +6 -> 11 Ice Block): floor(11/2) = 5 >= 5 solo-blocks!
    let (mut state, mut undo) = setup_combat(&[ENEMY_DELPHANA_MASTERS], CombatPhase::Block);
    apply_checked(
        &mut state,
        &mut undo,
        LegalAction::PlayCardPowered {
            hand_index: 0,
            card_id: CardId::from(CARD_TOVAK_COLD_TOUGHNESS),
            mana_color: Some(BasicManaColor::Blue),
        },
    );
    let delphana_id = state.combat.as_ref().unwrap().enemies[0].instance_id.clone();
    let events = apply_checked(
        &mut state,
        &mut undo,
        LegalAction::DeclareBlock {
            enemy_instance_id: delphana_id,
            attack_index: 0,
        },
    );
    assert_eq!(find_block_declared(&events), (5, 5, true));

    // Elemental Priests (Fire 3 + Ice 3, Fire+Ice res, +4 -> 9 Ice Block):
    // Blocking Fire 3 attack (attack_index 0) uses 9 efficient Ice Block.
    let (mut state, mut undo) = setup_combat(&[ENEMY_ELEMENTAL_PRIESTS], CombatPhase::Block);
    apply_checked(
        &mut state,
        &mut undo,
        LegalAction::PlayCardPowered {
            hand_index: 0,
            card_id: CardId::from(CARD_TOVAK_COLD_TOUGHNESS),
            mana_color: Some(BasicManaColor::Blue),
        },
    );
    let priests_id = state.combat.as_ref().unwrap().enemies[0].instance_id.clone();
    let events = apply_checked(
        &mut state,
        &mut undo,
        LegalAction::DeclareBlock {
            enemy_instance_id: priests_id,
            attack_index: 0,
        },
    );
    assert_eq!(find_block_declared(&events), (9, 3, true));

    // Crystal Sprites (Ice 1 + Ice 1, Ice res, Elusive, Defend -> +4 -> 9 Ice Block):
    // Blocking Ice 1 attack (inefficient): floor(9/2) = 4.
    let (mut state, mut undo) = setup_combat(&[ENEMY_CRYSTAL_SPRITES], CombatPhase::Block);
    apply_checked(
        &mut state,
        &mut undo,
        LegalAction::PlayCardPowered {
            hand_index: 0,
            card_id: CardId::from(CARD_TOVAK_COLD_TOUGHNESS),
            mana_color: Some(BasicManaColor::Blue),
        },
    );
    let sprites_id = state.combat.as_ref().unwrap().enemies[0].instance_id.clone();
    let events = apply_checked(
        &mut state,
        &mut undo,
        LegalAction::DeclareBlock {
            enemy_instance_id: sprites_id,
            attack_index: 0,
        },
    );
    assert_eq!(find_block_declared(&events), (4, 1, true));

    // Prowlers (Physical 4, +0 -> 5 Ice Block).
    let (mut state, mut undo) = setup_combat(&[ENEMY_PROWLERS], CombatPhase::Block);
    apply_checked(
        &mut state,
        &mut undo,
        LegalAction::PlayCardPowered {
            hand_index: 0,
            card_id: CardId::from(CARD_TOVAK_COLD_TOUGHNESS),
            mana_color: Some(BasicManaColor::Blue),
        },
    );
    let prowlers_id = state.combat.as_ref().unwrap().enemies[0].instance_id.clone();
    let events = apply_checked(
        &mut state,
        &mut undo,
        LegalAction::DeclareBlock {
            enemy_instance_id: prowlers_id,
            attack_index: 0,
        },
    );
    assert_eq!(find_block_declared(&events), (5, 4, true));
}

#[test]
fn cold_toughness_powered_negated_by_arcane_immunity_shadow_volkare_and_faction_leader() {
    // 1. Shadow (ColdFire 4, Elusive, ArcaneImmunity): 5 Ice -> floor(5/2)=2 < 4.
    let (mut state, mut undo) = setup_combat(&[ENEMY_SHADOW], CombatPhase::Block);
    apply_checked(
        &mut state,
        &mut undo,
        LegalAction::PlayCardPowered {
            hand_index: 0,
            card_id: CardId::from(CARD_TOVAK_COLD_TOUGHNESS),
            mana_color: Some(BasicManaColor::Blue),
        },
    );
    assert!(!enumerate_legal_actions_with_undo(&state, 0, &undo)
        .actions
        .iter()
        .any(|a| matches!(a, LegalAction::DeclareBlock { .. })));

    // 2. General Volkare (Gold die = ColdFire 3, Brutal, Assassination, ArcaneImmunity):
    // Without ArcaneImmunity he'd give +4 -> 9 Ice -> 4 >= 3; with ArcaneImmunity: 5 Ice -> 2 < 3.
    let mut state = create_solo_game(43, Hero::Tovak);
    state.round_phase = RoundPhase::PlayerTurns;
    state.source.dice.clear();
    state.players[0].hand = vec![CardId::from(CARD_TOVAK_COLD_TOUGHNESS)];
    state.players[0].crystals.blue = 1;
    state.combat = Some(Box::new(CombatState {
        phase: CombatPhase::Block,
        enemies: vec![CombatEnemy {
            instance_id: CombatInstanceId::from(VOLKARE_COMBAT_INSTANCE_ID),
            enemy_id: EnemyId::from(ENEMY_VOLKARE),
            is_blocked: false,
            is_defeated: false,
            damage_assigned: false,
            is_required_for_conquest: true,
            summoned_by_instance_id: None,
            is_summoner_hidden: false,
            attacks_blocked: vec![false],
            attacks_damage_assigned: vec![false],
            attacks_cancelled: vec![false],
            origin: CombatEnemyOrigin::VolkarePersonal {
                die_color: ManaColor::Gold,
            },
        }],
        ..CombatState::default()
    }));
    let mut undo = UndoStack::new();
    apply_checked(
        &mut state,
        &mut undo,
        LegalAction::PlayCardPowered {
            hand_index: 0,
            card_id: CardId::from(CARD_TOVAK_COLD_TOUGHNESS),
            mana_color: Some(BasicManaColor::Blue),
        },
    );
    assert!(
        !enumerate_legal_actions_with_undo(&state, 0, &undo)
            .actions
            .iter()
            .any(|a| matches!(a, LegalAction::DeclareBlock { .. })),
        "Volkare has Arcane Immunity so Cold Toughness (5 Ice -> 2 effective vs ColdFire 3) must not block"
    );

    // 3. Faction Leader (Elementalist Level 3: ColdFire 4, Fire+Ice res, Brutal, ArcaneImmunity):
    // Without ArcaneImmunity: +5 -> 10 Ice -> 5 >= 4; with ArcaneImmunity: 5 Ice -> 2 < 4.
    let mut state = create_solo_game(44, Hero::Tovak);
    state.round_phase = RoundPhase::PlayerTurns;
    state.source.dice.clear();
    state.players[0].hand = vec![CardId::from(CARD_TOVAK_COLD_TOUGHNESS)];
    state.players[0].crystals.blue = 1;
    state.combat = Some(Box::new(CombatState {
        phase: CombatPhase::Block,
        enemies: vec![CombatEnemy {
            instance_id: CombatInstanceId::from(TEST_LEADER_INSTANCE_ID),
            enemy_id: EnemyId::from(ENEMY_ELEMENTALIST_LEADER),
            is_blocked: false,
            is_defeated: false,
            damage_assigned: false,
            is_required_for_conquest: true,
            summoned_by_instance_id: None,
            is_summoner_hidden: false,
            attacks_blocked: vec![false],
            attacks_damage_assigned: vec![false],
            attacks_cancelled: vec![false],
            origin: CombatEnemyOrigin::FactionLeader {
                faction: Faction::Elementalist,
                level: 3,
                hex_coord: None,
            },
        }],
        ..CombatState::default()
    }));
    let mut undo = UndoStack::new();
    apply_checked(
        &mut state,
        &mut undo,
        LegalAction::PlayCardPowered {
            hand_index: 0,
            card_id: CardId::from(CARD_TOVAK_COLD_TOUGHNESS),
            mana_color: Some(BasicManaColor::Blue),
        },
    );
    assert!(
        !enumerate_legal_actions_with_undo(&state, 0, &undo)
            .actions
            .iter()
            .any(|a| matches!(a, LegalAction::DeclareBlock { .. })),
        "Elementalist Faction Leader has Arcane Immunity so Cold Toughness must give +0 bonus"
    );
}

#[test]
fn cold_toughness_uses_summoned_monster_token_not_summoner() {
    // 1. Orc Summoners (+1 Summon) summons Earth Elemental (+4: Physical res, Fortified, Cumbersome, Brutal).
    // Blocking the summoned Earth Elemental must yield 5 + 4 = 9 Ice Block (not 5 + 1 = 6).
    let (mut state, mut undo) = setup_combat(&[ENEMY_ORC_SUMMONERS], CombatPhase::RangedSiege);
    state.enemy_tokens.brown_draw = vec![EnemyTokenId::from(format!("{ENEMY_EARTH_ELEMENTAL}_1"))];
    apply_checked(&mut state, &mut undo, LegalAction::EndCombatPhase);
    assert_eq!(state.combat.as_ref().unwrap().phase, CombatPhase::Block);
    apply_checked(
        &mut state,
        &mut undo,
        LegalAction::PlayCardPowered {
            hand_index: 0,
            card_id: CardId::from(CARD_TOVAK_COLD_TOUGHNESS),
            mana_color: Some(BasicManaColor::Blue),
        },
    );
    let summoned_id = state
        .combat
        .as_ref()
        .unwrap()
        .enemies
        .iter()
        .find(|e| e.summoned_by_instance_id.is_some())
        .expect("summoned enemy must exist")
        .instance_id
        .clone();
    let events = apply_checked(
        &mut state,
        &mut undo,
        LegalAction::DeclareBlock {
            enemy_instance_id: summoned_id,
            attack_index: 0,
        },
    );
    assert_eq!(find_block_declared(&events), (9, 4, true));

    // 2. Orc Summoners (no Arcane Immunity) summons Shadow (Arcane Immunity, ColdFire 4).
    // Must respect Shadow's Arcane Immunity: 5 Ice -> floor(5/2) = 2 < 4 -> cannot block.
    let (mut state, mut undo) = setup_combat(&[ENEMY_ORC_SUMMONERS], CombatPhase::RangedSiege);
    state.enemy_tokens.brown_draw = vec![EnemyTokenId::from(format!("{ENEMY_SHADOW}_1"))];
    apply_checked(&mut state, &mut undo, LegalAction::EndCombatPhase);
    apply_checked(
        &mut state,
        &mut undo,
        LegalAction::PlayCardPowered {
            hand_index: 0,
            card_id: CardId::from(CARD_TOVAK_COLD_TOUGHNESS),
            mana_color: Some(BasicManaColor::Blue),
        },
    );
    assert!(!enumerate_legal_actions_with_undo(&state, 0, &undo)
        .actions
        .iter()
        .any(|a| matches!(a, LegalAction::DeclareBlock { .. })));

    // 3. Dragon Summoner (HAS Arcane Immunity!) summons Earth Elemental (NO Arcane Immunity).
    // Blocking the summoned Earth Elemental still receives its +4 bonus -> 9 Ice Block!
    let (mut state, mut undo) = setup_combat(&[ENEMY_DRAGON_SUMMONER], CombatPhase::RangedSiege);
    state.enemy_tokens.brown_draw = vec![
        EnemyTokenId::from(format!("{ENEMY_EARTH_ELEMENTAL}_1")),
        EnemyTokenId::from(format!("{ENEMY_EARTH_ELEMENTAL}_2")),
    ];
    apply_checked(&mut state, &mut undo, LegalAction::EndCombatPhase);
    apply_checked(
        &mut state,
        &mut undo,
        LegalAction::PlayCardPowered {
            hand_index: 0,
            card_id: CardId::from(CARD_TOVAK_COLD_TOUGHNESS),
            mana_color: Some(BasicManaColor::Blue),
        },
    );
    let summoned_id = state
        .combat
        .as_ref()
        .unwrap()
        .enemies
        .iter()
        .find(|e| e.summoned_by_instance_id.is_some())
        .expect("Dragon Summoner must summon an enemy")
        .instance_id
        .clone();
    let events = apply_checked(
        &mut state,
        &mut undo,
        LegalAction::DeclareBlock {
            enemy_instance_id: summoned_id,
            attack_index: 0,
        },
    );
    assert_eq!(find_block_declared(&events), (9, 4, true));
}

#[test]
fn cold_toughness_ignores_fortified_site_wall_city_and_interactive_combat_bonuses() {
    // Prowlers as a city defender at a fortified, walled Red+Green city with an Interactive Combat Red die:
    // Red city grants Brutal and Green city grants Poison, and the Red die adds +1 Attack (4 -> 5),
    // but none of these external bonuses are printed on the token, so Cold Toughness stays +0 (5 Ice Block).
    let (mut state, mut undo) = setup_combat(&[ENEMY_PROWLERS], CombatPhase::Block);
    let prowlers_id = state.combat.as_ref().unwrap().enemies[0].instance_id.clone();
    {
        let combat = state.combat.as_mut().unwrap();
        combat.enemies[0].is_required_for_conquest = true;
        combat.is_at_fortified_site = true;
        combat.is_wall_fortified = true;
        combat.city_color = Some(BasicManaColor::Red);
        combat.secondary_city_color = Some(BasicManaColor::Green);
        combat.interactive_combat = Some(InteractiveCombatState {
            overseer_id: PlayerId::from(TEST_OVERSEER_ID),
            target_enemy_instance_id: prowlers_id.clone(),
            selected_color: Some(ManaColor::Red),
            reveal_status: InteractiveCombatRevealStatus::Revealed,
            bonus_fame_settled: false,
        });
    }
    apply_checked(
        &mut state,
        &mut undo,
        LegalAction::PlayCardPowered {
            hand_index: 0,
            card_id: CardId::from(CARD_TOVAK_COLD_TOUGHNESS),
            mana_color: Some(BasicManaColor::Blue),
        },
    );
    let events = apply_checked(
        &mut state,
        &mut undo,
        LegalAction::DeclareBlock {
            enemy_instance_id: prowlers_id,
            attack_index: 0,
        },
    );
    // Interactive Combat Red die adds +1 Attack (4 -> 5), confirming it is active,
    // while Cold Toughness stays at base 5 Ice Block (+0 bonus).
    assert_eq!(find_block_declared(&events), (5, 5, true));

    // Delphana Masters as a Blue city defender (ColdFire 5 + 1 Blue city = 6 damage):
    // Cold Toughness bonus stays +6 (11 Ice -> floor(11/2) = 5 < 6), so cannot solo-block.
    let (mut state, mut undo) = setup_combat(&[ENEMY_DELPHANA_MASTERS], CombatPhase::Block);
    {
        let combat = state.combat.as_mut().unwrap();
        combat.enemies[0].is_required_for_conquest = true;
        combat.city_color = Some(BasicManaColor::Blue);
    }
    apply_checked(
        &mut state,
        &mut undo,
        LegalAction::PlayCardPowered {
            hand_index: 0,
            card_id: CardId::from(CARD_TOVAK_COLD_TOUGHNESS),
            mana_color: Some(BasicManaColor::Blue),
        },
    );
    assert!(!enumerate_legal_actions_with_undo(&state, 0, &undo)
        .actions
        .iter()
        .any(|a| matches!(a, LegalAction::DeclareBlock { .. })));
}

#[test]
fn cold_toughness_bonus_is_consumed_on_single_block_and_on_block_phase_exit() {
    // 1. Multi-enemy combat: Cold Toughness bonus applies only to the first DeclareBlock.
    let (mut state, mut undo) =
        setup_combat(&[ENEMY_EARTH_ELEMENTAL, ENEMY_FIRE_GOLEMS], CombatPhase::Block);
    state.players[0].hand.push(CardId::from(CARD_RAGE));
    apply_checked(
        &mut state,
        &mut undo,
        LegalAction::PlayCardPowered {
            hand_index: 0,
            card_id: CardId::from(CARD_TOVAK_COLD_TOUGHNESS),
            mana_color: Some(BasicManaColor::Blue),
        },
    );
    assert_eq!(cold_toughness_modifier_count(&state), 1);

    let earth_id = state.combat.as_ref().unwrap().enemies[0].instance_id.clone();
    let events = apply_checked(
        &mut state,
        &mut undo,
        LegalAction::DeclareBlock {
            enemy_instance_id: earth_id,
            attack_index: 0,
        },
    );
    assert_eq!(find_block_declared(&events), (9, 4, true));
    assert_eq!(
        cold_toughness_modifier_count(&state),
        0,
        "ColdToughnessBlock must be consumed after one DeclareBlock"
    );

    // Fire Golems (Fire Attack 3, +4 bonus if modifier were still present) must NOT be blockable
    // with just Rage basic Block 2 Physical (inefficient = 1 < 3).
    apply_checked(
        &mut state,
        &mut undo,
        LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(CARD_RAGE),
        },
    );
    apply_checked(&mut state, &mut undo, LegalAction::ResolveChoice { choice_index: 1 });
    assert!(
        !enumerate_legal_actions_with_undo(&state, 0, &undo)
            .actions
            .iter()
            .any(|a| matches!(a, LegalAction::DeclareBlock { .. })),
        "consumed ColdToughnessBlock must not grant +4 Ice Block to a 2nd enemy"
    );

    // 2. Exiting Block phase via EndCombatPhase without declaring a block clears ColdToughnessBlock.
    let (mut state, mut undo) = setup_combat(&[ENEMY_PROWLERS], CombatPhase::Block);
    apply_checked(
        &mut state,
        &mut undo,
        LegalAction::PlayCardPowered {
            hand_index: 0,
            card_id: CardId::from(CARD_TOVAK_COLD_TOUGHNESS),
            mana_color: Some(BasicManaColor::Blue),
        },
    );
    assert_eq!(cold_toughness_modifier_count(&state), 1);
    apply_checked(&mut state, &mut undo, LegalAction::EndCombatPhase);
    assert_eq!(
        cold_toughness_modifier_count(&state),
        0,
        "EndCombatPhase leaving Block must clear unspent ColdToughnessBlock"
    );
}

#[test]
fn cold_toughness_concentration_boosts_once_and_maximal_effect_doubles_base_and_bonus() {
    // 1. Concentration (+2) boosts Cold Toughness powered once: 5 + 2 = 7 base Ice + 1×bonus.
    let (mut state, mut undo) = setup_combat(&[ENEMY_EARTH_ELEMENTAL], CombatPhase::Block);
    state.players[0].hand = vec![
        CardId::from(CARD_CONCENTRATION),
        CardId::from(CARD_TOVAK_COLD_TOUGHNESS),
    ];
    state.players[0].crystals.green = 1;
    state.players[0].crystals.blue = 0;

    apply_checked(
        &mut state,
        &mut undo,
        LegalAction::PlayCardPowered {
            hand_index: 0,
            card_id: CardId::from(CARD_CONCENTRATION),
            mana_color: Some(BasicManaColor::Green),
        },
    );
    if let Some(ActivePending::Choice(choice)) = &state.players[0].pending.active {
        if let ChoiceResolution::BoostTarget {
            eligible_hand_indices,
        } = &choice.resolution
        {
            let idx = eligible_hand_indices
                .iter()
                .position(|&hi| state.players[0].hand[hi].as_str() == CARD_TOVAK_COLD_TOUGHNESS)
                .unwrap();
            apply_checked(&mut state, &mut undo, LegalAction::ResolveChoice { choice_index: idx });
        }
    }
    assert_eq!(state.players[0].combat_accumulator.block_elements.ice, 7);
    assert_eq!(state.players[0].combat_accumulator.block_elements.physical, 0);
    assert_eq!(cold_toughness_modifier_count(&state), 1);

    let earth_id = state.combat.as_ref().unwrap().enemies[0].instance_id.clone();
    let events = apply_checked(
        &mut state,
        &mut undo,
        LegalAction::DeclareBlock {
            enemy_instance_id: earth_id,
            attack_index: 0,
        },
    );
    assert_eq!(find_block_declared(&events), (11, 4, true));

    // 2. Maximal Effect powered (multiplier = 2) doubles base (10 Ice) and bonus (2 × 5 = 10 Ice)
    //    -> 20 Ice Block total -> floor(20/2) = 10 effective vs High Dragon ColdFire 6,
    //    and consumes both ColdToughnessBlock modifiers on that single block.
    let (mut state, mut undo) = setup_combat(&[ENEMY_HIGH_DRAGON], CombatPhase::Block);
    state.players[0].hand = vec![
        CardId::from(CARD_MAXIMAL_EFFECT),
        CardId::from(CARD_TOVAK_COLD_TOUGHNESS),
    ];
    state.players[0].crystals.red = 1;
    state.players[0].crystals.blue = 0;

    apply_checked(
        &mut state,
        &mut undo,
        LegalAction::PlayCardPowered {
            hand_index: 0,
            card_id: CardId::from(CARD_MAXIMAL_EFFECT),
            mana_color: Some(BasicManaColor::Red),
        },
    );
    apply_checked(
        &mut state,
        &mut undo,
        LegalAction::ResolveMaximalEffect { hand_index: 0 },
    );
    assert_eq!(state.players[0].combat_accumulator.block_elements.ice, 10);
    assert_eq!(cold_toughness_modifier_count(&state), 2);

    let dragon_id = state.combat.as_ref().unwrap().enemies[0].instance_id.clone();
    let events = apply_checked(
        &mut state,
        &mut undo,
        LegalAction::DeclareBlock {
            enemy_instance_id: dragon_id,
            attack_index: 0,
        },
    );
    assert_eq!(find_block_declared(&events), (10, 6, true));
    assert_eq!(cold_toughness_modifier_count(&state), 0);
}

#[test]
fn cold_toughness_bonus_counts_toward_shield_bash_excess_armor_reduction() {
    // Swamp Dragon: Physical Attack 5 (Swift -> required 10), Armor 9, Swift + Paralyze (+2 bonus).
    // Shield Bash powered (Block 5 Physical + ShieldBashArmorReduction)
    // + Cold Toughness powered (5 + 2 = 7 Ice Block) = 12 effective block.
    // Shield Bash excess = 12 - 5 (undoubled attack) = 7 -> Swamp Dragon armor drops 9 -> 2
    // (without Cold Toughness bonus: excess 10 - 5 = 5 -> armor 4).
    let (mut state, mut undo) = setup_combat(&[ENEMY_SWAMP_DRAGON], CombatPhase::Block);
    state.players[0].hand = vec![
        CardId::from(CARD_SHIELD_BASH),
        CardId::from(CARD_TOVAK_COLD_TOUGHNESS),
    ];
    state.players[0].crystals.blue = 2;

    apply_checked(
        &mut state,
        &mut undo,
        LegalAction::PlayCardPowered {
            hand_index: 0,
            card_id: CardId::from(CARD_SHIELD_BASH),
            mana_color: Some(BasicManaColor::Blue),
        },
    );
    apply_checked(
        &mut state,
        &mut undo,
        LegalAction::PlayCardPowered {
            hand_index: 0,
            card_id: CardId::from(CARD_TOVAK_COLD_TOUGHNESS),
            mana_color: Some(BasicManaColor::Blue),
        },
    );
    let swamp_id = state.combat.as_ref().unwrap().enemies[0].instance_id.clone();
    let events = apply_checked(
        &mut state,
        &mut undo,
        LegalAction::DeclareBlock {
            enemy_instance_id: swamp_id,
            attack_index: 0,
        },
    );
    assert_eq!(find_block_declared(&events), (12, 10, true));

    // Advance Block -> AssignDamage -> Attack:
    // 1 Physical Attack is insufficient (armor = 2), while 2 Physical Attack defeats Swamp Dragon.
    apply_checked(&mut state, &mut undo, LegalAction::EndCombatPhase);
    apply_checked(&mut state, &mut undo, LegalAction::EndCombatPhase);
    assert_eq!(state.combat.as_ref().unwrap().phase, CombatPhase::Attack);
    state.players[0].combat_accumulator.attack.normal = 1;
    state.players[0].combat_accumulator.attack.normal_elements.physical = 1;
    apply_checked(&mut state, &mut undo, LegalAction::SubsetSelect { index: 0 });
    assert!(
        !enumerate_legal_actions_with_undo(&state, 0, &undo)
            .actions
            .contains(&LegalAction::ResolveAttack),
        "Swamp Dragon armor must be 2, not 1"
    );
    state.players[0].combat_accumulator.attack.normal = 2;
    state.players[0].combat_accumulator.attack.normal_elements.physical = 2;
    apply_checked(&mut state, &mut undo, LegalAction::ResolveAttack);
    assert!(
        state.combat.as_ref().unwrap().enemies[0].is_defeated,
        "Shield Bash excess (12 - 5 = 7) must reduce Swamp Dragon armor 9 -> 2"
    );
}

#[test]
fn cold_toughness_undo_after_declare_block_restores_modifier_cleanly() {
    let (mut state, mut undo) = setup_combat(&[ENEMY_DELPHANA_MASTERS], CombatPhase::Block);
    apply_checked(
        &mut state,
        &mut undo,
        LegalAction::PlayCardPowered {
            hand_index: 0,
            card_id: CardId::from(CARD_TOVAK_COLD_TOUGHNESS),
            mana_color: Some(BasicManaColor::Blue),
        },
    );
    let delphana_id = state.combat.as_ref().unwrap().enemies[0].instance_id.clone();
    apply_checked(
        &mut state,
        &mut undo,
        LegalAction::DeclareBlock {
            enemy_instance_id: delphana_id.clone(),
            attack_index: 0,
        },
    );
    assert!(state.combat.as_ref().unwrap().enemies[0].is_blocked);
    assert_eq!(cold_toughness_modifier_count(&state), 0);

    // Undo DeclareBlock: modifier and Ice Block 5 must return, allowing DeclareBlock again.
    apply_checked(&mut state, &mut undo, LegalAction::Undo);
    assert!(!state.combat.as_ref().unwrap().enemies[0].is_blocked);
    assert_eq!(state.players[0].combat_accumulator.block_elements.ice, 5);
    assert_eq!(cold_toughness_modifier_count(&state), 1);

    let events = apply_checked(
        &mut state,
        &mut undo,
        LegalAction::DeclareBlock {
            enemy_instance_id: delphana_id,
            attack_index: 0,
        },
    );
    assert_eq!(find_block_declared(&events), (5, 5, true));
}

#[test]
fn cold_toughness_powered_phase_gating_and_shapeshift_move_conversion() {
    // 1. Powered Cold Toughness is playable in Block only (not RangedSiege, Attack, or outside combat).
    for (phase, should_be_playable) in [
        (Some(CombatPhase::RangedSiege), false),
        (Some(CombatPhase::Block), true),
        (Some(CombatPhase::Attack), false),
        (None, false),
    ] {
        let mut state = create_solo_game(45, Hero::Tovak);
        state.round_phase = RoundPhase::PlayerTurns;
        state.source.dice.clear();
        state.players[0].hand = vec![CardId::from(CARD_TOVAK_COLD_TOUGHNESS)];
        state.players[0].crystals.blue = 1;
        if let Some(combat_phase) = phase {
            let tokens = vec![EnemyTokenId::from(format!("{ENEMY_PROWLERS}_1"))];
            execute_enter_combat(&mut state, 0, &tokens, false, None, Default::default()).unwrap();
            state.combat.as_mut().unwrap().phase = combat_phase;
        }
        let undo = UndoStack::new();
        let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
        let has_powered = legal.actions.iter().any(|a| {
            matches!(
                a,
                LegalAction::PlayCardPowered { card_id, .. }
                    if card_id.as_str() == CARD_TOVAK_COLD_TOUGHNESS
            )
        });
        assert_eq!(
            has_powered, should_be_playable,
            "powered Cold Toughness playability mismatch for phase {phase:?}"
        );
    }

    // 2. Shapeshift -> Move on Cold Toughness powered outside combat converts Ice Block 5 -> Move 5
    //    and strips ColdToughnessBlock so no dangling modifier is created.
    let mut state = create_solo_game(46, Hero::Braevalar);
    state.round_phase = RoundPhase::PlayerTurns;
    state.source.dice.clear();
    state.players[0].hand = vec![CardId::from(CARD_TOVAK_COLD_TOUGHNESS)];
    state.players[0].crystals.blue = 1;
    let pid = state.players[0].id.clone();
    state.active_modifiers.push(ActiveModifier {
        id: ModifierId::from(TEST_SHAPESHIFT_MOD_ID),
        source: ModifierSource::Skill {
            skill_id: SkillId::from(SKILL_BRAEVALAR_SHAPESHIFT),
            player_id: pid.clone(),
        },
        duration: ModifierDuration::Turn,
        scope: ModifierScope::SelfScope,
        effect: ModifierEffect::ShapeshiftActive {
            target_card_id: CardId::from(CARD_TOVAK_COLD_TOUGHNESS),
            target_type: ShapeshiftTarget::Move,
            choice_index: None,
            combat_type: None,
            element: None,
        },
        created_at_round: 1,
        created_by_player_id: pid,
    });
    let mut undo = UndoStack::new();
    apply_checked(
        &mut state,
        &mut undo,
        LegalAction::PlayCardPowered {
            hand_index: 0,
            card_id: CardId::from(CARD_TOVAK_COLD_TOUGHNESS),
            mana_color: Some(BasicManaColor::Blue),
        },
    );
    assert_eq!(state.players[0].move_points, 5);
    assert_eq!(state.players[0].combat_accumulator.block_elements.total(), 0);
    assert_eq!(cold_toughness_modifier_count(&state), 0);
}

#[test]
fn cold_toughness_combat_search_greedy_solo_blocks_delphana_masters() {
    let (state, _undo) = setup_combat(&[ENEMY_DELPHANA_MASTERS], CombatPhase::Block);
    let result = mk_engine::combat_search::search_combat_greedy(
        &state,
        &mk_engine::combat_search::GreedyCombatConfig::default(),
    )
    .expect("greedy combat search must succeed");
    assert_eq!(
        result.wounds_taken, 0,
        "greedy combat search must use powered Cold Toughness (11 Ice Block) to solo-block Delphana Masters"
    );
}

#[test]
fn cold_toughness_fire_gem_upgrades_both_base_and_scaling_bonus_to_cold_fire() {
    let give_fire_gem = |state: &mut GameState| {
        if !state
            .scenario_config
            .enabled_expansions
            .contains(&ExpansionId::ShadesOfTezla)
        {
            state
                .scenario_config
                .enabled_expansions
                .push(ExpansionId::ShadesOfTezla);
        }
        state.players[0].faction_tokens.push(OwnedFactionToken {
            token_id: FactionTokenId::from(FIRE_GEM),
            acquired_this_turn: false,
        });
    };

    // 1. Storm Dragon: Ice Attack 4 Swift (8 required), Ice res, Elusive, Swift (+4 bonus).
    //    Fire Gem upgrades BOTH base 5 Ice and +4 scaling bonus to ColdFire (9 ColdFire >= 8).
    //    (If only base 5 became ColdFire and +4 stayed Ice, effective block would be 5 + 4/2 = 7 < 8.)
    let (mut state, mut undo) = setup_combat(&[ENEMY_STORM_DRAGON], CombatPhase::Block);
    give_fire_gem(&mut state);
    apply_checked(
        &mut state,
        &mut undo,
        LegalAction::UseFactionToken {
            token_id: FactionTokenId::from(FIRE_GEM),
        },
    );
    apply_checked(
        &mut state,
        &mut undo,
        LegalAction::PlayCardPowered {
            hand_index: 0,
            card_id: CardId::from(CARD_TOVAK_COLD_TOUGHNESS),
            mana_color: Some(BasicManaColor::Blue),
        },
    );
    assert_eq!(state.players[0].combat_accumulator.block_elements.cold_fire, 5);
    assert_eq!(state.players[0].combat_accumulator.block_elements.ice, 0);
    assert!(
        !state
            .active_modifiers
            .iter()
            .any(|m| matches!(m.effect, ModifierEffect::SingleCardElement { .. })),
        "Fire Gem SingleCardElement must be consumed by Cold Toughness"
    );
    assert!(state.active_modifiers.iter().any(|m| matches!(
        m.effect,
        ModifierEffect::ColdToughnessBlock {
            element: Element::ColdFire,
        }
    )));
    let storm_id = state.combat.as_ref().unwrap().enemies[0].instance_id.clone();
    let events = apply_checked(
        &mut state,
        &mut undo,
        LegalAction::DeclareBlock {
            enemy_instance_id: storm_id,
            attack_index: 0,
        },
    );
    assert_eq!(find_block_declared(&events), (9, 8, true));

    // 2. High Dragon (ColdFire 6, +5 bonus): Fire Gem upgrades to 5 + 5 = 10 ColdFire effective!
    let (mut state, mut undo) = setup_combat(&[ENEMY_HIGH_DRAGON], CombatPhase::Block);
    give_fire_gem(&mut state);
    apply_checked(
        &mut state,
        &mut undo,
        LegalAction::UseFactionToken {
            token_id: FactionTokenId::from(FIRE_GEM),
        },
    );
    apply_checked(
        &mut state,
        &mut undo,
        LegalAction::PlayCardPowered {
            hand_index: 0,
            card_id: CardId::from(CARD_TOVAK_COLD_TOUGHNESS),
            mana_color: Some(BasicManaColor::Blue),
        },
    );
    let dragon_id = state.combat.as_ref().unwrap().enemies[0].instance_id.clone();
    let events = apply_checked(
        &mut state,
        &mut undo,
        LegalAction::DeclareBlock {
            enemy_instance_id: dragon_id,
            attack_index: 0,
        },
    );
    assert_eq!(find_block_declared(&events), (10, 6, true));

    // 3. Concentration + Cold Toughness + Fire Gem: Concentration combo rejects Fire Gem,
    //    so Fire Gem stays unconsumed and both base (7) and scaling bonus remain Ice.
    let (mut state, mut undo) = setup_combat(&[ENEMY_STORM_DRAGON], CombatPhase::Block);
    give_fire_gem(&mut state);
    state.players[0].hand = vec![
        CardId::from(CARD_CONCENTRATION),
        CardId::from(CARD_TOVAK_COLD_TOUGHNESS),
    ];
    state.players[0].crystals.green = 1;
    state.players[0].crystals.blue = 0;
    apply_checked(
        &mut state,
        &mut undo,
        LegalAction::UseFactionToken {
            token_id: FactionTokenId::from(FIRE_GEM),
        },
    );
    apply_checked(
        &mut state,
        &mut undo,
        LegalAction::PlayCardPowered {
            hand_index: 0,
            card_id: CardId::from(CARD_CONCENTRATION),
            mana_color: Some(BasicManaColor::Green),
        },
    );
    assert_eq!(state.players[0].combat_accumulator.block_elements.cold_fire, 0);
    assert_eq!(state.players[0].combat_accumulator.block_elements.ice, 7);
    assert!(state.active_modifiers.iter().any(|m| matches!(
        m.effect,
        ModifierEffect::ColdToughnessBlock {
            element: Element::Ice,
        }
    )));
    assert!(
        state
            .active_modifiers
            .iter()
            .any(|m| matches!(m.effect, ModifierEffect::SingleCardElement { .. })),
        "Concentration combo must not consume Fire Gem"
    );
}

#[test]
fn cold_toughness_shapeshift_transforms_scaling_branch_and_prevents_phase_leaks() {
    let push_shapeshift = |state: &mut GameState, target_type: ShapeshiftTarget| {
        let pid = state.players[0].id.clone();
        state.active_modifiers.push(ActiveModifier {
            id: ModifierId::from(TEST_SHAPESHIFT_MOD_ID),
            source: ModifierSource::Skill {
                skill_id: SkillId::from(SKILL_BRAEVALAR_SHAPESHIFT),
                player_id: pid.clone(),
            },
            duration: ModifierDuration::Turn,
            scope: ModifierScope::SelfScope,
            effect: ModifierEffect::ShapeshiftActive {
                target_card_id: CardId::from(CARD_TOVAK_COLD_TOUGHNESS),
                target_type,
                choice_index: None,
                combat_type: None,
                element: None,
            },
            created_at_round: 1,
            created_by_player_id: pid,
        });
    };

    let has_powered_ct = |state: &GameState, undo: &UndoStack| {
        enumerate_legal_actions_with_undo(state, 0, undo)
            .actions
            .iter()
            .any(|a| {
                matches!(
                    a,
                    LegalAction::PlayCardPowered { card_id, .. }
                        if card_id.as_str() == CARD_TOVAK_COLD_TOUGHNESS
                )
            })
    };

    // 1. Shapeshift -> Attack powered Cold Toughness must NOT leak into PvE Block phase.
    let (mut state, undo) = setup_combat(&[ENEMY_PROWLERS], CombatPhase::Block);
    push_shapeshift(&mut state, ShapeshiftTarget::Attack);
    assert!(
        !has_powered_ct(&state, &undo),
        "Shapeshift->Attack powered Cold Toughness must not be legal in PvE Block phase"
    );

    // 2. Shapeshift -> Move powered Cold Toughness must NOT leak into PvE Block phase (no Cumbersome).
    let (mut state, undo) = setup_combat(&[ENEMY_PROWLERS], CombatPhase::Block);
    push_shapeshift(&mut state, ShapeshiftTarget::Move);
    assert!(
        !has_powered_ct(&state, &undo),
        "Shapeshift->Move powered Cold Toughness must not be legal in PvE Block phase without Cumbersome"
    );

    // 3. Shapeshift -> Move powered Cold Toughness must NOT be legal during IS_INTERACTING,
    //    IS_RESTING, or after HAS_TAKEN_ACTION_THIS_TURN.
    for flag in [
        PlayerFlags::IS_INTERACTING,
        PlayerFlags::IS_RESTING,
        PlayerFlags::HAS_TAKEN_ACTION_THIS_TURN,
    ] {
        let mut state = create_solo_game(47, Hero::Braevalar);
        state.round_phase = RoundPhase::PlayerTurns;
        state.source.dice.clear();
        state.players[0].hand = vec![CardId::from(CARD_TOVAK_COLD_TOUGHNESS)];
        state.players[0].crystals.blue = 1;
        state.players[0].flags.insert(flag);
        push_shapeshift(&mut state, ShapeshiftTarget::Move);
        let undo = UndoStack::new();
        assert!(
            !has_powered_ct(&state, &undo),
            "Shapeshift->Move powered Cold Toughness must not be legal with flag {flag:?}"
        );
    }
}

#[test]
fn cold_toughness_concentration_not_playable_outside_combat_without_shapeshift() {
    // 1. Outside combat with only [Concentration, Cold Toughness], powered Concentration
    //    must NOT be enumerated (Cold Toughness powered is unresolvable outside combat).
    let mut state = create_solo_game(48, Hero::Tovak);
    state.round_phase = RoundPhase::PlayerTurns;
    state.source.dice.clear();
    state.players[0].hand = vec![
        CardId::from(CARD_CONCENTRATION),
        CardId::from(CARD_TOVAK_COLD_TOUGHNESS),
    ];
    state.players[0].crystals.green = 1;
    let undo = UndoStack::new();
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(
        !legal.actions.iter().any(|a| matches!(
            a,
            LegalAction::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_CONCENTRATION
        )),
        "powered Concentration must not be playable outside combat with only Cold Toughness as target"
    );

    // 2. Outside combat WITH Shapeshift -> Move on Cold Toughness, powered Concentration IS legal
    //    and yields Move 5 + 2 = 7 with no dangling ColdToughnessBlock modifier.
    let mut state = create_solo_game(49, Hero::Braevalar);
    state.round_phase = RoundPhase::PlayerTurns;
    state.source.dice.clear();
    state.players[0].hand = vec![
        CardId::from(CARD_CONCENTRATION),
        CardId::from(CARD_TOVAK_COLD_TOUGHNESS),
    ];
    state.players[0].crystals.green = 1;
    let pid = state.players[0].id.clone();
    state.active_modifiers.push(ActiveModifier {
        id: ModifierId::from(TEST_SHAPESHIFT_MOD_ID),
        source: ModifierSource::Skill {
            skill_id: SkillId::from(SKILL_BRAEVALAR_SHAPESHIFT),
            player_id: pid.clone(),
        },
        duration: ModifierDuration::Turn,
        scope: ModifierScope::SelfScope,
        effect: ModifierEffect::ShapeshiftActive {
            target_card_id: CardId::from(CARD_TOVAK_COLD_TOUGHNESS),
            target_type: ShapeshiftTarget::Move,
            choice_index: None,
            combat_type: None,
            element: None,
        },
        created_at_round: 1,
        created_by_player_id: pid,
    });
    let mut undo = UndoStack::new();
    apply_checked(
        &mut state,
        &mut undo,
        LegalAction::PlayCardPowered {
            hand_index: 0,
            card_id: CardId::from(CARD_CONCENTRATION),
            mana_color: Some(BasicManaColor::Green),
        },
    );
    assert_eq!(state.players[0].move_points, 7);
    assert_eq!(cold_toughness_modifier_count(&state), 0);

    // 3. In combat Block phase, powered Concentration with [Concentration, Cold Toughness] IS legal.
    let (mut state, undo) = setup_combat(&[ENEMY_PROWLERS], CombatPhase::Block);
    state.players[0].hand = vec![
        CardId::from(CARD_CONCENTRATION),
        CardId::from(CARD_TOVAK_COLD_TOUGHNESS),
    ];
    state.players[0].crystals.green = 1;
    state.players[0].crystals.blue = 0;
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(
        legal.actions.iter().any(|a| matches!(
            a,
            LegalAction::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_CONCENTRATION
        )),
        "powered Concentration with Cold Toughness must be legal in combat Block phase"
    );
}
