use super::test_sites::place_player_on_site;
use super::*;
use crate::liberation::{mark_location_for_liberation, LiberationConfig};
use mk_data::cards::{CARD_FIREBALL, CARD_WOUND};
use mk_data::enemies::ENEMY_PROWLERS;
use mk_data::enemy_piles::format_enemy_token_id;
use mk_data::skills::SKILL_BRAEVALAR_BEGUILE;
use mk_data::units::{get_unit, UNIT_MAGIC_FAMILIARS};
use mk_types::effect::EffectCondition;

fn guard_location(state: &mut GameState, site_type: SiteType) {
    let pos = place_player_on_site(state, site_type);
    state.enemy_tokens.green_draw =
        vec![EnemyTokenId::from(format_enemy_token_id(ENEMY_PROWLERS, 1))];
    let spawn = LiberationEnemySpawn {
        color: EnemyColor::Green,
        faction: None,
        count: 1,
        is_revealed: true,
    };
    let mut config = LiberationConfig::for_site(site_type, vec![spawn]);
    config.reward = None;
    mark_location_for_liberation(state, pos, config).unwrap();
}

fn defeat_guard(state: &mut GameState, undo: &mut UndoStack) {
    let attack = &mut state.players[0].combat_accumulator.attack;
    attack.ranged = 3;
    attack.ranged_elements.physical = 3;
    execute_attack(state, undo, CombatType::Ranged, 1);
    apply_enumerated(state, undo, |a| matches!(a, LegalAction::EndCombatPhase));
    assert!(state.combat.is_none());
}

#[test]
fn glade_benefits_unlock_on_the_liberating_turn() {
    for site in [SiteType::MagicalGlade, SiteType::HiddenValley] {
        for (time, mana) in [
            (TimeOfDay::Day, ManaColor::Gold),
            (TimeOfDay::Night, ManaColor::Black),
        ] {
            let (mut state, mut undo) = setup_with_skill(Hero::Braevalar, SKILL_BRAEVALAR_BEGUILE);
            state.time_of_day = time;
            state.players[0].hand = vec![CardId::from(CARD_MARCH), CardId::from(CARD_WOUND)];
            guard_location(&mut state, site);
            activate_skill(&mut state, &mut undo, SKILL_BRAEVALAR_BEGUILE);
            assert_eq!(state.players[0].influence_points, 3);
            crate::card_play::play_card(&mut state, 0, 0, false, None).unwrap();
            crate::end_turn::end_turn(&mut state, 0).unwrap();
            assert!(state.players[0].pure_mana.is_empty());
            assert!(state.players[0].hand.contains(&CardId::from(CARD_WOUND)));

            apply_enumerated(&mut state, &mut undo, |a| {
                matches!(a, LegalAction::EnterSite)
            });
            defeat_guard(&mut state, &mut undo);
            crate::end_turn::end_turn(&mut state, 0).unwrap();
            assert!(!state.players[0].hand.contains(&CardId::from(CARD_WOUND)));
            assert_eq!(state.players[0].pure_mana.len(), 1);
            assert_eq!(state.players[0].pure_mana[0].color, mana);
            activate_skill(&mut state, &mut undo, SKILL_BRAEVALAR_BEGUILE);
            assert_eq!(state.players[0].influence_points, 4);
        }
    }
}

#[test]
fn locked_glade_blocks_interaction_and_recruitment_even_mid_interaction() {
    for site in [SiteType::MagicalGlade, SiteType::HiddenValley] {
        let mut state = setup_playing_game(vec![CARD_MARCH]);
        let mut undo = UndoStack::new();
        let unit = UnitId::from(UNIT_MAGIC_FAMILIARS);
        let cost = get_unit(UNIT_MAGIC_FAMILIARS).unwrap().influence_cost;
        state.offers.units = vec![unit.clone()];
        state.players[0].influence_points = cost;
        state.players[0].pure_mana.push(ManaToken {
            color: ManaColor::Red,
            source: ManaTokenSource::Effect,
            cannot_power_spells: false,
        });
        place_player_on_site(&mut state, site);
        let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
        assert!(legal.actions.contains(&LegalAction::BeginInteraction));
        assert!(!legal.actions.contains(&LegalAction::EnterSite));
        let mut unlocked_interacting = state.clone();
        unlocked_interacting.players[0]
            .flags
            .insert(PlayerFlags::IS_INTERACTING);
        let recruit_req = crate::commerce::RecruitUnitRequest {
            unit_id: &unit,
            offer_index: 0,
            influence_cost: cost,
            use_bonds_of_loyalty: false,
            discount_reputation_penalty: 0,
            mana_color: Some(BasicManaColor::Red),
        };
        assert!(
            crate::commerce::validate_recruit_unit(&unlocked_interacting, 0, recruit_req).is_ok(),
            "unlocked {site:?} with Red mana must allow recruiting Magic Familiars"
        );

        guard_location(&mut state, site);
        let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
        assert!(!legal.actions.contains(&LegalAction::BeginInteraction));
        let mut interacting = state.clone();
        interacting.players[0]
            .flags
            .insert(PlayerFlags::IS_INTERACTING);
        let legal = enumerate_legal_actions_with_undo(&interacting, 0, &undo);
        assert!(!legal
            .actions
            .iter()
            .any(|a| matches!(a, LegalAction::RecruitUnit { .. })));
        let locked_err = crate::commerce::validate_recruit_unit(&interacting, 0, recruit_req)
            .expect_err("locked glade must reject recruitment");
        assert!(
            locked_err.contains("site does not allow recruitment"),
            "expected site lock rejection, got: {locked_err}"
        );

        apply_enumerated(&mut state, &mut undo, |a| {
            matches!(a, LegalAction::EnterSite)
        });
        defeat_guard(&mut state, &mut undo);
        crate::end_turn::end_turn(&mut state, 0).unwrap();
        state.players[0].influence_points = cost;
        apply_enumerated(&mut state, &mut undo, |a| {
            matches!(a, LegalAction::BeginInteraction)
        });
        apply_enumerated(&mut state, &mut undo, |a| {
            matches!(a, LegalAction::RecruitUnit { .. })
        });
        assert_eq!(state.players[0].units[0].unit_id, unit);
    }
}

#[test]
fn dark_sites_keep_night_payments_while_the_turn_start_token_is_locked() {
    for site in [SiteType::Graveyard, SiteType::Necropolis] {
        let mut state = setup_playing_game(vec![CARD_MARCH, CARD_FIREBALL]);
        let mut undo = UndoStack::new();
        guard_location(&mut state, site);
        state.time_of_day = TimeOfDay::Night;
        crate::end_turn::apply_turn_start_site_mana(&mut state, 0);
        assert!(state.players[0].pure_mana.is_empty());

        state.time_of_day = TimeOfDay::Day;
        state.players[0].crystals.red = 1;
        state.players[0].crystals.green = 0;
        state.players[0].pure_mana.push(ManaToken {
            color: ManaColor::Gold,
            source: ManaTokenSource::Effect,
            cannot_power_spells: false,
        });
        state.source.dice.truncate(2);
        state.source.dice[0].color = ManaColor::Gold;
        state.source.dice[0].is_depleted = false;
        state.source.dice[1].color = ManaColor::Black;
        state.source.dice[1].is_depleted = true;
        let check_payments = |state: &GameState| {
            assert!(crate::effect_queue::evaluate_condition_pub(
                state,
                0,
                &EffectCondition::IsNightOrUnderground
            ));
            let colors: Vec<_> = crate::mana::usable_source_dice(state, 0)
                .map(|die| die.color)
                .collect();
            assert_eq!(colors, [ManaColor::Black]);
            let march = mk_data::cards::get_card(CARD_MARCH).unwrap();
            assert!(!crate::card_payment::can_pay(
                state,
                0,
                &march,
                EffectMode::Powered,
                Some(BasicManaColor::Green),
            ));
            let spell = mk_data::cards::get_card(CARD_FIREBALL).unwrap();
            assert!(crate::card_payment::can_pay(
                state,
                0,
                &spell,
                EffectMode::Powered,
                None
            ));
        };
        check_payments(&state);
        apply_enumerated(&mut state, &mut undo, |a| {
            matches!(a, LegalAction::EnterSite)
        });
        check_payments(&state);
        defeat_guard(&mut state, &mut undo);
        state.time_of_day = TimeOfDay::Night;
        crate::end_turn::end_turn(&mut state, 0).unwrap();
        assert_eq!(state.players[0].pure_mana.len(), 1);
        assert_eq!(state.players[0].pure_mana[0].color, ManaColor::Black);
    }
}
