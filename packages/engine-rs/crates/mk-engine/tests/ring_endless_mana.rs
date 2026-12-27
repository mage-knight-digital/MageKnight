use std::collections::BTreeMap;

use mk_data::cards::{
    CARD_BLOOD_OF_ANCIENTS, CARD_BLOOD_RAGE, CARD_FIREBALL, CARD_INTIMIDATE, CARD_PURE_MAGIC,
    CARD_RAGE, CARD_RUBY_RING, CARD_SAPPHIRE_RING, CARD_SWIFTNESS, CARD_WOUND,
};
use mk_data::skills::{SKILL_GOLDYX_UNIVERSAL_POWER, SKILL_KRANG_REGENERATE};
use mk_data::units::{UNIT_FIRE_MAGES, UNIT_ICE_MAGES};
use mk_engine::action_pipeline::apply_legal_action;
use mk_engine::end_turn::end_turn;
use mk_engine::legal_actions::enumerate_legal_actions;
use mk_engine::setup::create_solo_game;
use mk_engine::undo::UndoStack;
use mk_types::enums::{
    BasicManaColor, CombatPhase, Hero, ManaColor, ManaSourceType, RoundPhase, SiteType, TimeOfDay,
    UnitState,
};
use mk_types::hex::HexCoord;
use mk_types::ids::{CardId, ModifierId, RuinsTokenId, SkillId, UnitId, UnitInstanceId};
use mk_types::legal_action::LegalAction;
use mk_types::modifier::{
    ActiveModifier, ModifierDuration, ModifierEffect, ModifierScope, ModifierSource, RuleOverride,
};
use mk_types::pending::{ActivePending, ChoiceResolution};
use mk_types::state::{
    CombatState, GameState, LiberationSite, ManaToken, ManaTokenSource, PlayerFlags, PlayerUnit,
    RuinsToken, Site,
};

const ALTAR_RED_TOKEN_ID: &str = "altar_red";
const FIRE_MAGES_INSTANCE: &str = "unit_fire_mages_0";
const ICE_MAGES_INSTANCE: &str = "unit_ice_mages_0";
const ALLOW_BLACK_AT_DAY_MOD: &str = "allow_black_at_day";

fn base_ring_state(hero: Hero, time_of_day: TimeOfDay, hand: &[&str]) -> GameState {
    let mut state = create_solo_game(42, hero);
    state.round_phase = RoundPhase::PlayerTurns;
    state.time_of_day = time_of_day;
    state.source.dice.clear();
    state.players[0].pure_mana.clear();
    state.players[0].crystals = Default::default();
    state.players[0].hand = hand.iter().map(|&id| CardId::from(id)).collect();
    state
}

fn play_powered_card(state: &mut GameState, undo: &mut UndoStack, target_card_id: &str) {
    let action = enumerate_legal_actions(state, 0)
        .actions
        .into_iter()
        .find(|a| {
            matches!(
                a,
                LegalAction::PlayCardPowered { card_id, .. } if card_id.as_str() == target_card_id
            )
        })
        .unwrap_or_else(|| panic!("expected PlayCardPowered for {target_card_id}"));
    let epoch = state.action_epoch;
    apply_legal_action(state, undo, 0, &action, epoch).unwrap();
}

fn has_powered_card(state: &GameState, target_card_id: &str) -> bool {
    enumerate_legal_actions(state, 0).actions.iter().any(|a| {
        matches!(
            a,
            LegalAction::PlayCardPowered { card_id, .. } if card_id.as_str() == target_card_id
        )
    })
}

fn mana_token(color: ManaColor) -> ManaToken {
    ManaToken {
        color,
        source: ManaTokenSource::Effect,
        cannot_power_spells: false,
    }
}

fn ready_unit(instance_id: &str, unit_id: &str, level: u8) -> PlayerUnit {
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
fn ruby_ring_powered_enables_powered_red_basic_action() {
    let mut state = base_ring_state(Hero::Tovak, TimeOfDay::Day, &[CARD_RUBY_RING, CARD_RAGE]);
    let mut undo = UndoStack::new();
    state.combat = Some(Box::new(CombatState {
        phase: CombatPhase::Attack,
        ..CombatState::default()
    }));

    play_powered_card(&mut state, &mut undo, CARD_RUBY_RING);
    assert!(
        has_powered_card(&state, CARD_RAGE),
        "Rage powered should be playable using Ruby Ring's endless Red mana"
    );
    play_powered_card(&mut state, &mut undo, CARD_RAGE);

    assert_eq!(state.players[0].combat_accumulator.attack.normal, 4);
    assert!(state.players[0].hand.is_empty());
    assert!(state.players[0].pure_mana.is_empty());
}

#[test]
fn ruby_ring_powered_enables_multiple_red_actions_and_blocks_wrong_color() {
    let mut state = base_ring_state(
        Hero::Tovak,
        TimeOfDay::Day,
        &[CARD_RUBY_RING, CARD_RAGE, CARD_BLOOD_RAGE, CARD_SWIFTNESS],
    );
    let mut undo = UndoStack::new();
    state.combat = Some(Box::new(CombatState {
        phase: CombatPhase::Attack,
        ..CombatState::default()
    }));

    play_powered_card(&mut state, &mut undo, CARD_RUBY_RING);

    // Non-matching Blue Basic Action must remain unplayable powered
    assert!(
        !has_powered_card(&state, CARD_SWIFTNESS),
        "Ruby Ring must not power non-matching White/Blue actions"
    );

    // Both Red Basic Action and Red Advanced Action can be powered in the same turn
    play_powered_card(&mut state, &mut undo, CARD_RAGE);
    assert_eq!(state.players[0].combat_accumulator.attack.normal, 4);

    assert!(
        has_powered_card(&state, CARD_BLOOD_RAGE),
        "Ruby Ring endless Red mana should power a second Red Advanced Action"
    );
    play_powered_card(&mut state, &mut undo, CARD_BLOOD_RAGE);
    // Blood Rage powered presents choice: Attack 4 (0) or Take Wound + Attack 9 (1)
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ResolveChoice { choice_index: 1 },
        epoch,
    )
    .unwrap();
    assert_eq!(state.players[0].combat_accumulator.attack.normal, 13);
    assert!(state.players[0].pure_mana.is_empty());
}

#[test]
fn ruby_ring_fame_bonus_only_counts_matching_spells_not_powered_actions() {
    let mut state = base_ring_state(Hero::Tovak, TimeOfDay::Day, &[CARD_RUBY_RING, CARD_RAGE]);
    let mut undo = UndoStack::new();
    state.players[0].fame = 0;
    state.players[0].deck = vec![CardId::from(CARD_SWIFTNESS); 5];
    state.combat = Some(Box::new(CombatState {
        phase: CombatPhase::Attack,
        ..CombatState::default()
    }));

    play_powered_card(&mut state, &mut undo, CARD_RUBY_RING);
    play_powered_card(&mut state, &mut undo, CARD_RAGE);
    state.combat = None;

    // Powered Red Basic Action must NOT record a Red spell cast or award Ring fame
    assert!(state.players[0].spells_cast_by_color_this_turn.is_empty());
    end_turn(&mut state, 0).unwrap();
    assert_eq!(
        state.players[0].fame, 0,
        "Ring Fame +1 bonus must not trigger for powered Action cards"
    );

    // Contrast: matching-color Spells (and only matching-color Spells) award Fame +1
    let mut spell_state = base_ring_state(Hero::Tovak, TimeOfDay::Day, &[CARD_RUBY_RING, CARD_RAGE]);
    let mut spell_undo = UndoStack::new();
    spell_state.players[0].fame = 0;
    spell_state.players[0].deck = vec![CardId::from(CARD_SWIFTNESS); 5];
    spell_state.combat = Some(Box::new(CombatState {
        phase: CombatPhase::Attack,
        ..CombatState::default()
    }));
    play_powered_card(&mut spell_state, &mut spell_undo, CARD_RUBY_RING);
    play_powered_card(&mut spell_state, &mut spell_undo, CARD_RAGE);
    spell_state.combat = None;
    let mut casts = BTreeMap::new();
    casts.insert(ManaColor::Red, 2);
    casts.insert(ManaColor::Blue, 3);
    spell_state.players[0].spells_cast_by_color_this_turn = casts;

    end_turn(&mut spell_state, 0).unwrap();
    assert_eq!(
        spell_state.players[0].fame, 2,
        "Ruby Ring Fame bonus must count only Red spells, not Blue spells or Actions"
    );
}

#[test]
fn ruby_ring_powered_pays_for_unit_abilities_and_preserves_crystals() {
    let mut state = base_ring_state(Hero::Tovak, TimeOfDay::Day, &[CARD_RUBY_RING]);
    let mut undo = UndoStack::new();
    state.players[0].crystals.red = 1;
    state.players[0].units.clear();
    state.players[0]
        .units
        .push(ready_unit(FIRE_MAGES_INSTANCE, UNIT_FIRE_MAGES, 3));
    state.players[0]
        .units
        .push(ready_unit(ICE_MAGES_INSTANCE, UNIT_ICE_MAGES, 3));
    state.combat = Some(Box::new(CombatState {
        phase: CombatPhase::Attack,
        ..CombatState::default()
    }));

    play_powered_card(&mut state, &mut undo, CARD_RUBY_RING);

    let legal = enumerate_legal_actions(&state, 0).actions;
    // Fire Mages ability index 1 = Fire Attack 6 (costs Red mana)
    let fire_attack = legal
        .iter()
        .find(|a| {
            matches!(
                a,
                LegalAction::ActivateUnit { unit_instance_id, ability_index: 1 }
                    if unit_instance_id.as_str() == FIRE_MAGES_INSTANCE
            )
        })
        .cloned()
        .expect("Fire Mages Red-mana ability should be activatable via Ruby Ring");

    // Ice Mages ability index 1 = Ice Attack 6 (costs Blue mana) must NOT be activatable
    let ice_attack = legal.iter().any(|a| {
        matches!(
            a,
            LegalAction::ActivateUnit { unit_instance_id, ability_index: 1 }
                if unit_instance_id.as_str() == ICE_MAGES_INSTANCE
        )
    });
    assert!(
        !ice_attack,
        "Ice Mages Blue-mana ability must not be activatable with only Ruby Ring"
    );

    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &fire_attack, epoch).unwrap();
    assert_eq!(state.players[0].combat_accumulator.attack.normal_elements.fire, 6);
    assert_eq!(
        state.players[0].crystals.red, 1,
        "Endless mana must be preferred over consuming a Red crystal"
    );
}

#[test]
fn endless_black_mana_respects_day_night_rules_for_non_card_costs() {
    // Day without override: Universal Power with Ruby Ring offers ONLY Red, not Black
    let mut day_state = base_ring_state(Hero::Goldyx, TimeOfDay::Day, &[CARD_RUBY_RING, CARD_RAGE]);
    let mut day_undo = UndoStack::new();
    day_state.players[0].skills = vec![SkillId::from(SKILL_GOLDYX_UNIVERSAL_POWER)];
    play_powered_card(&mut day_state, &mut day_undo, CARD_RUBY_RING);

    let use_up = LegalAction::UseSkill {
        skill_id: SkillId::from(SKILL_GOLDYX_UNIVERSAL_POWER),
    };
    let epoch = day_state.action_epoch;
    apply_legal_action(&mut day_state, &mut day_undo, 0, &use_up, epoch).unwrap();
    // Single option (Red only) auto-resolves with no pending choice!
    assert!(
        day_state.players[0].pending.active.is_none(),
        "During Day without override, Ruby Ring must supply only Red (not Black) to Universal Power"
    );

    // Night: Universal Power with Ruby Ring offers BOTH Red and Black
    let mut night_state =
        base_ring_state(Hero::Goldyx, TimeOfDay::Night, &[CARD_RUBY_RING, CARD_RAGE]);
    let mut night_undo = UndoStack::new();
    night_state.players[0].skills = vec![SkillId::from(SKILL_GOLDYX_UNIVERSAL_POWER)];
    play_powered_card(&mut night_state, &mut night_undo, CARD_RUBY_RING);

    let epoch = night_state.action_epoch;
    apply_legal_action(&mut night_state, &mut night_undo, 0, &use_up, epoch).unwrap();
    match &night_state.players[0].pending.active {
        Some(ActivePending::Choice(choice)) => match &choice.resolution {
            ChoiceResolution::UniversalPowerMana { available_colors } => {
                assert_eq!(available_colors, &[ManaColor::Red, ManaColor::Black]);
            }
            other => panic!("expected UniversalPowerMana choice, got {other:?}"),
        },
        other => panic!("expected pending choice for Red+Black at Night, got {other:?}"),
    }
    let black_idx = 1;
    let epoch = night_state.action_epoch;
    apply_legal_action(
        &mut night_state,
        &mut night_undo,
        0,
        &LegalAction::ResolveChoice {
            choice_index: black_idx,
        },
        epoch,
    )
    .unwrap();
    assert!(night_state.players[0].pending.active.is_none());

    // Day WITH AllowBlackAtDay override: Universal Power offers BOTH Red and Black
    let mut override_state =
        base_ring_state(Hero::Goldyx, TimeOfDay::Day, &[CARD_RUBY_RING, CARD_RAGE]);
    let mut override_undo = UndoStack::new();
    override_state.players[0].skills = vec![SkillId::from(SKILL_GOLDYX_UNIVERSAL_POWER)];
    let pid = override_state.players[0].id.clone();
    override_state.active_modifiers.push(ActiveModifier {
        id: ModifierId::from(ALLOW_BLACK_AT_DAY_MOD),
        source: ModifierSource::Card {
            card_id: CardId::from(ALLOW_BLACK_AT_DAY_MOD),
            player_id: pid.clone(),
        },
        duration: ModifierDuration::Turn,
        scope: ModifierScope::SelfScope,
        effect: ModifierEffect::RuleOverride {
            rule: RuleOverride::AllowBlackAtDay,
        },
        created_at_round: 1,
        created_by_player_id: pid,
    });
    play_powered_card(&mut override_state, &mut override_undo, CARD_RUBY_RING);
    let epoch = override_state.action_epoch;
    apply_legal_action(&mut override_state, &mut override_undo, 0, &use_up, epoch).unwrap();
    assert!(matches!(
        &override_state.players[0].pending.active,
        Some(ActivePending::Choice(choice))
            if matches!(
                &choice.resolution,
                ChoiceResolution::UniversalPowerMana { available_colors }
                    if available_colors == &[ManaColor::Red, ManaColor::Black]
            )
    ));
}

#[test]
fn ruby_ring_powered_pays_for_altar_tribute_and_seal_graveyard() {
    // 1. Red Altar Tribute (3 Red mana)
    let mut altar_state = base_ring_state(Hero::Tovak, TimeOfDay::Day, &[CARD_RUBY_RING]);
    let mut altar_undo = UndoStack::new();
    altar_state.players[0].fame = 0;
    let pos = altar_state.players[0].position.expect("player has position");
    if let Some(hex) = altar_state.map.hexes.get_mut(&pos.key()) {
        hex.site = Some(Site {
            site_type: SiteType::AncientRuins,
            owner: None,
            is_conquered: false,
            is_burned: false,
            is_secret: false,
            city_color: None,
            mine_color: None,
            deep_mine_colors: None,
        });
        hex.ruins_token = Some(RuinsToken {
            token_id: RuinsTokenId::from(ALTAR_RED_TOKEN_ID),
            is_revealed: true,
        });
    }

    play_powered_card(&mut altar_state, &mut altar_undo, CARD_RUBY_RING);
    let tribute = enumerate_legal_actions(&altar_state, 0)
        .actions
        .into_iter()
        .find(|a| matches!(a, LegalAction::AltarTribute { .. }))
        .expect("Red Altar tribute should be affordable with Ruby Ring endless Red mana");
    let epoch = altar_state.action_epoch;
    apply_legal_action(&mut altar_state, &mut altar_undo, 0, &tribute, epoch).unwrap();
    assert_eq!(altar_state.players[0].fame, 7);

    // 2. SealGraveyard during Day (Night mana rules apply on Graveyard -> Red AND Black offered)
    let mut gy_state = base_ring_state(Hero::Tovak, TimeOfDay::Day, &[CARD_RUBY_RING]);
    let mut gy_undo = UndoStack::new();
    let gy_pos = HexCoord::new(0, 0);
    gy_state.players[0].position = Some(gy_pos);
    gy_state.players[0].reputation = 0;
    let pid = gy_state.players[0].id.clone();
    if let Some(hex) = gy_state.map.hexes.get_mut(&gy_pos.key()) {
        hex.site = Some(Site {
            site_type: SiteType::Graveyard,
            owner: None,
            is_conquered: false,
            is_burned: false,
            is_secret: false,
            city_color: None,
            mine_color: None,
            deep_mine_colors: None,
        });
    }
    gy_state.map.liberation_sites.insert(
        gy_pos.key(),
        LiberationSite {
            coord: gy_pos,
            site_type: SiteType::Graveyard,
            is_liberated: true,
            liberated_by: Some(pid),
            pending_spawns: Vec::new(),
            reward: None,
            reputation_bonus: 0,
            shield_on_liberate: false,
            requires_sealing: true,
            sealed_by: None,
        },
    );

    play_powered_card(&mut gy_state, &mut gy_undo, CARD_RUBY_RING);
    let seal_actions: Vec<LegalAction> = enumerate_legal_actions(&gy_state, 0)
        .actions
        .into_iter()
        .filter(|a| matches!(a, LegalAction::SealGraveyard { .. }))
        .collect();
    let has_red_seal = seal_actions.iter().any(|a| {
        matches!(
            a,
            LegalAction::SealGraveyard { mana_source }
                if mana_source.source_type == ManaSourceType::Token
                    && mana_source.color == ManaColor::Red
        )
    });
    let black_seal = seal_actions
        .iter()
        .find(|a| {
            matches!(
                a,
                LegalAction::SealGraveyard { mana_source }
                    if mana_source.source_type == ManaSourceType::Token
                        && mana_source.color == ManaColor::Black
            )
        })
        .cloned()
        .expect("SealGraveyard should offer Black endless mana on a Graveyard even during Day");
    assert!(has_red_seal, "SealGraveyard should offer Red endless mana");

    let epoch = gy_state.action_epoch;
    apply_legal_action(&mut gy_state, &mut gy_undo, 0, &black_seal, epoch).unwrap();
    assert_eq!(gy_state.players[0].reputation, 1);
    assert_eq!(
        gy_state.map.liberation_sites[&gy_pos.key()].sealed_by.as_ref(),
        Some(&gy_state.players[0].id)
    );
}

#[test]
fn ruby_ring_powered_pays_for_spell_purchase_and_blood_of_ancients() {
    // 1. Mage Tower BuySpell (7 Influence + 1 Red mana)
    let mut buy_state = base_ring_state(Hero::Tovak, TimeOfDay::Day, &[CARD_RUBY_RING]);
    let mut buy_undo = UndoStack::new();
    let pos = buy_state.players[0].position.expect("player has position");
    let pid = buy_state.players[0].id.clone();
    if let Some(hex) = buy_state.map.hexes.get_mut(&pos.key()) {
        hex.site = Some(Site {
            site_type: SiteType::MageTower,
            owner: Some(pid),
            is_conquered: true,
            is_burned: false,
            is_secret: false,
            city_color: None,
            mine_color: None,
            deep_mine_colors: None,
        });
    }
    buy_state.offers.spells = vec![CardId::from(CARD_FIREBALL)];
    buy_state.players[0].flags.insert(PlayerFlags::IS_INTERACTING);
    buy_state.players[0].influence_points = 7;

    play_powered_card(&mut buy_state, &mut buy_undo, CARD_RUBY_RING);
    let buy_spell = enumerate_legal_actions(&buy_state, 0)
        .actions
        .into_iter()
        .find(|a| {
            matches!(
                a,
                LegalAction::BuySpell { card_id, mana_color: BasicManaColor::Red, .. }
                    if card_id.as_str() == CARD_FIREBALL
            )
        })
        .expect("BuySpell for Fireball should be affordable using Ruby Ring's endless Red mana");
    let epoch = buy_state.action_epoch;
    apply_legal_action(&mut buy_state, &mut buy_undo, 0, &buy_spell, epoch).unwrap();
    assert!(
        buy_state.players[0]
            .deck
            .first()
            .is_some_and(|c| c.as_str() == CARD_FIREBALL),
        "Purchased Fireball should be placed on top of player's deck"
    );

    // 2. Blood of Ancients basic with BOTH Ruby Ring AND a real Red token:
    //    must deduplicate Token(Red), auto-select the single option, and preserve the real token.
    let mut boa_state = base_ring_state(
        Hero::Tovak,
        TimeOfDay::Day,
        &[CARD_RUBY_RING, CARD_BLOOD_OF_ANCIENTS],
    );
    let mut boa_undo = UndoStack::new();
    boa_state.offers.advanced_actions = vec![CardId::from(CARD_INTIMIDATE)];
    boa_state.players[0].pure_mana.push(mana_token(ManaColor::Red));

    play_powered_card(&mut boa_state, &mut boa_undo, CARD_RUBY_RING);
    let play_boa = enumerate_legal_actions(&boa_state, 0)
        .actions
        .into_iter()
        .find(|a| {
            matches!(
                a,
                LegalAction::PlayCardBasic { card_id, .. }
                    if card_id.as_str() == CARD_BLOOD_OF_ANCIENTS
            )
        })
        .expect("Blood of Ancients basic should be playable");
    let epoch = boa_state.action_epoch;
    apply_legal_action(&mut boa_state, &mut boa_undo, 0, &play_boa, epoch).unwrap();

    // Auto-resolved without a duplicate Token(Red) choice prompt, and preserved the real Red token
    assert!(
        boa_state.players[0].pending.active.is_none(),
        "Deduplicated Endless+Token Red option should auto-resolve for single Red AA in offer"
    );
    assert_eq!(
        boa_state.players[0].pure_mana.len(),
        1,
        "Endless Red mana must preserve the player's real Red token"
    );
    assert!(
        boa_state.players[0]
            .hand
            .iter()
            .any(|c| c.as_str() == CARD_INTIMIDATE),
        "Blood of Ancients should gain Intimidate to hand"
    );
}

#[test]
fn sapphire_ring_powered_pays_for_pure_magic_powering_and_extra_mana() {
    let mut state = base_ring_state(
        Hero::Tovak,
        TimeOfDay::Day,
        &[CARD_SAPPHIRE_RING, CARD_PURE_MAGIC],
    );
    let mut undo = UndoStack::new();
    state.combat = Some(Box::new(CombatState {
        phase: CombatPhase::Attack,
        ..CombatState::default()
    }));

    play_powered_card(&mut state, &mut undo, CARD_SAPPHIRE_RING);
    assert!(
        has_powered_card(&state, CARD_PURE_MAGIC),
        "Pure Magic powered should be playable when Sapphire Ring covers both powering and extra Blue mana"
    );
    play_powered_card(&mut state, &mut undo, CARD_PURE_MAGIC);

    // Pure Magic powered spending Blue in combat grants Physical Block 7
    assert_eq!(state.players[0].combat_accumulator.block, 7);
    assert!(state.players[0].pure_mana.is_empty());
}

#[test]
fn ruby_ring_powered_pays_for_regenerate_skill() {
    let mut state = base_ring_state(
        Hero::Krang,
        TimeOfDay::Day,
        &[CARD_RUBY_RING, CARD_WOUND],
    );
    let mut undo = UndoStack::new();
    state.players[0].skills = vec![SkillId::from(SKILL_KRANG_REGENERATE)];
    state.players[0].deck = vec![CardId::from(CARD_SWIFTNESS)];

    play_powered_card(&mut state, &mut undo, CARD_RUBY_RING);
    let use_regen = enumerate_legal_actions(&state, 0)
        .actions
        .into_iter()
        .find(|a| {
            matches!(
                a,
                LegalAction::UseSkill { skill_id } if skill_id.as_str() == SKILL_KRANG_REGENERATE
            )
        })
        .expect("Krang's Regenerate should be usable with Ruby Ring's endless Red mana");

    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &use_regen, epoch).unwrap();
    // Wound cured + 1 card drawn for Red bonus color
    assert!(
        !state.players[0]
            .hand
            .iter()
            .any(|c| c.as_str() == CARD_WOUND),
        "Wound should be removed from hand by Regenerate"
    );
    assert!(
        state.players[0]
            .hand
            .iter()
            .any(|c| c.as_str() == CARD_SWIFTNESS),
        "Red endless mana should trigger Krang's Regenerate draw bonus"
    );
}
