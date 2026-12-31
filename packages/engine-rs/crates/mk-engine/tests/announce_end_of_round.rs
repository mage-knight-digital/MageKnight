//! Integration tests for `LegalAction::AnnounceEndOfRound` turn-start gating,
//! immediate turn forfeiture, event synthesis, and mid-turn last-card completion (#1640).

use mk_data::cards::{CARD_BANNER_OF_COURAGE, CARD_BANNER_OF_GLORY, CARD_MARCH, CARD_RAGE, CARD_WOUND};
use mk_data::faction_tokens::HEALING_HERBS;
use mk_data::scenarios::{
    full_cooperation_2p, get_scenario, SCENARIO_FULL_COOPERATION_2P, SCENARIO_ONE_TO_RETURN_3P,
};
use mk_data::skills::{
    SKILL_ARYTHEA_MOTIVATION, SKILL_ARYTHEA_RITUAL_OF_PAIN, SKILL_GOLDYX_POTION_MAKING,
    SKILL_KRANG_MASTER_OF_CHAOS, SKILL_NOROWAS_LEAVES_IN_THE_WIND,
    SKILL_NOROWAS_PRAYER_OF_WEATHER,
};
use mk_data::tactics::{
    TACTIC_EARLY_BIRD, TACTIC_MANA_SEARCH, TACTIC_MIDNIGHT_MEDITATION, TACTIC_PLANNING,
    TACTIC_PREPARATION, TACTIC_SPARING_POWER, TACTIC_THE_RIGHT_MOMENT,
};
use mk_data::units::UNIT_PEASANTS;
use mk_engine::action_pipeline::{apply_legal_action, ApplyError};
use mk_engine::legal_actions::{active_player_id, enumerate_legal_actions_with_undo};
use mk_engine::setup::{create_multiplayer_game, create_two_player_game, place_initial_tiles};
use mk_engine::undo::UndoStack;
use mk_engine::volkare::spawn_volkare;
use mk_types::enums::{
    BasicManaColor, GamePhase, Hero, ManaColor, PvpDefenderAttendance, RoundPhase, SiteType,
    Terrain, UnitState,
};
use mk_types::events::GameEvent;
use mk_types::hex::HexCoord;
use mk_types::ids::{
    CardId, FactionTokenId, PlayerId, SkillId, SourceDieId, TacticId, UnitId, UnitInstanceId,
};
use mk_types::legal_action::{LegalAction, TacticDecisionData};
use mk_types::pending::{ActivePending, PendingTacticDecision};
use mk_types::state::{
    BannerAttachment, GameState, InteractiveSkillPayload, InteractiveSkillPlacement,
    MagicalSeal, ManaToken, ManaTokenSource, MasterOfChaosState, OwnedFactionToken, PlayerFlags,
    PlayerUnit, Site, SourceDie, VolkareMovementMode, VOLKARE_ACTOR_ID,
};

const ACTION_ANNOUNCE_END_OF_ROUND: &str = "AnnounceEndOfRound";
const UNIT_INSTANCE_PEASANTS: &str = "peasants_0";
const DIE_0: &str = "die_0";

/// Advance a 2P game past tactics selection so `player_1` goes first (`TACTIC_EARLY_BIRD`)
/// and `player_0` goes second (`TACTIC_PLANNING`).
fn setup_2p_player_turns(seed: u32, hero_0: Hero, hero_1: Hero) -> (GameState, UndoStack) {
    let mut state = create_two_player_game(seed, hero_0, hero_1);
    let mut undo = UndoStack::new();

    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        1,
        &LegalAction::SelectTactic {
            tactic_id: TacticId::from(TACTIC_EARLY_BIRD),
        },
        epoch,
    )
    .unwrap();

    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::SelectTactic {
            tactic_id: TacticId::from(TACTIC_PLANNING),
        },
        epoch,
    )
    .unwrap();

    assert_eq!(state.round_phase, RoundPhase::PlayerTurns);
    assert_eq!(active_player_id(&state), Some(&state.players[1].id));
    (state, undo)
}

fn make_unit(instance_id: &str, unit_id: &str, unit_state: UnitState) -> PlayerUnit {
    PlayerUnit {
        instance_id: UnitInstanceId::from(instance_id),
        unit_id: UnitId::from(unit_id),
        level: 1,
        state: unit_state,
        wounded: false,
        poisoned: false,
        used_resistance_this_combat: false,
        used_ability_indices: Vec::new(),
        mana_token: None,
    }
}

fn place_site_hex(state: &mut GameState, coord: HexCoord, site: Site) {
    let hex = state
        .map
        .hexes
        .get_mut(&coord.key())
        .expect("coord should exist on starting tile");
    hex.terrain = Terrain::Plains;
    hex.site = Some(site);
    hex.rampaging_enemies.clear();
    hex.enemies.clear();
}

fn assert_announce_rejected_atomically(
    state: &mut GameState,
    undo: &mut UndoStack,
    player_idx: usize,
    context: &str,
) {
    let legal = enumerate_legal_actions_with_undo(state, player_idx, undo);
    assert!(
        !legal.actions.contains(&LegalAction::AnnounceEndOfRound),
        "{context}: AnnounceEndOfRound must not be enumerated, got {:?}",
        legal.actions
    );

    let before_json = serde_json::to_value(&*state).unwrap();
    let before_epoch = state.action_epoch;
    let before_undo_depth = undo.depth();
    let before_can_undo = undo.can_undo();
    let before_checkpoint = undo.is_checkpoint_active();

    let err = apply_legal_action(
        state,
        undo,
        player_idx,
        &LegalAction::AnnounceEndOfRound,
        before_epoch,
    )
    .expect_err(&format!(
        "{context}: direct AnnounceEndOfRound must return Err"
    ));
    assert!(
        matches!(&err, ApplyError::InternalError(msg) if msg.contains(ACTION_ANNOUNCE_END_OF_ROUND)),
        "{context}: unexpected error {err:?}"
    );
    assert_eq!(
        serde_json::to_value(&*state).unwrap(),
        before_json,
        "{context}: rejected AnnounceEndOfRound must leave GameState untouched"
    );
    assert_eq!(state.action_epoch, before_epoch);
    assert_eq!(undo.depth(), before_undo_depth);
    assert_eq!(undo.can_undo(), before_can_undo);
    assert_eq!(undo.is_checkpoint_active(), before_checkpoint);
}

// =============================================================================
// 1. Confirmed Repro 1 — Immediate Forfeit & Events
// =============================================================================

#[test]
fn repro1_announce_end_of_round_immediately_forfeits_turn_and_advances_player() {
    let (mut state, mut undo) = setup_2p_player_turns(42, Hero::Arythea, Hero::Tovak);
    let p0_id = state.players[0].id.clone();
    let p1_id = state.players[1].id.clone();

    state.players[1].deck.clear();
    let original_hand = vec![CardId::from(CARD_MARCH), CardId::from(CARD_MARCH)];
    state.players[1].hand = original_hand.clone();

    let legal = enumerate_legal_actions_with_undo(&state, 1, &undo);
    assert!(legal.actions.contains(&LegalAction::AnnounceEndOfRound));

    let res = apply_legal_action(
        &mut state,
        &mut undo,
        1,
        &LegalAction::AnnounceEndOfRound,
        legal.epoch,
    )
    .unwrap();

    assert_eq!(state.end_of_round_announced_by.as_ref(), Some(&p1_id));
    assert_eq!(state.players_with_final_turn, vec![p0_id.clone()]);
    assert_eq!(
        active_player_id(&state),
        Some(&p0_id),
        "AnnounceEndOfRound must immediately forfeit and advance active player to player_0"
    );
    assert_eq!(
        state.players[1].hand, original_hand,
        "Unplayed hand cards must remain in hand until round reshuffle"
    );
    assert_eq!(
        res.events,
        vec![
            GameEvent::ActionTaken {
                player_id: p1_id.clone(),
                action_type: ACTION_ANNOUNCE_END_OF_ROUND.to_string(),
                detail: None,
            },
            GameEvent::TurnEnded { player_id: p1_id },
            GameEvent::TurnStarted {
                player_id: p0_id,
                round: state.round,
                time_of_day: state.time_of_day,
            },
        ]
    );
}

// =============================================================================
// 2. Confirmed Repro 2 + Undo
// =============================================================================

#[test]
fn repro2_playing_card_mid_turn_blocks_announce_and_undo_restores_it() {
    let (mut state, mut undo) = setup_2p_player_turns(43, Hero::Arythea, Hero::Tovak);
    let p0_id = state.players[0].id.clone();
    let p1_id = state.players[1].id.clone();

    state.players[1].deck.clear();
    state.players[1].hand = vec![CardId::from(CARD_MARCH), CardId::from(CARD_RAGE)];

    let pre_legal = enumerate_legal_actions_with_undo(&state, 1, &undo);
    assert!(pre_legal.actions.contains(&LegalAction::AnnounceEndOfRound));

    // Play CARD_MARCH basic mid-turn.
    apply_legal_action(
        &mut state,
        &mut undo,
        1,
        &LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(CARD_MARCH),
        },
        pre_legal.epoch,
    )
    .unwrap();
    assert!(state.players[1].flags.contains(PlayerFlags::HAS_LEFT_TURN_START));
    assert!(undo.can_undo());

    // AnnounceEndOfRound must be removed and rejected atomically (preserving UndoStack).
    assert_announce_rejected_atomically(&mut state, &mut undo, 1, "after PlayCardBasic");

    // Undo restores turn start -> AnnounceEndOfRound reappears and executes cleanly.
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 1, &LegalAction::Undo, epoch).unwrap();
    assert!(!state.players[1].flags.contains(PlayerFlags::HAS_LEFT_TURN_START));

    let restored_legal = enumerate_legal_actions_with_undo(&state, 1, &undo);
    assert!(restored_legal.actions.contains(&LegalAction::AnnounceEndOfRound));

    apply_legal_action(
        &mut state,
        &mut undo,
        1,
        &LegalAction::AnnounceEndOfRound,
        restored_legal.epoch,
    )
    .unwrap();
    assert_eq!(state.end_of_round_announced_by.as_ref(), Some(&p1_id));
    assert_eq!(active_player_id(&state), Some(&p0_id));
}

// =============================================================================
// 3. Flagless Mid-Turn Actions Immediately Close Turn-Start Window
// =============================================================================

#[test]
fn flagless_mid_turn_actions_remove_and_reject_announce_end_of_round() {
    // 3a. OncePerRound skill (Leaves in the Wind)
    {
        let (mut state, mut undo) = setup_2p_player_turns(50, Hero::Arythea, Hero::Norowas);
        state.players[1].deck.clear();
        state.players[1]
            .skills
            .push(SkillId::from(SKILL_NOROWAS_LEAVES_IN_THE_WIND));
        let pre = enumerate_legal_actions_with_undo(&state, 1, &undo);
        assert!(pre.actions.contains(&LegalAction::AnnounceEndOfRound));

        apply_legal_action(
            &mut state,
            &mut undo,
            1,
            &LegalAction::UseSkill {
                skill_id: SkillId::from(SKILL_NOROWAS_LEAVES_IN_THE_WIND),
            },
            pre.epoch,
        )
        .unwrap();
        assert!(!state.players[1].pending.has_active());
        assert_announce_rejected_atomically(&mut state, &mut undo, 1, "OncePerRound Leaves in the Wind");
    }

    // 3b. OncePerRound skill (Potion Making)
    {
        let (mut state, mut undo) = setup_2p_player_turns(51, Hero::Arythea, Hero::Goldyx);
        state.players[1].deck.clear();
        state.players[1]
            .skills
            .push(SkillId::from(SKILL_GOLDYX_POTION_MAKING));
        let pre = enumerate_legal_actions_with_undo(&state, 1, &undo);
        assert!(pre.actions.contains(&LegalAction::AnnounceEndOfRound));

        apply_legal_action(
            &mut state,
            &mut undo,
            1,
            &LegalAction::UseSkill {
                skill_id: SkillId::from(SKILL_GOLDYX_POTION_MAKING),
            },
            pre.epoch,
        )
        .unwrap();
        assert!(!state.players[1].pending.has_active());
        assert_announce_rejected_atomically(&mut state, &mut undo, 1, "OncePerRound Potion Making");
    }

    // 3c. Interactive skill (Ritual of Pain)
    {
        let (mut state, mut undo) = setup_2p_player_turns(52, Hero::Tovak, Hero::Arythea);
        state.players[1].deck.clear();
        state.players[1].hand = vec![CardId::from(CARD_WOUND), CardId::from(CARD_MARCH)];
        state.players[1]
            .skills
            .push(SkillId::from(SKILL_ARYTHEA_RITUAL_OF_PAIN));
        let pre = enumerate_legal_actions_with_undo(&state, 1, &undo);
        assert!(pre.actions.contains(&LegalAction::AnnounceEndOfRound));

        apply_legal_action(
            &mut state,
            &mut undo,
            1,
            &LegalAction::UseSkill {
                skill_id: SkillId::from(SKILL_ARYTHEA_RITUAL_OF_PAIN),
            },
            pre.epoch,
        )
        .unwrap();
        if state.players[1].pending.has_active() {
            let epoch = state.action_epoch;
            apply_legal_action(
                &mut state,
                &mut undo,
                1,
                &LegalAction::ResolveChoice { choice_index: 0 },
                epoch,
            )
            .unwrap();
        }
        assert!(!state.players[1].pending.has_active());
        assert!(state.players[1].flags.contains(PlayerFlags::HAS_LEFT_TURN_START));
        assert_announce_rejected_atomically(&mut state, &mut undo, 1, "Interactive Ritual of Pain");
    }

    // 3d. ActivateUnit
    {
        let (mut state, mut undo) = setup_2p_player_turns(53, Hero::Arythea, Hero::Tovak);
        state.players[1].deck.clear();
        state.players[1]
            .units
            .push(make_unit(UNIT_INSTANCE_PEASANTS, UNIT_PEASANTS, UnitState::Ready));
        let pre = enumerate_legal_actions_with_undo(&state, 1, &undo);
        assert!(pre.actions.contains(&LegalAction::AnnounceEndOfRound));
        let activate_action = pre
            .actions
            .iter()
            .find(|a| matches!(a, LegalAction::ActivateUnit { .. }))
            .expect("Peasants Move ability must be enumerated")
            .clone();

        apply_legal_action(&mut state, &mut undo, 1, &activate_action, pre.epoch).unwrap();
        assert!(!state.players[1].pending.has_active());
        assert_announce_rejected_atomically(&mut state, &mut undo, 1, "ActivateUnit");
    }

    // 3e. AssignBanner
    {
        let (mut state, mut undo) = setup_2p_player_turns(54, Hero::Arythea, Hero::Tovak);
        state.players[1].deck.clear();
        state.players[1].hand = vec![CardId::from(CARD_BANNER_OF_GLORY), CardId::from(CARD_MARCH)];
        state.players[1]
            .units
            .push(make_unit(UNIT_INSTANCE_PEASANTS, UNIT_PEASANTS, UnitState::Ready));
        let pre = enumerate_legal_actions_with_undo(&state, 1, &undo);
        assert!(pre.actions.contains(&LegalAction::AnnounceEndOfRound));

        apply_legal_action(
            &mut state,
            &mut undo,
            1,
            &LegalAction::AssignBanner {
                hand_index: 0,
                card_id: CardId::from(CARD_BANNER_OF_GLORY),
                unit_instance_id: UnitInstanceId::from(UNIT_INSTANCE_PEASANTS),
            },
            pre.epoch,
        )
        .unwrap();
        assert!(!state.players[1].pending.has_active());
        assert_announce_rejected_atomically(&mut state, &mut undo, 1, "AssignBanner");
    }

    // 3f. UseBannerCourage
    {
        let (mut state, mut undo) = setup_2p_player_turns(55, Hero::Arythea, Hero::Tovak);
        state.players[1].deck.clear();
        state.players[1]
            .units
            .push(make_unit(UNIT_INSTANCE_PEASANTS, UNIT_PEASANTS, UnitState::Spent));
        state.players[1].attached_banners.push(BannerAttachment {
            banner_id: CardId::from(CARD_BANNER_OF_COURAGE),
            unit_instance_id: UnitInstanceId::from(UNIT_INSTANCE_PEASANTS),
            is_used_this_round: false,
        });
        let pre = enumerate_legal_actions_with_undo(&state, 1, &undo);
        assert!(pre.actions.contains(&LegalAction::AnnounceEndOfRound));

        apply_legal_action(
            &mut state,
            &mut undo,
            1,
            &LegalAction::UseBannerCourage {
                unit_instance_id: UnitInstanceId::from(UNIT_INSTANCE_PEASANTS),
            },
            pre.epoch,
        )
        .unwrap();
        assert!(!state.players[1].pending.has_active());
        assert_announce_rejected_atomically(&mut state, &mut undo, 1, "UseBannerCourage");
    }

    // 3g. UseFactionToken
    {
        let (mut state, mut undo) = setup_2p_player_turns(56, Hero::Arythea, Hero::Tovak);
        state.players[1].deck.clear();
        state.players[1].hand = vec![CardId::from(CARD_WOUND), CardId::from(CARD_MARCH)];
        state.players[1].faction_tokens.push(OwnedFactionToken {
            token_id: FactionTokenId::from(HEALING_HERBS),
            acquired_this_turn: false,
        });
        let pre = enumerate_legal_actions_with_undo(&state, 1, &undo);
        assert!(pre.actions.contains(&LegalAction::AnnounceEndOfRound));
        assert!(pre.actions.contains(&LegalAction::UseFactionToken {
            token_id: FactionTokenId::from(HEALING_HERBS),
        }));

        apply_legal_action(
            &mut state,
            &mut undo,
            1,
            &LegalAction::UseFactionToken {
                token_id: FactionTokenId::from(HEALING_HERBS),
            },
            pre.epoch,
        )
        .unwrap();
        assert!(!state.players[1].pending.has_active());
        assert_announce_rejected_atomically(&mut state, &mut undo, 1, "UseFactionToken");
    }

    // 3h. RemoveMagicalSeal
    {
        let (mut state, mut undo) = setup_2p_player_turns(57, Hero::Arythea, Hero::Tovak);
        state.players[1].deck.clear();
        state.magical_seals.push(MagicalSeal {
            row: 1,
            threshold: 3,
            color: ManaColor::Red,
        });
        state.players[1].pure_mana.push(ManaToken {
            color: ManaColor::Red,
            source: ManaTokenSource::Effect,
            cannot_power_spells: false,
        });
        let pre = enumerate_legal_actions_with_undo(&state, 1, &undo);
        assert!(pre.actions.contains(&LegalAction::AnnounceEndOfRound));
        assert!(pre.actions.contains(&LegalAction::RemoveMagicalSeal {
            row: 1,
            mana_color: ManaColor::Red,
        }));

        apply_legal_action(
            &mut state,
            &mut undo,
            1,
            &LegalAction::RemoveMagicalSeal {
                row: 1,
                mana_color: ManaColor::Red,
            },
            pre.epoch,
        )
        .unwrap();
        assert!(!state.players[1].pending.has_active());
        assert_announce_rejected_atomically(&mut state, &mut undo, 1, "RemoveMagicalSeal");
    }

    // 3i. InitiateManaSearch (both immediately while pending AND after SubsetConfirm clears pending)
    {
        let (mut state, mut undo) = setup_2p_player_turns(58, Hero::Arythea, Hero::Tovak);
        state.players[1].deck.clear();
        state.players[1].selected_tactic = Some(TacticId::from(TACTIC_MANA_SEARCH));
        state.source.dice = vec![SourceDie {
            id: SourceDieId::from(DIE_0),
            color: ManaColor::Red,
            is_depleted: false,
            taken_by_player_id: None,
        }];
        let pre = enumerate_legal_actions_with_undo(&state, 1, &undo);
        assert!(pre.actions.contains(&LegalAction::AnnounceEndOfRound));
        assert!(pre.actions.contains(&LegalAction::InitiateManaSearch));

        apply_legal_action(
            &mut state,
            &mut undo,
            1,
            &LegalAction::InitiateManaSearch,
            pre.epoch,
        )
        .unwrap();
        assert!(state.players[1].flags.contains(PlayerFlags::HAS_LEFT_TURN_START));
        assert_announce_rejected_atomically(&mut state, &mut undo, 1, "InitiateManaSearch pending");

        // Confirm selection (pool_size == 1 auto-confirms on SubsetSelect { index: 0 }).
        let epoch = state.action_epoch;
        apply_legal_action(
            &mut state,
            &mut undo,
            1,
            &LegalAction::SubsetSelect { index: 0 },
            epoch,
        )
        .unwrap();
        assert!(!state.players[1].pending.has_active());
        assert_announce_rejected_atomically(&mut state, &mut undo, 1, "after ManaSearch confirmed");
    }

    // 3j. ActivateTactic(TACTIC_THE_RIGHT_MOMENT)
    {
        let (mut state, mut undo) = setup_2p_player_turns(59, Hero::Arythea, Hero::Tovak);
        state.players[1].deck.clear();
        state.players[1].selected_tactic = Some(TacticId::from(TACTIC_THE_RIGHT_MOMENT));
        let pre = enumerate_legal_actions_with_undo(&state, 1, &undo);
        assert!(pre.actions.contains(&LegalAction::AnnounceEndOfRound));
        assert!(pre.actions.contains(&LegalAction::ActivateTactic));

        apply_legal_action(&mut state, &mut undo, 1, &LegalAction::ActivateTactic, pre.epoch)
            .unwrap();
        assert!(!state.players[1].pending.has_active());
        assert_announce_rejected_atomically(
            &mut state,
            &mut undo,
            1,
            "ActivateTactic(TACTIC_THE_RIGHT_MOMENT)",
        );
    }

    // 3k. RotateMasterOfChaosFree
    {
        let (mut state, mut undo) = setup_2p_player_turns(60, Hero::Arythea, Hero::Krang);
        state.players[1].deck.clear();
        state.players[1]
            .skills
            .push(SkillId::from(SKILL_KRANG_MASTER_OF_CHAOS));
        state.players[1].master_of_chaos_state = Some(MasterOfChaosState {
            position: ManaColor::Blue,
            free_rotate_available: true,
        });
        let pre = enumerate_legal_actions_with_undo(&state, 1, &undo);
        assert!(pre.actions.contains(&LegalAction::AnnounceEndOfRound));
        assert!(pre.actions.contains(&LegalAction::RotateMasterOfChaosFree));

        apply_legal_action(
            &mut state,
            &mut undo,
            1,
            &LegalAction::RotateMasterOfChaosFree,
            pre.epoch,
        )
        .unwrap();
        assert!(!state.players[1].pending.has_active());
        assert_announce_rejected_atomically(&mut state, &mut undo, 1, "RotateMasterOfChaosFree");
    }

    // 3l. Active-player ReturnInteractiveSkill blocks announce; out-of-turn ReturnInteractiveSkill
    // by non-active player must NOT set HAS_LEFT_TURN_START on that player.
    {
        let (mut state, mut undo) = setup_2p_player_turns(61, Hero::Norowas, Hero::Tovak);
        let p0_id = state.players[0].id.clone();
        state.players[1].deck.clear();
        state.interactive_skill_center.push(InteractiveSkillPlacement {
            skill_id: SkillId::from(SKILL_NOROWAS_PRAYER_OF_WEATHER),
            owner_id: p0_id,
            placement_turn: state.turn_number,
            payload: InteractiveSkillPayload::PrayerOfWeather,
        });
        let pre = enumerate_legal_actions_with_undo(&state, 1, &undo);
        assert!(pre.actions.contains(&LegalAction::AnnounceEndOfRound));
        assert!(pre.actions.contains(&LegalAction::ReturnInteractiveSkill {
            skill_id: SkillId::from(SKILL_NOROWAS_PRAYER_OF_WEATHER),
        }));

        apply_legal_action(
            &mut state,
            &mut undo,
            1,
            &LegalAction::ReturnInteractiveSkill {
                skill_id: SkillId::from(SKILL_NOROWAS_PRAYER_OF_WEATHER),
            },
            pre.epoch,
        )
        .unwrap();
        assert!(!state.players[1].pending.has_active());
        assert_announce_rejected_atomically(
            &mut state,
            &mut undo,
            1,
            "active-player ReturnInteractiveSkill",
        );

        // Out-of-turn return by player_0 (non-active during player_1's turn) must not mark player_0
        // as having left turn start.
        let (mut oot_state, mut oot_undo) = setup_2p_player_turns(62, Hero::Tovak, Hero::Norowas);
        let p1_id = oot_state.players[1].id.clone();
        oot_state.players[0].deck.clear();
        oot_state.interactive_skill_center.push(InteractiveSkillPlacement {
            skill_id: SkillId::from(SKILL_NOROWAS_PRAYER_OF_WEATHER),
            owner_id: p1_id,
            placement_turn: oot_state.turn_number,
            payload: InteractiveSkillPayload::PrayerOfWeather,
        });
        let epoch = oot_state.action_epoch;
        apply_legal_action(
            &mut oot_state,
            &mut oot_undo,
            0,
            &LegalAction::ReturnInteractiveSkill {
                skill_id: SkillId::from(SKILL_NOROWAS_PRAYER_OF_WEATHER),
            },
            epoch,
        )
        .unwrap();
        assert!(
            !oot_state.players[0]
                .flags
                .contains(PlayerFlags::HAS_LEFT_TURN_START),
            "out-of-turn ReturnInteractiveSkill must not set HAS_LEFT_TURN_START"
        );
    }
}

// =============================================================================
// 4. Rulebook §1e Before-Turn Effects Emptying Deck Keep AnnounceEndOfRound Legal
// =============================================================================

#[test]
fn before_turn_effects_emptying_deck_keep_announce_end_of_round_legal() {
    // 4a. PlunderSite drawing last 2 cards
    {
        let (mut state, mut undo) = setup_2p_player_turns(70, Hero::Arythea, Hero::Tovak);
        let village = HexCoord::new(1, 0);
        place_site_hex(
            &mut state,
            village,
            Site {
                site_type: SiteType::Village,
                owner: None,
                is_conquered: false,
                is_burned: false,
                is_secret: false,
                city_color: None,
                mine_color: None,
                deep_mine_colors: None,
            },
        );
        state.players[1].position = Some(village);
        state.players[1].deck = vec![CardId::from(CARD_MARCH), CardId::from(CARD_RAGE)];
        state.players[1].pending.active = Some(ActivePending::PlunderDecision);

        let epoch = state.action_epoch;
        apply_legal_action(&mut state, &mut undo, 1, &LegalAction::PlunderSite, epoch).unwrap();
        assert!(state.players[1].deck.is_empty());

        let legal = enumerate_legal_actions_with_undo(&state, 1, &undo);
        assert!(
            legal.actions.contains(&LegalAction::AnnounceEndOfRound),
            "PlunderSite emptying deck must keep AnnounceEndOfRound legal"
        );
        apply_legal_action(
            &mut state,
            &mut undo,
            1,
            &LegalAction::AnnounceEndOfRound,
            legal.epoch,
        )
        .unwrap();
        assert_eq!(active_player_id(&state), Some(&state.players[0].id));
    }

    // 4b. SparingPowerStash stashing last card
    {
        let (mut state, mut undo) = setup_2p_player_turns(71, Hero::Arythea, Hero::Tovak);
        state.players[1].selected_tactic = Some(TacticId::from(TACTIC_SPARING_POWER));
        state.players[1].deck = vec![CardId::from(CARD_MARCH)];
        state.players[1]
            .flags
            .insert(PlayerFlags::BEFORE_TURN_TACTIC_PENDING);
        state.players[1].pending.active = Some(ActivePending::TacticDecision(
            PendingTacticDecision::SparingPower,
        ));

        let epoch = state.action_epoch;
        apply_legal_action(
            &mut state,
            &mut undo,
            1,
            &LegalAction::ResolveTacticDecision {
                data: TacticDecisionData::SparingPowerStash,
            },
            epoch,
        )
        .unwrap();
        assert!(state.players[1].deck.is_empty());

        let legal = enumerate_legal_actions_with_undo(&state, 1, &undo);
        assert!(
            legal.actions.contains(&LegalAction::AnnounceEndOfRound),
            "SparingPowerStash emptying deck must keep AnnounceEndOfRound legal"
        );
        apply_legal_action(
            &mut state,
            &mut undo,
            1,
            &LegalAction::AnnounceEndOfRound,
            legal.epoch,
        )
        .unwrap();
        assert_eq!(active_player_id(&state), Some(&state.players[0].id));
    }

    // 4c. Preparation taking last card
    {
        let (mut state, mut undo) = setup_2p_player_turns(72, Hero::Arythea, Hero::Tovak);
        state.players[1].selected_tactic = Some(TacticId::from(TACTIC_PREPARATION));
        state.players[1].deck = vec![CardId::from(CARD_MARCH)];
        state.players[1].pending.active = Some(ActivePending::TacticDecision(
            PendingTacticDecision::Preparation {
                deck_snapshot: vec![CardId::from(CARD_MARCH)],
            },
        ));

        let epoch = state.action_epoch;
        apply_legal_action(
            &mut state,
            &mut undo,
            1,
            &LegalAction::ResolveTacticDecision {
                data: TacticDecisionData::Preparation { deck_card_index: 0 },
            },
            epoch,
        )
        .unwrap();
        assert!(state.players[1].deck.is_empty());

        let legal = enumerate_legal_actions_with_undo(&state, 1, &undo);
        assert!(
            legal.actions.contains(&LegalAction::AnnounceEndOfRound),
            "Preparation emptying deck must keep AnnounceEndOfRound legal"
        );
        apply_legal_action(
            &mut state,
            &mut undo,
            1,
            &LegalAction::AnnounceEndOfRound,
            legal.epoch,
        )
        .unwrap();
        assert_eq!(active_player_id(&state), Some(&state.players[0].id));
    }

    // 4d. MidnightMeditation on empty deck
    {
        let (mut state, mut undo) = setup_2p_player_turns(73, Hero::Arythea, Hero::Tovak);
        state.players[1].selected_tactic = Some(TacticId::from(TACTIC_MIDNIGHT_MEDITATION));
        state.players[1].deck.clear();
        state.players[1].hand = vec![CardId::from(CARD_MARCH), CardId::from(CARD_RAGE)];

        let epoch = state.action_epoch;
        apply_legal_action(&mut state, &mut undo, 1, &LegalAction::ActivateTactic, epoch).unwrap();
        let epoch = state.action_epoch;
        apply_legal_action(
            &mut state,
            &mut undo,
            1,
            &LegalAction::SubsetSelect { index: 0 },
            epoch,
        )
        .unwrap();
        let epoch = state.action_epoch;
        apply_legal_action(&mut state, &mut undo, 1, &LegalAction::SubsetConfirm, epoch).unwrap();
        assert!(state.players[1].deck.is_empty());

        let legal = enumerate_legal_actions_with_undo(&state, 1, &undo);
        assert!(
            legal.actions.contains(&LegalAction::AnnounceEndOfRound),
            "MidnightMeditation on empty deck must keep AnnounceEndOfRound legal"
        );
        apply_legal_action(
            &mut state,
            &mut undo,
            1,
            &LegalAction::AnnounceEndOfRound,
            legal.epoch,
        )
        .unwrap();
        assert_eq!(active_player_id(&state), Some(&state.players[0].id));
    }

    // 4e. Motivation skill emptying deck
    {
        let (mut state, mut undo) = setup_2p_player_turns(74, Hero::Tovak, Hero::Arythea);
        state.players[1].deck = vec![CardId::from(CARD_MARCH), CardId::from(CARD_RAGE)];
        state.players[1]
            .skills
            .push(SkillId::from(SKILL_ARYTHEA_MOTIVATION));

        let epoch = state.action_epoch;
        apply_legal_action(
            &mut state,
            &mut undo,
            1,
            &LegalAction::UseSkill {
                skill_id: SkillId::from(SKILL_ARYTHEA_MOTIVATION),
            },
            epoch,
        )
        .unwrap();
        assert!(state.players[1].deck.is_empty());

        let legal = enumerate_legal_actions_with_undo(&state, 1, &undo);
        assert!(
            legal.actions.contains(&LegalAction::AnnounceEndOfRound),
            "Motivation emptying deck must keep AnnounceEndOfRound legal"
        );
        apply_legal_action(
            &mut state,
            &mut undo,
            1,
            &LegalAction::AnnounceEndOfRound,
            legal.epoch,
        )
        .unwrap();
        assert_eq!(active_player_id(&state), Some(&state.players[0].id));
    }
}

// =============================================================================
// 5. Site Benefits & Turn-Start Mana Denied on Forfeit
// =============================================================================

#[test]
fn announce_end_of_round_denies_mine_deep_mine_glade_benefits_and_wipes_turn_start_mana() {
    // 5a. Mine: grants 0 crystals
    {
        let (mut state, mut undo) = setup_2p_player_turns(80, Hero::Arythea, Hero::Tovak);
        let mine_coord = HexCoord::new(1, 0);
        place_site_hex(
            &mut state,
            mine_coord,
            Site {
                site_type: SiteType::Mine,
                owner: None,
                is_conquered: false,
                is_burned: false,
                is_secret: false,
                city_color: None,
                mine_color: Some(BasicManaColor::Red),
                deep_mine_colors: None,
            },
        );
        state.players[1].position = Some(mine_coord);
        state.players[1].deck.clear();
        state.players[1].crystals.red = 0;

        let epoch = state.action_epoch;
        apply_legal_action(&mut state, &mut undo, 1, &LegalAction::AnnounceEndOfRound, epoch)
            .unwrap();
        assert_eq!(state.players[1].crystals.red, 0);
        assert!(!state.players[1].pending.has_active());
    }

    // 5b. Deep Mine: grants 0 crystals and installs 0 pending choices
    {
        let (mut state, mut undo) = setup_2p_player_turns(81, Hero::Arythea, Hero::Tovak);
        let deep_mine = HexCoord::new(1, 0);
        place_site_hex(
            &mut state,
            deep_mine,
            Site {
                site_type: SiteType::DeepMine,
                owner: None,
                is_conquered: false,
                is_burned: false,
                is_secret: false,
                city_color: None,
                mine_color: None,
                deep_mine_colors: Some(
                    [BasicManaColor::Red, BasicManaColor::Blue]
                        .into_iter()
                        .collect(),
                ),
            },
        );
        state.players[1].position = Some(deep_mine);
        state.players[1].deck.clear();
        state.players[1].crystals = Default::default();

        let epoch = state.action_epoch;
        apply_legal_action(&mut state, &mut undo, 1, &LegalAction::AnnounceEndOfRound, epoch)
            .unwrap();
        assert_eq!(state.players[1].crystals, Default::default());
        assert!(!state.players[1].pending.has_active());
    }

    // 5c. Magical Glade + turn-start Glade/Tower mana: removes 0 wounds, 0 pending, wipes pure_mana
    {
        let (mut state, mut undo) = setup_2p_player_turns(82, Hero::Arythea, Hero::Tovak);
        let glade = HexCoord::new(1, 0);
        place_site_hex(
            &mut state,
            glade,
            Site {
                site_type: SiteType::MagicalGlade,
                owner: None,
                is_conquered: false,
                is_burned: false,
                is_secret: false,
                city_color: None,
                mine_color: None,
                deep_mine_colors: None,
            },
        );
        state.players[1].position = Some(glade);
        state.players[1].deck.clear();
        state.players[1].hand = vec![CardId::from(CARD_WOUND), CardId::from(CARD_MARCH)];
        state.players[1].discard = vec![CardId::from(CARD_WOUND)];
        // Simulate turn-start Glade + conquered Mage Tower mana tokens.
        state.players[1].pure_mana.push(ManaToken {
            color: ManaColor::Gold,
            source: ManaTokenSource::Effect,
            cannot_power_spells: false,
        });
        state.players[1].pure_mana.push(ManaToken {
            color: ManaColor::Gold,
            source: ManaTokenSource::Effect,
            cannot_power_spells: false,
        });

        let epoch = state.action_epoch;
        apply_legal_action(&mut state, &mut undo, 1, &LegalAction::AnnounceEndOfRound, epoch)
            .unwrap();
        assert_eq!(
            state.players[1]
                .hand
                .iter()
                .filter(|c| c.as_str() == CARD_WOUND)
                .count(),
            1,
            "Magical Glade must not remove hand wound on AnnounceEndOfRound forfeit"
        );
        assert_eq!(
            state.players[1]
                .discard
                .iter()
                .filter(|c| c.as_str() == CARD_WOUND)
                .count(),
            1,
            "Magical Glade must not remove discard wound on AnnounceEndOfRound forfeit"
        );
        assert!(!state.players[1].pending.has_active());
        assert!(
            state.players[1].pure_mana.is_empty(),
            "Turn-start Glade/Tower mana must be wiped on AnnounceEndOfRound forfeit"
        );
    }
}

// =============================================================================
// 6. Flipped Opponent -> Immediate Round 2 Transition & HAS_LEFT_TURN_START Cleared
// =============================================================================

#[test]
fn announce_end_of_round_with_flipped_opponent_transitions_immediately_to_round_2() {
    let (mut state, mut undo) = setup_2p_player_turns(90, Hero::Arythea, Hero::Tovak);
    let p1_id = state.players[1].id.clone();

    state.players[1].deck.clear();
    // Opponent player_0 has a flipped Round Order token and a lingering HAS_LEFT_TURN_START.
    state.players[0]
        .flags
        .insert(PlayerFlags::ROUND_ORDER_TOKEN_FLIPPED | PlayerFlags::HAS_LEFT_TURN_START);

    let epoch = state.action_epoch;
    let res = apply_legal_action(
        &mut state,
        &mut undo,
        1,
        &LegalAction::AnnounceEndOfRound,
        epoch,
    )
    .unwrap();

    assert_eq!(state.round, 2);
    assert_eq!(state.round_phase, RoundPhase::TacticsSelection);
    assert!(
        !state.players[0].flags.contains(PlayerFlags::HAS_LEFT_TURN_START),
        "HAS_LEFT_TURN_START must be cleared for player_0 in Round 2"
    );
    assert!(
        !state.players[1].flags.contains(PlayerFlags::HAS_LEFT_TURN_START),
        "HAS_LEFT_TURN_START must be cleared for player_1 in Round 2"
    );
    assert!(matches!(
        res.events.as_slice(),
        [
            GameEvent::ActionTaken { player_id: a_id, action_type, detail: None },
            GameEvent::TurnEnded { player_id: e_id },
            GameEvent::RoundEnded { round: 1 },
            GameEvent::TurnStarted { round: 2, .. },
        ] if *a_id == p1_id && action_type == ACTION_ANNOUNCE_END_OF_ROUND && *e_id == p1_id
    ));
}

// =============================================================================
// 7. Mid-Turn Last-Card Completion (Spend Points + Mine/Glade Benefits + Auto-EoR)
// =============================================================================

#[test]
fn mid_turn_last_card_allows_spending_move_collecting_site_benefits_and_auto_announcing_eor() {
    // 7a. Play last CARD_MARCH, spend 2 Move onto Mine, finish via EndTurn -> crystal + auto-EoR.
    {
        let (mut state, mut undo) = setup_2p_player_turns(100, Hero::Arythea, Hero::Tovak);
        let origin = HexCoord::new(0, 0);
        let mine_coord = HexCoord::new(1, 0);
        place_site_hex(
            &mut state,
            mine_coord,
            Site {
                site_type: SiteType::Mine,
                owner: None,
                is_conquered: false,
                is_burned: false,
                is_secret: false,
                city_color: None,
                mine_color: Some(BasicManaColor::Blue),
                deep_mine_colors: None,
            },
        );
        state.players[1].position = Some(origin);
        state.players[1].deck.clear();
        state.players[1].hand = vec![CardId::from(CARD_MARCH)];
        state.players[1].crystals.blue = 0;

        let epoch = state.action_epoch;
        apply_legal_action(
            &mut state,
            &mut undo,
            1,
            &LegalAction::PlayCardBasic {
                hand_index: 0,
                card_id: CardId::from(CARD_MARCH),
            },
            epoch,
        )
        .unwrap();
        assert!(state.players[1].hand.is_empty());
        assert!(state.players[1].deck.is_empty());

        let legal = enumerate_legal_actions_with_undo(&state, 1, &undo);
        assert!(
            legal.actions.contains(&LegalAction::Move {
                target: mine_coord,
                cost: 2,
            }),
            "Player must be able to spend Move points after playing last card with empty deck"
        );
        assert!(legal.actions.contains(&LegalAction::EndTurn));
        assert!(!legal.actions.contains(&LegalAction::AnnounceEndOfRound));
        assert!(!legal.actions.contains(&LegalAction::ForfeitTurn));

        apply_legal_action(
            &mut state,
            &mut undo,
            1,
            &LegalAction::Move {
                target: mine_coord,
                cost: 2,
            },
            legal.epoch,
        )
        .unwrap();

        let epoch = state.action_epoch;
        apply_legal_action(&mut state, &mut undo, 1, &LegalAction::EndTurn, epoch).unwrap();
        assert_eq!(
            state.players[1].crystals.blue, 1,
            "Mine crystal must be granted on regular EndTurn after playing last card"
        );
        assert_eq!(
            state.end_of_round_announced_by, None,
            "EndTurn with empty hand+deck must not auto-announce End of Round"
        );
        assert!(state.players_with_final_turn.is_empty());
        assert_eq!(active_player_id(&state), Some(&state.players[0].id));
    }

    // 7b. Standing on Magical Glade: play last CARD_MARCH with a wound in discard -> EndTurn
    // removes the discard wound and does not auto-announce End of Round.
    {
        let (mut state, mut undo) = setup_2p_player_turns(101, Hero::Arythea, Hero::Tovak);
        let glade = HexCoord::new(1, 0);
        place_site_hex(
            &mut state,
            glade,
            Site {
                site_type: SiteType::MagicalGlade,
                owner: None,
                is_conquered: false,
                is_burned: false,
                is_secret: false,
                city_color: None,
                mine_color: None,
                deep_mine_colors: None,
            },
        );
        state.players[1].position = Some(glade);
        state.players[1].deck.clear();
        state.players[1].hand = vec![CardId::from(CARD_MARCH)];
        state.players[1].discard = vec![CardId::from(CARD_WOUND)];

        let epoch = state.action_epoch;
        apply_legal_action(
            &mut state,
            &mut undo,
            1,
            &LegalAction::PlayCardBasic {
                hand_index: 0,
                card_id: CardId::from(CARD_MARCH),
            },
            epoch,
        )
        .unwrap();

        let legal = enumerate_legal_actions_with_undo(&state, 1, &undo);
        assert!(legal.actions.contains(&LegalAction::EndTurn));
        assert!(!legal.actions.contains(&LegalAction::AnnounceEndOfRound));
        assert!(!legal.actions.contains(&LegalAction::ForfeitTurn));

        apply_legal_action(&mut state, &mut undo, 1, &LegalAction::EndTurn, legal.epoch).unwrap();
        assert!(
            !state.players[1]
                .discard
                .iter()
                .any(|c| c.as_str() == CARD_WOUND),
            "Magical Glade must remove wound on regular EndTurn after playing last card"
        );
        assert_eq!(
            state.end_of_round_announced_by, None,
            "EndTurn with empty hand+deck must not auto-announce End of Round"
        );
    }
}

// =============================================================================
// 8. Scenario Variants & Atomicity
// =============================================================================

#[test]
fn announce_end_of_round_scenario_variants_and_rejection_atomicity() {
    // 8a. Coop 2P with Dummy (empty Dummy deck does not overwrite announcer)
    {
        let mut state = create_multiplayer_game(
            110,
            &[Hero::Arythea, Hero::Tovak],
            full_cooperation_2p(),
            SCENARIO_FULL_COOPERATION_2P,
        );
        state.round_phase = RoundPhase::PlayerTurns;
        let p0_id = state.players[0].id.clone();
        let p1_id = state.players[1].id.clone();
        state.turn_order = vec![
            p0_id.clone(),
            PlayerId::from(mk_engine::dummy_player::DUMMY_PLAYER_ID),
            p1_id.clone(),
        ];
        state.current_player_index = 0;
        state.players[0].deck.clear();
        let dummy = state.dummy_player.as_mut().unwrap();
        dummy.deck.clear();
        dummy.current_turn_index = dummy.precomputed_turns.len();

        let mut undo = UndoStack::new();
        let epoch = state.action_epoch;
        apply_legal_action(&mut state, &mut undo, 0, &LegalAction::AnnounceEndOfRound, epoch)
            .unwrap();
        assert_eq!(state.end_of_round_announced_by.as_ref(), Some(&p0_id));
        assert_eq!(state.players_with_final_turn, vec![p1_id.clone()]);
        assert_eq!(active_player_id(&state), Some(&p1_id));
    }

    // 8b. 2P Volkare (Volkare skipped, advances directly to P1)
    {
        let mut state = create_two_player_game(111, Hero::Arythea, Hero::Tovak);
        spawn_volkare(&mut state, Some(HexCoord::new(0, 0)), VolkareMovementMode::Moving);
        state.round_phase = RoundPhase::PlayerTurns;
        let p0_id = state.players[0].id.clone();
        let p1_id = state.players[1].id.clone();
        state.turn_order = vec![
            p0_id.clone(),
            PlayerId::from(VOLKARE_ACTOR_ID),
            p1_id.clone(),
        ];
        state.current_player_index = 0;
        state.players[0].deck.clear();
        state.volkare.as_mut().unwrap().round_order_token_flipped = true;

        let mut undo = UndoStack::new();
        let epoch = state.action_epoch;
        apply_legal_action(&mut state, &mut undo, 0, &LegalAction::AnnounceEndOfRound, epoch)
            .unwrap();
        assert_eq!(state.end_of_round_announced_by.as_ref(), Some(&p0_id));
        assert_eq!(active_player_id(&state), Some(&p1_id));
        assert!(
            state.volkare.as_ref().unwrap().round_order_token_flipped,
            "Volkare's turn must be skipped without flipping its token back"
        );
    }

    // 8c. 3P One to Return with 1 eliminated player
    {
        let config = get_scenario(SCENARIO_ONE_TO_RETURN_3P).unwrap();
        let mut state = create_multiplayer_game(
            112,
            &[Hero::Arythea, Hero::Tovak, Hero::Goldyx],
            config,
            SCENARIO_ONE_TO_RETURN_3P,
        );
        place_initial_tiles(&mut state);
        state.round_phase = RoundPhase::PlayerTurns;
        state.players[0].flags.insert(PlayerFlags::ELIMINATED);
        let p1_id = state.players[1].id.clone();
        let p2_id = state.players[2].id.clone();
        state.turn_order = vec![p1_id.clone(), p2_id.clone()];
        state.current_player_index = 0;
        state.players[1].deck.clear();

        let mut undo = UndoStack::new();
        let epoch = state.action_epoch;
        apply_legal_action(&mut state, &mut undo, 1, &LegalAction::AnnounceEndOfRound, epoch)
            .unwrap();
        assert_eq!(state.end_of_round_announced_by.as_ref(), Some(&p1_id));
        assert_eq!(state.players_with_final_turn, vec![p2_id.clone()]);
        assert_eq!(active_player_id(&state), Some(&p2_id));
    }

    // 8d. scenario_end_triggered with final_turns_remaining == Some(1) immediately ends game
    {
        let (mut state, mut undo) = setup_2p_player_turns(113, Hero::Arythea, Hero::Tovak);
        let p1_id = state.players[1].id.clone();
        state.scenario_end_triggered = true;
        state.final_turns_remaining = Some(1);
        state.players[1].deck.clear();

        let epoch = state.action_epoch;
        let res = apply_legal_action(
            &mut state,
            &mut undo,
            1,
            &LegalAction::AnnounceEndOfRound,
            epoch,
        )
        .unwrap();
        assert!(res.game_ended);
        assert!(state.game_ended);
        assert_eq!(state.phase, GamePhase::End);
        assert!(matches!(
            res.events.as_slice(),
            [
                GameEvent::ActionTaken { player_id: a_id, action_type, detail: None },
                GameEvent::TurnEnded { player_id: e_id },
                GameEvent::GameEnded { .. },
            ] if *a_id == p1_id && action_type == ACTION_ANNOUNCE_END_OF_ROUND && *e_id == p1_id
        ));
    }

    // 8e. Rejected direct AnnounceEndOfRound (non-empty deck & mid-turn) leaves state & UndoStack untouched
    {
        let (mut state, mut undo) = setup_2p_player_turns(114, Hero::Arythea, Hero::Tovak);
        assert!(!state.players[1].deck.is_empty());
        undo.save(&state);
        assert_announce_rejected_atomically(&mut state, &mut undo, 1, "non-empty deck");
    }

    // 8f. Direct validation guards & IS_TIME_BENT_TURN allowance
    {
        // TacticsSelection phase rejects AnnounceEndOfRound
        let mut state = create_two_player_game(115, Hero::Arythea, Hero::Tovak);
        state.players[0].deck.clear();
        let mut undo = UndoStack::new();
        assert_announce_rejected_atomically(&mut state, &mut undo, 0, "during TacticsSelection");

        // Solo game (active_player_count == 1) rejects AnnounceEndOfRound
        let mut solo = mk_engine::setup::create_solo_game(116, Hero::Arythea);
        solo.round_phase = RoundPhase::PlayerTurns;
        solo.players[0].deck.clear();
        let mut solo_undo = UndoStack::new();
        assert_announce_rejected_atomically(&mut solo, &mut solo_undo, 0, "solo game");

        // Already announced, active pending, immediate-spend mana, eliminated, out-of-bounds index
        let (mut s, mut u) = setup_2p_player_turns(117, Hero::Arythea, Hero::Tovak);
        s.players[1].deck.clear();

        let mut s_announced = s.clone();
        s_announced.end_of_round_announced_by = Some(s_announced.players[0].id.clone());
        assert_announce_rejected_atomically(&mut s_announced, &mut u, 1, "already announced");

        let mut s_pending = s.clone();
        s_pending.players[1].pending.active = Some(ActivePending::PlunderDecision);
        assert_announce_rejected_atomically(&mut s_pending, &mut u, 1, "active pending choice");

        let mut s_imm = s.clone();
        s_imm.players[1].pure_mana.push(ManaToken {
            color: ManaColor::Red,
            source: ManaTokenSource::Immediate,
            cannot_power_spells: false,
        });
        assert_announce_rejected_atomically(&mut s_imm, &mut u, 1, "immediate-spend mana");

        let mut s_elim = s.clone();
        s_elim.players[1].flags.insert(PlayerFlags::ELIMINATED);
        assert_announce_rejected_atomically(&mut s_elim, &mut u, 1, "eliminated player");

        let mut s_pending_coop = s.clone();
        s_pending_coop.pending_cooperative_assault =
            Some(mk_types::state::CooperativeAssaultProposal {
                target: mk_types::state::CooperativeAssaultTarget::City,
                proposer_idx: 1,
                hex_coord: HexCoord::new(1, 0),
                invited_player_idxs: vec![0],
                distribution: vec![(1, 1), (0, 1)],
                accepted_player_idxs: vec![],
            });
        assert_announce_rejected_atomically(
            &mut s_pending_coop,
            &mut u,
            1,
            "pending cooperative assault proposal",
        );

        // IS_TIME_BENT_TURN explicitly allows AnnounceEndOfRound at turn start with empty deck.
        let mut s_tb = s.clone();
        s_tb.players[1].flags.insert(PlayerFlags::IS_TIME_BENT_TURN);
        let legal_tb = enumerate_legal_actions_with_undo(&s_tb, 1, &u);
        assert!(legal_tb.actions.contains(&LegalAction::AnnounceEndOfRound));
        apply_legal_action(&mut s_tb, &mut u, 1, &LegalAction::AnnounceEndOfRound, legal_tb.epoch)
            .unwrap();
        assert_eq!(active_player_id(&s_tb), Some(&s_tb.players[0].id));

        // Non-active player calling AnnounceEndOfRound directly is rejected atomically.
        let mut s_inactive = s.clone();
        s_inactive.players[0].deck.clear();
        assert_announce_rejected_atomically(&mut s_inactive, &mut u, 0, "non-active player");

        // Active player cannot announce while another player holds an immediate blocking pending.
        let mut s_other_pending = s.clone();
        s_other_pending.players[0].pending.active = Some(ActivePending::PlunderDecision);
        assert_announce_rejected_atomically(
            &mut s_other_pending,
            &mut u,
            1,
            "cross-player immediate blocking pending",
        );
    }
}

// =============================================================================
// 9. Partial PvP Defender Carryover Does Not Block Next-Turn AnnounceEndOfRound
// =============================================================================

#[test]
fn partial_pvp_defender_card_play_and_mana_search_preserve_next_turn_announce_end_of_round() {
    let finish_pvp_draw = |state: &mut GameState, undo: &mut UndoStack| {
        for _ in 0..8 {
            if state.pvp_combat.is_none() {
                break;
            }
            let active_id = active_player_id(state).expect("active PvP player").clone();
            let active_idx = state
                .players
                .iter()
                .position(|p| p.id == active_id)
                .unwrap();
            let epoch = state.action_epoch;
            apply_legal_action(state, undo, active_idx, &LegalAction::EndCombatPhase, epoch)
                .unwrap();
        }
        assert!(state.pvp_combat.is_none());
    };

    // 9a. Partial defender plays last card during PvP -> at next regular turn start with
    //     empty hand+deck, must get AnnounceEndOfRound (NOT ForfeitTurn).
    {
        let (mut state, mut undo) = setup_2p_player_turns(120, Hero::Arythea, Hero::Tovak);
        state.scenario_config.pvp_enabled = true;
        let origin = HexCoord::new(0, 0);
        let shared = HexCoord::new(1, 0);
        state.players[1].position = Some(origin);
        state.players[1].move_points = 4;
        state.players[1].hand = vec![CardId::from(CARD_MARCH)];
        state.players[0].position = Some(shared);
        state.players[0].deck.clear();
        state.players[0].hand = vec![CardId::from(CARD_MARCH)];

        let epoch = state.action_epoch;
        apply_legal_action(
            &mut state,
            &mut undo,
            1,
            &LegalAction::Move {
                target: shared,
                cost: 2,
            },
            epoch,
        )
        .unwrap();
        let p0_id = state.players[0].id.clone();
        let epoch = state.action_epoch;
        apply_legal_action(
            &mut state,
            &mut undo,
            1,
            &LegalAction::InitiatePvp {
                target_player_id: p0_id,
            },
            epoch,
        )
        .unwrap();
        let epoch = state.action_epoch;
        apply_legal_action(
            &mut state,
            &mut undo,
            0,
            &LegalAction::ChoosePvpAttendance {
                attendance: PvpDefenderAttendance::Partial,
            },
            epoch,
        )
        .unwrap();
        // Advance through RangedSiege into Melee until player_0 can play their last card.
        let mut played_pvp_card = false;
        for _ in 0..8 {
            if state.pvp_combat.is_none() {
                break;
            }
            let active_id = active_player_id(&state).expect("active PvP player").clone();
            let active_idx = state
                .players
                .iter()
                .position(|p| p.id == active_id)
                .unwrap();
            if active_idx == 0 && !played_pvp_card {
                let pvp_legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
                if let Some(card_play) = pvp_legal
                    .actions
                    .iter()
                    .find(|a| matches!(a, LegalAction::PlayCardSideways { .. }))
                    .cloned()
                {
                    apply_legal_action(&mut state, &mut undo, 0, &card_play, pvp_legal.epoch)
                        .unwrap();
                    assert!(
                        state.players[0].cards_played_this_turn > 0,
                        "PvP card play must increment cards_played_this_turn"
                    );
                    played_pvp_card = true;
                }
            }
            let epoch = state.action_epoch;
            apply_legal_action(&mut state, &mut undo, active_idx, &LegalAction::EndCombatPhase, epoch)
                .unwrap();
        }
        assert!(played_pvp_card, "Partial PvP defender must have played their last card");
        assert!(state.pvp_combat.is_none());

        // Aggressor finishes turn -> defender (player_0) starts regular turn with empty hand & deck.
        assert_eq!(state.players[0].cards_played_this_turn, 0);
        let epoch = state.action_epoch;
        apply_legal_action(&mut state, &mut undo, 1, &LegalAction::EndTurn, epoch).unwrap();
        assert_eq!(active_player_id(&state), Some(&state.players[0].id));
        assert!(state.players[0].hand.is_empty());
        assert!(state.players[0].deck.is_empty());

        let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
        assert!(
            legal.actions.contains(&LegalAction::AnnounceEndOfRound),
            "Partial PvP defender starting turn with empty hand+deck must get AnnounceEndOfRound, got {:?}",
            legal.actions
        );
        assert!(!legal.actions.contains(&LegalAction::ForfeitTurn));
        apply_legal_action(
            &mut state,
            &mut undo,
            0,
            &LegalAction::AnnounceEndOfRound,
            legal.epoch,
        )
        .unwrap();
        assert_eq!(
            state.end_of_round_announced_by.as_ref(),
            Some(&state.players[0].id)
        );
    }

    // 9b. Partial defender uses Mana Search during DefenderAttendance -> at next regular turn
    //     start, mana_search_used_this_turn remains true (no double Mana Search) AND
    //     AnnounceEndOfRound is still legal.
    {
        let (mut state, mut undo) = setup_2p_player_turns(121, Hero::Arythea, Hero::Tovak);
        state.scenario_config.pvp_enabled = true;
        let origin = HexCoord::new(0, 0);
        let shared = HexCoord::new(1, 0);
        state.players[1].position = Some(origin);
        state.players[1].move_points = 4;
        state.players[0].position = Some(shared);
        state.players[0].deck.clear();
        state.players[0].hand = vec![CardId::from(CARD_MARCH)];
        state.players[0].selected_tactic = Some(TacticId::from(TACTIC_MANA_SEARCH));
        state.source.dice = vec![SourceDie {
            id: SourceDieId::from(DIE_0),
            color: ManaColor::Red,
            is_depleted: false,
            taken_by_player_id: None,
        }];

        let epoch = state.action_epoch;
        apply_legal_action(
            &mut state,
            &mut undo,
            1,
            &LegalAction::Move {
                target: shared,
                cost: 2,
            },
            epoch,
        )
        .unwrap();
        let p0_id = state.players[0].id.clone();
        let epoch = state.action_epoch;
        apply_legal_action(
            &mut state,
            &mut undo,
            1,
            &LegalAction::InitiatePvp {
                target_player_id: p0_id,
            },
            epoch,
        )
        .unwrap();
        // Defender uses Mana Search before choosing Partial attendance.
        let epoch = state.action_epoch;
        apply_legal_action(&mut state, &mut undo, 0, &LegalAction::InitiateManaSearch, epoch)
            .unwrap();
        let epoch = state.action_epoch;
        apply_legal_action(
            &mut state,
            &mut undo,
            0,
            &LegalAction::SubsetSelect { index: 0 },
            epoch,
        )
        .unwrap();
        assert!(state.players[0].tactic_state.mana_search_used_this_turn);

        let epoch = state.action_epoch;
        apply_legal_action(
            &mut state,
            &mut undo,
            0,
            &LegalAction::ChoosePvpAttendance {
                attendance: PvpDefenderAttendance::Partial,
            },
            epoch,
        )
        .unwrap();
        finish_pvp_draw(&mut state, &mut undo);

        // Aggressor ends turn -> defender's regular turn starts.
        let epoch = state.action_epoch;
        apply_legal_action(&mut state, &mut undo, 1, &LegalAction::EndTurn, epoch).unwrap();
        assert_eq!(active_player_id(&state), Some(&state.players[0].id));
        assert!(
            state.players[0].tactic_state.mana_search_used_this_turn,
            "Partial PvP Mana Search cooldown must carry over into the defender's regular turn"
        );

        let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
        assert!(!legal.actions.contains(&LegalAction::InitiateManaSearch));
        assert!(
            legal.actions.contains(&LegalAction::AnnounceEndOfRound),
            "Partial PvP pre-attendance Mana Search must not block regular-turn AnnounceEndOfRound, got {:?}",
            legal.actions
        );
        apply_legal_action(
            &mut state,
            &mut undo,
            0,
            &LegalAction::AnnounceEndOfRound,
            legal.epoch,
        )
        .unwrap();
        assert_eq!(
            state.end_of_round_announced_by.as_ref(),
            Some(&state.players[0].id)
        );
    }
}

// =============================================================================
// 9. Turn-Start-Only End-of-Round Announcement (#1746)
// =============================================================================

#[test]
fn two_player_full_turn_cycle_after_last_card_end_turn() {
    let (mut state, mut undo) = setup_2p_player_turns(1746, Hero::Arythea, Hero::Tovak);
    let mine_coord = HexCoord::new(1, 0);
    place_site_hex(
        &mut state,
        mine_coord,
        Site {
            site_type: SiteType::Mine,
            owner: None,
            is_conquered: false,
            is_burned: false,
            is_secret: false,
            city_color: None,
            mine_color: Some(BasicManaColor::Red),
            deep_mine_colors: None,
        },
    );
    state.players[1].position = Some(HexCoord::new(0, 0));
    state.players[1].deck.clear();
    state.players[1].hand = vec![CardId::from(CARD_MARCH)];

    state.players[0].deck = vec![CardId::from(CARD_RAGE), CardId::from(CARD_MARCH)];
    state.players[0].hand = vec![CardId::from(CARD_MARCH)];

    // P1 plays last card, moves onto Red Mine, and ends turn.
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        1,
        &LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(CARD_MARCH),
        },
        epoch,
    )
    .unwrap();
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        1,
        &LegalAction::Move {
            target: mine_coord,
            cost: 2,
        },
        epoch,
    )
    .unwrap();
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 1, &LegalAction::EndTurn, epoch).unwrap();

    assert_eq!(state.players[1].crystals.red, 1);
    assert_eq!(
        state.end_of_round_announced_by, None,
        "EndTurn with empty hand+deck must not auto-announce End of Round"
    );
    assert!(state.players_with_final_turn.is_empty());
    assert_eq!(active_player_id(&state), Some(&state.players[0].id));

    // P0 plays a regular turn and draws cards back up.
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(CARD_MARCH),
        },
        epoch,
    )
    .unwrap();
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndTurn, epoch).unwrap();
    assert_eq!(state.end_of_round_announced_by, None);
    assert_eq!(
        state.players[0].hand.len(),
        2,
        "P0 must draw cards on their regular turn after P1 emptied hand+deck"
    );

    // P1's next turn forces AnnounceEndOfRound at turn start.
    assert_eq!(active_player_id(&state), Some(&state.players[1].id));
    let p1_legal = enumerate_legal_actions_with_undo(&state, 1, &undo);
    assert_eq!(p1_legal.actions, vec![LegalAction::AnnounceEndOfRound]);
    apply_legal_action(
        &mut state,
        &mut undo,
        1,
        &LegalAction::AnnounceEndOfRound,
        p1_legal.epoch,
    )
    .unwrap();
    assert_eq!(
        state.end_of_round_announced_by.as_ref(),
        Some(&state.players[1].id)
    );
    assert_eq!(state.players_with_final_turn, vec![state.players[0].id.clone()]);
    assert_eq!(active_player_id(&state), Some(&state.players[0].id));

    // P0 takes their second (final) turn -> Round 2 starts.
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(CARD_RAGE),
        },
        epoch,
    )
    .unwrap();
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndTurn, epoch).unwrap();
    assert_eq!(state.round, 2);
    assert_eq!(state.round_phase, RoundPhase::TacticsSelection);
}

#[test]
fn sparing_power_stored_cards_survive_empty_hand_and_deck_end_turn_solo_and_2p() {
    use mk_engine::setup::create_solo_game;

    // Solo: stashed card survives empty hand+deck EndTurn and retains Glade turn-start mana.
    {
        let mut state = create_solo_game(1746, Hero::Arythea);
        // Sparing Power is a Night tactic; switch to Night tactics so SelectTactic is strictly legal.
        state.time_of_day = mk_types::enums::TimeOfDay::Night;
        state.available_tactics = vec![TacticId::from(TACTIC_SPARING_POWER)];
        let mut undo = UndoStack::new();
        let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
        assert!(legal.actions.contains(&LegalAction::SelectTactic {
            tactic_id: TacticId::from(TACTIC_SPARING_POWER),
        }));
        apply_legal_action(
            &mut state,
            &mut undo,
            0,
            &LegalAction::SelectTactic {
                tactic_id: TacticId::from(TACTIC_SPARING_POWER),
            },
            legal.epoch,
        )
        .unwrap();
        // Resolve the immediate SparingPower prompt? Note: solo setup puts dummy in turn_order.
        let glade = HexCoord::new(1, 0);
        place_site_hex(
            &mut state,
            glade,
            Site {
                site_type: SiteType::MagicalGlade,
                owner: None,
                is_conquered: false,
                is_burned: false,
                is_secret: false,
                city_color: None,
                mine_color: None,
                deep_mine_colors: None,
            },
        );
        state.players[0].position = Some(glade);
        state.players[0].pending.active = None;
        state.players[0].flags.remove(
            PlayerFlags::BEFORE_TURN_TACTIC_PENDING | PlayerFlags::SPARING_POWER_USED_THIS_TURN,
        );
        state.players[0].hand = vec![CardId::from(CARD_MARCH)];
        state.players[0].deck.clear();
        state.players[0].tactic_state.sparing_power_stored = vec![CardId::from(CARD_RAGE)];
        state.players[0].pure_mana.clear();

        // Keep dummy deck rich enough not to announce during this turn cycle.
        if let Some(ref mut dummy) = state.dummy_player {
            dummy.deck = vec![CardId::from(CARD_MARCH); 16];
        }

        let epoch = state.action_epoch;
        apply_legal_action(
            &mut state,
            &mut undo,
            0,
            &LegalAction::PlayCardBasic {
                hand_index: 0,
                card_id: CardId::from(CARD_MARCH),
            },
            epoch,
        )
        .unwrap();
        let epoch = state.action_epoch;
        apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndTurn, epoch).unwrap();

        assert_eq!(state.round, 1, "Solo round must not end with stashed Sparing Power");
        assert_eq!(state.end_of_round_announced_by, None);
        assert!(matches!(
            state.players[0].pending.active,
            Some(ActivePending::TacticDecision(PendingTacticDecision::SparingPower))
        ));
        assert!(
            state.players[0]
                .pure_mana
                .iter()
                .any(|t| t.color == ManaColor::Black),
            "Turn-start Night Magical Glade mana must be granted when Sparing Power has stored cards"
        );

        let epoch = state.action_epoch;
        apply_legal_action(
            &mut state,
            &mut undo,
            0,
            &LegalAction::ResolveTacticDecision {
                data: TacticDecisionData::SparingPowerTake,
            },
            epoch,
        )
        .unwrap();
        assert_eq!(state.players[0].hand, vec![CardId::from(CARD_RAGE)]);
        let epoch = state.action_epoch;
        apply_legal_action(
            &mut state,
            &mut undo,
            0,
            &LegalAction::PlayCardBasic {
                hand_index: 0,
                card_id: CardId::from(CARD_RAGE),
            },
            epoch,
        )
        .unwrap();
        let epoch = state.action_epoch;
        apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndTurn, epoch).unwrap();
        assert_eq!(state.end_of_round_announced_by, None);
    }

    // 2P: stashed card survives empty hand+deck EndTurn and is offered on next turn.
    {
        let (mut state, mut undo) = setup_2p_player_turns(1747, Hero::Arythea, Hero::Tovak);
        let glade = HexCoord::new(1, 0);
        place_site_hex(
            &mut state,
            glade,
            Site {
                site_type: SiteType::MagicalGlade,
                owner: None,
                is_conquered: false,
                is_burned: false,
                is_secret: false,
                city_color: None,
                mine_color: None,
                deep_mine_colors: None,
            },
        );
        state.players[1].position = Some(glade);
        state.players[1].selected_tactic = Some(TacticId::from(TACTIC_SPARING_POWER));
        state.players[1].flags.remove(
            PlayerFlags::TACTIC_FLIPPED
                | PlayerFlags::BEFORE_TURN_TACTIC_PENDING
                | PlayerFlags::SPARING_POWER_USED_THIS_TURN,
        );
        state.players[1].hand = vec![CardId::from(CARD_MARCH)];
        state.players[1].deck.clear();
        state.players[1].tactic_state.sparing_power_stored = vec![CardId::from(CARD_RAGE)];
        state.players[1].pure_mana.clear();

        // P1 empties hand+deck and ends turn.
        let epoch = state.action_epoch;
        apply_legal_action(
            &mut state,
            &mut undo,
            1,
            &LegalAction::PlayCardBasic {
                hand_index: 0,
                card_id: CardId::from(CARD_MARCH),
            },
            epoch,
        )
        .unwrap();
        let epoch = state.action_epoch;
        apply_legal_action(&mut state, &mut undo, 1, &LegalAction::EndTurn, epoch).unwrap();
        assert_eq!(state.end_of_round_announced_by, None);

        // P0 takes a normal turn.
        let p0_card = state.players[0].hand[0].clone();
        let epoch = state.action_epoch;
        apply_legal_action(
            &mut state,
            &mut undo,
            0,
            &LegalAction::PlayCardBasic {
                hand_index: 0,
                card_id: p0_card,
            },
            epoch,
        )
        .unwrap();
        let epoch = state.action_epoch;
        apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndTurn, epoch).unwrap();

        assert_eq!(active_player_id(&state), Some(&state.players[1].id));
        assert!(matches!(
            state.players[1].pending.active,
            Some(ActivePending::TacticDecision(PendingTacticDecision::SparingPower))
        ));
        assert!(
            state.players[1]
                .pure_mana
                .iter()
                .any(|t| t.color == ManaColor::Gold),
            "2P turn-start Magical Glade mana must be granted when Sparing Power has stored cards"
        );
        let epoch = state.action_epoch;
        apply_legal_action(
            &mut state,
            &mut undo,
            1,
            &LegalAction::ResolveTacticDecision {
                data: TacticDecisionData::SparingPowerTake,
            },
            epoch,
        )
        .unwrap();
        assert_eq!(state.players[1].hand, vec![CardId::from(CARD_RAGE)]);
    }
}

#[test]
fn solo_extra_turn_with_empty_hand_and_deck_executes_before_forfeit_round_end() {
    use mk_engine::setup::create_solo_game;
    use mk_types::modifier::{ActiveModifier, ModifierDuration, ModifierEffect, ModifierScope, ModifierSource, RuleOverride};
    use mk_types::ids::ModifierId;

    // The Right Moment
    {
        let mut state = create_solo_game(1748, Hero::Arythea);
        let mut undo = UndoStack::new();
        let epoch = state.action_epoch;
        apply_legal_action(
            &mut state,
            &mut undo,
            0,
            &LegalAction::SelectTactic {
                tactic_id: TacticId::from(TACTIC_THE_RIGHT_MOMENT),
            },
            epoch,
        )
        .unwrap();
        state.players[0].hand = vec![CardId::from(CARD_MARCH)];
        state.players[0].deck.clear();
        state.players[0].tactic_state.extra_turn_pending = true;
        if let Some(ref mut dummy) = state.dummy_player {
            dummy.deck = vec![CardId::from(CARD_MARCH); 16];
        }

        let epoch = state.action_epoch;
        apply_legal_action(
            &mut state,
            &mut undo,
            0,
            &LegalAction::PlayCardBasic {
                hand_index: 0,
                card_id: CardId::from(CARD_MARCH),
            },
            epoch,
        )
        .unwrap();
        let epoch = state.action_epoch;
        apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndTurn, epoch).unwrap();

        assert_eq!(state.round, 1, "Extra turn must execute before round end");
        assert_eq!(state.end_of_round_announced_by, None);
        assert!(!state.players[0].tactic_state.extra_turn_pending);
        assert_eq!(active_player_id(&state), Some(&state.players[0].id));

        // Now start of extra turn with empty hand & deck -> ForfeitTurn announces EoR and ends round cleanly.
        let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
        assert_eq!(legal.actions, vec![LegalAction::ForfeitTurn]);
        apply_legal_action(&mut state, &mut undo, 0, &LegalAction::ForfeitTurn, legal.epoch)
            .unwrap();
        assert_eq!(state.round, 2);
        assert_eq!(state.round_phase, RoundPhase::TacticsSelection);
    }

    // Time Bending
    {
        let mut state = create_solo_game(1749, Hero::Arythea);
        let mut undo = UndoStack::new();
        let epoch = state.action_epoch;
        apply_legal_action(
            &mut state,
            &mut undo,
            0,
            &LegalAction::SelectTactic {
                tactic_id: TacticId::from(TACTIC_EARLY_BIRD),
            },
            epoch,
        )
        .unwrap();
        state.players[0].hand = vec![CardId::from(CARD_MARCH)];
        state.players[0].deck.clear();
        state.active_modifiers.push(ActiveModifier {
            id: ModifierId::from("tb_solo_1746"),
            source: ModifierSource::Card {
                card_id: CardId::from(mk_data::cards::CARD_SPACE_BENDING),
                player_id: state.players[0].id.clone(),
            },
            duration: ModifierDuration::Turn,
            scope: ModifierScope::SelfScope,
            effect: ModifierEffect::RuleOverride {
                rule: RuleOverride::TimeBendingActive,
            },
            created_at_round: state.round,
            created_by_player_id: state.players[0].id.clone(),
        });
        if let Some(ref mut dummy) = state.dummy_player {
            dummy.deck = vec![CardId::from(CARD_MARCH); 16];
        }

        let epoch = state.action_epoch;
        apply_legal_action(
            &mut state,
            &mut undo,
            0,
            &LegalAction::PlayCardBasic {
                hand_index: 0,
                card_id: CardId::from(CARD_MARCH),
            },
            epoch,
        )
        .unwrap();
        let epoch = state.action_epoch;
        apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndTurn, epoch).unwrap();

        assert_eq!(state.round, 1, "Time Bending extra turn must execute before round end");
        assert_eq!(state.end_of_round_announced_by, None);
        assert!(state.players[0].flags.contains(PlayerFlags::IS_TIME_BENT_TURN));
        assert_eq!(active_player_id(&state), Some(&state.players[0].id));
    }
}

#[test]
fn solo_start_of_turn_forfeit_announces_eor_runs_dummy_final_turn_and_ends_round() {
    use mk_engine::setup::create_solo_game;

    let mut state = create_solo_game(1750, Hero::Arythea);
    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::SelectTactic {
            tactic_id: TacticId::from(TACTIC_EARLY_BIRD),
        },
        epoch,
    )
    .unwrap();
    state.players[0].hand.clear();
    state.players[0].deck.clear();
    assert!(state.dummy_player.as_ref().unwrap().deck.len() >= 10);

    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert_eq!(legal.actions, vec![LegalAction::ForfeitTurn]);
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::ForfeitTurn, legal.epoch)
        .unwrap();

    // Dummy must have taken one final turn before Round 2 started (and Round 2 resets dummy deck/turn index).
    assert_eq!(state.round, 2, "Solo start-of-turn ForfeitTurn must end the round cleanly");
    assert_eq!(state.round_phase, RoundPhase::TacticsSelection);
    assert_eq!(state.end_of_round_announced_by, None);

    // Also verify Dummy's final turn actually executed by using round limit (no round reset).
    let mut state_end = create_solo_game(1751, Hero::Arythea);
    let mut undo_end = UndoStack::new();
    let epoch = state_end.action_epoch;
    apply_legal_action(
        &mut state_end,
        &mut undo_end,
        0,
        &LegalAction::SelectTactic {
            tactic_id: TacticId::from(TACTIC_EARLY_BIRD),
        },
        epoch,
    )
    .unwrap();
    state_end.round = state_end.scenario_config.total_rounds;
    state_end.players[0].hand.clear();
    state_end.players[0].deck.clear();
    let dummy_turn_idx_before = state_end.dummy_player.as_ref().unwrap().current_turn_index;
    let legal = enumerate_legal_actions_with_undo(&state_end, 0, &undo_end);
    assert_eq!(legal.actions, vec![LegalAction::ForfeitTurn]);
    apply_legal_action(
        &mut state_end,
        &mut undo_end,
        0,
        &LegalAction::ForfeitTurn,
        legal.epoch,
    )
    .unwrap();
    assert!(state_end.game_ended);
    assert_eq!(
        state_end.end_of_round_announced_by.as_ref(),
        Some(&state_end.players[0].id)
    );
    assert_eq!(
        state_end.dummy_player.as_ref().unwrap().current_turn_index,
        dummy_turn_idx_before + 1,
        "Dummy must take its one final turn after human announces EoR via start-of-turn ForfeitTurn"
    );
}

#[test]
fn multiplayer_mid_turn_forfeit_after_healing_herbs_does_not_announce_eor() {
    let (mut state, mut undo) = setup_2p_player_turns(1752, Hero::Arythea, Hero::Tovak);
    state.players[1].deck.clear();
    state.players[1].hand = vec![CardId::from(CARD_WOUND)];
    state.players[1].faction_tokens.push(OwnedFactionToken {
        token_id: FactionTokenId::from(HEALING_HERBS),
        acquired_this_turn: false,
    });

    // Use Healing Herbs to remove sole wound -> leaves turn start with empty hand & deck.
    let legal = enumerate_legal_actions_with_undo(&state, 1, &undo);
    let use_herbs = legal
        .actions
        .iter()
        .find(|a| matches!(a, LegalAction::UseFactionToken { token_id, .. } if token_id.as_str() == HEALING_HERBS))
        .cloned()
        .expect("Healing Herbs must be usable at turn start with a Wound");
    apply_legal_action(&mut state, &mut undo, 1, &use_herbs, legal.epoch).unwrap();

    // If Healing Herbs opened a choice or immediately removed the wound, resolve any pending.
    let legal = enumerate_legal_actions_with_undo(&state, 1, &undo);
    assert!(state.players[1].hand.is_empty());
    assert!(state.players[1].deck.is_empty());
    assert!(legal.actions.contains(&LegalAction::ForfeitTurn));
    assert!(!legal.actions.contains(&LegalAction::AnnounceEndOfRound));

    apply_legal_action(&mut state, &mut undo, 1, &LegalAction::ForfeitTurn, legal.epoch).unwrap();
    assert_eq!(
        state.end_of_round_announced_by, None,
        "Mid-turn ForfeitTurn in multiplayer must not announce End of Round"
    );
    assert_eq!(active_player_id(&state), Some(&state.players[0].id));

    // P0 takes a normal turn.
    let p0_card = state.players[0].hand[0].clone();
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: p0_card,
        },
        epoch,
    )
    .unwrap();
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndTurn, epoch).unwrap();

    // P1's next turn forces AnnounceEndOfRound at turn start.
    assert_eq!(active_player_id(&state), Some(&state.players[1].id));
    let p1_legal = enumerate_legal_actions_with_undo(&state, 1, &undo);
    assert_eq!(p1_legal.actions, vec![LegalAction::AnnounceEndOfRound]);
}

#[test]
fn scenario_end_time_efficiency_bonus_preserved_on_last_card_conquest() {
    use mk_types::enums::CombatPhase;
    use mk_types::scoring::ScoringModuleType;
    use mk_types::ids::{CombatInstanceId, EnemyId};
    use mk_types::state::{CombatEnemy, CombatEnemyOrigin, CombatState};

    let mut state = create_multiplayer_game(
        1753,
        &[Hero::Arythea, Hero::Tovak],
        full_cooperation_2p(),
        SCENARIO_FULL_COOPERATION_2P,
    );
    state.round_phase = RoundPhase::PlayerTurns;
    state.scenario_config.city_tile_count = 1;
    let city_coord = HexCoord::new(1, 0);
    place_site_hex(
        &mut state,
        city_coord,
        Site {
            site_type: SiteType::City,
            owner: None,
            is_conquered: false,
            is_burned: false,
            is_secret: false,
            city_color: Some(BasicManaColor::Blue),
            mine_color: None,
            deep_mine_colors: None,
        },
    );
    state.players[0].position = Some(city_coord);
    state.players[0].deck.clear();
    state.players[0].hand = vec![CardId::from(CARD_MARCH)];
    state.combat = Some(Box::new(CombatState {
        phase: CombatPhase::Attack,
        enemies: vec![CombatEnemy {
            instance_id: CombatInstanceId::from("enemy_0"),
            enemy_id: EnemyId::from(mk_data::enemies::ENEMY_GUARDSMEN),
            is_blocked: false,
            is_defeated: true,
            damage_assigned: false,
            is_required_for_conquest: true,
            summoned_by_instance_id: None,
            is_summoner_hidden: false,
            attacks_blocked: vec![false],
            attacks_damage_assigned: vec![false],
            attacks_cancelled: vec![false],
            origin: CombatEnemyOrigin::default(),
        }],
        combat_hex_coord: Some(city_coord),
        is_at_fortified_site: true,
        ..CombatState::default()
    }));

    let mut undo = UndoStack::new();
    // Play last card sideways as Attack during combat so the conquest genuinely empties hand via a legal action.
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let play_last = LegalAction::PlayCardSideways {
        hand_index: 0,
        card_id: CardId::from(CARD_MARCH),
        sideways_as: mk_types::enums::SidewaysAs::Attack,
    };
    assert!(legal.actions.contains(&play_last));
    apply_legal_action(&mut state, &mut undo, 0, &play_last, legal.epoch).unwrap();
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(legal.actions.contains(&LegalAction::EndCombatPhase));
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndCombatPhase, legal.epoch).unwrap();
    assert!(state.scenario_end_triggered);
    assert_eq!(state.final_turns_remaining, Some(3));

    // P0 finishes conquering turn with empty hand & deck (final_turns_remaining == 3 -> 2).
    assert!(state.players[0].hand.is_empty());
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(legal.actions.contains(&LegalAction::EndTurn));
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndTurn, legal.epoch).unwrap();
    assert_eq!(
        state.end_of_round_announced_by, None,
        "Conquering last city on last card with final_turns_remaining >= 2 must not announce EoR"
    );
    assert_eq!(state.final_turns_remaining, Some(2));

    // P1 takes a normal final turn (2 -> 1).
    let p1_card = state.players[1].hand[0].clone();
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        1,
        &LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: p1_card,
        },
        epoch,
    )
    .unwrap();
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 1, &LegalAction::EndTurn, epoch).unwrap();
    assert_eq!(state.end_of_round_announced_by, None);
    assert_eq!(state.final_turns_remaining, Some(1));

    // P0 forfeits at start of final turn (1 -> 0) -> game ends with +5 Time Efficiency bonus intact.
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::ForfeitTurn, epoch).unwrap();
    assert!(state.game_ended);
    assert_eq!(
        state.end_of_round_announced_by, None,
        "Forfeiting on final turn with final_turns_remaining == 1 must preserve +5 bonus"
    );
    let score = state.final_score_result.as_ref().unwrap();
    let has_time_eff_bonus = score.player_results.iter().any(|pr| {
        pr.module_results.iter().any(|m| {
            m.module_type == ScoringModuleType::TimeEfficiency
                && m.breakdown
                    .iter()
                    .any(|b| b.points == 5 && b.description == "End of Round not announced")
        })
    });
    assert!(
        has_time_eff_bonus,
        "Expected +5 End of Round not announced bonus, got {:?}",
        score
    );
}
