use mk_data::cards::{
    CARD_CHARM, CARD_DETERMINATION, CARD_FIREBALL, CARD_MARCH, CARD_RAGE, CARD_WOUND,
};
use mk_data::enemies::{
    attack_count, get_enemy, ENEMY_AIR_ELEMENTAL, ENEMY_DRAGON_SUMMONER, ENEMY_GARGOYLE,
    ENEMY_MEDUSA, ENEMY_ORC_SUMMONERS, ENEMY_PROWLERS, ENEMY_SHROUDED_NECROMANCERS,
    ENEMY_WEREWOLF,
};
use mk_data::enemy_piles::format_enemy_token_id;
use mk_engine::action_pipeline::apply_checked_action;
use mk_engine::combat::build_combat_enemy;
use mk_engine::legal_actions::enumerate_legal_actions_with_undo;
use mk_engine::setup::create_solo_game;
use mk_engine::undo::UndoStack;
use mk_types::enums::{CombatPhase, EnemyColor, Hero, ManaColor, RoundPhase, TimeOfDay};
use mk_types::ids::{CardId, CombatInstanceId, EnemyId, EnemyTokenId};
use mk_types::legal_action::LegalAction;
use mk_types::modifier::{ModifierEffect, ModifierScope};
use mk_types::pending::{ActivePending, ChoiceResolution};
use mk_types::state::{
    CombatEnemy, CombatEnemyOrigin, CombatState, GameState, ManaToken, ManaTokenSource,
};

const ENEMY_0: &str = "enemy_0";
const ENEMY_1: &str = "enemy_1";
const ENEMY_2: &str = "enemy_2";
const ENEMY_3: &str = "enemy_3";

fn mana_token(color: ManaColor) -> ManaToken {
    ManaToken {
        color,
        source: ManaTokenSource::Effect,
        cannot_power_spells: false,
    }
}

fn make_enemy(instance_id: &str, enemy_id: &str) -> CombatEnemy {
    let num_attacks = get_enemy(enemy_id).map_or(1, attack_count);
    build_combat_enemy(
        CombatInstanceId::from(instance_id),
        EnemyId::from(enemy_id),
        num_attacks,
        false,
        None,
        CombatEnemyOrigin::default(),
    )
}

fn make_summoned_enemy(
    instance_id: &str,
    enemy_id: &str,
    color: EnemyColor,
    summoned_by: &str,
) -> CombatEnemy {
    let num_attacks = get_enemy(enemy_id).map_or(1, attack_count);
    build_combat_enemy(
        CombatInstanceId::from(instance_id),
        EnemyId::from(enemy_id),
        num_attacks,
        false,
        Some(CombatInstanceId::from(summoned_by)),
        CombatEnemyOrigin::Summoned {
            token_id: EnemyTokenId::from(format_enemy_token_id(enemy_id, 1)),
            color,
        },
    )
}

fn setup_night_combat(
    phase: CombatPhase,
    enemies: Vec<CombatEnemy>,
    hand: &[&str],
    mana: &[ManaColor],
    brown_draw: &[(&str, u32)],
) -> (GameState, UndoStack) {
    let mut state = create_solo_game(42, Hero::Tovak);
    state.round_phase = RoundPhase::PlayerTurns;
    state.time_of_day = TimeOfDay::Night;
    state.source.dice.clear();
    state.enemy_tokens.brown_draw = brown_draw
        .iter()
        .map(|(enemy_id, copy)| EnemyTokenId::from(format_enemy_token_id(enemy_id, *copy)))
        .collect();
    state.players[0].hand = hand.iter().map(|id| CardId::from(*id)).collect();
    state.players[0].pure_mana = mana.iter().copied().map(mana_token).collect();
    state.players[0].crystals = Default::default();
    state.combat = Some(Box::new(CombatState {
        phase,
        enemies,
        ..CombatState::default()
    }));
    (state, UndoStack::new())
}

fn checked(state: &mut GameState, undo: &mut UndoStack, action: &LegalAction) {
    let epoch = state.action_epoch;
    apply_checked_action(state, undo, 0, action, epoch)
        .unwrap_or_else(|err| panic!("checked action {action:?} failed: {err:?}"));
}

fn advance_to_phase(state: &mut GameState, undo: &mut UndoStack, target: CombatPhase) {
    for _ in 0..24 {
        if state.combat.as_ref().map(|c| c.phase) == Some(target) {
            return;
        }
        let legal = enumerate_legal_actions_with_undo(state, 0, undo);
        if legal.actions.contains(&LegalAction::EndCombatPhase) {
            checked(state, undo, &LegalAction::EndCombatPhase);
        } else if let Some(assign) = legal
            .actions
            .iter()
            .find(|a| matches!(a, LegalAction::AssignDamageToHero { .. }))
            .cloned()
        {
            checked(state, undo, &assign);
        } else {
            panic!(
                "cannot advance to {target:?}; legal actions: {:?}",
                legal.actions
            );
        }
    }
    panic!("did not reach {target:?}");
}

fn cast_possess_targeting_enemy_id(
    state: &mut GameState,
    undo: &mut UndoStack,
    target_enemy_id: &str,
) -> String {
    let possess = enumerate_legal_actions_with_undo(state, 0, undo)
        .actions
        .into_iter()
        .find(|a| {
            matches!(a, LegalAction::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_CHARM)
        })
        .expect("Possess (Charm powered) should be playable");
    checked(state, undo, &possess);

    if let Some(ActivePending::Choice(choice)) = &state.players[0].pending.active {
        let ChoiceResolution::PossessEnemyTarget { eligible_enemy_ids } = &choice.resolution else {
            panic!("expected PossessEnemyTarget choice, got {:?}", choice.resolution);
        };
        let combat = state.combat.as_ref().unwrap();
        let (choice_index, instance_id) = eligible_enemy_ids
            .iter()
            .enumerate()
            .find_map(|(idx, inst_id)| {
                let enemy = combat
                    .enemies
                    .iter()
                    .find(|e| e.instance_id.as_str() == inst_id.as_str())?;
                (enemy.enemy_id.as_str() == target_enemy_id).then(|| (idx, inst_id.clone()))
            })
            .unwrap_or_else(|| {
                panic!(
                    "expected {target_enemy_id} among Possess choices {eligible_enemy_ids:?}"
                )
            });
        checked(state, undo, &LegalAction::ResolveChoice { choice_index });
        instance_id
    } else {
        state
            .combat
            .as_ref()
            .unwrap()
            .enemies
            .iter()
            .find(|e| {
                !e.is_defeated
                    && !e.is_summoner_hidden
                    && e.enemy_id.as_str() == target_enemy_id
            })
            .expect("auto-resolved Possess target should exist")
            .instance_id
            .as_str()
            .to_string()
    }
}

fn declare_targets(state: &mut GameState, undo: &mut UndoStack, indices: &[usize]) {
    for &idx in indices {
        checked(state, undo, &LegalAction::SubsetSelect { index: idx });
    }
    let legal = enumerate_legal_actions_with_undo(state, 0, undo);
    if legal.actions.contains(&LegalAction::SubsetConfirm) {
        checked(state, undo, &LegalAction::SubsetConfirm);
    }
}

fn can_resolve_attack(state: &GameState, undo: &UndoStack) -> bool {
    enumerate_legal_actions_with_undo(state, 0, undo)
        .actions
        .contains(&LegalAction::ResolveAttack)
}

fn has_skip_modifier(state: &GameState, enemy_instance_id: &str) -> bool {
    state.active_modifiers.iter().any(|m| {
        matches!(&m.effect, ModifierEffect::EnemySkipAttack)
            && matches!(&m.scope, ModifierScope::OneEnemy { enemy_id } if enemy_id == enemy_instance_id)
    })
}

fn possess_restriction_ids(state: &GameState) -> Vec<String> {
    state
        .active_modifiers
        .iter()
        .filter_map(|m| match &m.effect {
            ModifierEffect::PossessAttackRestriction {
                possessed_enemy_id, ..
            } => Some(possessed_enemy_id.clone()),
            _ => None,
        })
        .collect()
}

fn wound_count_in_hand(state: &GameState) -> usize {
    state.players[0]
        .hand
        .iter()
        .filter(|c| c.as_str() == CARD_WOUND)
        .count()
}

#[test]
fn possess_on_summoned_enemy_cannot_target_returning_summoner() {
    let (mut state, mut undo) = setup_night_combat(
        CombatPhase::RangedSiege,
        vec![make_enemy(ENEMY_0, ENEMY_ORC_SUMMONERS)],
        &[CARD_CHARM, CARD_MARCH],
        &[ManaColor::White, ManaColor::Black],
        &[(ENEMY_MEDUSA, 1)],
    );

    // Entering Block summons Medusa (6 Physical, Paralyze) and hides Orc Summoners (Armor 4).
    advance_to_phase(&mut state, &mut undo, CombatPhase::Block);
    let summoned_id = cast_possess_targeting_enemy_id(&mut state, &mut undo, ENEMY_MEDUSA);
    assert_ne!(summoned_id, ENEMY_0);
    assert!(
        has_skip_modifier(&state, &summoned_id),
        "EnemySkipAttack must target the summoned Medusa"
    );

    // Medusa skips its attack (0 wounds, March not discarded by Paralyze), then is removed at Attack.
    advance_to_phase(&mut state, &mut undo, CombatPhase::Attack);
    assert_eq!(wound_count_in_hand(&state), 0);
    assert!(state.players[0].hand.iter().any(|c| c.as_str() == CARD_MARCH));
    assert_eq!(state.players[0].combat_accumulator.attack.normal_elements.physical, 6);
    assert_eq!(state.combat.as_ref().unwrap().enemies.len(), 1);
    assert_eq!(
        state.combat.as_ref().unwrap().enemies[0].instance_id.as_str(),
        ENEMY_0
    );
    assert_eq!(possess_restriction_ids(&state), vec![ENEMY_0.to_string()]);

    // Declaring returning Orc Summoners (Armor 4) with 0 other attack MUST NOT allow ResolveAttack.
    declare_targets(&mut state, &mut undo, &[0]);
    assert!(
        !can_resolve_attack(&state, &undo),
        "Possess on a summoned monster must forbid attacking its own returning Summoner"
    );
}

#[test]
fn control_possess_on_non_summoned_enemy_cannot_target_itself() {
    // Matched control: non-summoned Medusa (6 Physical, Armor 4, no Physical resist).
    let (mut state, mut undo) = setup_night_combat(
        CombatPhase::RangedSiege,
        vec![make_enemy(ENEMY_0, ENEMY_MEDUSA)],
        &[CARD_CHARM, CARD_MARCH],
        &[ManaColor::White, ManaColor::Black],
        &[],
    );

    advance_to_phase(&mut state, &mut undo, CombatPhase::Block);
    cast_possess_targeting_enemy_id(&mut state, &mut undo, ENEMY_MEDUSA);
    advance_to_phase(&mut state, &mut undo, CombatPhase::Attack);
    assert_eq!(state.players[0].combat_accumulator.attack.normal_elements.physical, 6);
    assert_eq!(possess_restriction_ids(&state), vec![ENEMY_0.to_string()]);

    declare_targets(&mut state, &mut undo, &[0]);
    assert!(
        !can_resolve_attack(&state, &undo),
        "Control: Possess must forbid attacking the possessed non-summoner enemy itself"
    );
}

#[test]
fn possess_on_summoned_enemy_can_target_other_enemy_and_forbids_combined_with_summoner() {
    let (mut state, mut undo) = setup_night_combat(
        CombatPhase::RangedSiege,
        vec![
            make_enemy(ENEMY_0, ENEMY_ORC_SUMMONERS), // Armor 4
            make_enemy(ENEMY_1, ENEMY_PROWLERS),      // 4 Physical, Armor 3
        ],
        &[CARD_CHARM, CARD_RAGE],
        &[ManaColor::White, ManaColor::Black],
        &[(ENEMY_MEDUSA, 1)],
    );

    advance_to_phase(&mut state, &mut undo, CombatPhase::Block);
    let medusa_id = cast_possess_targeting_enemy_id(&mut state, &mut undo, ENEMY_MEDUSA);
    assert!(has_skip_modifier(&state, &medusa_id));
    assert!(!has_skip_modifier(&state, ENEMY_1));

    // Prowlers still attacks in AssignDamage (4 Physical vs Armor 2 Tovak -> 2 wounds),
    // while possessed Medusa skips its attack (Rage is not discarded by Paralyze).
    advance_to_phase(&mut state, &mut undo, CombatPhase::Attack);
    assert_eq!(wound_count_in_hand(&state), 2);
    assert!(state.players[0].hand.iter().any(|c| c.as_str() == CARD_RAGE));
    assert_eq!(state.players[0].combat_accumulator.attack.normal_elements.physical, 6);
    assert_eq!(possess_restriction_ids(&state), vec![ENEMY_0.to_string()]);

    // Play Rage basic (+2 unrestricted Physical Melee -> total 8 >= 4 + 3 = 7 combined Armor).
    let play_rage = enumerate_legal_actions_with_undo(&state, 0, &undo)
        .actions
        .into_iter()
        .find(|a| {
            matches!(a, LegalAction::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_RAGE)
        })
        .expect("Rage basic should be playable");
    checked(&mut state, &mut undo, &play_rage);
    checked(&mut state, &mut undo, &LegalAction::ResolveChoice { choice_index: 0 });
    assert_eq!(state.players[0].combat_accumulator.attack.normal_elements.physical, 8);

    // Combined attack [Orc Summoners, Prowlers] (Armor 7) must STILL be denied:
    // excluding 6 possessed Physical leaves only 2 unrestricted Physical < 7.
    let before_decl = state.clone();
    let before_undo = undo.clone();
    declare_targets(&mut state, &mut undo, &[0, 1]);
    assert!(
        !can_resolve_attack(&state, &undo),
        "combined attack including returning Summoner must exclude the possessed summon's attack"
    );

    // Targeting ONLY the other enemy (Prowlers, Armor 3) succeeds and consumes the restriction.
    state = before_decl;
    undo = before_undo;
    declare_targets(&mut state, &mut undo, &[1]);
    assert!(can_resolve_attack(&state, &undo));
    checked(&mut state, &mut undo, &LegalAction::ResolveAttack);
    let combat = state.combat.as_ref().unwrap();
    assert!(!combat.enemies[0].is_defeated, "Orc Summoners should remain undefeated");
    assert!(combat.enemies[1].is_defeated, "other enemy Prowlers should be defeated");
    assert!(
        possess_restriction_ids(&state).is_empty(),
        "spending possessed attack on another enemy must consume the restriction"
    );
}

#[test]
fn possess_on_summoned_enemy_split_attack_kills_summoner_with_unrestricted_and_keeps_possessed() {
    let (mut state, mut undo) = setup_night_combat(
        CombatPhase::RangedSiege,
        vec![
            make_enemy(ENEMY_0, ENEMY_ORC_SUMMONERS), // Armor 4
            make_enemy(ENEMY_1, ENEMY_PROWLERS),      // Armor 3
        ],
        &[CARD_CHARM, CARD_RAGE],
        &[ManaColor::White, ManaColor::Black, ManaColor::Red],
        &[(ENEMY_MEDUSA, 1)],
    );

    advance_to_phase(&mut state, &mut undo, CombatPhase::Block);
    cast_possess_targeting_enemy_id(&mut state, &mut undo, ENEMY_MEDUSA);
    advance_to_phase(&mut state, &mut undo, CombatPhase::Attack);
    assert_eq!(state.players[0].combat_accumulator.attack.normal_elements.physical, 6);

    // Rage powered grants 4 unrestricted Physical Melee (total 10 Physical).
    let play_rage = enumerate_legal_actions_with_undo(&state, 0, &undo)
        .actions
        .into_iter()
        .find(|a| {
            matches!(a, LegalAction::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_RAGE)
        })
        .expect("Rage powered should be playable");
    checked(&mut state, &mut undo, &play_rage);
    assert_eq!(state.players[0].combat_accumulator.attack.normal_elements.physical, 10);

    // Attack 1: Kill returning Orc Summoners (Armor 4) using ONLY the 4 unrestricted Physical.
    declare_targets(&mut state, &mut undo, &[0]);
    assert!(can_resolve_attack(&state, &undo));
    checked(&mut state, &mut undo, &LegalAction::ResolveAttack);
    assert!(state.combat.as_ref().unwrap().enemies[0].is_defeated);
    assert_eq!(
        possess_restriction_ids(&state),
        vec![ENEMY_0.to_string()],
        "restriction must remain until the reserved possessed attack is spent"
    );

    // Attack 2: Reserved 6 possessed Physical remains unspent and defeats Prowlers (sole remaining target, index 0).
    let unspent = mk_engine::combat_resolution::unspent_attack(&state.players[0].combat_accumulator);
    assert_eq!(unspent.normal_elements.physical, 6);
    declare_targets(&mut state, &mut undo, &[0]);
    assert!(can_resolve_attack(&state, &undo));
    checked(&mut state, &mut undo, &LegalAction::ResolveAttack);
    assert!(state.combat.as_ref().unwrap().enemies[1].is_defeated);
    assert!(
        possess_restriction_ids(&state).is_empty(),
        "spending the preserved possessed attack on Prowlers must consume the restriction"
    );
    checked(&mut state, &mut undo, &LegalAction::EndCombatPhase);
    assert!(
        state.combat.is_none(),
        "ending Attack phase after defeating both enemies should finish combat"
    );
}

#[test]
fn possess_on_dragon_summoner_single_summon_skips_only_possessed_and_restricts_summoner() {
    let (mut state, mut undo) = setup_night_combat(
        CombatPhase::RangedSiege,
        vec![
            make_enemy(ENEMY_0, ENEMY_DRAGON_SUMMONER), // Armor 8, Physical resist, 2x Brown Summon
            make_enemy(ENEMY_1, ENEMY_PROWLERS),        // Armor 3
        ],
        &[CARD_CHARM, CARD_DETERMINATION, CARD_FIREBALL],
        &[ManaColor::White, ManaColor::Black, ManaColor::Blue, ManaColor::Red],
        &[(ENEMY_AIR_ELEMENTAL, 1), (ENEMY_GARGOYLE, 1)],
    );

    advance_to_phase(&mut state, &mut undo, CombatPhase::Block);
    let air_id = cast_possess_targeting_enemy_id(&mut state, &mut undo, ENEMY_AIR_ELEMENTAL);
    let gargoyle_id = state
        .combat
        .as_ref()
        .unwrap()
        .enemies
        .iter()
        .find(|e| e.enemy_id.as_str() == ENEMY_GARGOYLE)
        .expect("second summon Gargoyle must exist")
        .instance_id
        .as_str()
        .to_string();
    assert!(has_skip_modifier(&state, &air_id));
    assert!(
        !has_skip_modifier(&state, &gargoyle_id),
        "possessing one Dragon Summoner summon must NOT skip its second summon"
    );

    // Block Prowlers with Determination powered (Block 5) so only Gargoyle remains unblocked.
    let play_det = enumerate_legal_actions_with_undo(&state, 0, &undo)
        .actions
        .into_iter()
        .find(|a| {
            matches!(a, LegalAction::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_DETERMINATION)
        })
        .expect("Determination powered should be playable");
    checked(&mut state, &mut undo, &play_det);
    checked(
        &mut state,
        &mut undo,
        &LegalAction::DeclareBlock {
            enemy_instance_id: CombatInstanceId::from(ENEMY_1),
            attack_index: 0,
        },
    );

    // AssignDamage: ONLY unskipped Gargoyle (5 Physical vs Armor 2 -> 3 wounds) deals damage;
    // possessed Air Elemental (3 ColdFire) skipped its attack (0 extra wounds).
    advance_to_phase(&mut state, &mut undo, CombatPhase::Attack);
    assert_eq!(wound_count_in_hand(&state), 3);
    assert_eq!(
        state.players[0].combat_accumulator.attack.normal_elements.cold_fire,
        3
    );
    assert_eq!(possess_restriction_ids(&state), vec![ENEMY_0.to_string()]);

    // Branch A: Possessed 3 ColdFire alone defeats the other enemy (Prowlers, Armor 3).
    let attack_start = state.clone();
    let attack_undo = undo.clone();
    declare_targets(&mut state, &mut undo, &[1]);
    assert!(
        can_resolve_attack(&state, &undo),
        "possessed summon's 3 ColdFire must still be usable against Prowlers"
    );
    checked(&mut state, &mut undo, &LegalAction::ResolveAttack);
    assert!(state.combat.as_ref().unwrap().enemies[1].is_defeated);

    // Branch B: Fireball basic adds 5 unrestricted Fire (5 Fire + 3 ColdFire = 8 == Dragon Summoner Armor 8,
    // neither resisted), yet ResolveAttack on Dragon Summoner MUST be denied because 3 ColdFire is restricted.
    state = attack_start;
    undo = attack_undo;
    let play_fireball = enumerate_legal_actions_with_undo(&state, 0, &undo)
        .actions
        .into_iter()
        .find(|a| {
            matches!(a, LegalAction::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_FIREBALL)
        })
        .expect("Fireball basic should be playable");
    checked(&mut state, &mut undo, &play_fireball);
    assert_eq!(state.players[0].combat_accumulator.attack.ranged_elements.fire, 5);
    declare_targets(&mut state, &mut undo, &[0]);
    assert!(
        !can_resolve_attack(&state, &undo),
        "possessed 3 ColdFire from Dragon Summoner's summon must be excluded against Dragon Summoner"
    );
}

#[test]
fn possess_on_both_dragon_summoner_summons_skips_and_restricts_both() {
    let (mut state, mut undo) = setup_night_combat(
        CombatPhase::RangedSiege,
        vec![make_enemy(ENEMY_0, ENEMY_DRAGON_SUMMONER)], // Armor 8, Physical resist
        &[CARD_CHARM, CARD_CHARM, CARD_FIREBALL],
        &[
            ManaColor::White,
            ManaColor::Black,
            ManaColor::White,
            ManaColor::Black,
            ManaColor::Red,
        ],
        &[(ENEMY_AIR_ELEMENTAL, 1), (ENEMY_WEREWOLF, 1)], // 3 ColdFire + 7 Physical
    );

    advance_to_phase(&mut state, &mut undo, CombatPhase::Block);
    cast_possess_targeting_enemy_id(&mut state, &mut undo, ENEMY_AIR_ELEMENTAL);
    cast_possess_targeting_enemy_id(&mut state, &mut undo, ENEMY_WEREWOLF);

    // Both summons skipped -> 0 wounds in AssignDamage!
    advance_to_phase(&mut state, &mut undo, CombatPhase::Attack);
    assert_eq!(wound_count_in_hand(&state), 0);
    assert_eq!(
        state.players[0].combat_accumulator.attack.normal_elements.cold_fire,
        3
    );
    assert_eq!(
        state.players[0].combat_accumulator.attack.normal_elements.physical,
        7
    );
    assert_eq!(
        possess_restriction_ids(&state),
        vec![ENEMY_0.to_string(), ENEMY_0.to_string()]
    );

    // Play Fireball basic (+5 unrestricted Fire):
    // - If only ColdFire were restricted: 5 Fire + 7/2 Phys = 8 >= 8 (would falsely pass).
    // - If only Physical were restricted: 5 Fire + 3 ColdFire = 8 >= 8 (would falsely pass).
    // - With BOTH restrictions mapped to ENEMY_0: only 5 Fire < 8 -> denied!
    let play_fireball = enumerate_legal_actions_with_undo(&state, 0, &undo)
        .actions
        .into_iter()
        .find(|a| {
            matches!(a, LegalAction::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_FIREBALL)
        })
        .expect("Fireball basic should be playable");
    checked(&mut state, &mut undo, &play_fireball);
    declare_targets(&mut state, &mut undo, &[0]);
    assert!(
        !can_resolve_attack(&state, &undo),
        "both possessed Dragon Summoner summons must be excluded against Dragon Summoner"
    );
}

#[test]
fn possess_on_chained_summon_resolves_restriction_to_root_summoner() {
    let mut root_summoner = make_enemy(ENEMY_0, ENEMY_SHROUDED_NECROMANCERS); // Armor 5
    root_summoner.is_summoner_hidden = true;
    let mut mid_summoner = make_summoned_enemy(
        ENEMY_1,
        ENEMY_SHROUDED_NECROMANCERS,
        EnemyColor::Green,
        ENEMY_0,
    );
    mid_summoner.is_summoner_hidden = true;
    let leaf_summon = make_summoned_enemy(ENEMY_2, ENEMY_MEDUSA, EnemyColor::Brown, ENEMY_1); // 6 Physical
    let other_enemy = make_enemy(ENEMY_3, ENEMY_PROWLERS); // Armor 3

    let (mut state, mut undo) = setup_night_combat(
        CombatPhase::Block,
        vec![root_summoner, mid_summoner, leaf_summon, other_enemy],
        &[CARD_CHARM],
        &[ManaColor::White, ManaColor::Black],
        &[],
    );

    cast_possess_targeting_enemy_id(&mut state, &mut undo, ENEMY_MEDUSA);
    advance_to_phase(&mut state, &mut undo, CombatPhase::Attack);

    // Both summoned layers (ENEMY_1, ENEMY_2) are removed; root summoner ENEMY_0 + ENEMY_3 remain.
    let remaining_ids: Vec<&str> = state
        .combat
        .as_ref()
        .unwrap()
        .enemies
        .iter()
        .map(|e| e.instance_id.as_str())
        .collect();
    assert_eq!(remaining_ids, vec![ENEMY_0, ENEMY_3]);
    assert_eq!(state.players[0].combat_accumulator.attack.normal_elements.physical, 6);
    assert_eq!(possess_restriction_ids(&state), vec![ENEMY_0.to_string()]);

    // Root Shrouded Necromancers (Armor 5 < 6 Physical) must NOT be killable with possessed attack.
    let attack_start = state.clone();
    let attack_undo = undo.clone();
    declare_targets(&mut state, &mut undo, &[0]);
    assert!(
        !can_resolve_attack(&state, &undo),
        "chained summon restriction must walk to root summoner ENEMY_0"
    );

    // Non-summoner Prowlers (index 1, Armor 3) IS killable with the 6 possessed Physical.
    state = attack_start;
    undo = attack_undo;
    declare_targets(&mut state, &mut undo, &[1]);
    assert!(can_resolve_attack(&state, &undo));
    checked(&mut state, &mut undo, &LegalAction::ResolveAttack);
    assert!(state.combat.as_ref().unwrap().enemies[1].is_defeated);
}

#[test]
fn possess_on_summoned_enemy_forfeits_if_summon_defeated_and_round_trips_undo() {
    // Part A: If the possessed summoned monster itself is defeated before Attack,
    // PossessPendingAttack forfeits even though the hidden Summoner is not defeated.
    let mut summoner = make_enemy(ENEMY_0, ENEMY_ORC_SUMMONERS);
    summoner.is_summoner_hidden = true;
    let summon = make_summoned_enemy(ENEMY_1, ENEMY_MEDUSA, EnemyColor::Brown, ENEMY_0);
    let (mut defeated_state, mut defeated_undo) = setup_night_combat(
        CombatPhase::Block,
        vec![summoner, summon],
        &[CARD_CHARM],
        &[ManaColor::White, ManaColor::Black],
        &[],
    );
    cast_possess_targeting_enemy_id(&mut defeated_state, &mut defeated_undo, ENEMY_MEDUSA);
    defeated_state.combat.as_mut().unwrap().enemies[1].is_defeated = true;
    advance_to_phase(&mut defeated_state, &mut defeated_undo, CombatPhase::Attack);
    assert_eq!(defeated_state.players[0].combat_accumulator.attack.normal, 0);
    assert!(possess_restriction_ids(&defeated_state).is_empty());

    // Part B: Undo across AssignDamage -> Attack restores PossessPendingAttack,
    // and re-advancing re-applies the Summoner-mapped PossessAttackRestriction.
    let (mut state, mut undo) = setup_night_combat(
        CombatPhase::RangedSiege,
        vec![make_enemy(ENEMY_0, ENEMY_ORC_SUMMONERS)],
        &[CARD_CHARM, CARD_MARCH],
        &[ManaColor::White, ManaColor::Black],
        &[(ENEMY_MEDUSA, 1)],
    );
    advance_to_phase(&mut state, &mut undo, CombatPhase::Block);
    cast_possess_targeting_enemy_id(&mut state, &mut undo, ENEMY_MEDUSA);
    advance_to_phase(&mut state, &mut undo, CombatPhase::AssignDamage);
    checked(&mut state, &mut undo, &LegalAction::EndCombatPhase);
    assert_eq!(state.combat.as_ref().unwrap().phase, CombatPhase::Attack);
    assert_eq!(possess_restriction_ids(&state), vec![ENEMY_0.to_string()]);

    // Undo back to AssignDamage.
    checked(&mut state, &mut undo, &LegalAction::Undo);
    assert_eq!(state.combat.as_ref().unwrap().phase, CombatPhase::AssignDamage);
    assert_eq!(state.players[0].combat_accumulator.attack.normal, 0);
    assert!(possess_restriction_ids(&state).is_empty());
    assert!(
        state
            .active_modifiers
            .iter()
            .any(|m| matches!(&m.effect, ModifierEffect::PossessPendingAttack { .. })),
        "Undo must restore PossessPendingAttack"
    );

    // Re-advance to Attack and verify returning Orc Summoners is still protected.
    checked(&mut state, &mut undo, &LegalAction::EndCombatPhase);
    assert_eq!(state.combat.as_ref().unwrap().phase, CombatPhase::Attack);
    assert_eq!(possess_restriction_ids(&state), vec![ENEMY_0.to_string()]);
    declare_targets(&mut state, &mut undo, &[0]);
    assert!(!can_resolve_attack(&state, &undo));
}
