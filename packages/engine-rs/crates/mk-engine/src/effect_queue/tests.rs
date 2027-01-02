use super::*;
use super::utils::{boost_card_effect, colored_card_offer_entries, scale_effect};
use mk_data::cards::{
    CARD_AMBUSH, CARD_BANNER_OF_FORTITUDE, CARD_BLOOD_RAGE, CARD_BOOK_OF_WISDOM,
    CARD_BOW_OF_STARSDAWN, CARD_BRAEVALAR_ONE_WITH_THE_LAND, CARD_CHARM, CARD_CHILL,
    CARD_CONCENTRATION, CARD_DECOMPOSE, CARD_DEMOLISH, CARD_DIAMOND_RING, CARD_DRUIDIC_STAFF,
    CARD_EMERALD_RING, CARD_ENDLESS_BAG_OF_GOLD,
    CARD_FIREBALL, CARD_FLAME_WALL, CARD_FORCE_OF_NATURE, CARD_FROST_BRIDGE, CARD_GOLDEN_GRAIL,
    CARD_GOLDYX_CRYSTAL_JOY, CARD_GOLDYX_WILL_FOCUS, CARD_HORN_OF_WRATH, CARD_ICE_BOLT,
    CARD_INTIMIDATE, CARD_MAGIC_TALENT,
    CARD_MARCH, CARD_MAXIMAL_EFFECT, CARD_MIND_READ, CARD_MIST_FORM,
    CARD_PEACEFUL_MOMENT, CARD_POWER_OF_CRYSTALS, CARD_PROMISE, CARD_RAGE,
    CARD_RESTORATION, CARD_RITUAL_ATTACK,
    CARD_RUBY_RING, CARD_SAPPHIRE_RING, CARD_SNOWSTORM, CARD_SONG_OF_WIND, CARD_STAMINA,
    CARD_STOUT_RESOLVE, CARD_SWIFTNESS, CARD_SWORD_OF_JUSTICE, CARD_TOME_OF_ALL_SPELLS,
    CARD_TRANQUILITY, CARD_WINGS_OF_WIND, CARD_WOUND,
};
use mk_data::enemies::{
    ENEMY_DIGGERS, ENEMY_ORC_STONETHROWERS, ENEMY_ORC_SUMMONERS, ENEMY_PROWLERS, ENEMY_SHADOW,
};
use mk_data::enemy_piles::format_enemy_token_id;
use mk_data::skills::SKILL_BRAEVALAR_NATURES_VENGEANCE;
use mk_data::units::{
    UNIT_ALTEM_GUARDIANS, UNIT_ALTEM_MAGES, UNIT_AMOTEP_FREEZERS, UNIT_MAGIC_FAMILIARS,
    UNIT_PEASANTS, UNIT_RED_CAPE_MONKS, UNIT_SHOCKTROOPS,
};
use mk_types::effect::*;
use mk_types::enums::*;
use mk_types::hex::HexCoord;
use mk_types::ids::{
    CardId, CombatInstanceId, EnemyId, EnemyTokenId, PlayerId, SourceDieId, UnitId, UnitInstanceId,
};
use mk_types::modifier::*;
use mk_types::pending::{
    ChoiceResolution, DeferredPending, EffectMode, PeacefulMomentOption,
    PendingChoice, PendingDecompose, PendingQueue,
};
use mk_types::rng::RngState;
use mk_types::state::*;

const TEST_UNKNOWN_CARD_ID: &str = "unknown_test_card";
const TEST_CALL_TO_ARMS_UNIT_ID: &str = UNIT_PEASANTS;
const TEST_COMBAT_ONLY_UNIT_ID: &str = UNIT_RED_CAPE_MONKS;
const TEST_ANY_PHASE_UNIT_ID: &str = UNIT_SHOCKTROOPS;
const TEST_FREE_RECRUIT_UNIT_ID: &str = UNIT_PEASANTS;
const TEST_ENEMY_INSTANCE_0: &str = "enemy_0";
const TEST_ENEMY_INSTANCE_1: &str = "enemy_1";
const TEST_LEVEL_4_UNIT_INSTANCE: &str = "u_l4";
const TEST_LEVEL_3_UNIT_INSTANCE: &str = "u_l3";
const TEST_RUINS_TOKEN_ID: &str = "ruins_test_0";

    /// Create a minimal GameState for testing with one player.
    fn test_state() -> GameState {
        GameState {
            phase: GamePhase::Round,
            time_of_day: TimeOfDay::Day,
            darkness_fallen: false,
            portal_closed: false,
            round: 1,
            turn_order: vec![PlayerId::from("p1")],
            current_player_index: 0,
            end_of_round_announced_by: None,
            players_with_final_turn: vec![],
            players: vec![test_player()],
            map: MapState::default(),
            combat: None,
            pvp_combat: None,
            round_phase: RoundPhase::PlayerTurns,
            available_tactics: vec![],
            removed_tactics: vec![],
            dummy_player_tactic: None,
            tactics_selection_order: vec![],
            current_tactic_selector: None,
            source: ManaSource::default(),
            offers: GameOffers::default(),
            enemy_tokens: EnemyTokenPiles::default(),
            ruins_tokens: RuinsTokenPiles::default(),
            faction_tokens: FactionTokenPiles::default(),
            decks: GameDecks::default(),
            city_level: 0,
            cities: Default::default(),
            active_modifiers: vec![],
            action_epoch: 0,
            next_instance_counter: 1,
            rng: RngState::new(42),
            wound_pile_count: None,
            scenario_id: mk_types::ids::ScenarioId::from("solo"),
            scenario_config: mk_data::scenarios::first_reconnaissance(),
            scenario_end_triggered: false,
            final_turns_remaining: None,
            game_ended: false,
            winning_player_id: None,
            pending_cooperative_assault: None,
            cooperative_assault: None,
            pending_cooperative_assault_end_turn: None,
            pending_volkare_attack: None,
            last_volkare_attack_outcome: None,
            pending_volkare_coop: None,
            last_volkare_coop_outcome: None,
            final_score_result: None,
            interactive_skill_center: Vec::new(),
            pending_source_opening_returns: Vec::new(),
            dummy_player: None,
            volkare: None,
            volkare_camp: None,
            volkare_quest: None,
            faction_leaders: Default::default(),
            pursuing_enemies: Vec::new(),
            turn_number: 0,
            night_incantation_players: Default::default(),
            magical_seals: Vec::new(),
            ghostly_attacks: None,
            pending_ghostly_attack: None,
            pending_action_upgrades: None,
            combat_garrison_fame_gained: 0,
            initial_aa_draft: None,
            hero_auction: None,
            event_buffer: Vec::new(),
            completed_combat: None,
        }
    }

    fn test_player() -> PlayerState {
        PlayerState {
            id: PlayerId::from("p1"),
            hero: Hero::Arythea,
            team: None,
            position: Some(HexCoord::new(0, 0)),
            turn_move_history: vec![],
            fame: 0,
            relic_pieces: 0,
            level: 1,
            blitz_bonus_level: 0,
            reputation: 0,
            armor: 2,
            hand_limit: 5,
            command_tokens: 1,
            hand: vec![],
            deck: vec![
                CardId::from(CARD_MARCH),
                CardId::from(CARD_SWIFTNESS),
                CardId::from(CARD_RAGE),
            ],
            discard: vec![],
            play_area: vec![],
            removed_cards: vec![],
            drafted_aa_cards: vec![],
            pending_drafted_aa_insert: false,
            units: Default::default(),
            bonds_of_loyalty_unit_instance_id: None,
            attached_banners: Default::default(),
            skills: vec![],
            skill_cooldowns: Default::default(),
            skill_flip_state: Default::default(),
            remaining_hero_skills: vec![],
            master_of_chaos_state: None,
            kept_enemy_tokens: Default::default(),
            keepable_enemy_tokens: Default::default(),
            faction_tokens: vec![],
            used_faction_tokens_this_turn: vec![],
            crystals: Crystals::default(),
            spent_crystals_this_turn: Crystals::default(),
            selected_tactic: None,
            tactic_state: Default::default(),
            pure_mana: vec![],
            used_die_ids: vec![],
            mana_draw_die_ids: vec![],
            mana_used_this_turn: vec![],
            combat_accumulator: Default::default(),
            move_points: 0,
            influence_points: 0,
            healing_points: 0,
            enemies_defeated_this_turn: 0,
            cards_played_this_turn: 0,
            wounds_healed_from_hand_this_turn: 0,
            units_healed_this_turn: vec![],
            units_attacked_or_blocked_this_turn: vec![],
            units_recruited_this_interaction: vec![],
            units_recruited_this_turn: vec![],
            spell_colors_cast_this_turn: vec![],
            spells_cast_by_color_this_turn: Default::default(),
            meditation_hand_limit_bonus: 0,
            wounds_received_this_turn: Default::default(),
            time_bending_set_aside_cards: vec![],
            mysterious_box_state: None,
            maze_entry: None,
            last_move_from: None,
            end_turn_step: EndTurnStage::Start,
            scheduled_card_effects: vec![],
            pending_incantation_crystal_rolls: 0,
            flags: PlayerFlags::empty(),
            pending: PendingQueue::new(),
        }
    }

    // ---- Atomic effects ----

    #[test]
    fn schedule_end_turn_effect_records_any_source_card() {
        let mut state = test_state();
        let mut queue = EffectQueue::new();
        queue.push(
            CardEffect::ScheduleEndTurn {
                effect: CardEndTurnEffect::OfferDeckPlacement {
                    destination: CardDeckPosition::Top,
                    requires_non_empty_deck: false,
                },
            },
            Some(CardId::from("fixture_card")),
        );

        assert!(matches!(queue.drain(&mut state, 0), DrainResult::Complete));
        assert_eq!(
            state.players[0].scheduled_card_effects,
            vec![ScheduledCardEffect {
                source_card_id: CardId::from("fixture_card"),
                effect: CardEndTurnEffect::OfferDeckPlacement {
                    destination: CardDeckPosition::Top,
                    requires_non_empty_deck: false,
                },
            }]
        );
    }

    #[test]
    fn gain_move() {
        let mut state = test_state();
        let mut queue = EffectQueue::new();
        queue.push(CardEffect::GainMove { amount: 3 }, None);
        let result = queue.drain(&mut state, 0);
        assert!(matches!(result, DrainResult::Complete));
        assert_eq!(state.players[0].move_points, 3);
    }

    #[test]
    fn gain_influence() {
        let mut state = test_state();
        let mut queue = EffectQueue::new();
        queue.push(CardEffect::GainInfluence { amount: 2 }, None);
        let result = queue.drain(&mut state, 0);
        assert!(matches!(result, DrainResult::Complete));
        assert_eq!(state.players[0].influence_points, 2);
    }

    #[test]
    fn gain_fame() {
        let mut state = test_state();
        let mut queue = EffectQueue::new();
        queue.push(CardEffect::GainFame { amount: 5 }, None);
        queue.drain(&mut state, 0);
        assert_eq!(state.players[0].fame, 5);
    }

    #[test]
    fn change_reputation_clamped() {
        let mut state = test_state();
        state.players[0].reputation = 6;
        let mut queue = EffectQueue::new();
        queue.push(CardEffect::ChangeReputation { amount: 5 }, None);
        queue.drain(&mut state, 0);
        assert_eq!(state.players[0].reputation, 7); // clamped to max

        state.players[0].reputation = -6;
        let mut queue = EffectQueue::new();
        queue.push(CardEffect::ChangeReputation { amount: -5 }, None);
        queue.drain(&mut state, 0);
        assert_eq!(state.players[0].reputation, -7); // clamped to min
    }

    #[test]
    fn draw_cards() {
        let mut state = test_state();
        let mut queue = EffectQueue::new();
        queue.push(CardEffect::DrawCards { count: 2 }, None);
        queue.drain(&mut state, 0);
        assert_eq!(state.players[0].hand.len(), 2);
        assert_eq!(state.players[0].deck.len(), 1);
        assert_eq!(state.players[0].hand[0].as_str(), CARD_MARCH);
        assert_eq!(state.players[0].hand[1].as_str(), CARD_SWIFTNESS);
    }

    #[test]
    fn draw_cards_limited_by_deck() {
        let mut state = test_state();
        let mut queue = EffectQueue::new();
        queue.push(CardEffect::DrawCards { count: 10 }, None);
        queue.drain(&mut state, 0);
        assert_eq!(state.players[0].hand.len(), 3); // only 3 in deck
        assert!(state.players[0].deck.is_empty());
    }

    #[test]
    fn gain_mana() {
        let mut state = test_state();
        let mut queue = EffectQueue::new();
        queue.push(
            CardEffect::GainMana {
                color: ManaColor::Red,
                amount: 2,
            },
            None,
        );
        queue.drain(&mut state, 0);
        assert_eq!(state.players[0].pure_mana.len(), 2);
        assert_eq!(state.players[0].pure_mana[0].color, ManaColor::Red);
    }

    #[test]
    fn gain_crystal() {
        let mut state = test_state();
        let mut queue = EffectQueue::new();
        queue.push(
            CardEffect::GainCrystal {
                color: Some(BasicManaColor::Blue),
            },
            None,
        );
        queue.drain(&mut state, 0);
        assert_eq!(state.players[0].crystals.blue, 1);
    }

    #[test]
    fn gain_crystal_overflow() {
        let mut state = test_state();
        state.players[0].crystals.blue = 3; // already at max
        let mut queue = EffectQueue::new();
        queue.push(
            CardEffect::GainCrystal {
                color: Some(BasicManaColor::Blue),
            },
            None,
        );
        queue.drain(&mut state, 0);
        assert_eq!(state.players[0].crystals.blue, 3); // unchanged
        assert_eq!(state.players[0].pure_mana.len(), 1); // got mana token instead
        assert_eq!(state.players[0].pure_mana[0].color, ManaColor::Blue);
    }

    #[test]
    fn take_wound() {
        let mut state = test_state();
        let mut queue = EffectQueue::new();
        queue.push(CardEffect::TakeWound, None);
        queue.drain(&mut state, 0);
        assert_eq!(state.players[0].hand.len(), 1);
        assert_eq!(state.players[0].hand[0].as_str(), CARD_WOUND);
    }

    #[test]
    fn gain_healing_removes_wounds() {
        let mut state = test_state();
        state.players[0].hand = vec![
            CardId::from(CARD_WOUND),
            CardId::from(CARD_MARCH),
            CardId::from(CARD_WOUND),
        ];
        let mut queue = EffectQueue::new();
        queue.push(CardEffect::GainHealing { amount: 1 }, None);
        queue.drain(&mut state, 0);
        assert_eq!(state.players[0].hand.len(), 2);
        // One wound removed, march remains, second wound remains
        assert_eq!(state.players[0].wounds_healed_from_hand_this_turn, 1);
    }

    #[test]
    fn gain_attack_requires_combat() {
        let mut state = test_state();
        let mut queue = EffectQueue::new();
        queue.push(
            CardEffect::GainAttack {
                amount: 3,
                combat_type: CombatType::Melee,
                element: Element::Physical,
            },
            None,
        );
        queue.drain(&mut state, 0);
        // No combat state, so attack should be skipped
        assert_eq!(state.players[0].combat_accumulator.attack.normal, 0);
    }

    #[test]
    fn gain_attack_in_combat() {
        let mut state = test_state();
        state.combat = Some(Box::new(CombatState {
            phase: CombatPhase::Attack,
            enemies: vec![],
            wounds_this_combat: 0,
            wounds_added_to_hand_this_combat: false,
            fame_gained: 0,
            is_at_fortified_site: false,
            units_allowed: true,
            night_mana_rules: false,
            assault_origin: None,
            combat_hex_coord: None,
            all_damage_blocked_this_phase: false,
            discard_enemies_on_failure: false,
            combat_context: CombatContext::Standard,
            cumbersome_reductions: Default::default(),
            used_defend: Default::default(),
            defend_bonuses: Default::default(),
            vampiric_armor_bonus: Default::default(),
            paid_thugs_damage_influence: Default::default(),
            damage_redirects: Default::default(),
            enemy_assignments: None,
            paid_heroes_assault_influence: false,
            declared_attack_targets: None,
            declared_attack_type: None,
            ..Default::default()
        }));

        let mut queue = EffectQueue::new();
        queue.push(
            CardEffect::GainAttack {
                amount: 4,
                combat_type: CombatType::Ranged,
                element: Element::Fire,
            },
            None,
        );
        queue.drain(&mut state, 0);
        assert_eq!(state.players[0].combat_accumulator.attack.ranged, 4);
        assert_eq!(
            state.players[0]
                .combat_accumulator
                .attack
                .ranged_elements
                .fire,
            4
        );
    }

    // ---- Structural effects ----

    #[test]
    fn compound_sequential() {
        let mut state = test_state();
        let mut queue = EffectQueue::new();
        queue.push(
            CardEffect::Compound {
                effects: vec![
                    CardEffect::GainMove { amount: 2 },
                    CardEffect::GainInfluence { amount: 3 },
                ],
            },
            None,
        );
        queue.drain(&mut state, 0);
        assert_eq!(state.players[0].move_points, 2);
        assert_eq!(state.players[0].influence_points, 3);
    }

    #[test]
    fn nested_compound() {
        let mut state = test_state();
        let mut queue = EffectQueue::new();
        queue.push(
            CardEffect::Compound {
                effects: vec![
                    CardEffect::Compound {
                        effects: vec![
                            CardEffect::GainMove { amount: 1 },
                            CardEffect::GainMove { amount: 1 },
                        ],
                    },
                    CardEffect::GainInfluence { amount: 5 },
                ],
            },
            None,
        );
        queue.drain(&mut state, 0);
        assert_eq!(state.players[0].move_points, 2);
        assert_eq!(state.players[0].influence_points, 5);
    }

    #[test]
    fn choice_auto_resolves_single_option() {
        let mut state = test_state();
        let mut queue = EffectQueue::new();
        // Only GainMove is resolvable (GainAttack needs combat)
        queue.push(
            CardEffect::Choice {
                options: vec![
                    CardEffect::GainMove { amount: 4 },
                    CardEffect::GainAttack {
                        amount: 3,
                        combat_type: CombatType::Melee,
                        element: Element::Physical,
                    },
                ],
            },
            None,
        );
        let result = queue.drain(&mut state, 0);
        assert!(matches!(result, DrainResult::Complete));
        assert_eq!(state.players[0].move_points, 4); // auto-resolved
    }

    #[test]
    fn choice_auto_resolve_emits_event() {
        let mut state = test_state();
        state.players[0].play_area.push(CardId::from(CARD_TRANQUILITY));
        let mut queue = EffectQueue::new();
        // Tranquility-like: Healing OR Draw. No wounds → only Draw is resolvable.
        queue.push(
            CardEffect::Choice {
                options: vec![
                    CardEffect::GainHealing { amount: 1 },
                    CardEffect::DrawCards { count: 1 },
                ],
            },
            Some(CardId::from(CARD_TRANQUILITY)),
        );
        queue.drain(&mut state, 0);
        assert_eq!(state.event_buffer.len(), 1);
        if let mk_types::events::GameEvent::ChoiceResolved {
            choice_index,
            card_id,
            chosen_description,
            ..
        } = &state.event_buffer[0]
        {
            assert_eq!(*choice_index, 0);
            assert_eq!(card_id.as_ref().unwrap().as_str(), CARD_TRANQUILITY);
            assert_eq!(chosen_description.as_deref(), Some("Draw 1"));
        } else {
            panic!("Expected ChoiceResolved event");
        }
    }

    #[test]
    fn choice_no_event_when_multiple_options() {
        let mut state = test_state();
        let mut queue = EffectQueue::new();
        // Both options resolvable → no auto-resolve event
        queue.push(
            CardEffect::Choice {
                options: vec![
                    CardEffect::GainMove { amount: 2 },
                    CardEffect::GainInfluence { amount: 2 },
                ],
            },
            None,
        );
        let result = queue.drain(&mut state, 0);
        assert!(matches!(result, DrainResult::NeedsChoice { .. }));
        assert!(state.event_buffer.is_empty());
    }

    #[test]
    fn choice_returns_needs_choice() {
        let mut state = test_state();
        let mut queue = EffectQueue::new();
        queue.push(
            CardEffect::Choice {
                options: vec![
                    CardEffect::GainMove { amount: 2 },
                    CardEffect::GainInfluence { amount: 3 },
                ],
            },
            None,
        );
        let result = queue.drain(&mut state, 0);
        match result {
            DrainResult::NeedsChoice {
                options,
                continuation,
                ..
            } => {
                assert_eq!(options.len(), 2);
                assert!(continuation.is_empty());
            }
            _ => panic!("Expected NeedsChoice"),
        }
        // State unchanged
        assert_eq!(state.players[0].move_points, 0);
        assert_eq!(state.players[0].influence_points, 0);
    }

    #[test]
    fn choice_in_compound_preserves_continuation() {
        let mut state = test_state();
        let mut queue = EffectQueue::new();
        queue.push(
            CardEffect::Compound {
                effects: vec![
                    CardEffect::GainMove { amount: 1 },
                    CardEffect::Choice {
                        options: vec![
                            CardEffect::GainInfluence { amount: 2 },
                            CardEffect::GainFame { amount: 3 },
                        ],
                    },
                    CardEffect::GainMove { amount: 5 }, // should be in continuation
                ],
            },
            None,
        );
        let result = queue.drain(&mut state, 0);
        // GainMove(1) applied before choice
        assert_eq!(state.players[0].move_points, 1);

        match result {
            DrainResult::NeedsChoice {
                options,
                continuation,
                ..
            } => {
                assert_eq!(options.len(), 2);
                assert_eq!(continuation.len(), 1); // GainMove(5) remains
            }
            _ => panic!("Expected NeedsChoice"),
        }
    }

    #[test]
    fn choice_resume_with_continuation() {
        let mut state = test_state();
        // Simulate: compound was interrupted by choice, player chose option
        // Now resume with chosen option + continuation
        let mut queue = EffectQueue::new();
        queue.push(CardEffect::GainInfluence { amount: 2 }, None); // chosen option
        queue.push_continuation(vec![QueuedEffect {
            effect: CardEffect::GainMove { amount: 5 },
            source_card_id: None,
        }]);

        let result = queue.drain(&mut state, 0);
        assert!(matches!(result, DrainResult::Complete));
        assert_eq!(state.players[0].influence_points, 2);
        assert_eq!(state.players[0].move_points, 5);
    }

    #[test]
    fn conditional_day() {
        let mut state = test_state();
        state.time_of_day = TimeOfDay::Day;
        let mut queue = EffectQueue::new();
        queue.push(
            CardEffect::Conditional {
                condition: EffectCondition::TimeOfDay {
                    time: TimeOfDay::Day,
                },
                then_effect: Box::new(CardEffect::GainMove { amount: 4 }),
                else_effect: Some(Box::new(CardEffect::GainMove { amount: 2 })),
            },
            None,
        );
        queue.drain(&mut state, 0);
        assert_eq!(state.players[0].move_points, 4); // day branch
    }

    #[test]
    fn conditional_night() {
        let mut state = test_state();
        state.time_of_day = TimeOfDay::Night;
        let mut queue = EffectQueue::new();
        queue.push(
            CardEffect::Conditional {
                condition: EffectCondition::TimeOfDay {
                    time: TimeOfDay::Day,
                },
                then_effect: Box::new(CardEffect::GainMove { amount: 4 }),
                else_effect: Some(Box::new(CardEffect::GainMove { amount: 2 })),
            },
            None,
        );
        queue.drain(&mut state, 0);
        assert_eq!(state.players[0].move_points, 2); // night branch (else)
    }

    #[test]
    fn scaling_per_wound_in_hand() {
        let mut state = test_state();
        state.players[0].hand = vec![
            CardId::from(CARD_WOUND),
            CardId::from(CARD_MARCH),
            CardId::from(CARD_WOUND),
            CardId::from(CARD_WOUND),
        ];
        let mut queue = EffectQueue::new();
        queue.push(
            CardEffect::Scaling {
                factor: ScalingFactor::PerWoundInHand,
                base_effect: Box::new(CardEffect::GainMove { amount: 1 }),
                bonus_per_count: Some(2),
                maximum: None,
            },
            None,
        );
        queue.drain(&mut state, 0);
        // 3 wounds * 2 per count = 6 bonus, base 1 = 7 total
        assert_eq!(state.players[0].move_points, 7);
    }

    #[test]
    fn scaling_per_crystal_color() {
        let mut state = test_state();
        state.players[0].crystals = Crystals {
            red: 2,
            blue: 0,
            green: 1,
            white: 0,
        };
        let mut queue = EffectQueue::new();
        queue.push(
            CardEffect::Scaling {
                factor: ScalingFactor::PerCrystalColor,
                base_effect: Box::new(CardEffect::GainInfluence { amount: 0 }),
                bonus_per_count: None, // default 1
                maximum: None,
            },
            None,
        );
        queue.drain(&mut state, 0);
        // 2 colors (red, green) * 1 + base 0 = 2
        assert_eq!(state.players[0].influence_points, 2);
    }

    #[test]
    fn noop_is_skipped() {
        let mut state = test_state();
        let mut queue = EffectQueue::new();
        queue.push(CardEffect::Noop, None);
        let result = queue.drain(&mut state, 0);
        assert!(matches!(result, DrainResult::Complete));
    }

    #[test]
    fn gain_crystal_no_color_needs_choice() {
        let mut state = test_state();
        let mut queue = EffectQueue::new();
        queue.push(CardEffect::GainCrystal { color: None }, None);
        let result = queue.drain(&mut state, 0);
        match result {
            DrainResult::NeedsChoice { options, .. } => {
                assert_eq!(options.len(), 4); // R, B, G, W
            }
            _ => panic!("Expected NeedsChoice for unspecified crystal color"),
        }
    }

    #[test]
    fn mind_read_offers_all_four_colors_and_maps_index_to_basic_color() {
        let mut state = test_state();
        state.players[0].crystals.red = 3;
        state.players[0].crystals.white = 3;
        let mut queue = EffectQueue::new();
        queue.push(CardEffect::MindRead { powered: false }, None);

        let result = queue.drain(&mut state, 0);
        let DrainResult::NeedsChoice { options, resolution, .. } = result else {
            panic!("Expected a choice across all 4 basic mana colors");
        };
        assert_eq!(options.len(), 4);
        state.players[0].pending.active = Some(ActivePending::Choice(PendingChoice {
            card_id: None,
            skill_id: None,
            unit_instance_id: None,
            options,
            continuation: vec![],
            movement_bonus_applied: false,
            resolution,
        }));

        // ALL_BASIC_MANA_COLORS order: [Red, Blue, Green, White]; index 2 is Green.
        resolve_pending_choice(&mut state, 0, 2).unwrap();

        assert_eq!(state.players[0].crystals.blue, 0);
        assert_eq!(state.players[0].crystals.green, 1);
    }

    #[test]
    fn mind_read_overflows_to_mana_token_when_all_crystal_colors_are_full() {
        let mut state = test_state();
        state.players[0].crystals.red = 3;
        state.players[0].crystals.blue = 3;
        state.players[0].crystals.green = 3;
        state.players[0].crystals.white = 3;
        let mut queue = EffectQueue::new();
        queue.push(CardEffect::MindRead { powered: false }, None);

        let result = queue.drain(&mut state, 0);
        let DrainResult::NeedsChoice { options, resolution, .. } = result else {
            panic!("Mind Read must offer all 4 colors even when all crystals are maxed");
        };
        assert_eq!(options.len(), 4);
        state.players[0].pending.active = Some(ActivePending::Choice(PendingChoice {
            card_id: None,
            skill_id: None,
            unit_instance_id: None,
            options,
            continuation: vec![],
            movement_bonus_applied: false,
            resolution,
        }));

        resolve_pending_choice(&mut state, 0, 0).unwrap();

        assert_eq!(
            state.players[0].crystals,
            Crystals {
                red: 3,
                blue: 3,
                green: 3,
                white: 3,
            }
        );
        assert_eq!(state.players[0].pure_mana.len(), 1);
        assert_eq!(state.players[0].pure_mana[0].color, ManaColor::Red);
    }

    #[test]
    fn mind_read_still_offers_all_four_colors_when_only_one_is_below_max() {
        let mut state = test_state();
        state.players[0].crystals.red = 3;
        state.players[0].crystals.blue = 3;
        state.players[0].crystals.green = 0;
        state.players[0].crystals.white = 3;
        let mut queue = EffectQueue::new();
        queue.push(CardEffect::MindRead { powered: true }, None);

        let DrainResult::NeedsChoice { options, resolution, .. } = queue.drain(&mut state, 0) else {
            panic!("Mind Read must offer all 4 colors even when only one is below max");
        };
        assert_eq!(options.len(), 4);
        state.players[0].pending.active = Some(ActivePending::Choice(PendingChoice {
            card_id: None,
            skill_id: None,
            unit_instance_id: None,
            options,
            continuation: vec![],
            movement_bonus_applied: false,
            resolution,
        }));

        resolve_pending_choice(&mut state, 0, 2).unwrap();

        assert_eq!(state.players[0].crystals.green, 1);
        assert_eq!(state.players[0].crystals.red, 3);
        assert_eq!(state.players[0].crystals.blue, 3);
        assert_eq!(state.players[0].crystals.white, 3);
        assert!(state.players[0].pure_mana.is_empty());
    }

    #[test]
    fn mind_read_choice_uses_all_basic_color_order_and_overflows_maxed_red() {
        let mut state = test_state();
        state.players[0].crystals.red = 3;
        let mut queue = EffectQueue::new();
        queue.push(CardEffect::MindRead { powered: false }, None);
        let DrainResult::NeedsChoice { options, continuation, resolution } = queue.drain(&mut state, 0) else {
            panic!("Mind Read should offer a choice");
        };
        assert_eq!(options.len(), 4);
        state.players[0].pending.active = Some(ActivePending::Choice(PendingChoice {
            card_id: None,
            skill_id: None,
            unit_instance_id: None,
            options,
            continuation: continuation
                .into_iter()
                .map(|q| ContinuationEntry { effect: q.effect, source_card_id: q.source_card_id })
                .collect(),
            movement_bonus_applied: false,
            resolution,
        }));
        resolve_pending_choice(&mut state, 0, 0).unwrap();
        assert_eq!(state.players[0].crystals.red, 3);
        assert_eq!(state.players[0].pure_mana.len(), 1);
        assert_eq!(state.players[0].pure_mana[0].color, ManaColor::Red);
    }

    #[test]
    fn mind_read_last_color_and_continuation() {
        let mut state = test_state();
        state.players[0].crystals.red = 3;
        let mut queue = EffectQueue::new();
        queue.push(CardEffect::MindRead { powered: true }, None);
        queue.push(CardEffect::GainMove { amount: 2 }, None);
        let DrainResult::NeedsChoice { options, continuation, resolution } = queue.drain(&mut state, 0) else {
            panic!("Mind Read should offer a choice");
        };
        assert_eq!(options.len(), 4);
        state.players[0].pending.active = Some(ActivePending::Choice(PendingChoice {
            card_id: None,
            skill_id: None,
            unit_instance_id: None,
            options,
            continuation: continuation
                .into_iter()
                .map(|q| ContinuationEntry { effect: q.effect, source_card_id: q.source_card_id })
                .collect(),
            movement_bonus_applied: false,
            resolution,
        }));
        resolve_pending_choice(&mut state, 0, 3).unwrap();
        assert_eq!(state.players[0].crystals.white, 1);
        assert_eq!(state.players[0].move_points, 2);
        assert!(state.players[0].pure_mana.is_empty());
    }

    #[test]
    fn mana_radiance_offers_all_four_colors_even_without_crystals() {
        let mut state = test_state();
        let mut queue = EffectQueue::new();
        queue.push(CardEffect::ManaMeltdown { powered: true }, None);

        let result = queue.drain(&mut state, 0);
        let DrainResult::NeedsChoice { options, resolution, .. } = result else {
            panic!("Expected all 4 basic color choices even with 0 crystals");
        };
        assert_eq!(options.len(), 4);
        assert!(matches!(
            &resolution,
            ChoiceResolution::ManaMeltdownColorSelect { available_colors }
                if available_colors == &ALL_BASIC_MANA_COLORS.to_vec()
        ));
        state.players[0].pending.active = Some(ActivePending::Choice(PendingChoice {
            card_id: None,
            skill_id: None,
            unit_instance_id: None,
            options,
            continuation: vec![],
            movement_bonus_applied: false,
            resolution,
        }));

        resolve_pending_choice(&mut state, 0, 0).unwrap();

        assert!(state.players[0].hand.is_empty());
        assert_eq!(state.players[0].crystals.red, 2);
        assert_eq!(state.players[0].crystals.blue, 0);
        assert_eq!(state.players[0].crystals.green, 0);
        assert_eq!(state.players[0].crystals.white, 0);
    }

    #[test]
    fn mana_radiance_takes_pre_gain_wounds_and_overflows_at_cap_three() {
        let mut state = test_state();
        state.players[0].crystals.red = 3;
        let mut queue = EffectQueue::new();
        queue.push(CardEffect::ManaMeltdown { powered: true }, None);

        let result = queue.drain(&mut state, 0);
        let DrainResult::NeedsChoice { options, resolution, .. } = result else {
            panic!("Expected all 4 basic color choices");
        };
        assert_eq!(options.len(), 4);
        state.players[0].pending.active = Some(ActivePending::Choice(PendingChoice {
            card_id: None,
            skill_id: None,
            unit_instance_id: None,
            options,
            continuation: vec![],
            movement_bonus_applied: false,
            resolution,
        }));

        resolve_pending_choice(&mut state, 0, 0).unwrap();

        assert_eq!(state.players[0].hand.len(), 3);
        assert_eq!(state.players[0].crystals.red, 3);
        assert_eq!(state.players[0].crystals.blue, 0);
        assert_eq!(state.players[0].crystals.green, 0);
        assert_eq!(state.players[0].crystals.white, 0);
        assert_eq!(state.players[0].pure_mana.len(), 2);
        assert!(state.players[0].pure_mana.iter().all(|t| t.color == ManaColor::Red));
    }

    #[test]
    fn mana_radiance_choice_applies_to_the_selected_color() {
        let mut state = test_state();
        state.players[0].crystals.blue = 1;
        state.players[0].crystals.green = 3;
        let mut queue = EffectQueue::new();
        queue.push(CardEffect::ManaMeltdown { powered: true }, None);

        let result = queue.drain(&mut state, 0);
        let DrainResult::NeedsChoice { options, resolution, .. } = result else {
            panic!("Expected all 4 basic color choices");
        };
        assert_eq!(options.len(), 4);
        state.players[0].pending.active = Some(ActivePending::Choice(PendingChoice {
            card_id: None,
            skill_id: None,
            unit_instance_id: None,
            options,
            continuation: vec![],
            movement_bonus_applied: false,
            resolution,
        }));

        // Index 2 is Green in ALL_BASIC_MANA_COLORS [Red, Blue, Green, White].
        resolve_pending_choice(&mut state, 0, 2).unwrap();

        assert_eq!(state.players[0].hand.len(), 3);
        assert_eq!(state.players[0].crystals.blue, 1);
        assert_eq!(state.players[0].crystals.green, 3);
        assert_eq!(state.players[0].crystals.red, 0);
        assert_eq!(state.players[0].crystals.white, 0);
        assert_eq!(state.players[0].pure_mana.len(), 2);
        assert!(state.players[0].pure_mana.iter().all(|t| t.color == ManaColor::Green));
    }

    #[test]
    fn non_enemy_spell_wound_ignores_veil_honors_cloak_and_triggers_combat_knockout_and_rush() {
        use mk_types::ids::ModifierId;

        // 1. Veil of Mist (WOUND_IMMUNITY_ACTIVE) is NOT consumed and does NOT block spell wound.
        let mut state = test_state();
        state.wound_pile_count = Some(5);
        state.players[0].flags.insert(PlayerFlags::WOUND_IMMUNITY_ACTIVE);
        super::apply_non_enemy_spell_wound(&mut state, 0, 1, true, None);
        assert!(
            state.players[0].flags.contains(PlayerFlags::WOUND_IMMUNITY_ACTIVE),
            "Veil of Mist must not be consumed by non-enemy spell wound"
        );
        assert_eq!(state.players[0].hand.iter().filter(|c| c.as_str() == CARD_WOUND).count(), 1);
        assert_eq!(state.players[0].wounds_received_this_turn.hand, 1);
        assert_eq!(state.wound_pile_count, Some(4));

        // 2. Cloak of Shielding (IgnoreNextWound) IS consumed in active combat and blocks 1 wound.
        let pid = state.players[0].id.clone();
        state.turn_order = vec![pid.clone()];
        state.current_player_index = 0;
        state.combat = Some(Box::new(CombatState::default()));
        state.active_modifiers.push(ActiveModifier {
            id: ModifierId::from("cloak_mod"),
            source: ModifierSource::Skill {
                skill_id: SkillId::from("cloak"),
                player_id: pid.clone(),
            },
            duration: ModifierDuration::Combat,
            scope: ModifierScope::SelfScope,
            effect: ModifierEffect::IgnoreNextWound,
            created_at_round: 1,
            created_by_player_id: pid.clone(),
        });
        super::apply_non_enemy_spell_wound(&mut state, 0, 2, true, None);
        assert!(
            !state.active_modifiers.iter().any(|m| matches!(m.effect, ModifierEffect::IgnoreNextWound)),
            "Cloak of Shielding must be consumed"
        );
        assert_eq!(state.players[0].hand.iter().filter(|c| c.as_str() == CARD_WOUND).count(), 2);
        assert_eq!(state.wound_pile_count, Some(3));

        // 3. PvE combat knockout discards non-wounds BEFORE Rush draws and checkpoints undo.
        let mut pve = combat_state();
        pve.turn_order = vec![pve.players[0].id.clone()];
        pve.current_player_index = 0;
        pve.players[0].hand = vec![CardId::from(CARD_MARCH), CardId::from(CARD_SWIFTNESS)];
        pve.players[0].deck = vec![CardId::from(CARD_RAGE)];
        let mut queue = EffectQueue::new();
        queue.push(CardEffect::RushOfAdrenaline { mode: EffectMode::Basic }, None);
        queue.drain(&mut pve, 0);
        let mut undo = UndoStack::new();
        undo.save(&pve);
        let limit = crate::combat_resolution::printed_hand_limit(&pve.players[0]);
        super::apply_non_enemy_spell_wound(&mut pve, 0, limit, true, Some(&mut undo));
        assert!(pve.players[0].flags.contains(PlayerFlags::KNOCKED_OUT));
        assert!(pve.players[0].discard.iter().any(|c| c.as_str() == CARD_MARCH));
        assert!(pve.players[0].discard.iter().any(|c| c.as_str() == CARD_SWIFTNESS));
        assert!(
            pve.players[0].hand.iter().any(|c| c.as_str() == CARD_RAGE),
            "Rush of Adrenaline must draw after Knockout discard without re-discarding"
        );
        assert!(!undo.can_undo(), "newly-triggered Knockout must checkpoint undo");
        assert_eq!(
            pve.combat
                .as_ref()
                .unwrap()
                .wounds_to_hand_by_player
                .get(&pve.players[0].id)
                .copied(),
            Some(limit)
        );
        assert_eq!(pve.combat.as_ref().unwrap().wounds_this_combat, limit);

        // 4. PvP combat knockout discards non-wounds, sets KNOCKED_OUT, checkpoints undo.
        let mut pvp_state = crate::setup::create_two_player_game(42, Hero::Arythea, Hero::Tovak);
        pvp_state.round_phase = RoundPhase::PlayerTurns;
        pvp_state.players[1].hand = vec![CardId::from(CARD_MARCH)];
        let pvp_p1_id = pvp_state.players[1].id.clone();
        let combat_hex = pvp_state.players[1].position.unwrap();
        crate::pvp::enter_pvp_combat(&mut pvp_state, 0, 1, combat_hex, None, false);
        let mut pvp_undo = UndoStack::new();
        pvp_undo.save(&pvp_state);
        let def_limit = crate::combat_resolution::printed_hand_limit(&pvp_state.players[1]);
        super::apply_non_enemy_spell_wound(&mut pvp_state, 1, def_limit, true, Some(&mut pvp_undo));
        assert!(pvp_state.players[1].flags.contains(PlayerFlags::KNOCKED_OUT));
        assert!(pvp_state.players[1].discard.iter().any(|c| c.as_str() == CARD_MARCH));
        assert!(!pvp_undo.can_undo(), "PvP Knockout must checkpoint undo");
        assert_eq!(
            pvp_state
                .pvp_combat
                .as_ref()
                .unwrap()
                .wounds_to_hand_by_player
                .get(&pvp_p1_id)
                .copied(),
            Some(def_limit)
        );
    }

    #[test]
    fn mana_radiance_coop_combat_scopes_wounds_cloak_and_shared_total() {
        use mk_data::scenarios::{full_conquest_3p, SCENARIO_FULL_CONQUEST_3P};
        use mk_types::ids::ModifierId;

        let mut state = crate::setup::create_multiplayer_game(
            42,
            &[Hero::Arythea, Hero::Tovak, Hero::Goldyx],
            full_conquest_3p(),
            SCENARIO_FULL_CONQUEST_3P,
        );
        state.round_phase = RoundPhase::PlayerTurns;
        state.turn_order = vec![
            state.players[0].id.clone(),
            state.players[1].id.clone(),
            state.players[2].id.clone(),
        ];
        state.current_player_index = 0;

        let p0_id = state.players[0].id.clone();
        let p1_id = state.players[1].id.clone();
        let p2_id = state.players[2].id.clone();

        // P0 (active turn owner) and P2 are in cooperative combat; P1 is NOT participating.
        let mut combat = CombatState::default();
        combat.cooperative_participants = vec![p0_id.clone(), p2_id.clone()];
        combat.active_cooperative_participant_idx = Some(0);
        state.combat = Some(Box::new(combat));

        for idx in 0..3 {
            state.players[idx].hand.clear();
            state.players[idx].crystals = Crystals::default();
        }
        state.players[0].crystals.red = 1;
        state.players[1].crystals.red = 2;
        state.players[2].crystals.red = 2;

        // Give Cloak of Shielding (IgnoreNextWound) to both non-participant P1 and coop teammate P2.
        for (mod_name, pid) in [("cloak_p1", &p1_id), ("cloak_p2", &p2_id)] {
            state.active_modifiers.push(ActiveModifier {
                id: ModifierId::from(mod_name),
                source: ModifierSource::Skill {
                    skill_id: SkillId::from("cloak"),
                    player_id: pid.clone(),
                },
                duration: ModifierDuration::Combat,
                scope: ModifierScope::SelfScope,
                effect: ModifierEffect::IgnoreNextWound,
                created_at_round: 1,
                created_by_player_id: pid.clone(),
            });
        }

        super::spells::resolve_mana_radiance(&mut state, 0, BasicManaColor::Red, None);

        // P0 (active turn owner): 1 wound, counted in both per-player map and shared total.
        assert_eq!(state.players[0].hand.iter().filter(|c| c.as_str() == CARD_WOUND).count(), 1);
        // P1 (non-participant): 2 wounds, Cloak NOT consumed, NOT tracked in combat.
        assert_eq!(state.players[1].hand.iter().filter(|c| c.as_str() == CARD_WOUND).count(), 2);
        assert!(
            state.active_modifiers.iter().any(|m| m.id.as_str() == "cloak_p1"),
            "non-participant Cloak must not be consumed"
        );
        // P2 (inactive coop participant): Cloak consumed (2 -> 1 wound), tracked per-player,
        // NOT added to active turn owner's shared `combat.wounds_this_combat`.
        assert_eq!(state.players[2].hand.iter().filter(|c| c.as_str() == CARD_WOUND).count(), 1);
        assert!(
            !state.active_modifiers.iter().any(|m| m.id.as_str() == "cloak_p2"),
            "coop participant Cloak must be consumed"
        );

        let combat = state.combat.as_ref().unwrap();
        assert_eq!(combat.wounds_to_hand_by_player.get(&p0_id).copied(), Some(1));
        assert_eq!(combat.wounds_to_hand_by_player.get(&p1_id), None);
        assert_eq!(combat.wounds_to_hand_by_player.get(&p2_id).copied(), Some(1));
        assert_eq!(
            combat.wounds_this_combat, 1,
            "shared combat.wounds_this_combat must only count the active turn owner's wounds"
        );
    }

    #[test]
    fn empty_queue_completes() {
        let mut state = test_state();
        let mut queue = EffectQueue::new();
        let result = queue.drain(&mut state, 0);
        assert!(matches!(result, DrainResult::Complete));
    }

    // ---- Multi-step / cost effect handlers ----

    #[test]
    fn convert_mana_to_crystal_no_tokens_skips() {
        let mut state = test_state();
        assert!(state.players[0].pure_mana.is_empty());
        let mut queue = EffectQueue::new();
        queue.push(CardEffect::ConvertManaToCrystal, None);
        let result = queue.drain(&mut state, 0);
        assert!(matches!(result, DrainResult::Complete));
        assert_eq!(state.players[0].crystals.red, 0);
    }

    #[test]
    fn convert_mana_to_crystal_single_color_auto_crystallizes() {
        let mut state = test_state();
        state.players[0].pure_mana.push(ManaToken {
            color: ManaColor::Red,
            source: ManaTokenSource::Effect,
            cannot_power_spells: false,
        });
        let mut queue = EffectQueue::new();
        queue.push(CardEffect::ConvertManaToCrystal, None);
        let result = queue.drain(&mut state, 0);
        assert!(matches!(result, DrainResult::Complete));
        assert_eq!(state.players[0].crystals.red, 1);
        assert!(state.players[0].pure_mana.is_empty()); // token consumed
    }

    #[test]
    fn convert_mana_to_crystal_multiple_colors_needs_choice() {
        let mut state = test_state();
        state.players[0].pure_mana.push(ManaToken {
            color: ManaColor::Red,
            source: ManaTokenSource::Effect,
            cannot_power_spells: false,
        });
        state.players[0].pure_mana.push(ManaToken {
            color: ManaColor::Blue,
            source: ManaTokenSource::Effect,
            cannot_power_spells: false,
        });
        let mut queue = EffectQueue::new();
        queue.push(CardEffect::ConvertManaToCrystal, None);
        let result = queue.drain(&mut state, 0);
        match result {
            DrainResult::NeedsChoice { options, .. } => {
                assert_eq!(options.len(), 2); // red and blue
            }
            _ => panic!("Expected NeedsChoice for multi-color crystallize"),
        }
    }

    #[test]
    fn convert_mana_gold_token_crystallizes_any_basic_color_by_day() {
        let mut state = test_state();
        state.players[0].pure_mana.push(make_mana_token(ManaColor::Gold));
        let mut queue = EffectQueue::new();
        queue.push(CardEffect::ConvertManaToCrystal, None);
        match queue.drain(&mut state, 0) {
            DrainResult::NeedsChoice { options, resolution, .. } => {
                // Mana S5: gold can become a crystal of any basic color during the day.
                let colors: Vec<_> = options
                    .iter()
                    .map(|option| match option {
                        CardEffect::GainCrystal { color: Some(color) } => *color,
                        other => panic!("unexpected option {other:?}"),
                    })
                    .collect();
                assert_eq!(colors, ALL_BASIC_MANA_COLORS.to_vec());
                assert!(matches!(resolution, ChoiceResolution::CrystallizeConsume));
            }
            other => panic!("Expected NeedsChoice, got {other:?}"),
        }
    }

    #[test]
    fn convert_mana_gold_token_not_crystallizable_at_night() {
        let mut state = test_state();
        state.time_of_day = TimeOfDay::Night;
        state.players[0].pure_mana.push(make_mana_token(ManaColor::Gold));
        assert!(!is_resolvable(&state, 0, &CardEffect::ConvertManaToCrystal));
        let mut queue = EffectQueue::new();
        queue.push(CardEffect::ConvertManaToCrystal, None);
        assert!(matches!(queue.drain(&mut state, 0), DrainResult::Complete));
        assert_eq!(state.players[0].pure_mana.len(), 1);
        assert_eq!(state.players[0].crystals, Crystals::default());
    }

    #[test]
    fn crystallize_from_source_die() {
        let mut state = test_state();
        // No tokens, but a red die is available
        assert!(state.players[0].pure_mana.is_empty());
        state.source.dice.push(SourceDie {
            id: SourceDieId::from("die_red"),
            color: ManaColor::Red,
            is_depleted: false,
            taken_by_player_id: None,
        });
        let mut queue = EffectQueue::new();
        queue.push(CardEffect::ConvertManaToCrystal, None);
        let result = queue.drain(&mut state, 0);
        assert!(matches!(result, DrainResult::Complete));
        assert_eq!(state.players[0].crystals.red, 1);
        // Die should be taken
        assert!(state.source.dice[0].taken_by_player_id.is_some());
        // USED_MANA_FROM_SOURCE flag should be set
        assert!(state.players[0].flags.contains(PlayerFlags::USED_MANA_FROM_SOURCE));
    }

    #[test]
    fn crystallize_prefers_token_over_die() {
        let mut state = test_state();
        // Red token + red die
        state.players[0].pure_mana.push(ManaToken {
            color: ManaColor::Red,
            source: ManaTokenSource::Effect,
            cannot_power_spells: false,
        });
        state.source.dice.push(SourceDie {
            id: SourceDieId::from("die_red"),
            color: ManaColor::Red,
            is_depleted: false,
            taken_by_player_id: None,
        });
        let mut queue = EffectQueue::new();
        queue.push(CardEffect::ConvertManaToCrystal, None);
        let result = queue.drain(&mut state, 0);
        assert!(matches!(result, DrainResult::Complete));
        assert_eq!(state.players[0].crystals.red, 1);
        // Token consumed
        assert!(state.players[0].pure_mana.is_empty());
        // Die untouched
        assert!(state.source.dice[0].taken_by_player_id.is_none());
        // Flag NOT set
        assert!(!state.players[0].flags.contains(PlayerFlags::USED_MANA_FROM_SOURCE));
    }

    #[test]
    fn crystallize_die_plus_token_different_colors() {
        let mut state = test_state();
        // Red token + blue die → choice with 2 options
        state.players[0].pure_mana.push(ManaToken {
            color: ManaColor::Red,
            source: ManaTokenSource::Effect,
            cannot_power_spells: false,
        });
        state.source.dice.push(SourceDie {
            id: SourceDieId::from("die_blue"),
            color: ManaColor::Blue,
            is_depleted: false,
            taken_by_player_id: None,
        });
        let mut queue = EffectQueue::new();
        queue.push(CardEffect::ConvertManaToCrystal, None);
        let result = queue.drain(&mut state, 0);
        match result {
            DrainResult::NeedsChoice { options, .. } => {
                assert_eq!(options.len(), 2);
            }
            _ => panic!("Expected NeedsChoice for token+die different colors"),
        }
    }

    #[test]
    fn crystallize_used_source_flag_blocks_die() {
        let mut state = test_state();
        // No tokens, red die available, but USED_MANA_FROM_SOURCE is set
        state.players[0].flags.insert(PlayerFlags::USED_MANA_FROM_SOURCE);
        state.source.dice.push(SourceDie {
            id: SourceDieId::from("die_red"),
            color: ManaColor::Red,
            is_depleted: false,
            taken_by_player_id: None,
        });
        let mut queue = EffectQueue::new();
        queue.push(CardEffect::ConvertManaToCrystal, None);
        let result = queue.drain(&mut state, 0);
        assert!(matches!(result, DrainResult::Complete)); // Skipped
        assert_eq!(state.players[0].crystals.red, 0);
    }

    #[test]
    fn crystallize_gold_die_by_day_becomes_chosen_crystal() {
        let mut state = test_state();
        state.source.dice.push(SourceDie {
            id: SourceDieId::from("die_gold"),
            color: ManaColor::Gold,
            is_depleted: false,
            taken_by_player_id: None,
        });
        let mut queue = EffectQueue::new();
        queue.push(CardEffect::ConvertManaToCrystal, None);
        let DrainResult::NeedsChoice { options, resolution, .. } = queue.drain(&mut state, 0)
        else {
            panic!("Expected a crystal color choice for a gold die");
        };
        assert_eq!(options.len(), 4);
        let red_index = options
            .iter()
            .position(|o| matches!(o, CardEffect::GainCrystal { color: Some(BasicManaColor::Red) }))
            .expect("red crystal option");
        state.players[0].pending.active = Some(ActivePending::Choice(PendingChoice {
            card_id: None,
            skill_id: None,
            unit_instance_id: None,
            options,
            continuation: Vec::new(),
            movement_bonus_applied: false,
            resolution,
        }));
        resolve_pending_choice(&mut state, 0, red_index).unwrap();
        // Mana S5: take a gold die by day and Crystallize it into a red crystal.
        assert_eq!(state.players[0].crystals.red, 1);
        assert!(state.source.dice[0].taken_by_player_id.is_some());
    }

    #[test]
    fn is_resolvable_crystallize_with_die() {
        let mut state = test_state();
        // No tokens, but a red die is available
        state.source.dice.push(SourceDie {
            id: SourceDieId::from("die_red"),
            color: ManaColor::Red,
            is_depleted: false,
            taken_by_player_id: None,
        });
        assert!(super::conditions::is_resolvable(&state, 0, &CardEffect::ConvertManaToCrystal));
    }

    #[test]
    fn is_resolvable_crystallize_blocked_by_flag() {
        let mut state = test_state();
        // No tokens, red die available, but flag is set
        state.players[0].flags.insert(PlayerFlags::USED_MANA_FROM_SOURCE);
        state.source.dice.push(SourceDie {
            id: SourceDieId::from("die_red"),
            color: ManaColor::Red,
            is_depleted: false,
            taken_by_player_id: None,
        });
        assert!(!super::conditions::is_resolvable(&state, 0, &CardEffect::ConvertManaToCrystal));
    }

    #[test]
    fn card_boost_no_eligible_cards_skips() {
        let mut state = test_state();
        // Hand empty → no eligible cards → skip
        state.players[0].hand.clear();
        let mut queue = EffectQueue::new();
        queue.push(CardEffect::CardBoost { bonus: 2 }, None);
        let result = queue.drain(&mut state, 0);
        assert!(matches!(result, DrainResult::Complete));
    }

    #[test]
    fn card_boost_only_wounds_skips() {
        let mut state = test_state();
        state.players[0].hand = vec![CardId::from(CARD_WOUND), CardId::from(CARD_WOUND)];
        let mut queue = EffectQueue::new();
        queue.push(CardEffect::CardBoost { bonus: 2 }, None);
        let result = queue.drain(&mut state, 0);
        assert!(matches!(result, DrainResult::Complete));
    }

    #[test]
    fn card_boost_single_eligible_auto_selects() {
        let mut state = test_state();
        state.players[0].hand = vec![CardId::from(CARD_MARCH)];
        let mut queue = EffectQueue::new();
        queue.push(CardEffect::CardBoost { bonus: 2 }, None);
        let result = queue.drain(&mut state, 0);
        assert!(matches!(result, DrainResult::Complete));
        // march moved from hand to play_area
        assert!(state.players[0].hand.is_empty());
        assert_eq!(state.players[0].play_area.len(), 1);
        assert_eq!(state.players[0].play_area[0].as_str(), CARD_MARCH);
        // march powered_effect is GainMove{4}, boosted by 2 → GainMove{6}
        assert_eq!(state.players[0].move_points, 6);
    }

    #[test]
    fn card_boost_multiple_eligible_returns_choice() {
        let mut state = test_state();
        state.players[0].hand = vec![CardId::from(CARD_MARCH), CardId::from(CARD_RAGE)];
        let mut queue = EffectQueue::new();
        queue.push(CardEffect::CardBoost { bonus: 1 }, None);
        let result = queue.drain(&mut state, 0);
        match result {
            DrainResult::NeedsChoice {
                options,
                resolution,
                ..
            } => {
                assert_eq!(options.len(), 2);
                assert!(matches!(options[0], CardEffect::GainMove { amount: 5 }));
                assert!(matches!(
                    options[1],
                    CardEffect::GainAttack {
                        amount: 5,
                        combat_type: CombatType::Melee,
                        element: Element::Physical,
                    }
                ));
                assert!(matches!(resolution, ChoiceResolution::BoostTarget { .. }));
            }
            _ => panic!("Expected NeedsChoice for multi-eligible card boost"),
        }
        // Hand unchanged until choice is resolved
        assert_eq!(state.players[0].hand.len(), 2);
    }

    #[test]
    fn mana_draw_powered_offers_color_choice() {
        let mut state = test_state();
        // Add an available (not taken, not depleted) source die
        state.source.dice.push(SourceDie {
            id: SourceDieId::from("die_1"),
            color: ManaColor::Gold,
            is_depleted: false,
            taken_by_player_id: None,
        });
        let mut queue = EffectQueue::new();
        queue.push(
            CardEffect::ManaDrawPowered {
                dice_count: 1,
                tokens_per_die: 2,
            },
            None,
        );
        let result = queue.drain(&mut state, 0);
        match result {
            DrainResult::NeedsChoice {
                options,
                resolution,
                ..
            } => {
                // Any basic color or black, never gold (Mana Draw S6); 2 tokens each.
                let colors: Vec<ManaColor> = options
                    .iter()
                    .map(|opt| match opt {
                        CardEffect::GainMana { color, amount } => {
                            assert_eq!(*amount, 2);
                            *color
                        }
                        _ => panic!("Expected GainMana options"),
                    })
                    .collect();
                assert_eq!(
                    colors,
                    vec![
                        ManaColor::Red,
                        ManaColor::Blue,
                        ManaColor::Green,
                        ManaColor::White,
                        ManaColor::Black,
                    ]
                );
                // Resolution should be ManaDrawTakeDie
                assert!(matches!(
                    resolution,
                    ChoiceResolution::ManaDrawTakeDie { .. }
                ));
            }
            _ => panic!("Expected NeedsChoice for mana draw powered"),
        }
    }

    #[test]
    fn mana_draw_powered_no_dice_skips() {
        let mut state = test_state();
        // No dice in source → should skip
        let mut queue = EffectQueue::new();
        queue.push(
            CardEffect::ManaDrawPowered {
                dice_count: 1,
                tokens_per_die: 2,
            },
            None,
        );
        let result = queue.drain(&mut state, 0);
        assert!(matches!(result, DrainResult::Complete)); // Skipped, nothing to do
    }

    #[test]
    fn apply_modifier_rule_adds_rule_override() {
        let mut state = test_state();
        let mut queue = EffectQueue::new();
        queue.push(
            CardEffect::ApplyModifier {
                effect: ModifierEffect::RuleOverride {
                    rule: RuleOverride::ExtraSourceDie,
                },
                duration: ModifierDuration::Turn,
                scope: ModifierScope::SelfScope,
            },
            None,
        );
        let result = queue.drain(&mut state, 0);
        assert!(matches!(result, DrainResult::Complete));
        assert_eq!(state.active_modifiers.len(), 1);
        match &state.active_modifiers[0].effect {
            ModifierEffect::RuleOverride { rule } => {
                assert_eq!(*rule, RuleOverride::ExtraSourceDie);
            }
            other => panic!("Expected RuleOverride, got {:?}", other),
        }
        assert_eq!(state.active_modifiers[0].duration, ModifierDuration::Turn);
    }

    #[test]
    fn apply_modifier_terrain_cost() {
        let mut state = test_state();
        // Put a card in play area so source tracking works
        state.players[0]
            .play_area
            .push(CardId::from(CARD_FROST_BRIDGE));
        let mut queue = EffectQueue::new();
        queue.push(
            CardEffect::ApplyModifier {
                effect: ModifierEffect::TerrainCost {
                    terrain: TerrainOrAll::Specific(Terrain::Swamp),
                    amount: 0,
                    minimum: 0,
                    replace_cost: Some(1),
                    coordinate: None,
                },
                duration: ModifierDuration::Turn,
                scope: ModifierScope::SelfScope,
            },
            None,
        );
        let result = queue.drain(&mut state, 0);
        assert!(matches!(result, DrainResult::Complete));
        assert_eq!(state.active_modifiers.len(), 1);
        match &state.active_modifiers[0].effect {
            ModifierEffect::TerrainCost {
                terrain,
                replace_cost,
                ..
            } => {
                assert_eq!(*terrain, TerrainOrAll::Specific(Terrain::Swamp));
                assert_eq!(*replace_cost, Some(1));
            }
            other => panic!("Expected TerrainCost, got {:?}", other),
        }
        // Source should be the card on top of play area
        match &state.active_modifiers[0].source {
            ModifierSource::Card { card_id, .. } => {
                assert_eq!(card_id.as_ref(), CARD_FROST_BRIDGE);
            }
            other => panic!("Expected Card source, got {:?}", other),
        }
    }

    #[test]
    fn apply_modifier_combat_duration() {
        let mut state = test_state();
        let mut queue = EffectQueue::new();
        queue.push(
            CardEffect::ApplyModifier {
                effect: ModifierEffect::UnitCombatBonus {
                    attack_bonus: 2,
                    block_bonus: 2,
                },
                duration: ModifierDuration::Combat,
                scope: ModifierScope::AllUnits,
            },
            None,
        );
        let result = queue.drain(&mut state, 0);
        assert!(matches!(result, DrainResult::Complete));
        assert_eq!(state.active_modifiers.len(), 1);
        assert_eq!(
            state.active_modifiers[0].duration,
            ModifierDuration::Combat
        );
        match &state.active_modifiers[0].scope {
            ModifierScope::AllUnits => {}
            other => panic!("Expected AllUnits scope, got {:?}", other),
        }
    }

    #[test]
    fn discard_cost_with_no_cards_skips() {
        let mut state = test_state();
        state.players[0].hand.clear(); // no cards to discard
        let mut queue = EffectQueue::new();
        queue.push(
            CardEffect::DiscardCost {
                count: 1,
                filter_wounds: true,
                wounds_only: false,
                then_effect: Box::new(CardEffect::GainMove { amount: 3 }),
            },
            None,
        );
        let result = queue.drain(&mut state, 0);
        assert!(matches!(result, DrainResult::Complete));
        assert_eq!(state.players[0].move_points, 0); // nothing happened
    }

    #[test]
    fn discard_cost_auto_discards_single_eligible() {
        let mut state = test_state();
        // Only 1 eligible card → auto-discard, then_effect resolves immediately
        state.players[0].hand = vec![CardId::from(CARD_MARCH)];
        let mut queue = EffectQueue::new();
        queue.push(
            CardEffect::DiscardCost {
                count: 1,
                filter_wounds: false,
                wounds_only: false,
                then_effect: Box::new(CardEffect::GainMove { amount: 3 }),
            },
            None,
        );
        let result = queue.drain(&mut state, 0);
        assert!(matches!(result, DrainResult::Complete));
        assert_eq!(state.players[0].hand.len(), 0); // discarded the only card
        assert_eq!(state.players[0].discard.len(), 1);
        assert!(state.players[0]
            .flags
            .contains(PlayerFlags::DISCARDED_CARD_THIS_TURN));
        assert_eq!(state.players[0].move_points, 3); // then_effect resolved
    }

    #[test]
    fn discard_cost_multiple_eligible_returns_choice() {
        let mut state = test_state();
        // 2 eligible cards → NeedsChoice (player picks which to discard)
        state.players[0].hand = vec![CardId::from(CARD_MARCH), CardId::from(CARD_RAGE)];
        let mut queue = EffectQueue::new();
        queue.push(
            CardEffect::DiscardCost {
                count: 1,
                filter_wounds: false,
                wounds_only: false,
                then_effect: Box::new(CardEffect::GainMove { amount: 3 }),
            },
            None,
        );
        let result = queue.drain(&mut state, 0);
        match result {
            DrainResult::NeedsChoice {
                options,
                resolution,
                ..
            } => {
                assert_eq!(options.len(), 2); // one option per eligible card
                                              // Each option is the then_effect
                for opt in &options {
                    assert!(matches!(opt, CardEffect::GainMove { amount: 3 }));
                }
                // Resolution should be DiscardThenContinue
                assert!(matches!(
                    resolution,
                    ChoiceResolution::DiscardThenContinue { .. }
                ));
            }
            _ => panic!("Expected NeedsChoice for multi-eligible discard"),
        }
        // Hand unchanged — no discard until player chooses
        assert_eq!(state.players[0].hand.len(), 2);
    }

    #[test]
    fn discard_cost_filter_wounds_skips_wounds() {
        let mut state = test_state();
        // Only wound cards in hand — can't discard if filter_wounds
        state.players[0].hand = vec![CardId::from(CARD_WOUND), CardId::from(CARD_WOUND)];
        let mut queue = EffectQueue::new();
        queue.push(
            CardEffect::DiscardCost {
                count: 1,
                filter_wounds: true,
                wounds_only: false,
                then_effect: Box::new(CardEffect::GainMove { amount: 3 }),
            },
            None,
        );
        let result = queue.drain(&mut state, 0);
        assert!(matches!(result, DrainResult::Complete));
        assert_eq!(state.players[0].hand.len(), 2); // no discard
        assert_eq!(state.players[0].move_points, 0); // nothing happened
    }

    #[test]
    fn discard_cost_auto_discard_then_inner_choice() {
        let mut state = test_state();
        // 1 non-wound + 1 wound (filter_wounds=true) → 1 eligible → auto-discard
        // then_effect is a Choice → NeedsChoice for the inner choice
        state.players[0].hand = vec![CardId::from(CARD_MARCH), CardId::from(CARD_WOUND)];
        let mut queue = EffectQueue::new();
        queue.push(
            CardEffect::DiscardCost {
                count: 1,
                filter_wounds: true,
                wounds_only: false,
                then_effect: Box::new(CardEffect::Choice {
                    options: vec![
                        CardEffect::GainMove { amount: 3 },
                        CardEffect::GainInfluence { amount: 3 },
                    ],
                }),
            },
            None,
        );
        let result = queue.drain(&mut state, 0);
        // Should have auto-discarded march (only eligible) and presented the inner choice
        assert_eq!(state.players[0].hand.len(), 1); // wound remains
        assert_eq!(state.players[0].discard.len(), 1); // march discarded
        match result {
            DrainResult::NeedsChoice { options, .. } => {
                assert_eq!(options.len(), 2); // move 3 or influence 3
            }
            _ => panic!("Expected NeedsChoice from inner choice"),
        }
    }

    // ---- Resolve pending choice ----

    #[test]
    fn resolve_pending_choice_no_pending_errors() {
        let mut state = test_state();
        let result = resolve_pending_choice(&mut state, 0, 0);
        assert_eq!(result.unwrap_err(), ResolveChoiceError::NoPendingChoice);
    }

    #[test]
    fn resolve_pending_choice_invalid_index_errors() {
        let mut state = test_state();
        state.players[0].pending.active = Some(ActivePending::Choice(PendingChoice {
            card_id: None,
            skill_id: None,
            unit_instance_id: None,
            options: vec![CardEffect::GainMove { amount: 2 }],
            continuation: vec![],
            movement_bonus_applied: false,
            resolution: ChoiceResolution::Standard,
        }));
        let result = resolve_pending_choice(&mut state, 0, 5);
        assert_eq!(result.unwrap_err(), ResolveChoiceError::InvalidChoiceIndex);
        // Pending should still be set
        assert!(state.players[0].pending.has_active());
    }

    #[test]
    fn resolve_pending_choice_applies_chosen_option() {
        let mut state = test_state();
        state.players[0].pending.active = Some(ActivePending::Choice(PendingChoice {
            card_id: Some(CardId::from(CARD_CONCENTRATION)),
            skill_id: None,
            unit_instance_id: None,
            options: vec![
                CardEffect::GainMana {
                    color: ManaColor::Blue,
                    amount: 1,
                },
                CardEffect::GainMana {
                    color: ManaColor::White,
                    amount: 1,
                },
                CardEffect::GainMana {
                    color: ManaColor::Red,
                    amount: 1,
                },
            ],
            continuation: vec![],
            movement_bonus_applied: false,
            resolution: ChoiceResolution::Standard,
        }));

        resolve_pending_choice(&mut state, 0, 1).unwrap(); // choose white
        assert_eq!(state.players[0].pure_mana.len(), 1);
        assert_eq!(state.players[0].pure_mana[0].color, ManaColor::White);
        assert!(!state.players[0].pending.has_active()); // resolved
    }

    #[test]
    fn resolve_pending_choice_resumes_continuation() {
        let mut state = test_state();
        // Set up a pending choice with continuation effects
        state.players[0].pending.active = Some(ActivePending::Choice(PendingChoice {
            card_id: None,
            skill_id: None,
            unit_instance_id: None,
            options: vec![
                CardEffect::GainInfluence { amount: 2 },
                CardEffect::GainFame { amount: 3 },
            ],
            continuation: vec![ContinuationEntry {
                effect: CardEffect::GainMove { amount: 5 },
                source_card_id: None,
            }],
            movement_bonus_applied: false,
            resolution: ChoiceResolution::Standard,
        }));

        resolve_pending_choice(&mut state, 0, 0).unwrap(); // choose influence
        assert_eq!(state.players[0].influence_points, 2);
        assert_eq!(state.players[0].move_points, 5); // continuation resolved
        assert!(!state.players[0].pending.has_active());
    }

    #[test]
    fn resolve_pending_choice_chain_produces_new_pending() {
        let mut state = test_state();
        // Choice where the chosen option decomposes into another choice
        state.players[0].pending.active = Some(ActivePending::Choice(PendingChoice {
            card_id: None,
            skill_id: None,
            unit_instance_id: None,
            options: vec![CardEffect::Choice {
                options: vec![
                    CardEffect::GainMove { amount: 1 },
                    CardEffect::GainInfluence { amount: 1 },
                ],
            }],
            continuation: vec![],
            movement_bonus_applied: false,
            resolution: ChoiceResolution::Standard,
        }));

        resolve_pending_choice(&mut state, 0, 0).unwrap();
        // The inner choice should create a new pending
        assert!(state.players[0].pending.has_active());
        if let Some(ActivePending::Choice(ref choice)) = state.players[0].pending.active {
            assert_eq!(choice.options.len(), 2);
        } else {
            panic!("Expected new pending choice");
        }
    }

    #[test]
    fn resolve_pending_wrong_type_errors() {
        let mut state = test_state();
        // Set a non-Choice pending type
        state.players[0].pending.active = Some(ActivePending::GladeWoundChoice);
        let result = resolve_pending_choice(&mut state, 0, 0);
        assert_eq!(result.unwrap_err(), ResolveChoiceError::NoPendingChoice);
        // The original pending should be preserved
        assert!(state.players[0].pending.has_active());
    }

    // ---- scale_effect recursive tests ----

    #[test]
    fn scale_effect_recursive_compound() {
        let effect = CardEffect::Compound {
            effects: vec![
                CardEffect::GainMove { amount: 1 },
                CardEffect::GainInfluence { amount: 2 },
            ],
        };
        let scaled = scale_effect(&effect, 3);
        match scaled {
            CardEffect::Compound { effects } => {
                assert_eq!(effects.len(), 2);
                assert!(matches!(effects[0], CardEffect::GainMove { amount: 4 }));
                assert!(matches!(
                    effects[1],
                    CardEffect::GainInfluence { amount: 5 }
                ));
            }
            _ => panic!("Expected Compound"),
        }
    }

    #[test]
    fn scale_effect_recursive_choice() {
        let effect = CardEffect::Choice {
            options: vec![
                CardEffect::GainAttack {
                    amount: 2,
                    combat_type: CombatType::Melee,
                    element: Element::Physical,
                },
                CardEffect::GainBlock {
                    amount: 2,
                    element: Element::Physical,
                },
            ],
        };
        let scaled = scale_effect(&effect, 2);
        match scaled {
            CardEffect::Choice { options } => {
                assert_eq!(options.len(), 2);
                match &options[0] {
                    CardEffect::GainAttack { amount, .. } => assert_eq!(*amount, 4),
                    _ => panic!("Expected GainAttack"),
                }
                match &options[1] {
                    CardEffect::GainBlock { amount, .. } => assert_eq!(*amount, 4),
                    _ => panic!("Expected GainBlock"),
                }
            }
            _ => panic!("Expected Choice"),
        }
    }

    #[test]
    fn boost_card_effect_only_boosts_move_influence_block_attack_and_leaves_scale_effect_intact() {
        // Non-Move/Influence/Block/Attack leaves stay unchanged under boost_card_effect,
        // while scale_effect continues to scale them for Scaling / DiscardForBonus callers.
        let non_boostable = [
            CardEffect::GainHealing { amount: 2 },
            CardEffect::GainMana {
                color: ManaColor::Blue,
                amount: 1,
            },
            CardEffect::DrawCards { count: 2 },
            CardEffect::GainFame { amount: 1 },
            CardEffect::ChangeReputation { amount: -1 },
        ];
        assert!(matches!(
            boost_card_effect(&non_boostable[0], 2),
            CardEffect::GainHealing { amount: 2 }
        ));
        assert!(matches!(
            boost_card_effect(&non_boostable[1], 2),
            CardEffect::GainMana {
                color: ManaColor::Blue,
                amount: 1
            }
        ));
        assert!(matches!(
            boost_card_effect(&non_boostable[2], 2),
            CardEffect::DrawCards { count: 2 }
        ));
        assert!(matches!(
            boost_card_effect(&non_boostable[3], 2),
            CardEffect::GainFame { amount: 1 }
        ));
        assert!(matches!(
            boost_card_effect(&non_boostable[4], 2),
            CardEffect::ChangeReputation { amount: -1 }
        ));

        // scale_effect still scales these for general Scaling callers.
        assert!(matches!(
            scale_effect(&non_boostable[0], 2),
            CardEffect::GainHealing { amount: 4 }
        ));
        assert!(matches!(
            scale_effect(&non_boostable[2], 2),
            CardEffect::DrawCards { count: 4 }
        ));
        assert!(matches!(
            scale_effect(&non_boostable[4], 2),
            CardEffect::ChangeReputation { amount: 1 }
        ));

        // Conditional + Compound recursion: boosts Attack/Block, keeps Reputation/Fame unchanged.
        let conditional = CardEffect::Conditional {
            condition: EffectCondition::TimeOfDay {
                time: TimeOfDay::Night,
            },
            then_effect: Box::new(CardEffect::Compound {
                effects: vec![
                    CardEffect::GainAttack {
                        amount: 4,
                        combat_type: CombatType::Ranged,
                        element: Element::Ice,
                    },
                    CardEffect::GainFame { amount: 1 },
                ],
            }),
            else_effect: Some(Box::new(CardEffect::GainBlock {
                amount: 3,
                element: Element::Physical,
            })),
        };
        match boost_card_effect(&conditional, 3) {
            CardEffect::Conditional {
                then_effect,
                else_effect,
                ..
            } => {
                match *then_effect {
                    CardEffect::Compound { effects } => {
                        assert!(matches!(
                            effects[0],
                            CardEffect::GainAttack {
                                amount: 7,
                                combat_type: CombatType::Ranged,
                                element: Element::Ice
                            }
                        ));
                        assert!(matches!(effects[1], CardEffect::GainFame { amount: 1 }));
                    }
                    other => panic!("Expected Compound, got {other:?}"),
                }
                assert!(matches!(
                    else_effect.as_deref(),
                    Some(CardEffect::GainBlock {
                        amount: 6,
                        element: Element::Physical
                    })
                ));
            }
            other => panic!("Expected Conditional, got {other:?}"),
        }
    }

    #[test]
    fn hand_limit_bonus_increments_one_shot_bonus() {
        let mut state = test_state();
        let initial_limit = state.players[0].hand_limit;
        let mut queue = EffectQueue::new();
        queue.push(CardEffect::HandLimitBonus { bonus: 2 }, None);
        let result = queue.drain(&mut state, 0);
        assert!(matches!(result, DrainResult::Complete));
        assert_eq!(state.players[0].hand_limit, initial_limit);
        assert_eq!(state.players[0].meditation_hand_limit_bonus, 2);
    }

    #[test]
    fn hand_limit_bonus_in_compound() {
        let mut state = test_state();
        let initial_limit = state.players[0].hand_limit;
        let mut queue = EffectQueue::new();
        queue.push(
            CardEffect::Compound {
                effects: vec![
                    CardEffect::GainMove { amount: 1 },
                    CardEffect::HandLimitBonus { bonus: 1 },
                ],
            },
            None,
        );
        let result = queue.drain(&mut state, 0);
        assert!(matches!(result, DrainResult::Complete));
        assert_eq!(state.players[0].move_points, 1);
        assert_eq!(state.players[0].hand_limit, initial_limit);
        assert_eq!(state.players[0].meditation_hand_limit_bonus, 1);
    }

    // ---- ReadyUnit effect ----

    const TEST_UNIT_ID: &str = "test_unit";

    fn make_combat_enemy(instance_id: &str, enemy_id: &str, is_defeated: bool) -> CombatEnemy {
        CombatEnemy {
            instance_id: CombatInstanceId::from(instance_id),
            enemy_id: EnemyId::from(enemy_id),
            is_blocked: false,
            is_defeated,
            damage_assigned: false,
            is_required_for_conquest: false,
            summoned_by_instance_id: None,
            is_summoner_hidden: false,
            attacks_blocked: Vec::new(),
            attacks_damage_assigned: Vec::new(),
            attacks_cancelled: Vec::new(),
            origin: CombatEnemyOrigin::default(),
        }
    }

    #[test]
    fn ready_unit_no_eligible_skips() {
        let mut state = test_state();
        // No units at all
        let mut queue = EffectQueue::new();
        queue.push(CardEffect::ReadyUnit { max_level: 3 }, None);
        let result = queue.drain(&mut state, 0);
        assert!(matches!(result, DrainResult::Complete));
    }

    #[test]
    fn ready_unit_no_spent_units_skips() {
        let mut state = test_state();
        // One unit but already Ready
        state.players[0].units.push(crate::make_unit("u0", TEST_UNIT_ID, 1, false));
        let mut queue = EffectQueue::new();
        queue.push(CardEffect::ReadyUnit { max_level: 3 }, None);
        let result = queue.drain(&mut state, 0);
        assert!(matches!(result, DrainResult::Complete));
        assert_eq!(state.players[0].units[0].state, UnitState::Ready);
    }

    #[test]
    fn ready_unit_one_eligible_auto_readies() {
        let mut state = test_state();
        state.players[0].units.push({ let mut u = crate::make_unit("u0", TEST_UNIT_ID, 2, false); u.state = UnitState::Spent; u }); // spent, level 2
        let mut queue = EffectQueue::new();
        queue.push(CardEffect::ReadyUnit { max_level: 2 }, None);
        let result = queue.drain(&mut state, 0);
        assert!(matches!(result, DrainResult::Complete));
        assert_eq!(state.players[0].units[0].state, UnitState::Ready);
    }

    #[test]
    fn ready_unit_level_filter_excludes_high_level() {
        let mut state = test_state();
        state.players[0].units.push({ let mut u = crate::make_unit("u0", TEST_UNIT_ID, 3, false); u.state = UnitState::Spent; u }); // spent, level 3
        let mut queue = EffectQueue::new();
        queue.push(CardEffect::ReadyUnit { max_level: 2 }, None); // max level 2
        let result = queue.drain(&mut state, 0);
        assert!(matches!(result, DrainResult::Complete));
        // Unit should still be spent (not eligible)
        assert_eq!(state.players[0].units[0].state, UnitState::Spent);
    }

    #[test]
    fn ready_unit_multiple_eligible_needs_choice() {
        let mut state = test_state();
        state.players[0].units.push({ let mut u = crate::make_unit("u0", TEST_UNIT_ID, 1, false); u.state = UnitState::Spent; u }); // spent, level 1
        state.players[0].units.push({ let mut u = crate::make_unit("u1", TEST_UNIT_ID, 2, false); u.state = UnitState::Spent; u }); // spent, level 2
        let mut queue = EffectQueue::new();
        queue.push(CardEffect::ReadyUnit { max_level: 3 }, None);
        let result = queue.drain(&mut state, 0);
        match result {
            DrainResult::NeedsChoice {
                options,
                resolution,
                ..
            } => {
                assert_eq!(options.len(), 2);
                assert!(matches!(
                    resolution,
                    ChoiceResolution::ReadyUnitTarget { .. }
                ));
            }
            _ => panic!("Expected NeedsChoice"),
        }
        // Both units still spent (choice not resolved yet)
        assert_eq!(state.players[0].units[0].state, UnitState::Spent);
        assert_eq!(state.players[0].units[1].state, UnitState::Spent);
    }

    #[test]
    fn ready_unit_choice_resolved_readies_selected() {
        let mut state = test_state();
        state.players[0].units.push({ let mut u = crate::make_unit("u0", TEST_UNIT_ID, 1, false); u.state = UnitState::Spent; u });
        state.players[0].units.push({ let mut u = crate::make_unit("u1", TEST_UNIT_ID, 2, false); u.state = UnitState::Spent; u });
        let mut queue = EffectQueue::new();
        queue.push(CardEffect::ReadyUnit { max_level: 3 }, None);
        let result = queue.drain(&mut state, 0);
        // Should be NeedsChoice — store pending
        match result {
            DrainResult::NeedsChoice {
                options,
                continuation,
                resolution,
            } => {
                state.players[0].pending.active =
                    Some(ActivePending::Choice(PendingChoice {
                        card_id: None,
                        skill_id: None,
                        unit_instance_id: None,
                        options,
                        continuation: continuation
                            .into_iter()
                            .map(|q| ContinuationEntry {
                                effect: q.effect,
                                source_card_id: q.source_card_id,
                            })
                            .collect(),
                        movement_bonus_applied: false,
                        resolution,
                    }));
            }
            _ => panic!("Expected NeedsChoice"),
        }
        // Resolve choice: pick unit 1 (index 1)
        resolve_pending_choice(&mut state, 0, 1).unwrap();
        // Unit 0 should still be spent, unit 1 should be ready
        assert_eq!(state.players[0].units[0].state, UnitState::Spent);
        assert_eq!(state.players[0].units[1].state, UnitState::Ready);
    }

    #[test]
    fn ready_unit_in_compound_with_healing() {
        let mut state = test_state();
        // Add a wound to heal
        state.players[0].hand.push(CardId::from(CARD_WOUND));
        // Add a spent unit
        state.players[0].units.push({ let mut u = crate::make_unit("u0", TEST_UNIT_ID, 1, false); u.state = UnitState::Spent; u });
        let mut queue = EffectQueue::new();
        queue.push(
            CardEffect::Compound {
                effects: vec![
                    CardEffect::GainHealing { amount: 1 },
                    CardEffect::ReadyUnit { max_level: 2 },
                ],
            },
            None,
        );
        let result = queue.drain(&mut state, 0);
        assert!(matches!(result, DrainResult::Complete));
        // Wound healed
        assert!(!state.players[0].hand.iter().any(|c| c.as_str() == CARD_WOUND));
        // Unit readied
        assert_eq!(state.players[0].units[0].state, UnitState::Ready);
    }

    // =========================================================================
    // AttackWithDefeatBonus tests
    // =========================================================================

    fn combat_state() -> GameState {
        let mut state = test_state();
        state.combat = Some(Box::new(CombatState::default()));
        state
    }

    #[test]
    fn attack_with_defeat_bonus_applies_attack_in_combat() {
        let mut state = combat_state();
        let mut queue = EffectQueue::new();
        queue.push(
            CardEffect::AttackWithDefeatBonus {
                amount: 3,
                combat_type: CombatType::Melee,
                element: Element::Physical,
                reputation_per_defeat: 1,
                fame_per_defeat: 0,
                armor_reduction_per_defeat: 0,
            },
            None,
        );
        let result = queue.drain(&mut state, 0);
        assert!(matches!(result, DrainResult::Complete));
        // Attack was applied
        assert_eq!(state.players[0].combat_accumulator.attack.normal, 3);
    }

    #[test]
    fn attack_with_defeat_bonus_registers_tracker() {
        let mut state = combat_state();
        let mut queue = EffectQueue::new();
        queue.push(
            CardEffect::AttackWithDefeatBonus {
                amount: 2,
                combat_type: CombatType::Melee,
                element: Element::Physical,
                reputation_per_defeat: 1,
                fame_per_defeat: 0,
                armor_reduction_per_defeat: 0,
            },
            None,
        );
        let result = queue.drain(&mut state, 0);
        assert!(matches!(result, DrainResult::Complete));
        // Tracker should be registered in deferred pending
        let has_tracker = state.players[0].pending.deferred.iter().any(|d| {
            matches!(d, DeferredPending::AttackDefeatFame(trackers) if !trackers.is_empty())
        });
        assert!(has_tracker, "Should have a defeat fame tracker");
        // Verify tracker fields
        if let Some(DeferredPending::AttackDefeatFame(trackers)) =
            state.players[0].pending.deferred.iter().find(|d| {
                matches!(d, DeferredPending::AttackDefeatFame(_))
            })
        {
            assert_eq!(trackers.len(), 1);
            assert_eq!(trackers[0].amount, 2);
            assert_eq!(trackers[0].remaining, 2);
            assert_eq!(trackers[0].reputation_per_defeat, Some(1));
            assert_eq!(trackers[0].fame_per_defeat, None);
        }
    }

    #[test]
    fn attack_with_defeat_bonus_skipped_without_combat() {
        let mut state = test_state();
        // No combat state
        let mut queue = EffectQueue::new();
        queue.push(
            CardEffect::AttackWithDefeatBonus {
                amount: 3,
                combat_type: CombatType::Melee,
                element: Element::Physical,
                reputation_per_defeat: 1,
                fame_per_defeat: 0,
                armor_reduction_per_defeat: 0,
            },
            None,
        );
        let result = queue.drain(&mut state, 0);
        assert!(matches!(result, DrainResult::Complete));
        // No attack applied
        assert_eq!(state.players[0].combat_accumulator.attack.normal, 0);
        // No tracker
        assert!(state.players[0].pending.deferred.is_empty());
    }

    #[test]
    fn attack_with_defeat_bonus_ranged_with_armor_reduction() {
        let mut state = combat_state();
        let mut queue = EffectQueue::new();
        queue.push(
            CardEffect::AttackWithDefeatBonus {
                amount: 3,
                combat_type: CombatType::Ranged,
                element: Element::Physical,
                reputation_per_defeat: 0,
                fame_per_defeat: 0,
                armor_reduction_per_defeat: 1,
            },
            None,
        );
        let result = queue.drain(&mut state, 0);
        assert!(matches!(result, DrainResult::Complete));
        // Ranged attack applied
        assert_eq!(state.players[0].combat_accumulator.attack.ranged, 3);
        // Tracker with armor reduction
        if let Some(DeferredPending::AttackDefeatFame(trackers)) =
            state.players[0].pending.deferred.iter().find(|d| {
                matches!(d, DeferredPending::AttackDefeatFame(_))
            })
        {
            assert_eq!(trackers[0].armor_reduction_per_defeat, Some(1));
            assert_eq!(trackers[0].reputation_per_defeat, None);
        } else {
            panic!("Expected AttackDefeatFame tracker");
        }
    }

    #[test]
    fn attack_with_defeat_bonus_in_choice() {
        // Chivalry pattern: Choice(GainAttack(3), AttackWithDefeatBonus(2))
        let mut state = combat_state();
        state.combat.as_mut().unwrap().phase = CombatPhase::Attack;
        let mut queue = EffectQueue::new();
        queue.push(
            CardEffect::Choice {
                options: vec![
                    CardEffect::GainAttack {
                        amount: 3,
                        combat_type: CombatType::Melee,
                        element: Element::Physical,
                    },
                    CardEffect::AttackWithDefeatBonus {
                        amount: 2,
                        combat_type: CombatType::Melee,
                        element: Element::Physical,
                        reputation_per_defeat: 1,
                        fame_per_defeat: 0,
                        armor_reduction_per_defeat: 0,
                    },
                ],
            },
            None,
        );
        let result = queue.drain(&mut state, 0);
        // Should need a choice (both options resolvable in combat)
        assert!(matches!(result, DrainResult::NeedsChoice { .. }));
    }

    #[test]
    fn attack_with_defeat_bonus_not_resolvable_without_combat() {
        let state = test_state(); // No combat
        let effect = CardEffect::AttackWithDefeatBonus {
            amount: 2,
            combat_type: CombatType::Melee,
            element: Element::Physical,
            reputation_per_defeat: 1,
            fame_per_defeat: 0,
            armor_reduction_per_defeat: 0,
        };
        assert!(!is_resolvable(&state, 0, &effect));
    }

    #[test]
    fn attack_with_defeat_bonus_resolvable_in_combat() {
        let mut state = combat_state();
        state.combat.as_mut().unwrap().phase = CombatPhase::Attack;
        let effect = CardEffect::AttackWithDefeatBonus {
            amount: 2,
            combat_type: CombatType::Melee,
            element: Element::Physical,
            reputation_per_defeat: 1,
            fame_per_defeat: 0,
            armor_reduction_per_defeat: 0,
        };
        assert!(is_resolvable(&state, 0, &effect));
    }

    #[test]
    fn scale_attack_with_defeat_bonus() {
        let effect = CardEffect::AttackWithDefeatBonus {
            amount: 2,
            combat_type: CombatType::Melee,
            element: Element::Physical,
            reputation_per_defeat: 1,
            fame_per_defeat: 0,
            armor_reduction_per_defeat: 0,
        };
        let scaled = scale_effect(&effect, 3);
        match scaled {
            CardEffect::AttackWithDefeatBonus {
                amount,
                reputation_per_defeat,
                ..
            } => {
                assert_eq!(amount, 5); // 2 + 3
                assert_eq!(reputation_per_defeat, 1); // unchanged
            }
            _ => panic!("Expected AttackWithDefeatBonus"),
        }
    }

    // =========================================================================
    // DiscardForBonus tests
    // =========================================================================

    #[test]
    fn discard_for_bonus_sets_pending() {
        let mut state = test_state();
        state.players[0].play_area.push(CardId::from(CARD_STOUT_RESOLVE));
        let mut queue = EffectQueue::new();
        queue.push(
            CardEffect::DiscardForBonus {
                choice_options: vec![
                    CardEffect::GainMove { amount: 2 },
                    CardEffect::GainInfluence { amount: 2 },
                ],
                bonus_per_card: 1,
                max_discards: 1,
                discard_filter: DiscardForBonusFilter::WoundOnly,
            },
            Some(CardId::from(CARD_STOUT_RESOLVE)),
        );
        let result = queue.drain(&mut state, 0);
        assert!(matches!(result, DrainResult::PendingSet));
        assert!(state.players[0].pending.active.is_some());
        match &state.players[0].pending.active {
            Some(ActivePending::DiscardForBonus(dfb)) => {
                assert_eq!(dfb.choice_options.len(), 2);
                assert_eq!(dfb.bonus_per_card, 1);
                assert_eq!(dfb.max_discards, 1);
                assert_eq!(dfb.discard_filter, DiscardForBonusFilter::WoundOnly);
            }
            other => panic!("Expected DiscardForBonus pending, got {:?}", other),
        }
    }

    #[test]
    fn discard_for_bonus_skipped_if_no_resolvable_options() {
        let mut state = test_state();
        // Options are attack and block, but not in combat
        let mut queue = EffectQueue::new();
        queue.push(
            CardEffect::DiscardForBonus {
                choice_options: vec![
                    CardEffect::GainAttack {
                        amount: 2,
                        combat_type: CombatType::Melee,
                        element: Element::Physical,
                    },
                    CardEffect::GainBlock {
                        amount: 2,
                        element: Element::Physical,
                    },
                ],
                bonus_per_card: 1,
                max_discards: 1,
                discard_filter: DiscardForBonusFilter::WoundOnly,
            },
            None,
        );
        let result = queue.drain(&mut state, 0);
        assert!(matches!(result, DrainResult::Complete)); // Skipped
        assert!(state.players[0].pending.active.is_none());
    }

    #[test]
    fn discard_for_bonus_filters_combat_only_options() {
        let mut state = test_state();
        state.players[0].play_area.push(CardId::from("test"));
        // Mix of combat and non-combat options; no combat active
        let mut queue = EffectQueue::new();
        queue.push(
            CardEffect::DiscardForBonus {
                choice_options: vec![
                    CardEffect::GainMove { amount: 2 },
                    CardEffect::GainAttack {
                        amount: 2,
                        combat_type: CombatType::Melee,
                        element: Element::Physical,
                    },
                ],
                bonus_per_card: 1,
                max_discards: 1,
                discard_filter: DiscardForBonusFilter::WoundOnly,
            },
            None,
        );
        let result = queue.drain(&mut state, 0);
        assert!(matches!(result, DrainResult::PendingSet));
        match &state.players[0].pending.active {
            Some(ActivePending::DiscardForBonus(dfb)) => {
                // Only GainMove should remain (attack filtered out)
                assert_eq!(dfb.choice_options.len(), 1);
                assert!(matches!(
                    dfb.choice_options[0],
                    CardEffect::GainMove { amount: 2 }
                ));
            }
            other => panic!("Expected DiscardForBonus, got {:?}", other),
        }
    }

    #[test]
    fn resolve_discard_for_bonus_no_discard() {
        let mut state = test_state();
        state.players[0].hand = vec![
            CardId::from(CARD_MARCH),
            CardId::from(CARD_WOUND),
        ];
        // Set up a DiscardForBonus pending
        state.players[0].pending.active = Some(ActivePending::DiscardForBonus(
            mk_types::pending::PendingDiscardForBonus {
                source_card_id: CardId::from(CARD_STOUT_RESOLVE),
                choice_options: vec![
                    CardEffect::GainMove { amount: 2 },
                    CardEffect::GainInfluence { amount: 2 },
                ],
                bonus_per_card: 1,
                max_discards: 1,
                discard_filter: DiscardForBonusFilter::WoundOnly,
            },
        ));

        // Resolve with choice_index=0 (Move), discard_count=0 (no discard)
        resolve_discard_for_bonus_with_undo(&mut state, 0, 0, 0, None).unwrap();

        assert!(state.players[0].pending.active.is_none());
        assert_eq!(state.players[0].move_points, 2); // base effect, no bonus
        assert_eq!(state.players[0].hand.len(), 2); // no cards discarded
    }

    #[test]
    fn resolve_discard_for_bonus_with_wound_discard() {
        let mut state = test_state();
        state.players[0].hand = vec![
            CardId::from(CARD_MARCH),
            CardId::from(CARD_WOUND),
        ];
        state.players[0].pending.active = Some(ActivePending::DiscardForBonus(
            mk_types::pending::PendingDiscardForBonus {
                source_card_id: CardId::from(CARD_STOUT_RESOLVE),
                choice_options: vec![
                    CardEffect::GainMove { amount: 2 },
                    CardEffect::GainInfluence { amount: 2 },
                ],
                bonus_per_card: 1,
                max_discards: 1,
                discard_filter: DiscardForBonusFilter::WoundOnly,
            },
        ));

        // Resolve with choice_index=0 (Move), discard_count=1 (discard 1 wound)
        resolve_discard_for_bonus_with_undo(&mut state, 0, 0, 1, None).unwrap();

        assert!(state.players[0].pending.active.is_none());
        assert_eq!(state.players[0].move_points, 3); // 2 + 1 (bonus)
        assert_eq!(state.players[0].hand.len(), 1); // wound removed
        assert_eq!(state.players[0].hand[0].as_str(), CARD_MARCH); // march remains
        assert_eq!(state.players[0].discard.len(), 1); // wound in discard
    }

    #[test]
    fn resolve_discard_for_bonus_powered_multiple_discards() {
        let mut state = test_state();
        state.players[0].hand = vec![
            CardId::from(CARD_MARCH),
            CardId::from(CARD_RAGE),
            CardId::from(CARD_WOUND),
        ];
        state.players[0].pending.active = Some(ActivePending::DiscardForBonus(
            mk_types::pending::PendingDiscardForBonus {
                source_card_id: CardId::from(CARD_STOUT_RESOLVE),
                choice_options: vec![
                    CardEffect::GainMove { amount: 3 },
                ],
                bonus_per_card: 2,
                max_discards: u32::MAX,
                discard_filter: DiscardForBonusFilter::AnyMaxOneWound,
            },
        ));

        // Resolve: Move 3 + discard 2 cards (1 non-wound + 1 wound) → bonus = 2*2 = 4
        resolve_discard_for_bonus_with_undo(&mut state, 0, 0, 2, None).unwrap();

        assert_eq!(state.players[0].move_points, 7); // 3 + 4
        assert_eq!(state.players[0].hand.len(), 1); // 1 card remains
        assert_eq!(state.players[0].discard.len(), 2); // 2 discarded
    }

    #[test]
    fn resolve_discard_for_bonus_invalid_choice_index() {
        let mut state = test_state();
        state.players[0].pending.active = Some(ActivePending::DiscardForBonus(
            mk_types::pending::PendingDiscardForBonus {
                source_card_id: CardId::from(CARD_STOUT_RESOLVE),
                choice_options: vec![
                    CardEffect::GainMove { amount: 2 },
                ],
                bonus_per_card: 1,
                max_discards: 1,
                discard_filter: DiscardForBonusFilter::WoundOnly,
            },
        ));

        let result = resolve_discard_for_bonus_with_undo(&mut state, 0, 5, 0, None);
        assert!(matches!(result, Err(ResolveChoiceError::InvalidChoiceIndex)));
        // Pending should be restored
        assert!(state.players[0].pending.active.is_some());
    }

    #[test]
    fn resolve_discard_for_bonus_no_pending() {
        let mut state = test_state();
        let result = resolve_discard_for_bonus_with_undo(&mut state, 0, 0, 0, None);
        assert!(matches!(result, Err(ResolveChoiceError::NoPendingChoice)));
    }

    #[test]
    fn discard_for_bonus_is_resolvable() {
        let state = test_state();
        let effect = CardEffect::DiscardForBonus {
            choice_options: vec![CardEffect::GainMove { amount: 2 }],
            bonus_per_card: 1,
            max_discards: 1,
            discard_filter: DiscardForBonusFilter::WoundOnly,
        };
        assert!(is_resolvable(&state, 0, &effect));
    }

    // =========================================================================
    // Decompose tests
    // =========================================================================

    #[test]
    fn decompose_sets_pending_with_eligible_cards() {
        let mut state = test_state();
        state.players[0].hand = vec![
            CardId::from(CARD_MARCH),
            CardId::from(CARD_RAGE),
        ];
        state.players[0].play_area = vec![CardId::from(CARD_DECOMPOSE)];

        let mut queue = EffectQueue::new();
        queue.push(
            CardEffect::Decompose {
                mode: mk_types::pending::EffectMode::Basic,
            },
            Some(CardId::from(CARD_DECOMPOSE)),
        );
        let result = queue.drain(&mut state, 0);
        assert!(matches!(result, DrainResult::PendingSet));
        assert!(matches!(
            state.players[0].pending.active,
            Some(ActivePending::Decompose(_))
        ));
    }

    #[test]
    fn decompose_skips_when_no_eligible_cards() {
        let mut state = test_state();
        // Only wound cards in hand (not action cards)
        state.players[0].hand = vec![CardId::from(CARD_WOUND)];

        let mut queue = EffectQueue::new();
        queue.push(
            CardEffect::Decompose {
                mode: mk_types::pending::EffectMode::Basic,
            },
            Some(CardId::from(CARD_DECOMPOSE)),
        );
        let result = queue.drain(&mut state, 0);
        assert!(matches!(result, DrainResult::Complete));
    }

    #[test]
    fn resolve_decompose_basic_gains_two_matching_crystals() {
        let mut state = test_state();
        state.players[0].hand = vec![CardId::from(CARD_MARCH)]; // Green card
        state.players[0].pending.active =
            Some(ActivePending::Decompose(PendingDecompose {
                source_card_id: CardId::from(CARD_DECOMPOSE),
                mode: mk_types::pending::EffectMode::Basic,
            }));

        let result = resolve_decompose_with_undo(&mut state, 0, 0, None);
        assert!(result.is_ok());

        // Card removed from hand to removed_cards
        assert!(state.players[0].hand.is_empty());
        assert_eq!(state.players[0].removed_cards.len(), 1);
        assert_eq!(state.players[0].removed_cards[0].as_str(), CARD_MARCH);

        // Gained 2 green crystals
        assert_eq!(state.players[0].crystals.green, 2);
        assert_eq!(state.players[0].crystals.red, 0);
        assert_eq!(state.players[0].crystals.blue, 0);
        assert_eq!(state.players[0].crystals.white, 0);
    }

    #[test]
    fn resolve_decompose_powered_gains_non_matching_crystals() {
        let mut state = test_state();
        state.players[0].hand = vec![CardId::from(CARD_RAGE)]; // Red card
        state.players[0].pending.active =
            Some(ActivePending::Decompose(PendingDecompose {
                source_card_id: CardId::from(CARD_DECOMPOSE),
                mode: mk_types::pending::EffectMode::Powered,
            }));

        let result = resolve_decompose_with_undo(&mut state, 0, 0, None);
        assert!(result.is_ok());

        // Card removed from hand
        assert!(state.players[0].hand.is_empty());
        assert_eq!(state.players[0].removed_cards.len(), 1);

        // Gained 1 crystal of each non-red color (blue, green, white)
        assert_eq!(state.players[0].crystals.red, 0);
        assert_eq!(state.players[0].crystals.blue, 1);
        assert_eq!(state.players[0].crystals.green, 1);
        assert_eq!(state.players[0].crystals.white, 1);
    }

    #[test]
    fn resolve_decompose_rejects_non_action_card() {
        let mut state = test_state();
        state.players[0].hand = vec![CardId::from(CARD_WOUND)]; // Not an action card
        state.players[0].pending.active =
            Some(ActivePending::Decompose(PendingDecompose {
                source_card_id: CardId::from(CARD_DECOMPOSE),
                mode: mk_types::pending::EffectMode::Basic,
            }));

        let result = resolve_decompose_with_undo(&mut state, 0, 0, None);
        assert!(result.is_err());
        // Pending should be restored
        assert!(state.players[0].pending.active.is_some());
    }

    #[test]
    fn resolve_decompose_rejects_invalid_index() {
        let mut state = test_state();
        state.players[0].hand = vec![CardId::from(CARD_MARCH)];
        state.players[0].pending.active =
            Some(ActivePending::Decompose(PendingDecompose {
                source_card_id: CardId::from(CARD_DECOMPOSE),
                mode: mk_types::pending::EffectMode::Basic,
            }));

        let result = resolve_decompose_with_undo(&mut state, 0, 5, None); // Out of bounds
        assert!(result.is_err());
    }

    // =========================================================================
    // DiscardForAttack tests
    // =========================================================================

    #[test]
    fn discard_for_attack_auto_discards_single_eligible_card() {
        let mut state = test_state();
        state.combat = Some(Box::new(CombatState::default()));
        state.players[0].hand = vec![CardId::from(CARD_MARCH)]; // Green card

        let attacks = vec![
            (
                BasicManaColor::Green,
                CardEffect::GainAttack {
                    amount: 2,
                    combat_type: CombatType::Siege,
                    element: Element::Physical,
                },
            ),
        ];

        let mut queue = EffectQueue::new();
        queue.push(
            CardEffect::DiscardForAttack {
                attacks_by_color: attacks,
                destination: HandCardDestination::Discard,
            },
            Some(CardId::from(CARD_RITUAL_ATTACK)),
        );
        let result = queue.drain(&mut state, 0);
        assert!(matches!(result, DrainResult::Complete));

        // Card discarded and flag set
        assert!(state.players[0].hand.is_empty());
        assert_eq!(state.players[0].discard, vec![CardId::from(CARD_MARCH)]);
        assert!(state.players[0].removed_cards.is_empty());
        assert!(state.players[0]
            .flags
            .contains(PlayerFlags::DISCARDED_CARD_THIS_TURN));

        // Attack applied
        let acc = &state.players[0].combat_accumulator.attack;
        assert_eq!(acc.siege, 2);
    }

    #[test]
    fn discard_for_attack_auto_throws_away_single_eligible_card() {
        let mut state = test_state();
        state.combat = Some(Box::new(CombatState::default()));
        state.players[0].hand = vec![CardId::from(CARD_MARCH)]; // Green card

        let attacks = vec![(
            BasicManaColor::Green,
            CardEffect::GainAttack {
                amount: 2,
                combat_type: CombatType::Siege,
                element: Element::Physical,
            },
        )];

        let mut queue = EffectQueue::new();
        queue.push(
            CardEffect::DiscardForAttack {
                attacks_by_color: attacks,
                destination: HandCardDestination::Removed,
            },
            Some(CardId::from(CARD_RITUAL_ATTACK)),
        );
        let result = queue.drain(&mut state, 0);
        assert!(matches!(result, DrainResult::Complete));

        assert!(state.players[0].hand.is_empty());
        assert!(state.players[0].discard.is_empty());
        assert_eq!(
            state.players[0].removed_cards,
            vec![CardId::from(CARD_MARCH)]
        );
        assert!(!state.players[0]
            .flags
            .contains(PlayerFlags::DISCARDED_CARD_THIS_TURN));
        assert_eq!(state.players[0].combat_accumulator.attack.siege, 2);
    }

    #[test]
    fn discard_for_attack_skips_outside_combat() {
        let mut state = test_state();
        // No combat
        state.players[0].hand = vec![CardId::from(CARD_MARCH)];

        let attacks = vec![
            (
                BasicManaColor::Green,
                CardEffect::GainAttack {
                    amount: 2,
                    combat_type: CombatType::Siege,
                    element: Element::Physical,
                },
            ),
        ];

        let mut queue = EffectQueue::new();
        queue.push(
            CardEffect::DiscardForAttack {
                attacks_by_color: attacks,
                destination: HandCardDestination::Removed,
            },
            None,
        );
        let result = queue.drain(&mut state, 0);
        assert!(matches!(result, DrainResult::Complete));
        // Card NOT discarded or removed
        assert_eq!(state.players[0].hand.len(), 1);
        assert!(state.players[0].discard.is_empty());
        assert!(state.players[0].removed_cards.is_empty());
    }

    #[test]
    fn discard_for_attack_offers_choice_with_multiple_cards() {
        let mut state = test_state();
        state.combat = Some(Box::new(CombatState::default()));
        state.players[0].hand = vec![
            CardId::from(CARD_MARCH),      // Green
            CardId::from(CARD_RAGE),        // Red
        ];

        let attacks = vec![
            (
                BasicManaColor::Red,
                CardEffect::GainAttack {
                    amount: 5,
                    combat_type: CombatType::Melee,
                    element: Element::Physical,
                },
            ),
            (
                BasicManaColor::Green,
                CardEffect::GainAttack {
                    amount: 2,
                    combat_type: CombatType::Siege,
                    element: Element::Physical,
                },
            ),
        ];

        let mut queue = EffectQueue::new();
        queue.push(
            CardEffect::DiscardForAttack {
                attacks_by_color: attacks,
                destination: HandCardDestination::Removed,
            },
            Some(CardId::from(CARD_RITUAL_ATTACK)),
        );
        let result = queue.drain(&mut state, 0);

        // Should need a choice: which card to throw away
        match result {
            DrainResult::NeedsChoice { options, resolution, .. } => {
                assert_eq!(options.len(), 2);
                // First option is green (march, idx 0), second is red (rage, idx 1)
                assert!(matches!(
                    options[0],
                    CardEffect::GainAttack {
                        amount: 2,
                        combat_type: CombatType::Siege,
                        element: Element::Physical,
                    }
                ));
                assert!(matches!(
                    options[1],
                    CardEffect::GainAttack {
                        amount: 5,
                        combat_type: CombatType::Melee,
                        element: Element::Physical,
                    }
                ));
                assert!(matches!(
                    resolution,
                    ChoiceResolution::DiscardThenContinue {
                        destination: HandCardDestination::Removed,
                        ..
                    }
                ));

                // Install pending choice and verify labels + resolution throw away instead of discarding.
                let pending = ActivePending::Choice(PendingChoice {
                    card_id: Some(CardId::from(CARD_RITUAL_ATTACK)),
                    skill_id: None,
                    unit_instance_id: None,
                    options,
                    continuation: Vec::new(),
                    movement_bonus_applied: false,
                    resolution,
                });
                assert_eq!(
                    crate::choice_description::pending_label(&pending),
                    "Choose a card to throw away"
                );
                state.players[0].pending.active = Some(pending);
                let owner_view =
                    crate::client_state::to_client_state(&state, &state.players[0].id);
                let opt_label = &owner_view.players[0].pending.as_ref().unwrap().options[1];
                assert!(
                    opt_label.starts_with("Throw away "),
                    "expected 'Throw away ...' label, got {opt_label}"
                );
                assert_eq!(
                    CardEffect::DiscardForAttack {
                        attacks_by_color: vec![],
                        destination: HandCardDestination::Removed,
                    }
                    .describe(),
                    Some("Throw away card for attack".to_string())
                );
                assert_eq!(
                    CardEffect::DiscardForAttack {
                        attacks_by_color: vec![],
                        destination: HandCardDestination::Discard,
                    }
                    .describe(),
                    Some("Discard card for attack".to_string())
                );

                resolve_pending_choice(&mut state, 0, 1).unwrap();
                assert_eq!(state.players[0].hand, vec![CardId::from(CARD_MARCH)]);
                assert!(state.players[0].discard.is_empty());
                assert_eq!(
                    state.players[0].removed_cards,
                    vec![CardId::from(CARD_RAGE)]
                );
                assert!(!state.players[0]
                    .flags
                    .contains(PlayerFlags::DISCARDED_CARD_THIS_TURN));
                assert_eq!(state.players[0].combat_accumulator.attack.normal, 5);
            }
            _ => panic!("Expected NeedsChoice, got {:?}", result),
        }
    }

    #[test]
    fn discard_for_attack_skips_when_no_matching_cards() {
        let mut state = test_state();
        state.combat = Some(Box::new(CombatState::default()));
        state.players[0].hand = vec![CardId::from(CARD_WOUND)]; // No action cards

        let attacks = vec![
            (
                BasicManaColor::Red,
                CardEffect::GainAttack {
                    amount: 5,
                    combat_type: CombatType::Melee,
                    element: Element::Physical,
                },
            ),
        ];

        let mut queue = EffectQueue::new();
        queue.push(
            CardEffect::DiscardForAttack {
                attacks_by_color: attacks,
                destination: HandCardDestination::Removed,
            },
            None,
        );
        let result = queue.drain(&mut state, 0);
        assert!(matches!(result, DrainResult::Complete));
    }

    #[test]
    fn discard_for_attack_serde_defaults_destination_to_discard() {
        let effect: CardEffect = serde_json::from_str(
            r#"{"type":"discard_for_attack","attacks_by_color":[]}"#,
        )
        .unwrap();
        assert!(matches!(
            effect,
            CardEffect::DiscardForAttack {
                destination: HandCardDestination::Discard,
                ..
            }
        ));

        let resolution: ChoiceResolution = serde_json::from_str(
            r#"{"DiscardThenContinue":{"eligible_indices":[0]}}"#,
        )
        .unwrap();
        assert!(matches!(
            resolution,
            ChoiceResolution::DiscardThenContinue {
                destination: HandCardDestination::Discard,
                ..
            }
        ));
    }

    // =========================================================================
    // Pure Magic tests
    // =========================================================================

    #[test]
    fn pure_magic_auto_selects_single_color() {
        let mut state = test_state();
        // Green mana → Move
        state.players[0].pure_mana = vec![ManaToken {
            color: ManaColor::Green,
            source: ManaTokenSource::Effect,
            cannot_power_spells: false,
        }];

        let mut queue = EffectQueue::new();
        queue.push(CardEffect::PureMagic { amount: 4 }, None);
        let result = queue.drain(&mut state, 0);

        assert!(matches!(result, DrainResult::Complete));
        // Token consumed
        assert!(state.players[0].pure_mana.is_empty());
        // Move points gained
        assert_eq!(state.players[0].move_points, 4);
    }

    #[test]
    fn pure_magic_skips_with_no_mana() {
        let mut state = test_state();
        state.players[0].pure_mana = vec![];

        let mut queue = EffectQueue::new();
        queue.push(CardEffect::PureMagic { amount: 4 }, None);
        let result = queue.drain(&mut state, 0);
        assert!(matches!(result, DrainResult::Complete));
    }

    #[test]
    fn pure_magic_offers_choice_with_multiple_colors() {
        let mut state = test_state();
        state.players[0].pure_mana = vec![
            ManaToken {
                color: ManaColor::Green,
                source: ManaTokenSource::Effect,
                cannot_power_spells: false,
            },
            ManaToken {
                color: ManaColor::White,
                source: ManaTokenSource::Effect,
                cannot_power_spells: false,
            },
        ];

        let mut queue = EffectQueue::new();
        queue.push(CardEffect::PureMagic { amount: 4 }, None);
        let result = queue.drain(&mut state, 0);

        match result {
            DrainResult::NeedsChoice { options, resolution, .. } => {
                // Green → Move 4, White → Influence 4
                assert_eq!(options.len(), 2);
                assert!(matches!(options[0], CardEffect::GainMove { amount: 4 }));
                assert!(matches!(options[1], CardEffect::GainInfluence { amount: 4 }));
                assert!(matches!(
                    resolution,
                    ChoiceResolution::PureMagicConsume { token_colors }
                        if token_colors == vec![ManaColor::Green, ManaColor::White]
                ));
            }
            _ => panic!("Expected NeedsChoice"),
        }
    }

    #[test]
    fn pure_magic_combat_only_colors_skipped_outside_combat() {
        let mut state = test_state();
        // Red and Blue are combat-only for pure magic
        state.players[0].pure_mana = vec![
            ManaToken {
                color: ManaColor::Red,
                source: ManaTokenSource::Effect,
                cannot_power_spells: false,
            },
            ManaToken {
                color: ManaColor::Blue,
                source: ManaTokenSource::Effect,
                cannot_power_spells: false,
            },
        ];

        let mut queue = EffectQueue::new();
        queue.push(CardEffect::PureMagic { amount: 4 }, None);
        let result = queue.drain(&mut state, 0);

        // Red/Blue give Attack/Block which are combat-only → skipped
        assert!(matches!(result, DrainResult::Complete));
        // Tokens NOT consumed (no valid options)
        assert_eq!(state.players[0].pure_mana.len(), 2);
    }

    #[test]
    fn pure_magic_combat_includes_all_four_colors() {
        let mut state = test_state();
        state.combat = Some(Box::new(CombatState::default()));
        state.players[0].pure_mana = vec![
            ManaToken {
                color: ManaColor::Red,
                source: ManaTokenSource::Effect,
                cannot_power_spells: false,
            },
            ManaToken {
                color: ManaColor::Blue,
                source: ManaTokenSource::Effect,
                cannot_power_spells: false,
            },
            ManaToken {
                color: ManaColor::Green,
                source: ManaTokenSource::Effect,
                cannot_power_spells: false,
            },
            ManaToken {
                color: ManaColor::White,
                source: ManaTokenSource::Effect,
                cannot_power_spells: false,
            },
        ];

        let mut queue = EffectQueue::new();
        queue.push(CardEffect::PureMagic { amount: 7 }, None);
        let result = queue.drain(&mut state, 0);

        match result {
            DrainResult::NeedsChoice { options, .. } => {
                // All 4 colors available → 4 options
                assert_eq!(options.len(), 4);
            }
            _ => panic!("Expected NeedsChoice"),
        }
    }

    #[test]
    fn pure_magic_gold_adds_missing_colors() {
        let mut state = test_state();
        // Only green basic token + gold
        state.players[0].pure_mana = vec![
            ManaToken {
                color: ManaColor::Green,
                source: ManaTokenSource::Effect,
                cannot_power_spells: false,
            },
            ManaToken {
                color: ManaColor::Gold,
                source: ManaTokenSource::Effect,
                cannot_power_spells: false,
            },
        ];

        let mut queue = EffectQueue::new();
        queue.push(CardEffect::PureMagic { amount: 4 }, None);
        let result = queue.drain(&mut state, 0);

        match result {
            DrainResult::NeedsChoice { options, resolution, .. } => {
                // Green (from green token) + White (from gold)
                assert_eq!(options.len(), 2);
                assert!(matches!(options[0], CardEffect::GainMove { amount: 4 }));
                assert!(matches!(options[1], CardEffect::GainInfluence { amount: 4 }));
                // Options are keyed by the basic color paid; gold stands in for White.
                assert!(matches!(
                    &resolution,
                    ChoiceResolution::PureMagicConsume { token_colors }
                        if *token_colors == vec![ManaColor::Green, ManaColor::White]
                ));
            }
            _ => panic!("Expected NeedsChoice"),
        }
    }

    #[test]
    fn pure_magic_needs_payable_mana_to_resolve() {
        let mut state = test_state();
        let effect = CardEffect::PureMagic { amount: 4 };
        assert!(!is_resolvable(&state, 0, &effect));
        // Mana A10: a crystal pays.
        state.players[0].crystals.green = 1;
        assert!(is_resolvable(&state, 0, &effect));
        // Outside Combat only Green/White grant an effect (Pure Magic S2).
        state.players[0].crystals = Crystals { red: 1, blue: 1, ..Crystals::default() };
        assert!(!is_resolvable(&state, 0, &effect));
    }

    #[test]
    fn decompose_is_resolvable() {
        let state = test_state();
        assert!(is_resolvable(
            &state,
            0,
            &CardEffect::Decompose {
                mode: mk_types::pending::EffectMode::Basic
            }
        ));
    }

    #[test]
    fn discard_for_attack_is_resolvable() {
        let attacks = vec![(
            BasicManaColor::Red,
            CardEffect::GainAttack {
                amount: 5,
                combat_type: CombatType::Melee,
                element: Element::Physical,
            },
        )];
        let effect = CardEffect::DiscardForAttack {
            attacks_by_color: attacks,
            destination: HandCardDestination::Removed,
        };

        // Outside combat: not resolvable even with a matching Action card.
        let mut state = test_state();
        state.players[0].hand = vec![CardId::from(CARD_RAGE)];
        assert!(!is_resolvable(&state, 0, &effect));

        // In combat with empty attacks_by_color: not resolvable.
        state.combat = Some(Box::new(CombatState::default()));
        assert!(!is_resolvable(
            &state,
            0,
            &CardEffect::DiscardForAttack {
                attacks_by_color: vec![],
                destination: HandCardDestination::Removed,
            }
        ));

        // In combat with matching Action card: resolvable when not excluded, rejected when excluded.
        assert!(is_resolvable(&state, 0, &effect));
        assert!(!is_resolvable_excluding_hand_index(
            &state,
            0,
            &effect,
            Some(0)
        ));

        // In combat with non-Action cards (Wound, Spell, Artifact): not resolvable.
        state.players[0].hand = vec![
            CardId::from(CARD_WOUND),
            CardId::from(CARD_FIREBALL),
            CardId::from(CARD_RUBY_RING),
        ];
        assert!(!is_resolvable(&state, 0, &effect));
    }

    // =========================================================================
    // HealUnit tests
    // =========================================================================

    #[test]
    fn heal_unit_no_wounded_skips() {
        let mut state = test_state();
        state.players[0].units.push(crate::make_unit("u0", TEST_UNIT_ID, 1, false)); // not wounded
        let mut queue = EffectQueue::new();
        queue.push(CardEffect::HealUnit { max_level: 4 }, None);
        let result = queue.drain(&mut state, 0);
        assert!(matches!(result, DrainResult::Complete));
        assert!(!state.players[0].units[0].wounded);
    }

    #[test]
    fn heal_unit_one_wounded_auto_heals() {
        let mut state = test_state();
        let mut u = crate::make_unit("u0", TEST_UNIT_ID, 2, false);
        u.wounded = true;
        state.players[0].units.push(u);
        let mut queue = EffectQueue::new();
        queue.push(CardEffect::HealUnit { max_level: 4 }, None);
        let result = queue.drain(&mut state, 0);
        assert!(matches!(result, DrainResult::Complete));
        assert!(!state.players[0].units[0].wounded);
    }

    #[test]
    fn heal_unit_level_filter_excludes_high_level() {
        let mut state = test_state();
        let mut u = crate::make_unit("u0", TEST_UNIT_ID, 3, false);
        u.wounded = true;
        state.players[0].units.push(u);
        let mut queue = EffectQueue::new();
        queue.push(CardEffect::HealUnit { max_level: 2 }, None);
        let result = queue.drain(&mut state, 0);
        assert!(matches!(result, DrainResult::Complete));
        // Unit should still be wounded (level 3 > max 2)
        assert!(state.players[0].units[0].wounded);
    }

    #[test]
    fn heal_unit_multiple_wounded_needs_choice() {
        let mut state = test_state();
        let mut u0 = crate::make_unit("u0", TEST_UNIT_ID, 1, false);
        u0.wounded = true;
        let mut u1 = crate::make_unit("u1", TEST_UNIT_ID, 2, false);
        u1.wounded = true;
        state.players[0].units.push(u0);
        state.players[0].units.push(u1);
        let mut queue = EffectQueue::new();
        queue.push(CardEffect::HealUnit { max_level: 4 }, None);
        let result = queue.drain(&mut state, 0);
        match result {
            DrainResult::NeedsChoice {
                options,
                resolution,
                ..
            } => {
                assert_eq!(options.len(), 2);
                assert!(matches!(
                    resolution,
                    ChoiceResolution::HealUnitTarget { .. }
                ));
            }
            _ => panic!("Expected NeedsChoice"),
        }
        // Both still wounded
        assert!(state.players[0].units[0].wounded);
        assert!(state.players[0].units[1].wounded);
    }

    #[test]
    fn heal_unit_choice_resolved_heals_selected() {
        let mut state = test_state();
        let mut u0 = crate::make_unit("u0", TEST_UNIT_ID, 1, false);
        u0.wounded = true;
        let mut u1 = crate::make_unit("u1", TEST_UNIT_ID, 2, false);
        u1.wounded = true;
        state.players[0].units.push(u0);
        state.players[0].units.push(u1);
        let mut queue = EffectQueue::new();
        queue.push(CardEffect::HealUnit { max_level: 4 }, None);
        let result = queue.drain(&mut state, 0);
        match result {
            DrainResult::NeedsChoice {
                options,
                continuation,
                resolution,
            } => {
                state.players[0].pending.active =
                    Some(ActivePending::Choice(PendingChoice {
                        card_id: None,
                        skill_id: None,
                        unit_instance_id: None,
                        options,
                        continuation: continuation
                            .into_iter()
                            .map(|q| ContinuationEntry {
                                effect: q.effect,
                                source_card_id: q.source_card_id,
                            })
                            .collect(),
                        movement_bonus_applied: false,
                        resolution,
                    }));
            }
            _ => panic!("Expected NeedsChoice"),
        }
        // Pick unit 1 (index 1)
        resolve_pending_choice(&mut state, 0, 1).unwrap();
        // Unit 0 still wounded, unit 1 healed
        assert!(state.players[0].units[0].wounded);
        assert!(!state.players[0].units[1].wounded);
    }

    // =========================================================================
    // Energy Flow tests
    // =========================================================================

    #[test]
    fn energy_flow_no_spent_units_skips() {
        let mut state = test_state();
        state.players[0].units.push(crate::make_unit("u0", TEST_UNIT_ID, 2, false)); // Ready, not spent
        let mut queue = EffectQueue::new();
        queue.push(CardEffect::EnergyFlow { heal: false }, None);
        let result = queue.drain(&mut state, 0);
        assert!(matches!(result, DrainResult::Complete));
        assert_eq!(state.players[0].units[0].state, UnitState::Ready);
    }

    #[test]
    fn energy_flow_one_spent_auto_readies() {
        let mut state = test_state();
        state.players[0].units.push({ let mut u = crate::make_unit("u0", TEST_UNIT_ID, 2, false); u.state = UnitState::Spent; u }); // Spent
        let mut queue = EffectQueue::new();
        queue.push(CardEffect::EnergyFlow { heal: false }, None);
        let result = queue.drain(&mut state, 0);
        assert!(matches!(result, DrainResult::Complete));
        assert_eq!(state.players[0].units[0].state, UnitState::Ready);
    }

    #[test]
    fn energy_flow_multiple_spent_needs_choice() {
        let mut state = test_state();
        state.players[0].units.push({ let mut u = crate::make_unit("u0", TEST_UNIT_ID, 1, false); u.state = UnitState::Spent; u });
        state.players[0].units.push({ let mut u = crate::make_unit("u1", TEST_UNIT_ID, 2, false); u.state = UnitState::Spent; u });
        let mut queue = EffectQueue::new();
        queue.push(CardEffect::EnergyFlow { heal: false }, None);
        let result = queue.drain(&mut state, 0);
        match result {
            DrainResult::NeedsChoice {
                options,
                resolution,
                ..
            } => {
                assert_eq!(options.len(), 2);
                assert!(matches!(
                    resolution,
                    ChoiceResolution::EnergyFlowTarget { .. }
                ));
            }
            _ => panic!("Expected NeedsChoice"),
        }
    }

    #[test]
    fn energy_flow_heal_readies_and_heals_wounded() {
        let mut state = test_state();
        let mut u = { let mut u = crate::make_unit("u0", TEST_UNIT_ID, 2, false); u.state = UnitState::Spent; u };
        u.wounded = true;
        state.players[0].units.push(u);
        let mut queue = EffectQueue::new();
        queue.push(CardEffect::EnergyFlow { heal: true }, None);
        let result = queue.drain(&mut state, 0);
        assert!(matches!(result, DrainResult::Complete));
        assert_eq!(state.players[0].units[0].state, UnitState::Ready);
        assert!(!state.players[0].units[0].wounded);
    }

    #[test]
    fn energy_flow_no_heal_keeps_wound() {
        let mut state = test_state();
        let mut u = { let mut u = crate::make_unit("u0", TEST_UNIT_ID, 2, false); u.state = UnitState::Spent; u };
        u.wounded = true;
        state.players[0].units.push(u);
        let mut queue = EffectQueue::new();
        queue.push(CardEffect::EnergyFlow { heal: false }, None);
        let result = queue.drain(&mut state, 0);
        assert!(matches!(result, DrainResult::Complete));
        assert_eq!(state.players[0].units[0].state, UnitState::Ready);
        assert!(state.players[0].units[0].wounded); // Still wounded
    }

    #[test]
    fn energy_flow_choice_resolved_readies_selected() {
        let mut state = test_state();
        state.players[0].units.push({ let mut u = crate::make_unit("u0", TEST_UNIT_ID, 1, false); u.state = UnitState::Spent; u });
        state.players[0].units.push({ let mut u = crate::make_unit("u1", TEST_UNIT_ID, 2, false); u.state = UnitState::Spent; u });
        let mut queue = EffectQueue::new();
        queue.push(CardEffect::EnergyFlow { heal: true }, None);
        let result = queue.drain(&mut state, 0);
        match result {
            DrainResult::NeedsChoice {
                options,
                continuation,
                resolution,
            } => {
                state.players[0].pending.active =
                    Some(ActivePending::Choice(PendingChoice {
                        card_id: None,
                        skill_id: None,
                        unit_instance_id: None,
                        options,
                        continuation: continuation
                            .into_iter()
                            .map(|q| ContinuationEntry {
                                effect: q.effect,
                                source_card_id: q.source_card_id,
                            })
                            .collect(),
                        movement_bonus_applied: false,
                        resolution,
                    }));
            }
            _ => panic!("Expected NeedsChoice"),
        }
        // Pick unit 1 (index 1)
        resolve_pending_choice(&mut state, 0, 1).unwrap();
        // Unit 0 still spent, unit 1 readied and healed
        assert_eq!(state.players[0].units[0].state, UnitState::Spent);
        assert_eq!(state.players[0].units[1].state, UnitState::Ready);
    }

    // =========================================================================
    // Possess Enemy tests
    // =========================================================================

    #[test]
    fn possess_enemy_without_eligible_enemies_skips() {
        let mut state = test_state();
        state.combat = Some(Box::new(CombatState {
            enemies: vec![make_combat_enemy(
                TEST_ENEMY_INSTANCE_0,
                ENEMY_PROWLERS,
                true,
            )],
            ..Default::default()
        }));
        let mut queue = EffectQueue::new();
        queue.push(CardEffect::PossessEnemy, None);

        assert!(matches!(queue.drain(&mut state, 0), DrainResult::Complete));
        assert!(state.active_modifiers.is_empty());
        assert_eq!(state.players[0].combat_accumulator.attack.normal, 0);
    }

    #[test]
    fn possess_enemy_auto_resolves_single_eligible_enemy() {
        // In RangedSiege (default phase): skips attack and queues PossessPendingAttack (0 attack now).
        let mut state = test_state();
        state.combat = Some(Box::new(CombatState {
            enemies: vec![make_combat_enemy(
                TEST_ENEMY_INSTANCE_0,
                ENEMY_PROWLERS,
                false,
            )],
            ..Default::default()
        }));
        let mut queue = EffectQueue::new();
        queue.push(CardEffect::PossessEnemy, None);

        assert!(matches!(queue.drain(&mut state, 0), DrainResult::Complete));
        assert_eq!(state.players[0].combat_accumulator.attack.normal, 0);
        assert!(state.active_modifiers.iter().any(|modifier| matches!(
            &modifier.effect,
            ModifierEffect::EnemySkipAttack
        )));
        assert!(state.active_modifiers.iter().any(|modifier| matches!(
            &modifier.effect,
            ModifierEffect::PossessPendingAttack {
                possessed_enemy_id,
                attack_amount: 4,
                element: Element::Physical,
                elements: Some(ElementalValues {
                    physical: 4,
                    fire: 0,
                    ice: 0,
                    cold_fire: 0,
                }),
                mana_overload_bonus: 0,
            } if possessed_enemy_id == TEST_ENEMY_INSTANCE_0
        )));

        // In Attack phase: skips attack and grants Melee attack immediately.
        let mut attack_state = test_state();
        attack_state.combat = Some(Box::new(CombatState {
            phase: CombatPhase::Attack,
            enemies: vec![make_combat_enemy(
                TEST_ENEMY_INSTANCE_0,
                ENEMY_PROWLERS,
                false,
            )],
            ..Default::default()
        }));
        let mut attack_queue = EffectQueue::new();
        attack_queue.push(CardEffect::PossessEnemy, None);

        assert!(matches!(
            attack_queue.drain(&mut attack_state, 0),
            DrainResult::Complete
        ));
        assert_eq!(attack_state.players[0].combat_accumulator.attack.normal, 4);
        assert!(attack_state.active_modifiers.iter().any(|modifier| matches!(
            &modifier.effect,
            ModifierEffect::EnemySkipAttack
        )));
        assert!(attack_state.active_modifiers.iter().any(|modifier| matches!(
            &modifier.effect,
            ModifierEffect::PossessAttackRestriction {
                possessed_enemy_id,
                attack_amount: 4,
                element: Element::Physical,
                elements: Some(ElementalValues {
                    physical: 4,
                    fire: 0,
                    ice: 0,
                    cold_fire: 0,
                }),
                also_siege: false,
            } if possessed_enemy_id == TEST_ENEMY_INSTANCE_0
        )));
    }

    #[test]
    fn possess_enemy_presents_choice_for_multiple_eligible_enemies() {
        let mut state = test_state();
        state.combat = Some(Box::new(CombatState {
            enemies: vec![
                make_combat_enemy(
                    TEST_ENEMY_INSTANCE_0,
                    ENEMY_PROWLERS,
                    false,
                ),
                make_combat_enemy(
                    TEST_ENEMY_INSTANCE_1,
                    ENEMY_DIGGERS,
                    false,
                ),
            ],
            ..Default::default()
        }));
        let mut queue = EffectQueue::new();
        queue.push(CardEffect::PossessEnemy, None);

        match queue.drain(&mut state, 0) {
            DrainResult::NeedsChoice { options, resolution, .. } => {
                assert_eq!(options.len(), 2);
                assert!(matches!(
                    resolution,
                    ChoiceResolution::PossessEnemyTarget { eligible_enemy_ids }
                        if eligible_enemy_ids == vec![
                            TEST_ENEMY_INSTANCE_0.to_string(),
                            TEST_ENEMY_INSTANCE_1.to_string(),
                        ]
                ));
            }
            other => panic!("Expected NeedsChoice, got {:?}", other),
        }
        assert!(state.active_modifiers.is_empty());
        assert_eq!(state.players[0].combat_accumulator.attack.normal, 0);
    }

    // =========================================================================
    // Mana Bolt tests
    // =========================================================================

    fn make_mana_token(color: ManaColor) -> ManaToken {
        ManaToken {
            color,
            source: ManaTokenSource::Effect,
            cannot_power_spells: false,
        }
    }

    #[test]
    fn mana_bolt_no_combat_skips() {
        let mut state = test_state(); // No combat
        state.players[0].pure_mana.push(make_mana_token(ManaColor::Blue));
        let mut queue = EffectQueue::new();
        queue.push(CardEffect::ManaBolt { base_value: 8 }, None);
        let result = queue.drain(&mut state, 0);
        assert!(matches!(result, DrainResult::Complete));
        // Token not consumed
        assert_eq!(state.players[0].pure_mana.len(), 1);
    }

    #[test]
    fn mana_bolt_no_tokens_skips() {
        let mut state = combat_state();
        // No tokens at all
        let mut queue = EffectQueue::new();
        queue.push(CardEffect::ManaBolt { base_value: 8 }, None);
        let result = queue.drain(&mut state, 0);
        assert!(matches!(result, DrainResult::Complete));
    }

    #[test]
    fn mana_bolt_single_blue_token_auto() {
        let mut state = combat_state();
        state.players[0].pure_mana.push(make_mana_token(ManaColor::Blue));
        let mut queue = EffectQueue::new();
        queue.push(CardEffect::ManaBolt { base_value: 8 }, None);
        let result = queue.drain(&mut state, 0);
        assert!(matches!(result, DrainResult::Complete));
        // Token consumed
        assert!(state.players[0].pure_mana.is_empty());
        // Should have gained Melee Ice 8 attack
        assert_eq!(state.players[0].combat_accumulator.attack.normal, 8);
    }

    #[test]
    fn mana_bolt_single_red_token() {
        let mut state = combat_state();
        state.players[0].pure_mana.push(make_mana_token(ManaColor::Red));
        let mut queue = EffectQueue::new();
        queue.push(CardEffect::ManaBolt { base_value: 8 }, None);
        let result = queue.drain(&mut state, 0);
        assert!(matches!(result, DrainResult::Complete));
        assert!(state.players[0].pure_mana.is_empty());
        // Red = Melee ColdFire (base-1) = 7
        assert_eq!(state.players[0].combat_accumulator.attack.normal, 7);
    }

    #[test]
    fn mana_bolt_gold_token_fills_gaps() {
        let mut state = combat_state();
        state.players[0].pure_mana.push(make_mana_token(ManaColor::Gold));
        let mut queue = EffectQueue::new();
        queue.push(CardEffect::ManaBolt { base_value: 8 }, None);
        let result = queue.drain(&mut state, 0);
        // Gold with no basic tokens → 4 options (one per basic color)
        match result {
            DrainResult::NeedsChoice {
                options,
                resolution,
                ..
            } => {
                assert_eq!(options.len(), 4);
                // Options are keyed by the basic color paid; gold stands in for each.
                assert!(matches!(
                    resolution,
                    ChoiceResolution::ManaBoltTokenSelect { token_options }
                        if token_options.iter().map(|option| option.0).collect::<Vec<_>>()
                            == ALL_BASIC_MANA_COLORS.map(ManaColor::from).to_vec()
                ));
            }
            _ => panic!("Expected NeedsChoice for gold token with all 4 options"),
        }
    }

    #[test]
    fn mana_bolt_multiple_tokens_needs_choice() {
        let mut state = combat_state();
        state.players[0].pure_mana.push(make_mana_token(ManaColor::Blue));
        state.players[0].pure_mana.push(make_mana_token(ManaColor::Red));
        let mut queue = EffectQueue::new();
        queue.push(CardEffect::ManaBolt { base_value: 8 }, None);
        let result = queue.drain(&mut state, 0);
        match result {
            DrainResult::NeedsChoice {
                options,
                resolution,
                ..
            } => {
                assert_eq!(options.len(), 2);
                assert!(matches!(
                    resolution,
                    ChoiceResolution::ManaBoltTokenSelect { token_options }
                        if token_options.iter().map(|option| option.0).collect::<Vec<_>>()
                            == vec![ManaColor::Red, ManaColor::Blue]
                ));
            }
            _ => panic!("Expected NeedsChoice"),
        }
    }

    #[test]
    fn mana_bolt_powered_base_value_11() {
        let mut state = combat_state();
        state.players[0].pure_mana.push(make_mana_token(ManaColor::Blue));
        let mut queue = EffectQueue::new();
        queue.push(CardEffect::ManaBolt { base_value: 11 }, None);
        let result = queue.drain(&mut state, 0);
        assert!(matches!(result, DrainResult::Complete));
        assert!(state.players[0].pure_mana.is_empty());
        // Blue = Melee Ice 11
        assert_eq!(state.players[0].combat_accumulator.attack.normal, 11);
    }

    #[test]
    fn mana_bolt_black_token_ignored() {
        let mut state = combat_state();
        state.players[0].pure_mana.push(make_mana_token(ManaColor::Black));
        let mut queue = EffectQueue::new();
        queue.push(CardEffect::ManaBolt { base_value: 8 }, None);
        let result = queue.drain(&mut state, 0);
        assert!(matches!(result, DrainResult::Complete));
        // Black not usable — token should still be there
        assert_eq!(state.players[0].pure_mana.len(), 1);
    }

    // =========================================================================
    // Offering (DiscardForCrystal) tests
    // =========================================================================

    #[test]
    fn discard_for_crystal_optional_skip() {
        let mut state = test_state();
        state.players[0].hand = vec![CardId::from(CARD_MARCH)]; // Green card
        let mut queue = EffectQueue::new();
        queue.push(CardEffect::DiscardForCrystal { optional: true }, None);
        let result = queue.drain(&mut state, 0);
        match result {
            DrainResult::NeedsChoice {
                options,
                continuation,
                resolution,
                ..
            } => {
                // 2 options: skip + march
                assert_eq!(options.len(), 2);
                state.players[0].pending.active =
                    Some(ActivePending::Choice(PendingChoice {
                        card_id: None,
                        skill_id: None,
                        unit_instance_id: None,
                        options,
                        continuation: continuation
                            .into_iter()
                            .map(|q| ContinuationEntry {
                                effect: q.effect,
                                source_card_id: q.source_card_id,
                            })
                            .collect(),
                        movement_bonus_applied: false,
                        resolution,
                    }));
            }
            _ => panic!("Expected NeedsChoice"),
        }
        // Choose index 0 = skip
        resolve_pending_choice(&mut state, 0, 0).unwrap();
        // Card still in hand, no crystal gained
        assert_eq!(state.players[0].hand.len(), 1);
        assert_eq!(state.players[0].crystals.green, 0);
    }

    #[test]
    fn discard_for_crystal_discard_one_card() {
        let mut state = test_state();
        state.players[0].hand = vec![CardId::from(CARD_MARCH)]; // Green card
        let mut queue = EffectQueue::new();
        queue.push(CardEffect::DiscardForCrystal { optional: true }, None);
        let result = queue.drain(&mut state, 0);
        match result {
            DrainResult::NeedsChoice {
                options,
                continuation,
                resolution,
                ..
            } => {
                state.players[0].pending.active =
                    Some(ActivePending::Choice(PendingChoice {
                        card_id: None,
                        skill_id: None,
                        unit_instance_id: None,
                        options,
                        continuation: continuation
                            .into_iter()
                            .map(|q| ContinuationEntry {
                                effect: q.effect,
                                source_card_id: q.source_card_id,
                            })
                            .collect(),
                        movement_bonus_applied: false,
                        resolution,
                    }));
            }
            _ => panic!("Expected NeedsChoice"),
        }
        // Choose index 1 = discard march (Green)
        resolve_pending_choice(&mut state, 0, 1).unwrap();
        // Card moved to discard, crystal gained
        assert!(state.players[0].hand.is_empty());
        assert_eq!(state.players[0].discard.len(), 1);
        assert_eq!(state.players[0].crystals.green, 1);
    }

    #[test]
    fn discard_for_crystal_wound_not_eligible() {
        let mut state = test_state();
        state.players[0].hand = vec![CardId::from(CARD_WOUND)]; // Only wounds
        let mut queue = EffectQueue::new();
        queue.push(CardEffect::DiscardForCrystal { optional: true }, None);
        let result = queue.drain(&mut state, 0);
        // No eligible cards → skip
        assert!(matches!(result, DrainResult::Complete));
    }

    #[test]
    fn offering_full_compound_basic() {
        // Test the full offering basic effect: GainCrystal(Red) + 3x DiscardForCrystal(optional)
        let mut state = test_state();
        state.players[0].hand = vec![]; // Empty hand — nothing to discard
        let mut queue = EffectQueue::new();
        queue.push(
            CardEffect::Compound {
                effects: vec![
                    CardEffect::GainCrystal {
                        color: Some(BasicManaColor::Red),
                    },
                    CardEffect::DiscardForCrystal { optional: true },
                    CardEffect::DiscardForCrystal { optional: true },
                    CardEffect::DiscardForCrystal { optional: true },
                ],
            },
            None,
        );
        let result = queue.drain(&mut state, 0);
        assert!(matches!(result, DrainResult::Complete));
        // Should have gained 1 Red crystal from GainCrystal, 3 DFCs skipped (no hand cards)
        assert_eq!(state.players[0].crystals.red, 1);
    }

    #[test]
    fn discard_for_crystal_non_optional_auto_selects() {
        let mut state = test_state();
        state.players[0].hand = vec![CardId::from(CARD_RAGE)]; // Red card, only one
        let mut queue = EffectQueue::new();
        queue.push(CardEffect::DiscardForCrystal { optional: false }, None);
        let result = queue.drain(&mut state, 0);
        assert!(matches!(result, DrainResult::Complete));
        // Auto-selected: card discarded, crystal gained
        assert!(state.players[0].hand.is_empty());
        assert_eq!(state.players[0].crystals.red, 1);
    }

    // =========================================================================
    // DiscardForCrystal — colorless artifact tests
    // =========================================================================

    #[test]
    fn discard_for_crystal_colorless_single_auto() {
        // Single colorless artifact in hand, non-optional → auto-discards → color choice
        let mut state = test_state();
        state.players[0].hand = vec![CardId::from(CARD_ENDLESS_BAG_OF_GOLD)];
        let mut queue = EffectQueue::new();
        queue.push(CardEffect::DiscardForCrystal { optional: false }, None);
        let result = queue.drain(&mut state, 0);
        // Auto-discard fires, but colorless → NeedsChoice with 4 crystal colors
        match result {
            DrainResult::NeedsChoice {
                options,
                continuation,
                resolution,
                ..
            } => {
                assert_eq!(options.len(), 4); // Red, Blue, Green, White
                state.players[0].pending.active =
                    Some(ActivePending::Choice(PendingChoice {
                        card_id: None,
                        skill_id: None,
                        unit_instance_id: None,
                        options,
                        continuation: continuation
                            .into_iter()
                            .map(|q| ContinuationEntry {
                                effect: q.effect,
                                source_card_id: q.source_card_id,
                            })
                            .collect(),
                        movement_bonus_applied: false,
                        resolution,
                    }));
            }
            _ => panic!("Expected NeedsChoice for crystal color, got {:?}", result),
        }
        // Card already discarded during auto-select
        assert!(state.players[0].hand.is_empty());
        assert_eq!(state.players[0].discard.len(), 1);
        // Pick Red (index 0)
        resolve_pending_choice(&mut state, 0, 0).unwrap();
        assert_eq!(state.players[0].crystals.red, 1);
    }

    #[test]
    fn discard_for_crystal_colorless_multi() {
        // Multiple cards including a colorless artifact → pick artifact → color choice
        let mut state = test_state();
        state.players[0].hand = vec![
            CardId::from(CARD_MARCH),                // Green
            CardId::from(CARD_ENDLESS_BAG_OF_GOLD),  // Colorless
        ];
        let mut queue = EffectQueue::new();
        queue.push(CardEffect::DiscardForCrystal { optional: false }, None);
        let result = queue.drain(&mut state, 0);
        // 2 eligible → NeedsChoice for card selection
        match result {
            DrainResult::NeedsChoice {
                options,
                continuation,
                resolution,
                ..
            } => {
                assert_eq!(options.len(), 2);
                state.players[0].pending.active =
                    Some(ActivePending::Choice(PendingChoice {
                        card_id: None,
                        skill_id: None,
                        unit_instance_id: None,
                        options,
                        continuation: continuation
                            .into_iter()
                            .map(|q| ContinuationEntry {
                                effect: q.effect,
                                source_card_id: q.source_card_id,
                            })
                            .collect(),
                        movement_bonus_applied: false,
                        resolution,
                    }));
            }
            _ => panic!("Expected NeedsChoice for card selection"),
        }
        // Choose index 1 = endless_bag_of_gold (colorless)
        resolve_pending_choice(&mut state, 0, 1).unwrap();
        // Now we should have a new pending choice for crystal color
        assert!(state.players[0].pending.active.is_some());
        match &state.players[0].pending.active {
            Some(ActivePending::Choice(choice)) => {
                assert_eq!(choice.options.len(), 4); // 4 crystal colors
            }
            other => panic!("Expected Choice pending for crystal color, got {:?}", other),
        }
        // Pick Blue (index 1)
        resolve_pending_choice(&mut state, 0, 1).unwrap();
        assert_eq!(state.players[0].crystals.blue, 1);
        assert_eq!(state.players[0].hand.len(), 1); // march still in hand
    }

    #[test]
    fn discard_for_crystal_colored_unchanged() {
        // Regression: normal colored card still auto-grants matching crystal
        let mut state = test_state();
        state.players[0].hand = vec![CardId::from(CARD_RAGE)]; // Red card
        let mut queue = EffectQueue::new();
        queue.push(CardEffect::DiscardForCrystal { optional: false }, None);
        let result = queue.drain(&mut state, 0);
        assert!(matches!(result, DrainResult::Complete));
        assert!(state.players[0].hand.is_empty());
        assert_eq!(state.players[0].crystals.red, 1);
    }

    // =========================================================================
    // Sacrifice tests
    // =========================================================================

    #[test]
    fn sacrifice_no_combat_skips() {
        let mut state = test_state(); // No combat
        state.players[0].crystals.green = 2;
        state.players[0].crystals.red = 2;
        let mut queue = EffectQueue::new();
        queue.push(CardEffect::Sacrifice, None);
        let result = queue.drain(&mut state, 0);
        assert!(matches!(result, DrainResult::Complete));
    }

    #[test]
    fn sacrifice_no_pairs_skips() {
        let mut state = combat_state();
        state.players[0].crystals.red = 1; // Only red, no partner
        let mut queue = EffectQueue::new();
        queue.push(CardEffect::Sacrifice, None);
        let result = queue.drain(&mut state, 0);
        assert!(matches!(result, DrainResult::Complete));
    }

    #[test]
    fn sacrifice_green_red_pair_siege_fire() {
        let mut state = combat_state();
        state.players[0].crystals.green = 2;
        state.players[0].crystals.red = 1;
        // Only Green+Red pair available (1 pair), auto-selected
        let mut queue = EffectQueue::new();
        queue.push(CardEffect::Sacrifice, None);
        let result = queue.drain(&mut state, 0);
        assert!(matches!(result, DrainResult::Complete));
        // 1 pair: Siege Fire 4 attack
        assert_eq!(state.players[0].combat_accumulator.attack.siege, 4);
        // Crystals: green 2→1, red 1→0
        assert_eq!(state.players[0].crystals.green, 1);
        assert_eq!(state.players[0].crystals.red, 0);
        // Mana tokens: 1 green + 1 red
        assert_eq!(state.players[0].pure_mana.len(), 2);
    }

    #[test]
    fn sacrifice_white_blue_pair_ranged_ice() {
        let mut state = combat_state();
        state.players[0].crystals.white = 2;
        state.players[0].crystals.blue = 2;
        // Only White+Blue pair available (2 pairs), auto-selected
        let mut queue = EffectQueue::new();
        queue.push(CardEffect::Sacrifice, None);
        let result = queue.drain(&mut state, 0);
        assert!(matches!(result, DrainResult::Complete));
        // 2 pairs: Ranged Ice 6 * 2 = 12 attack
        assert_eq!(state.players[0].combat_accumulator.attack.ranged, 12);
        // Crystals: white 2→0, blue 2→0
        assert_eq!(state.players[0].crystals.white, 0);
        assert_eq!(state.players[0].crystals.blue, 0);
        // Tokens: 2 white + 2 blue = 4
        assert_eq!(state.players[0].pure_mana.len(), 4);
    }

    #[test]
    fn sacrifice_multiple_pair_types_needs_choice() {
        let mut state = combat_state();
        state.players[0].crystals.green = 1;
        state.players[0].crystals.red = 1;
        state.players[0].crystals.blue = 1;
        // Green+Red (1 pair) and Green+Blue (1 pair) both available
        let mut queue = EffectQueue::new();
        queue.push(CardEffect::Sacrifice, None);
        let result = queue.drain(&mut state, 0);
        match result {
            DrainResult::NeedsChoice {
                options,
                resolution,
                ..
            } => {
                assert_eq!(options.len(), 2);
                assert!(matches!(
                    resolution,
                    ChoiceResolution::SacrificePairSelect { .. }
                ));
            }
            _ => panic!("Expected NeedsChoice for multiple pair types"),
        }
    }

    #[test]
    fn sacrifice_asymmetric_crystals_uses_min() {
        let mut state = combat_state();
        state.players[0].crystals.green = 3;
        state.players[0].crystals.red = 1;
        // min(3, 1) = 1 pair
        let mut queue = EffectQueue::new();
        queue.push(CardEffect::Sacrifice, None);
        let result = queue.drain(&mut state, 0);
        assert!(matches!(result, DrainResult::Complete));
        assert_eq!(state.players[0].combat_accumulator.attack.siege, 4); // 1 pair * 4
        assert_eq!(state.players[0].crystals.green, 2); // 3→2
        assert_eq!(state.players[0].crystals.red, 0); // 1→0
    }

    // =========================================================================
    // Mana Claim tests
    // =========================================================================

    fn make_source_die(id: &str, color: ManaColor) -> SourceDie {
        SourceDie {
            id: SourceDieId::from(id),
            color,
            is_depleted: false,
            taken_by_player_id: None,
        }
    }

    #[test]
    fn mana_claim_no_basic_dice_skips() {
        let mut state = test_state();
        // Only gold and black dice
        state.source.dice = vec![
            make_source_die("d0", ManaColor::Gold),
            make_source_die("d1", ManaColor::Black),
        ];
        let mut queue = EffectQueue::new();
        queue.push(CardEffect::ManaClaim { with_curse: false }, None);
        let result = queue.drain(&mut state, 0);
        assert!(matches!(result, DrainResult::Complete));
    }

    #[test]
    fn mana_claim_single_die_goes_to_mode_choice() {
        let mut state = test_state();
        state.source.dice = vec![make_source_die("d0", ManaColor::Blue)];
        let mut queue = EffectQueue::new();
        queue.push(CardEffect::ManaClaim { with_curse: false }, None);
        let result = queue.drain(&mut state, 0);
        // Single die auto-selected → mode choice pending
        assert!(matches!(result, DrainResult::PendingSet));
        assert!(state.players[0].pending.active.is_some());
        match &state.players[0].pending.active {
            Some(ActivePending::Choice(pc)) => {
                assert_eq!(pc.options.len(), 2); // burst vs sustained
                assert!(matches!(
                    pc.resolution,
                    ChoiceResolution::ManaClaimModeSelect { .. }
                ));
            }
            _ => panic!("Expected mode choice pending"),
        }
    }

    #[test]
    fn mana_claim_multiple_dice_needs_choice() {
        let mut state = test_state();
        state.source.dice = vec![
            make_source_die("d0", ManaColor::Blue),
            make_source_die("d1", ManaColor::Red),
        ];
        let mut queue = EffectQueue::new();
        queue.push(CardEffect::ManaClaim { with_curse: false }, None);
        let result = queue.drain(&mut state, 0);
        match result {
            DrainResult::NeedsChoice {
                options,
                resolution,
                ..
            } => {
                assert_eq!(options.len(), 2);
                assert!(matches!(
                    resolution,
                    ChoiceResolution::ManaClaimDieSelect { .. }
                ));
            }
            _ => panic!("Expected NeedsChoice for die selection"),
        }
    }

    #[test]
    fn mana_claim_burst_grants_3_tokens() {
        let mut state = test_state();
        state.source.dice = vec![make_source_die("d0", ManaColor::Blue)];
        let mut queue = EffectQueue::new();
        queue.push(CardEffect::ManaClaim { with_curse: false }, None);
        let _result = queue.drain(&mut state, 0);
        // Mode choice is now pending; resolve with index 0 = burst
        resolve_pending_choice(&mut state, 0, 0).unwrap();
        // Should have 3 blue tokens
        assert_eq!(state.players[0].pure_mana.len(), 3);
        assert!(state.players[0].pure_mana.iter().all(|t| t.color == ManaColor::Blue));
        // Die should be marked as claimed
        assert_eq!(
            state.source.dice[0].taken_by_player_id,
            Some(PlayerId::from("p1"))
        );
    }

    #[test]
    fn mana_claim_sustained_adds_modifier_without_immediate_token_and_grants_next_turn() {
        let mut state = test_state();
        state.source.dice = vec![make_source_die("d0", ManaColor::Green)];
        let mut queue = EffectQueue::new();
        queue.push(CardEffect::ManaClaim { with_curse: false }, None);
        let _result = queue.drain(&mut state, 0);
        // Mode choice pending; resolve with index 1 = sustained
        resolve_pending_choice(&mut state, 0, 1).unwrap();
        // Sustained starts on the next turn — no immediate token on casting turn
        assert!(state.players[0].pure_mana.is_empty());
        // Should have ManaClaimSustained modifier
        assert!(state.active_modifiers.iter().any(|m| matches!(
            &m.effect,
            ModifierEffect::ManaClaimSustained { color, .. } if *color == BasicManaColor::Green
        )));
        // Die marked as claimed
        assert_eq!(
            state.source.dice[0].taken_by_player_id,
            Some(PlayerId::from("p1"))
        );
        // Starting the caster's next turn grants 1 Green token
        crate::end_turn::start_player_turn(&mut state, 0);
        assert_eq!(state.players[0].pure_mana.len(), 1);
        assert_eq!(state.players[0].pure_mana[0].color, ManaColor::Green);
    }

    #[test]
    fn mana_claim_invalid_mode_index_direct_leaves_die_unclaimed() {
        let mut state = test_state();
        state.source.dice = vec![make_source_die("d0", ManaColor::Red)];
        let mut queue = EffectQueue::new();
        queue.push(CardEffect::ManaClaim { with_curse: true }, None);
        let _result = queue.drain(&mut state, 0);
        // Call mana_claim::resolve_choice directly to verify the defense-in-depth
        // guard inside execute_mana_claim_mode rejects choice_index > 1 before mutating.
        let Some(ActivePending::Choice(choice)) = state.players[0].pending.active.take() else {
            panic!("expected ManaClaimModeSelect choice");
        };
        assert!(super::mana_claim::resolve_choice(&mut state, 0, 2, choice, None).is_err());
        assert!(state.source.dice[0].taken_by_player_id.is_none());
        assert!(state.active_modifiers.is_empty());
        assert!(state.players[0].pure_mana.is_empty());
        assert!(state.players[0].pending.has_active());
    }

    #[test]
    fn mana_claim_with_curse_pushes_mana_curse_for_burst_and_sustained() {
        for mode_index in [0, 1] {
            let mut state = test_state();
            state.source.dice = vec![make_source_die("d0", ManaColor::Red)];
            let mut queue = EffectQueue::new();
            queue.push(CardEffect::ManaClaim { with_curse: true }, None);
            let _result = queue.drain(&mut state, 0);
            resolve_pending_choice(&mut state, 0, mode_index).unwrap();
            assert!(
                state.active_modifiers.iter().any(|m| {
                    m.duration == ModifierDuration::Round
                        && m.scope == ModifierScope::OtherPlayers
                        && matches!(
                            &m.effect,
                            ModifierEffect::ManaCurse {
                                color: BasicManaColor::Red,
                                claimed_die_id,
                                wounded_player_ids_this_turn,
                            } if claimed_die_id.as_str() == "d0"
                                && wounded_player_ids_this_turn.is_empty()
                        )
                }),
                "mode_index={mode_index} must install Round/OtherPlayers ManaCurse modifier"
            );
        }
    }

    #[test]
    fn mana_claim_depleted_die_not_eligible() {
        let mut state = test_state();
        let mut die = make_source_die("d0", ManaColor::Blue);
        die.is_depleted = true;
        state.source.dice = vec![die];
        let mut queue = EffectQueue::new();
        queue.push(CardEffect::ManaClaim { with_curse: false }, None);
        let result = queue.drain(&mut state, 0);
        assert!(matches!(result, DrainResult::Complete));
    }

    #[test]
    fn mana_claim_already_taken_die_not_eligible() {
        let mut state = test_state();
        let mut die = make_source_die("d0", ManaColor::Blue);
        die.taken_by_player_id = Some(PlayerId::from("p2"));
        state.source.dice = vec![die];
        let mut queue = EffectQueue::new();
        queue.push(CardEffect::ManaClaim { with_curse: false }, None);
        let result = queue.drain(&mut state, 0);
        assert!(matches!(result, DrainResult::Complete));
    }

    #[test]
    fn mana_claim_with_curse_solo_no_crash() {
        let mut state = test_state();
        state.source.dice = vec![make_source_die("d0", ManaColor::Red)];
        let mut queue = EffectQueue::new();
        queue.push(CardEffect::ManaClaim { with_curse: true }, None);
        let _result = queue.drain(&mut state, 0);
        // Burst mode
        resolve_pending_choice(&mut state, 0, 0).unwrap();
        // Should still work fine — curse is a no-op in solo
        assert_eq!(state.players[0].pure_mana.len(), 3);
    }

    #[test]
    fn synthetic_out_of_range_multi_step_choices_fall_through_to_chosen_effect_and_continuation() {
        let cases = [
            (
                ChoiceResolution::ManaClaimDieSelect {
                    with_curse: false,
                    die_ids: Vec::new(),
                    die_colors: Vec::new(),
                },
                vec![CardEffect::GainMove { amount: 2 }],
                0,
            ),
            (
                ChoiceResolution::WingsOfNightTarget {
                    eligible_enemy_ids: Vec::new(),
                    targets_so_far: 1,
                },
                vec![CardEffect::Noop, CardEffect::GainMove { amount: 2 }],
                1,
            ),
            (
                ChoiceResolution::ReadyUnitsBudgetSelect {
                    eligible_unit_indices: Vec::new(),
                    remaining_levels: 3,
                },
                vec![CardEffect::Noop, CardEffect::GainMove { amount: 2 }],
                1,
            ),
        ];

        for (resolution, options, choice_index) in cases {
            let mut state = test_state();
            state.players[0].pending.active = Some(ActivePending::Choice(PendingChoice {
                card_id: Some(CardId::from(CARD_MARCH)),
                skill_id: None,
                unit_instance_id: None,
                options,
                continuation: vec![ContinuationEntry {
                    effect: CardEffect::GainInfluence { amount: 3 },
                    source_card_id: Some(CardId::from(CARD_MARCH)),
                }],
                movement_bonus_applied: false,
                resolution,
            }));

            resolve_pending_choice(&mut state, 0, choice_index).unwrap();

            assert!(state.players[0].pending.active.is_none());
            assert_eq!(state.players[0].move_points, 2);
            assert_eq!(state.players[0].influence_points, 3);
        }
    }

    // =========================================================================
    // is_resolvable tests for new spells
    // =========================================================================

    #[test]
    fn energy_flow_is_resolvable_with_spent_units() {
        let mut state = test_state();
        state.players[0].units.push({ let mut u = crate::make_unit("u0", TEST_UNIT_ID, 2, false); u.state = UnitState::Spent; u });
        assert!(is_resolvable(
            &state,
            0,
            &CardEffect::EnergyFlow { heal: false }
        ));
    }

    #[test]
    fn energy_flow_not_resolvable_without_spent_units() {
        let mut state = test_state();
        state.players[0].units.push(crate::make_unit("u0", TEST_UNIT_ID, 2, false)); // Ready
        assert!(!is_resolvable(
            &state,
            0,
            &CardEffect::EnergyFlow { heal: false }
        ));
    }

    #[test]
    fn mana_bolt_is_resolvable_with_non_black_token() {
        let mut state = combat_state();
        state.players[0].pure_mana.push(make_mana_token(ManaColor::Blue));
        assert!(is_resolvable(
            &state,
            0,
            &CardEffect::ManaBolt { base_value: 8 }
        ));
    }

    #[test]
    fn mana_bolt_not_resolvable_with_only_black() {
        let mut state = combat_state();
        state.players[0].pure_mana.push(make_mana_token(ManaColor::Black));
        assert!(!is_resolvable(
            &state,
            0,
            &CardEffect::ManaBolt { base_value: 8 }
        ));
    }

    #[test]
    fn sacrifice_is_resolvable_with_pair() {
        let mut state = combat_state();
        state.players[0].crystals.green = 1;
        state.players[0].crystals.red = 1;
        assert!(is_resolvable(&state, 0, &CardEffect::Sacrifice));
    }

    #[test]
    fn sacrifice_not_resolvable_without_pair() {
        let mut state = combat_state();
        state.players[0].crystals.red = 1; // Only red, no matching partner
        assert!(!is_resolvable(&state, 0, &CardEffect::Sacrifice));
    }

    #[test]
    fn mana_claim_is_resolvable_with_basic_die() {
        let mut state = test_state();
        state.source.dice = vec![make_source_die("d0", ManaColor::Blue)];
        assert!(is_resolvable(
            &state,
            0,
            &CardEffect::ManaClaim { with_curse: false }
        ));
    }

    #[test]
    fn mana_claim_not_resolvable_without_basic_die() {
        let mut state = test_state();
        state.source.dice = vec![make_source_die("d0", ManaColor::Gold)];
        assert!(!is_resolvable(
            &state,
            0,
            &CardEffect::ManaClaim { with_curse: false }
        ));
    }

    #[test]
    fn enemy_target_spells_require_an_eligible_enemy() {
        const ARCANE_IMMUNE_ENEMY: &str = ENEMY_SHADOW;
        const TARGETABLE_ENEMY: &str = ENEMY_ORC_STONETHROWERS;
        let mut state = test_state();

        for effect in [
            CardEffect::WingsOfNight,
            CardEffect::BannerOfFearPowered,
            CardEffect::PossessEnemy,
        ] {
            // Outside combat: not resolvable.
            state.combat = None;
            assert!(!is_resolvable(&state, 0, &effect));

            // Empty combat: not resolvable.
            state.combat = Some(Box::new(CombatState::default()));
            assert!(!is_resolvable(&state, 0, &effect));

            // Only Arcane Immune enemy: not resolvable.
            state.combat.as_mut().unwrap().enemies =
                vec![make_combat_enemy(TEST_ENEMY_INSTANCE_0, ARCANE_IMMUNE_ENEMY, false)];
            assert!(!is_resolvable(&state, 0, &effect));

            // Only defeated non-arcane-immune enemy: not resolvable.
            state.combat.as_mut().unwrap().enemies =
                vec![make_combat_enemy(TEST_ENEMY_INSTANCE_0, TARGETABLE_ENEMY, true)];
            assert!(!is_resolvable(&state, 0, &effect));

            // Active, visible, non-arcane-immune enemy: resolvable.
            state.combat.as_mut().unwrap().enemies[0].is_defeated = false;
            assert!(is_resolvable(&state, 0, &effect));
        }
    }

    #[test]
    fn mandatory_discard_for_crystal_requires_non_wound_card() {
        let mut state = test_state();
        let mandatory = CardEffect::DiscardForCrystal { optional: false };
        let optional = CardEffect::DiscardForCrystal { optional: true };

        // Empty hand: optional is resolvable, mandatory is not.
        assert!(!is_resolvable(&state, 0, &mandatory));
        assert!(is_resolvable(&state, 0, &optional));

        // Wound-only hand: optional is resolvable, mandatory is not.
        state.players[0].hand.push(CardId::from(CARD_WOUND));
        assert!(!is_resolvable(&state, 0, &mandatory));
        assert!(is_resolvable(&state, 0, &optional));

        // Non-wound card present: mandatory becomes resolvable.
        state.players[0].hand.push(CardId::from(CARD_MARCH));
        assert!(is_resolvable(&state, 0, &mandatory));
    }

    #[test]
    fn enemy_target_spells_ignore_hidden_summoners() {
        const SUMMONER_ENEMY: &str = ENEMY_ORC_SUMMONERS;
        let mut state = test_state();
        let mut hidden_summoner = make_combat_enemy(TEST_ENEMY_INSTANCE_0, SUMMONER_ENEMY, false);
        hidden_summoner.is_summoner_hidden = true;
        state.combat = Some(Box::new(CombatState {
            phase: CombatPhase::Block,
            enemies: vec![hidden_summoner],
            ..CombatState::default()
        }));

        for effect in [
            CardEffect::WingsOfNight,
            CardEffect::BannerOfFearPowered,
            CardEffect::PossessEnemy,
        ] {
            assert!(
                !is_resolvable(&state, 0, &effect),
                "hidden summoner should not make {:?} resolvable",
                effect
            );
        }
    }

    #[test]
    fn wings_of_night_not_resolvable_when_all_enemies_already_targeted() {
        const TARGETABLE_ENEMY: &str = ENEMY_ORC_STONETHROWERS;
        let mut state = test_state();
        state.combat = Some(Box::new(CombatState {
            enemies: vec![make_combat_enemy(TEST_ENEMY_INSTANCE_0, TARGETABLE_ENEMY, false)],
            ..CombatState::default()
        }));
        let player_id = state.players[0].id.clone();
        state.active_modifiers.push(ActiveModifier {
            id: mk_types::ids::ModifierId::from("wings_night_enemy_0"),
            source: ModifierSource::Card {
                card_id: CardId::from(CARD_WINGS_OF_WIND),
                player_id: player_id.clone(),
            },
            duration: ModifierDuration::Combat,
            scope: ModifierScope::OneEnemy {
                enemy_id: TEST_ENEMY_INSTANCE_0.to_string(),
            },
            effect: ModifierEffect::EnemySkipAttack,
            created_at_round: state.round,
            created_by_player_id: player_id,
        });

        assert!(!is_resolvable(&state, 0, &CardEffect::WingsOfNight));
        assert!(!is_resolvable(&state, 0, &CardEffect::BannerOfFearPowered));
    }

    #[test]
    fn skip_enemy_attack_excludes_other_skip_modifier_and_cancelled_or_blocked_attacks() {
        const TARGETABLE_ENEMY: &str = ENEMY_ORC_STONETHROWERS;
        const MULTI_ATTACK_ENEMY: &str = mk_data::enemies::ENEMY_HYDRA;
        let mut state = test_state();
        let mut cancelled_enemy = make_combat_enemy(TEST_ENEMY_INSTANCE_1, TARGETABLE_ENEMY, false);
        cancelled_enemy.attacks_cancelled = vec![true];
        let mut blocked_enemy = make_combat_enemy("enemy_2", TARGETABLE_ENEMY, false);
        blocked_enemy.attacks_blocked = vec![true];
        let mut mixed_enemy = make_combat_enemy("enemy_3", MULTI_ATTACK_ENEMY, false);
        mixed_enemy.attacks_cancelled = vec![true, false, true];
        mixed_enemy.attacks_blocked = vec![false, true, false];
        state.combat = Some(Box::new(CombatState {
            phase: CombatPhase::Block,
            enemies: vec![
                make_combat_enemy(TEST_ENEMY_INSTANCE_0, TARGETABLE_ENEMY, false),
                cancelled_enemy,
                blocked_enemy,
                mixed_enemy,
            ],
            ..CombatState::default()
        }));
        let player_id = state.players[0].id.clone();
        // Enemy 0 skipped by a different source (Charm / Possess).
        state.active_modifiers.push(ActiveModifier {
            id: mk_types::ids::ModifierId::from("possess_skip_0"),
            source: ModifierSource::Card {
                card_id: CardId::from(CARD_CHARM),
                player_id: player_id.clone(),
            },
            duration: ModifierDuration::Combat,
            scope: ModifierScope::OneEnemy {
                enemy_id: TEST_ENEMY_INSTANCE_0.to_string(),
            },
            effect: ModifierEffect::EnemySkipAttack,
            created_at_round: state.round,
            created_by_player_id: player_id,
        });

        assert!(!is_resolvable(&state, 0, &CardEffect::WingsOfNight));
        assert!(!is_resolvable(&state, 0, &CardEffect::BannerOfFearPowered));

        // Unblock 1 attack on the mixed multi-attack enemy -> becomes the sole eligible target.
        state.combat.as_mut().unwrap().enemies[3].attacks_blocked[1] = false;
        assert_eq!(
            super::skip_enemy_attack_eligible_enemies_pub(&state, 0),
            vec!["enemy_3".to_string()]
        );

        // Enemy 1 uncancelled becomes eligible alongside enemy_3; enemy 0 and enemy 2 stay excluded.
        state.combat.as_mut().unwrap().enemies[1].attacks_cancelled = vec![false];
        assert_eq!(
            super::skip_enemy_attack_eligible_enemies_pub(&state, 0),
            vec![TEST_ENEMY_INSTANCE_1.to_string(), "enemy_3".to_string()]
        );
    }

    // =========================================================================
    // Advanced Action Card Tests
    // =========================================================================

    // ---- Force of Nature (basic = SelectUnitForModifier) ----

    #[test]
    fn force_of_nature_basic_no_units_skips() {
        let mut state = test_state();
        let mut queue = EffectQueue::new();
        queue.push(
            CardEffect::SelectUnitForModifier {
                modifier: ModifierEffect::GrantResistances {
                    resistances: vec![ResistanceElement::Physical],
                },
                duration: ModifierDuration::Combat,
            },
            Some(CardId::from(CARD_FORCE_OF_NATURE)),
        );
        let result = queue.drain(&mut state, 0);
        assert!(matches!(result, DrainResult::Complete));
        assert!(state.active_modifiers.is_empty());
    }

    #[test]
    fn force_of_nature_basic_one_unit_auto_applies() {
        let mut state = test_state();
        state.players[0].units.push(crate::make_unit("u0", TEST_UNIT_ID, 2, false));
        let mut queue = EffectQueue::new();
        queue.push(
            CardEffect::SelectUnitForModifier {
                modifier: ModifierEffect::GrantResistances {
                    resistances: vec![ResistanceElement::Physical],
                },
                duration: ModifierDuration::Combat,
            },
            Some(CardId::from(CARD_FORCE_OF_NATURE)),
        );
        let result = queue.drain(&mut state, 0);
        assert!(matches!(result, DrainResult::Complete));
        assert_eq!(state.active_modifiers.len(), 1);
        let m = &state.active_modifiers[0];
        assert!(matches!(&m.effect, ModifierEffect::GrantResistances { resistances } if resistances.contains(&ResistanceElement::Physical)));
        assert!(matches!(m.scope, ModifierScope::OneUnit { unit_index: 0 }));
        assert!(matches!(m.duration, ModifierDuration::Combat));
    }

    #[test]
    fn force_of_nature_basic_multiple_units_needs_choice() {
        let mut state = test_state();
        state.players[0].units.push(crate::make_unit("u0", TEST_UNIT_ID, 2, false));
        state.players[0].units.push({ let mut u = crate::make_unit("u1", TEST_UNIT_ID, 1, false); u.state = UnitState::Spent; u });
        let mut queue = EffectQueue::new();
        queue.push(
            CardEffect::SelectUnitForModifier {
                modifier: ModifierEffect::GrantResistances {
                    resistances: vec![ResistanceElement::Physical],
                },
                duration: ModifierDuration::Combat,
            },
            Some(CardId::from(CARD_FORCE_OF_NATURE)),
        );
        let result = queue.drain(&mut state, 0);
        match result {
            DrainResult::NeedsChoice { options, resolution, .. } => {
                assert_eq!(options.len(), 2);
                assert!(matches!(resolution, ChoiceResolution::SelectUnitModifier { eligible_unit_indices } if eligible_unit_indices == vec![0, 1]));
            }
            other => panic!("Expected NeedsChoice, got {:?}", other),
        }
    }

    #[test]
    fn force_of_nature_basic_choice_resolves_to_second_unit() {
        let mut state = test_state();
        state.players[0].units.push(crate::make_unit("u0", TEST_UNIT_ID, 2, false));
        state.players[0].units.push({ let mut u = crate::make_unit("u1", TEST_UNIT_ID, 1, false); u.state = UnitState::Spent; u });
        // Set up pending choice as if NeedsChoice was returned
        state.players[0].pending.active = Some(ActivePending::Choice(PendingChoice {
            card_id: Some(CardId::from(CARD_FORCE_OF_NATURE)),
            skill_id: None,
            unit_instance_id: None,
            options: vec![CardEffect::Noop, CardEffect::Noop],
            continuation: vec![],
            resolution: ChoiceResolution::SelectUnitModifier {
                eligible_unit_indices: vec![0, 1],
            },
            movement_bonus_applied: false,
        }));
        resolve_pending_choice(&mut state, 0, 1).unwrap();
        assert_eq!(state.active_modifiers.len(), 1);
        let m = &state.active_modifiers[0];
        assert!(matches!(m.scope, ModifierScope::OneUnit { unit_index: 1 }));
    }

    #[test]
    fn force_of_nature_basic_resolvable_with_units() {
        let mut state = test_state();
        state.players[0].units.push(crate::make_unit("u0", TEST_UNIT_ID, 1, false));
        assert!(is_resolvable(
            &state,
            0,
            &CardEffect::SelectUnitForModifier {
                modifier: ModifierEffect::GrantResistances {
                    resistances: vec![ResistanceElement::Physical],
                },
                duration: ModifierDuration::Combat,
            }
        ));
    }

    #[test]
    fn force_of_nature_basic_not_resolvable_without_units() {
        let state = test_state();
        assert!(!is_resolvable(
            &state,
            0,
            &CardEffect::SelectUnitForModifier {
                modifier: ModifierEffect::GrantResistances {
                    resistances: vec![ResistanceElement::Physical],
                },
                duration: ModifierDuration::Combat,
            }
        ));
    }

    #[test]
    fn force_of_nature_powered_choice_attack_or_block() {
        let mut state = combat_state();
        let mut queue = EffectQueue::new();
        queue.push(
            CardEffect::Choice {
                options: vec![
                    CardEffect::GainAttack {
                        amount: 3,
                        combat_type: CombatType::Siege,
                        element: Element::Physical,
                    },
                    CardEffect::GainBlock {
                        amount: 6,
                        element: Element::Physical,
                    },
                ],
            },
            Some(CardId::from(CARD_FORCE_OF_NATURE)),
        );
        let result = queue.drain(&mut state, 0);
        match result {
            DrainResult::NeedsChoice { options, .. } => {
                assert_eq!(options.len(), 2);
            }
            other => panic!("Expected NeedsChoice, got {:?}", other),
        }
    }

    #[test]
    fn force_of_nature_powered_siege_resolves() {
        let mut state = combat_state();
        state.players[0].pending.active = Some(ActivePending::Choice(PendingChoice {
            card_id: Some(CardId::from(CARD_FORCE_OF_NATURE)),
            skill_id: None,
            unit_instance_id: None,
            options: vec![
                CardEffect::GainAttack {
                    amount: 3,
                    combat_type: CombatType::Siege,
                    element: Element::Physical,
                },
                CardEffect::GainBlock {
                    amount: 6,
                    element: Element::Physical,
                },
            ],
            continuation: vec![],
            resolution: ChoiceResolution::Standard,
            movement_bonus_applied: false,
        }));
        resolve_pending_choice(&mut state, 0, 0).unwrap();
        assert_eq!(state.players[0].combat_accumulator.attack.siege, 3);
    }

    // ---- Song of Wind Powered ----

    #[test]
    fn song_of_wind_powered_grants_move_and_terrain_mods() {
        let mut state = test_state();
        let mut queue = EffectQueue::new();
        queue.push(CardEffect::SongOfWindPowered, None);
        let result = queue.drain(&mut state, 0);
        assert!(matches!(result, DrainResult::Complete));
        assert_eq!(state.players[0].move_points, 2);
        // 3 terrain modifiers (Plains, Desert, Wasteland)
        let terrain_mods: Vec<_> = state.active_modifiers.iter().filter(|m| {
            matches!(&m.effect, ModifierEffect::TerrainCost { .. })
        }).collect();
        assert_eq!(terrain_mods.len(), 3);
    }

    #[test]
    fn song_of_wind_powered_no_blue_mana_no_lake_choice() {
        let mut state = test_state();
        // No blue mana anywhere
        let mut queue = EffectQueue::new();
        queue.push(CardEffect::SongOfWindPowered, None);
        let result = queue.drain(&mut state, 0);
        assert!(matches!(result, DrainResult::Complete));
        // Only 3 terrain mods (no lake)
        let terrain_mods: Vec<_> = state.active_modifiers.iter().filter(|m| {
            matches!(&m.effect, ModifierEffect::TerrainCost { .. })
        }).collect();
        assert_eq!(terrain_mods.len(), 3);
    }

    #[test]
    fn song_of_wind_powered_blue_token_offers_lake_choice() {
        let mut state = test_state();
        state.players[0].pure_mana.push(make_mana_token(ManaColor::Blue));
        let mut queue = EffectQueue::new();
        queue.push(CardEffect::SongOfWindPowered, None);
        let result = queue.drain(&mut state, 0);
        // Should get NeedsChoice with SongOfWindLake resolution (after move + terrain mods resolve)
        match result {
            DrainResult::NeedsChoice { options, resolution, .. } => {
                assert_eq!(options.len(), 2); // skip or lake
                assert!(matches!(resolution, ChoiceResolution::SongOfWindLake));
            }
            other => panic!("Expected NeedsChoice for lake, got {:?}", other),
        }
        // Move and terrain mods already applied
        assert_eq!(state.players[0].move_points, 2);
        let terrain_mods: Vec<_> = state.active_modifiers.iter().filter(|m| {
            matches!(&m.effect, ModifierEffect::TerrainCost { .. })
        }).collect();
        assert_eq!(terrain_mods.len(), 3);
    }

    #[test]
    fn song_of_wind_powered_lake_accept_consumes_blue_token() {
        let mut state = test_state();
        state.players[0].pure_mana.push(make_mana_token(ManaColor::Blue));
        let mut queue = EffectQueue::new();
        queue.push(CardEffect::SongOfWindPowered, Some(CardId::from(CARD_SONG_OF_WIND)));
        let DrainResult::NeedsChoice { options, continuation, resolution } = queue.drain(&mut state, 0) else {
            panic!("Expected NeedsChoice for lake");
        };
        assert!(matches!(resolution, ChoiceResolution::SongOfWindLake));
        state.players[0].pending.active = Some(ActivePending::Choice(PendingChoice {
            card_id: Some(CardId::from(CARD_SONG_OF_WIND)),
            skill_id: None,
            unit_instance_id: None,
            options,
            continuation: continuation
                .into_iter()
                .map(|qe| ContinuationEntry {
                    effect: qe.effect,
                    source_card_id: qe.source_card_id,
                })
                .collect(),
            resolution,
            movement_bonus_applied: false,
        }));
        resolve_pending_choice(&mut state, 0, 1).unwrap();
        // Blue token consumed
        assert!(state.players[0].pure_mana.is_empty());
        // Lake modifier applied
        let has_lake = state.active_modifiers.iter().any(|m| {
            matches!(&m.effect, ModifierEffect::TerrainCost { terrain: TerrainOrAll::Specific(Terrain::Lake), replace_cost: Some(0), .. })
        });
        assert!(has_lake);
    }

    #[test]
    fn song_of_wind_powered_lake_decline_keeps_token() {
        let mut state = test_state();
        state.players[0].pure_mana.push(make_mana_token(ManaColor::Blue));
        let mut queue = EffectQueue::new();
        queue.push(CardEffect::SongOfWindPowered, Some(CardId::from(CARD_SONG_OF_WIND)));
        let DrainResult::NeedsChoice { options, continuation, resolution } = queue.drain(&mut state, 0) else {
            panic!("Expected NeedsChoice for lake");
        };
        assert!(matches!(resolution, ChoiceResolution::SongOfWindLake));
        state.players[0].pending.active = Some(ActivePending::Choice(PendingChoice {
            card_id: Some(CardId::from(CARD_SONG_OF_WIND)),
            skill_id: None,
            unit_instance_id: None,
            options,
            continuation: continuation
                .into_iter()
                .map(|qe| ContinuationEntry {
                    effect: qe.effect,
                    source_card_id: qe.source_card_id,
                })
                .collect(),
            resolution,
            movement_bonus_applied: false,
        }));
        resolve_pending_choice(&mut state, 0, 0).unwrap();
        // No lake modifier
        let has_lake = state.active_modifiers.iter().any(|m| {
            matches!(&m.effect, ModifierEffect::TerrainCost { terrain: TerrainOrAll::Specific(Terrain::Lake), .. })
        });
        assert!(!has_lake);
        // Blue token still present
        assert_eq!(state.players[0].pure_mana.len(), 1);
    }

    #[test]
    fn song_of_wind_powered_lake_with_blue_crystal() {
        let mut state = test_state();
        state.players[0].crystals.blue = 1;
        let mut queue = EffectQueue::new();
        queue.push(CardEffect::SongOfWindPowered, None);
        let result = queue.drain(&mut state, 0);
        // Should offer lake choice with SongOfWindLake since blue crystal available
        assert!(matches!(
            result,
            DrainResult::NeedsChoice { resolution: ChoiceResolution::SongOfWindLake, .. }
        ));
    }

    #[test]
    fn song_of_wind_powered_lake_with_blue_die() {
        let mut state = test_state();
        state.source.dice = vec![make_source_die("d0", ManaColor::Blue)];
        let mut queue = EffectQueue::new();
        queue.push(CardEffect::SongOfWindPowered, None);
        let result = queue.drain(&mut state, 0);
        assert!(matches!(
            result,
            DrainResult::NeedsChoice { resolution: ChoiceResolution::SongOfWindLake, .. }
        ));
    }

    #[test]
    fn song_of_wind_powered_no_blue_crystal_or_die() {
        let mut state = test_state();
        state.source.dice = vec![make_source_die("d0", ManaColor::Red)];
        state.players[0].crystals.red = 2;
        let mut queue = EffectQueue::new();
        queue.push(CardEffect::SongOfWindPowered, None);
        let result = queue.drain(&mut state, 0);
        assert!(matches!(result, DrainResult::Complete));
    }

    fn assert_song_of_wind_terrain_mods(state: &GameState) {
        let expected = [Terrain::Plains, Terrain::Desert, Terrain::Wasteland];
        assert_eq!(
            state.active_modifiers.len(),
            expected.len(),
            "expected exactly {} active modifiers, got {:?}",
            expected.len(),
            state.active_modifiers
        );
        let terrains: Vec<Terrain> = state
            .active_modifiers
            .iter()
            .map(|m| match &m.effect {
                ModifierEffect::TerrainCost {
                    terrain: TerrainOrAll::Specific(terrain),
                    ..
                } => *terrain,
                other => panic!("expected TerrainCost for specific terrain, got {other:?}"),
            })
            .collect();
        for terrain in expected {
            assert!(
                terrains.contains(&terrain),
                "missing terrain modifier for {terrain:?}; got {terrains:?}"
            );
        }
    }

    #[test]
    fn song_of_wind_powered_terrain_mods_turn_duration() {
        let mut state = test_state();
        let mut queue = EffectQueue::new();
        queue.push(CardEffect::SongOfWindPowered, None);
        queue.drain(&mut state, 0);
        assert_song_of_wind_terrain_mods(&state);
        for m in &state.active_modifiers {
            assert!(matches!(m.duration, ModifierDuration::Turn));
            assert!(matches!(m.scope, ModifierScope::SelfScope));
        }
    }

    #[test]
    fn song_of_wind_powered_terrain_mods_are_minus_2() {
        let mut state = test_state();
        let mut queue = EffectQueue::new();
        queue.push(CardEffect::SongOfWindPowered, None);
        queue.drain(&mut state, 0);
        assert_song_of_wind_terrain_mods(&state);
        for m in &state.active_modifiers {
            match &m.effect {
                ModifierEffect::TerrainCost {
                    amount, minimum, ..
                } => {
                    assert_eq!(*amount, -2);
                    assert_eq!(*minimum, 0);
                }
                other => panic!("expected TerrainCost modifier, got {other:?}"),
            }
        }
    }

    // ---- Rush of Adrenaline ----

    #[test]
    fn rush_basic_no_wounds_creates_modifier_3_remaining() {
        let mut state = test_state();
        let mut queue = EffectQueue::new();
        queue.push(CardEffect::RushOfAdrenaline { mode: EffectMode::Basic }, None);
        let result = queue.drain(&mut state, 0);
        assert!(matches!(result, DrainResult::Complete));
        let m = state.active_modifiers.iter().find(|m| {
            matches!(&m.effect, ModifierEffect::RushOfAdrenalineActive { .. })
        }).expect("Should have RushOfAdrenaline modifier");
        if let ModifierEffect::RushOfAdrenalineActive { mode, remaining_draws, thrown_first_wound } = &m.effect {
            assert!(matches!(mode, mk_types::modifier::RushOfAdrenalineMode::Basic));
            assert_eq!(*remaining_draws, 3);
            assert!(!thrown_first_wound);
        }
    }

    #[test]
    fn rush_basic_retroactive_draws_1_wound() {
        let mut state = test_state();
        state.players[0].wounds_received_this_turn.hand = 1;
        let initial_deck = state.players[0].deck.len();
        let mut queue = EffectQueue::new();
        queue.push(CardEffect::RushOfAdrenaline { mode: EffectMode::Basic }, None);
        queue.drain(&mut state, 0);
        // 1 card drawn retroactively
        assert_eq!(state.players[0].hand.len(), 1);
        assert_eq!(state.players[0].deck.len(), initial_deck - 1);
        // Modifier with 2 remaining
        let m = state.active_modifiers.iter().find(|m| {
            matches!(&m.effect, ModifierEffect::RushOfAdrenalineActive { .. })
        }).unwrap();
        if let ModifierEffect::RushOfAdrenalineActive { remaining_draws, .. } = &m.effect {
            assert_eq!(*remaining_draws, 2);
        }
    }

    #[test]
    fn rush_basic_retroactive_capped_at_3() {
        let mut state = test_state();
        state.players[0].wounds_received_this_turn.hand = 5;
        let mut queue = EffectQueue::new();
        queue.push(CardEffect::RushOfAdrenaline { mode: EffectMode::Basic }, None);
        queue.drain(&mut state, 0);
        // 3 drawn (capped), deck had 3 cards
        assert_eq!(state.players[0].hand.len(), 3);
        assert!(state.players[0].deck.is_empty());
        // No modifier (remaining=0)
        assert!(!state.active_modifiers.iter().any(|m| {
            matches!(&m.effect, ModifierEffect::RushOfAdrenalineActive { .. })
        }));
    }

    #[test]
    fn rush_basic_partial_creates_modifier() {
        let mut state = test_state();
        state.players[0].wounds_received_this_turn.hand = 2;
        let mut queue = EffectQueue::new();
        queue.push(CardEffect::RushOfAdrenaline { mode: EffectMode::Basic }, None);
        queue.drain(&mut state, 0);
        assert_eq!(state.players[0].hand.len(), 2);
        let m = state.active_modifiers.iter().find(|m| {
            matches!(&m.effect, ModifierEffect::RushOfAdrenalineActive { .. })
        }).unwrap();
        if let ModifierEffect::RushOfAdrenalineActive { remaining_draws, .. } = &m.effect {
            assert_eq!(*remaining_draws, 1);
        }
    }

    #[test]
    fn rush_basic_empty_deck_graceful() {
        let mut state = test_state();
        state.players[0].wounds_received_this_turn.hand = 2;
        state.players[0].deck = vec![CardId::from(CARD_MARCH)]; // only 1 card
        let mut queue = EffectQueue::new();
        queue.push(CardEffect::RushOfAdrenaline { mode: EffectMode::Basic }, None);
        queue.drain(&mut state, 0);
        // Only 1 card drawn (deck exhausted)
        assert_eq!(state.players[0].hand.len(), 1);
        // Modifier with remaining=1
        let m = state.active_modifiers.iter().find(|m| {
            matches!(&m.effect, ModifierEffect::RushOfAdrenalineActive { .. })
        }).unwrap();
        if let ModifierEffect::RushOfAdrenalineActive { remaining_draws, .. } = &m.effect {
            assert_eq!(*remaining_draws, 1);
        }
    }

    #[test]
    fn rush_powered_no_wounds_creates_modifier() {
        let mut state = test_state();
        let mut queue = EffectQueue::new();
        queue.push(CardEffect::RushOfAdrenaline { mode: EffectMode::Powered }, None);
        queue.drain(&mut state, 0);
        let m = state.active_modifiers.iter().find(|m| {
            matches!(&m.effect, ModifierEffect::RushOfAdrenalineActive { .. })
        }).expect("Should have modifier");
        if let ModifierEffect::RushOfAdrenalineActive { mode, remaining_draws, thrown_first_wound } = &m.effect {
            assert!(matches!(mode, mk_types::modifier::RushOfAdrenalineMode::Powered));
            assert_eq!(*remaining_draws, 3);
            assert!(!thrown_first_wound);
        }
    }

    #[test]
    fn rush_powered_throws_first_wound() {
        let mut state = test_state();
        state.players[0].wounds_received_this_turn.hand = 1;
        state.players[0].hand.push(CardId::from(CARD_WOUND));
        let initial_deck = state.players[0].deck.len();
        let mut queue = EffectQueue::new();
        queue.push(CardEffect::RushOfAdrenaline { mode: EffectMode::Powered }, None);
        queue.drain(&mut state, 0);
        // Wound thrown to removed_cards
        assert!(state.players[0].removed_cards.iter().any(|c| c.as_str() == CARD_WOUND));
        // Wound removed from hand
        assert!(!state.players[0].hand.iter().any(|c| c.as_str() == CARD_WOUND));
        // 1 draw for the thrown wound
        let cards_drawn = initial_deck - state.players[0].deck.len();
        assert!(cards_drawn >= 1);
    }

    #[test]
    fn rush_powered_throw_plus_retroactive() {
        let mut state = test_state();
        state.players[0].wounds_received_this_turn.hand = 3;
        state.players[0].hand.push(CardId::from(CARD_WOUND));
        // 3 cards in deck
        let mut queue = EffectQueue::new();
        queue.push(CardEffect::RushOfAdrenaline { mode: EffectMode::Powered }, None);
        queue.drain(&mut state, 0);
        // thrown=true, 1 draw for throw + 2 retroactive = 3 draws total
        assert!(state.players[0].removed_cards.iter().any(|c| c.as_str() == CARD_WOUND));
        // Modifier: remaining = 3 - 2 = 1
        let m = state.active_modifiers.iter().find(|m| {
            matches!(&m.effect, ModifierEffect::RushOfAdrenalineActive { .. })
        }).unwrap();
        if let ModifierEffect::RushOfAdrenalineActive { remaining_draws, thrown_first_wound, .. } = &m.effect {
            assert_eq!(*remaining_draws, 1);
            assert!(*thrown_first_wound);
        }
    }

    #[test]
    fn rush_powered_max_scenario_no_modifier() {
        let mut state = test_state();
        state.players[0].wounds_received_this_turn.hand = 4;
        state.players[0].hand.push(CardId::from(CARD_WOUND));
        // Need enough deck to draw
        state.players[0].deck = vec![
            CardId::from(CARD_MARCH),
            CardId::from(CARD_SWIFTNESS),
            CardId::from(CARD_RAGE),
            CardId::from(CARD_STAMINA),
        ];
        let mut queue = EffectQueue::new();
        queue.push(CardEffect::RushOfAdrenaline { mode: EffectMode::Powered }, None);
        queue.drain(&mut state, 0);
        // thrown + 3 retroactive = 4 handled, remaining = 0
        assert!(!state.active_modifiers.iter().any(|m| {
            matches!(&m.effect, ModifierEffect::RushOfAdrenalineActive { .. })
        }));
    }

    #[test]
    fn rush_powered_no_wound_card_despite_counter() {
        let mut state = test_state();
        state.players[0].wounds_received_this_turn.hand = 1;
        // No wound card in hand (already played/discarded somehow)
        let mut queue = EffectQueue::new();
        queue.push(CardEffect::RushOfAdrenaline { mode: EffectMode::Powered }, None);
        queue.drain(&mut state, 0);
        // Not thrown (no wound in hand)
        assert!(state.players[0].removed_cards.is_empty());
        // 1 retroactive draw
        assert_eq!(state.players[0].hand.len(), 1);
        // Modifier: remaining=2 (3-1 retro)
        let m = state.active_modifiers.iter().find(|m| {
            matches!(&m.effect, ModifierEffect::RushOfAdrenalineActive { .. })
        }).unwrap();
        if let ModifierEffect::RushOfAdrenalineActive { remaining_draws, thrown_first_wound, .. } = &m.effect {
            assert_eq!(*remaining_draws, 2);
            assert!(!thrown_first_wound);
        }
    }

    #[test]
    fn rush_basic_modifier_turn_duration() {
        let mut state = test_state();
        let mut queue = EffectQueue::new();
        queue.push(CardEffect::RushOfAdrenaline { mode: EffectMode::Basic }, None);
        queue.drain(&mut state, 0);
        let m = state.active_modifiers.iter().find(|m| {
            matches!(&m.effect, ModifierEffect::RushOfAdrenalineActive { .. })
        }).unwrap();
        assert!(matches!(m.duration, ModifierDuration::Turn));
        assert!(matches!(m.scope, ModifierScope::SelfScope));
    }

    #[test]
    fn rush_powered_empty_deck_for_throw() {
        let mut state = test_state();
        state.players[0].wounds_received_this_turn.hand = 1;
        state.players[0].hand.push(CardId::from(CARD_WOUND));
        state.players[0].deck.clear();
        let mut queue = EffectQueue::new();
        queue.push(CardEffect::RushOfAdrenaline { mode: EffectMode::Powered }, None);
        queue.drain(&mut state, 0);
        // Wound thrown
        assert!(state.players[0].removed_cards.iter().any(|c| c.as_str() == CARD_WOUND));
        // No draw happened (empty deck)
        assert!(state.players[0].hand.is_empty());
    }

    #[test]
    fn rush_powered_deferred_full_flow_throws_first_draws_four_and_clears() {
        let mut state = test_state();
        state.wound_pile_count = Some(5);
        state.players[0].deck = vec![
            CardId::from(CARD_MARCH),
            CardId::from(CARD_SWIFTNESS),
            CardId::from(CARD_RAGE),
            CardId::from(CARD_STAMINA),
            CardId::from(CARD_CONCENTRATION),
        ];

        let mut queue = EffectQueue::new();
        queue.push(CardEffect::RushOfAdrenaline { mode: EffectMode::Powered }, None);
        queue.drain(&mut state, 0);

        // Wound 1 via TakeWound (Blood Rage cost path)
        queue.push(CardEffect::TakeWound, None);
        queue.drain(&mut state, 0);
        assert_eq!(state.players[0].wounds_received_this_turn.hand, 1);
        assert_eq!(state.players[0].removed_cards.len(), 1);
        assert_eq!(state.players[0].removed_cards[0].as_str(), CARD_WOUND);
        assert_eq!(state.wound_pile_count, Some(6), "thrown wound returns to wound pile");
        assert!(!state.players[0].hand.iter().any(|c| c.as_str() == CARD_WOUND));
        assert_eq!(state.players[0].deck.len(), 4);
        let m = state
            .active_modifiers
            .iter()
            .find(|m| matches!(&m.effect, ModifierEffect::RushOfAdrenalineActive { .. }))
            .expect("modifier should stay active");
        assert!(matches!(
            &m.effect,
            ModifierEffect::RushOfAdrenalineActive {
                mode: mk_types::modifier::RushOfAdrenalineMode::Powered,
                remaining_draws: 3,
                thrown_first_wound: true,
            }
        ));

        // Wounds 2, 3, 4 draw 3 more cards and remove the modifier
        for _ in 0..3 {
            queue.push(CardEffect::TakeWound, None);
            queue.drain(&mut state, 0);
        }
        assert_eq!(state.players[0].wounds_received_this_turn.hand, 4);
        assert_eq!(state.players[0].deck.len(), 1, "4 cards drawn total");
        assert_eq!(state.players[0].removed_cards.len(), 1, "only first wound thrown");
        assert!(!state.active_modifiers.iter().any(|m| {
            matches!(&m.effect, ModifierEffect::RushOfAdrenalineActive { .. })
        }));

        // Wound 5 draws 0
        queue.push(CardEffect::TakeWound, None);
        queue.drain(&mut state, 0);
        assert_eq!(state.players[0].deck.len(), 1);
    }

    #[test]
    fn rush_retroactive_parity_for_take_wound_and_mana_meltdown() {
        // TakeWound increments wounds_received_this_turn.hand so retroactive Basic Rush draws
        let mut state = test_state();
        state.players[0].deck = vec![CardId::from(CARD_MARCH), CardId::from(CARD_RAGE)];
        let mut queue = EffectQueue::new();
        queue.push(CardEffect::TakeWound, None);
        queue.drain(&mut state, 0);
        assert_eq!(state.players[0].wounds_received_this_turn.hand, 1);

        queue.push(CardEffect::RushOfAdrenaline { mode: EffectMode::Basic }, None);
        queue.drain(&mut state, 0);
        assert_eq!(state.players[0].deck.len(), 1);

        // Mana Meltdown powered (2 crystals -> 2 wounds) increments counter & retroactive Powered Rush throws 1 + draws 2
        let mut state = test_state();
        state.players[0].crystals.red = 2;
        state.players[0].deck = vec![
            CardId::from(CARD_MARCH),
            CardId::from(CARD_SWIFTNESS),
            CardId::from(CARD_RAGE),
        ];
        super::spells::resolve_mana_radiance(&mut state, 0, BasicManaColor::Red, None);
        assert_eq!(state.players[0].wounds_received_this_turn.hand, 2);

        let mut queue = EffectQueue::new();
        queue.push(CardEffect::RushOfAdrenaline { mode: EffectMode::Powered }, None);
        queue.drain(&mut state, 0);
        assert_eq!(state.players[0].removed_cards.len(), 1);
        assert_eq!(state.players[0].deck.len(), 1, "1 throw-draw + 1 retroactive draw");
    }

    #[test]
    fn rush_negated_take_wound_does_not_trigger_or_consume_charges() {
        let mut state = test_state();
        let pid = state.players[0].id.clone();
        state.players[0].deck = vec![CardId::from(CARD_MARCH), CardId::from(CARD_RAGE)];
        let mut queue = EffectQueue::new();
        queue.push(CardEffect::RushOfAdrenaline { mode: EffectMode::Basic }, None);
        queue.drain(&mut state, 0);

        // Mist Form immunity blocks TakeWound without triggering Rush
        state.players[0].flags.insert(PlayerFlags::WOUND_IMMUNITY_ACTIVE);
        queue.push(CardEffect::TakeWound, None);
        queue.drain(&mut state, 0);
        assert!(
            !state.players[0].flags.contains(PlayerFlags::WOUND_IMMUNITY_ACTIVE),
            "WOUND_IMMUNITY_ACTIVE must be consumed before testing IgnoreNextWound"
        );
        assert_eq!(state.players[0].wounds_received_this_turn.hand, 0);
        assert_eq!(state.players[0].deck.len(), 2);

        // Cloak of Shielding (IgnoreNextWound) blocks TakeWound without triggering Rush
        let cloak_id = crate::modifiers::push_modifier(
            &mut state,
            0,
            "cloak_test",
            ModifierSource::Card {
                card_id: CardId::from(CARD_MARCH),
                player_id: pid,
            },
            ModifierDuration::Turn,
            ModifierScope::SelfScope,
            ModifierEffect::IgnoreNextWound,
        );
        queue.push(CardEffect::TakeWound, None);
        queue.drain(&mut state, 0);
        assert!(
            !state.active_modifiers.iter().any(|m| m.id == cloak_id),
            "IgnoreNextWound modifier must be consumed by TakeWound"
        );
        assert_eq!(state.players[0].wounds_received_this_turn.hand, 0);
        assert_eq!(state.players[0].deck.len(), 2);

        let m = state
            .active_modifiers
            .iter()
            .find(|m| matches!(&m.effect, ModifierEffect::RushOfAdrenalineActive { .. }))
            .unwrap();
        assert!(matches!(
            &m.effect,
            ModifierEffect::RushOfAdrenalineActive { remaining_draws: 3, .. }
        ));
    }

    #[test]
    fn rush_stacked_modifiers_basic_x3_and_powered_x2_single_wound_safe() {
        // Basic x3: single wound draws 3 cards and decrements each modifier by 1
        let mut state = test_state();
        state.players[0].deck = vec![
            CardId::from(CARD_MARCH),
            CardId::from(CARD_SWIFTNESS),
            CardId::from(CARD_RAGE),
            CardId::from(CARD_STAMINA),
        ];
        let mut queue = EffectQueue::new();
        for _ in 0..3 {
            queue.push(CardEffect::RushOfAdrenaline { mode: EffectMode::Basic }, None);
        }
        queue.drain(&mut state, 0);
        queue.push(CardEffect::TakeWound, None);
        queue.drain(&mut state, 0);
        assert_eq!(state.players[0].deck.len(), 1);
        let basic_mods: Vec<_> = state
            .active_modifiers
            .iter()
            .filter_map(|m| match &m.effect {
                ModifierEffect::RushOfAdrenalineActive {
                    remaining_draws, ..
                } => Some(*remaining_draws),
                _ => None,
            })
            .collect();
        assert_eq!(basic_mods, vec![2, 2, 2], "all 3 Basic Rush modifiers must remain active");

        // Powered x2 with only 1 wound in hand: first throws + draws (rem 3, thrown true),
        // second finds no wound card left and draws via remaining_draws (rem 2, thrown false) without panicking.
        let mut state = test_state();
        state.players[0].deck = vec![
            CardId::from(CARD_MARCH),
            CardId::from(CARD_SWIFTNESS),
            CardId::from(CARD_RAGE),
        ];
        let mut queue = EffectQueue::new();
        for _ in 0..2 {
            queue.push(CardEffect::RushOfAdrenaline { mode: EffectMode::Powered }, None);
        }
        queue.drain(&mut state, 0);
        queue.push(CardEffect::TakeWound, None);
        queue.drain(&mut state, 0);

        assert_eq!(state.players[0].removed_cards.len(), 1);
        assert_eq!(state.players[0].deck.len(), 1);
        let mods: Vec<_> = state
            .active_modifiers
            .iter()
            .filter_map(|m| match &m.effect {
                ModifierEffect::RushOfAdrenalineActive {
                    remaining_draws,
                    thrown_first_wound,
                    ..
                } => Some((*remaining_draws, *thrown_first_wound)),
                _ => None,
            })
            .collect();
        assert_eq!(mods, vec![(3, true), (2, false)]);
    }

    // ---- Power of Crystals ----

    #[test]
    fn power_crystals_basic_all_unowned_4_colors() {
        let mut state = test_state();
        // All at 0 — 4 eligible colors
        let mut queue = EffectQueue::new();
        queue.push(CardEffect::PowerOfCrystalsBasic, None);
        let result = queue.drain(&mut state, 0);
        match result {
            DrainResult::NeedsChoice { options, resolution, .. } => {
                assert_eq!(options.len(), 4);
                assert!(matches!(
                    resolution,
                    ChoiceResolution::PowerOfCrystalsGainColor { eligible_colors }
                        if eligible_colors
                            == vec![
                                BasicManaColor::Red,
                                BasicManaColor::Blue,
                                BasicManaColor::Green,
                                BasicManaColor::White,
                            ]
                ));
            }
            other => panic!("Expected NeedsChoice, got {:?}", other),
        }
    }

    #[test]
    fn power_crystals_basic_one_owned_3_colors() {
        let mut state = test_state();
        state.players[0].crystals.red = 1;
        let mut queue = EffectQueue::new();
        queue.push(CardEffect::PowerOfCrystalsBasic, None);
        let result = queue.drain(&mut state, 0);
        match result {
            DrainResult::NeedsChoice { options, resolution, .. } => {
                assert_eq!(options.len(), 3);
                assert!(matches!(
                    resolution,
                    ChoiceResolution::PowerOfCrystalsGainColor { eligible_colors }
                        if eligible_colors
                            == vec![
                                BasicManaColor::Blue,
                                BasicManaColor::Green,
                                BasicManaColor::White,
                            ]
                ));
            }
            other => panic!("Expected NeedsChoice, got {:?}", other),
        }
    }

    #[test]
    fn power_crystals_basic_two_owned_2_colors() {
        let mut state = test_state();
        state.players[0].crystals.red = 1;
        state.players[0].crystals.green = 2;
        let mut queue = EffectQueue::new();
        queue.push(CardEffect::PowerOfCrystalsBasic, None);
        let result = queue.drain(&mut state, 0);
        match result {
            DrainResult::NeedsChoice { options, resolution, .. } => {
                assert_eq!(options.len(), 2);
                assert!(matches!(
                    resolution,
                    ChoiceResolution::PowerOfCrystalsGainColor { eligible_colors }
                        if eligible_colors == vec![BasicManaColor::Blue, BasicManaColor::White]
                ));
            }
            other => panic!("Expected NeedsChoice, got {:?}", other),
        }
    }

    #[test]
    fn power_crystals_basic_one_unowned_auto() {
        let mut state = test_state();
        state.players[0].crystals.red = 1;
        state.players[0].crystals.blue = 1;
        state.players[0].crystals.green = 1;
        state.players[0].crystals.white = 0;
        let mut queue = EffectQueue::new();
        queue.push(CardEffect::PowerOfCrystalsBasic, None);
        let result = queue.drain(&mut state, 0);
        assert!(matches!(result, DrainResult::Complete));
        assert_eq!(state.players[0].crystals.red, 1);
        assert_eq!(state.players[0].crystals.blue, 1);
        assert_eq!(state.players[0].crystals.green, 1);
        assert_eq!(state.players[0].crystals.white, 1);
    }

    #[test]
    fn power_crystals_basic_all_owned_below_max_skips() {
        let mut state = test_state();
        state.players[0].crystals.red = 3;
        state.players[0].crystals.blue = 3;
        state.players[0].crystals.green = 3;
        state.players[0].crystals.white = 2;
        let mut queue = EffectQueue::new();
        queue.push(CardEffect::PowerOfCrystalsBasic, None);
        let result = queue.drain(&mut state, 0);
        assert!(matches!(result, DrainResult::Complete));
        assert_eq!(state.players[0].crystals.red, 3);
        assert_eq!(state.players[0].crystals.blue, 3);
        assert_eq!(state.players[0].crystals.green, 3);
        assert_eq!(state.players[0].crystals.white, 2);
    }

    #[test]
    fn power_crystals_basic_all_owned_at_one_skips() {
        let mut state = test_state();
        state.players[0].crystals.red = 1;
        state.players[0].crystals.blue = 1;
        state.players[0].crystals.green = 1;
        state.players[0].crystals.white = 1;
        let mut queue = EffectQueue::new();
        queue.push(CardEffect::PowerOfCrystalsBasic, None);
        let result = queue.drain(&mut state, 0);
        assert!(matches!(result, DrainResult::Complete));
        assert_eq!(state.players[0].crystals.red, 1);
        assert_eq!(state.players[0].crystals.blue, 1);
        assert_eq!(state.players[0].crystals.green, 1);
        assert_eq!(state.players[0].crystals.white, 1);
    }

    #[test]
    fn power_crystals_basic_choice_gains_crystal() {
        let mut state = test_state();
        state.players[0].pending.active = Some(ActivePending::Choice(PendingChoice {
            card_id: None,
            skill_id: None,
            unit_instance_id: None,
            options: vec![CardEffect::Noop; 4],
            continuation: vec![],
            resolution: ChoiceResolution::PowerOfCrystalsGainColor {
                eligible_colors: vec![
                    BasicManaColor::Red,
                    BasicManaColor::Blue,
                    BasicManaColor::Green,
                    BasicManaColor::White,
                ],
            },
            movement_bonus_applied: false,
        }));
        resolve_pending_choice(&mut state, 0, 1).unwrap();
        assert_eq!(state.players[0].crystals.blue, 1);
    }

    #[test]
    fn power_crystals_powered_no_combat_3_options() {
        let mut state = test_state();
        state.players[0].hand = vec![CardId::from(CARD_WOUND)];
        state.players[0].deck = vec![CardId::from(CARD_MARCH), CardId::from(CARD_STAMINA)];
        let mut queue = EffectQueue::new();
        queue.push(
            CardEffect::PowerOfCrystalsPowered { move_boost: 0 },
            Some(CardId::from(CARD_POWER_OF_CRYSTALS)),
        );
        let result = queue.drain(&mut state, 0);
        match result {
            DrainResult::NeedsChoice {
                options,
                continuation,
                ..
            } => {
                assert_eq!(options.len(), 3);
                // Move(4), Heal(2), Draw(2) with 0 complete sets
                assert!(matches!(options[0], CardEffect::GainMove { amount: 4 }));
                assert!(matches!(options[1], CardEffect::GainHealing { amount: 2 }));
                assert!(matches!(options[2], CardEffect::DrawCards { count: 2 }));
                assert!(continuation.is_empty());
            }
            other => panic!("Expected NeedsChoice, got {:?}", other),
        }
    }

    #[test]
    fn power_crystals_powered_1_complete_set() {
        let mut state = test_state();
        state.players[0].crystals.red = 1;
        state.players[0].crystals.blue = 1;
        state.players[0].crystals.green = 1;
        state.players[0].crystals.white = 1;
        state.players[0].hand = vec![CardId::from(CARD_WOUND)];
        state.players[0].deck = vec![CardId::from(CARD_MARCH), CardId::from(CARD_STAMINA)];
        let mut queue = EffectQueue::new();
        queue.push(
            CardEffect::PowerOfCrystalsPowered { move_boost: 0 },
            Some(CardId::from(CARD_POWER_OF_CRYSTALS)),
        );
        let result = queue.drain(&mut state, 0);
        match result {
            DrainResult::NeedsChoice {
                options,
                continuation,
                ..
            } => {
                assert_eq!(options.len(), 3);
                assert!(matches!(options[0], CardEffect::GainMove { amount: 4 }));
                assert!(matches!(options[1], CardEffect::GainHealing { amount: 2 }));
                assert!(matches!(options[2], CardEffect::DrawCards { count: 2 }));
                assert_eq!(continuation.len(), 1);
                assert_eq!(
                    continuation[0].source_card_id.as_ref().map(|c| c.as_str()),
                    Some(CARD_POWER_OF_CRYSTALS)
                );
                match &continuation[0].effect {
                    CardEffect::Choice { options: set_opts } => {
                        assert!(matches!(set_opts[0], CardEffect::GainMove { amount: 2 }));
                        assert!(matches!(set_opts[1], CardEffect::GainHealing { amount: 1 }));
                        assert!(matches!(set_opts[2], CardEffect::DrawCards { count: 1 }));
                    }
                    other => panic!("Expected per-set Choice continuation, got {:?}", other),
                }
            }
            other => panic!("Expected NeedsChoice, got {:?}", other),
        }
    }

    #[test]
    fn power_crystals_powered_2_complete_sets() {
        let mut state = test_state();
        state.players[0].crystals.red = 2;
        state.players[0].crystals.blue = 2;
        state.players[0].crystals.green = 2;
        state.players[0].crystals.white = 2;
        state.players[0].hand = vec![CardId::from(CARD_WOUND)];
        state.players[0].deck = vec![
            CardId::from(CARD_MARCH),
            CardId::from(CARD_STAMINA),
            CardId::from(CARD_RAGE),
        ];
        let mut queue = EffectQueue::new();
        queue.push(
            CardEffect::PowerOfCrystalsPowered { move_boost: 0 },
            Some(CardId::from(CARD_POWER_OF_CRYSTALS)),
        );
        let result = queue.drain(&mut state, 0);
        match result {
            DrainResult::NeedsChoice {
                options,
                continuation,
                ..
            } => {
                assert_eq!(options.len(), 3);
                assert!(matches!(options[0], CardEffect::GainMove { amount: 4 }));
                assert!(matches!(options[1], CardEffect::GainHealing { amount: 2 }));
                assert!(matches!(options[2], CardEffect::DrawCards { count: 2 }));
                assert_eq!(continuation.len(), 2);
                for entry in &continuation {
                    match &entry.effect {
                        CardEffect::Choice { options: set_opts } => {
                            assert!(matches!(set_opts[0], CardEffect::GainMove { amount: 2 }));
                            assert!(matches!(set_opts[1], CardEffect::GainHealing { amount: 1 }));
                            assert!(matches!(set_opts[2], CardEffect::DrawCards { count: 1 }));
                        }
                        other => panic!("Expected per-set Choice continuation, got {:?}", other),
                    }
                }
            }
            other => panic!("Expected NeedsChoice, got {:?}", other),
        }
    }

    #[test]
    fn power_crystals_powered_in_combat_skips() {
        let mut state = combat_state();
        let effect = CardEffect::PowerOfCrystalsPowered { move_boost: 0 };
        assert!(!is_resolvable(&state, 0, &effect));
        let mut queue = EffectQueue::new();
        queue.push(effect, None);
        let result = queue.drain(&mut state, 0);
        assert!(matches!(result, DrainResult::Complete));
        assert_eq!(state.players[0].move_points, 0);
        assert_eq!(state.players[0].healing_points, 0);
        assert!(state.players[0].pending.active.is_none());
    }

    #[test]
    fn power_crystals_powered_draw_unlocks_heal_on_next_step() {
        let mut state = test_state();
        state.players[0].crystals.red = 1;
        state.players[0].crystals.blue = 1;
        state.players[0].crystals.green = 1;
        state.players[0].crystals.white = 1;
        state.players[0].hand.clear();
        state.players[0].deck = vec![CardId::from(CARD_WOUND), CardId::from(CARD_MARCH)];

        let mut undo = crate::undo::UndoStack::new();
        undo.save(&state);

        let run = crate::effect_queue::continuation::run_effects(
            &mut state,
            0,
            vec![QueuedEffect {
                effect: CardEffect::PowerOfCrystalsPowered { move_boost: 0 },
                source_card_id: Some(CardId::from(CARD_POWER_OF_CRYSTALS)),
            }],
            crate::effect_queue::continuation::PendingChoiceAttribution::card(CardId::from(
                CARD_POWER_OF_CRYSTALS,
            )),
            Some(&mut undo),
        );
        assert_eq!(
            run,
            crate::effect_queue::continuation::ContinuationOutcome::ChoiceInstalled
        );

        // Step 1: 0 wounds -> ONLY [Move 4, Draw 2]
        let Some(ActivePending::Choice(c1)) = &state.players[0].pending.active else {
            panic!("Expected base choice pending");
        };
        assert_eq!(c1.options.len(), 2);
        assert!(matches!(c1.options[0], CardEffect::GainMove { amount: 4 }));
        assert!(matches!(c1.options[1], CardEffect::DrawCards { count: 2 }));

        // Pick Draw 2 -> checkpoint set, Wound drawn into hand, deck now empty
        crate::effect_queue::resolve_pending_choice_with_undo(
            &mut state,
            0,
            1,
            Some(&mut undo),
        )
        .unwrap();
        assert!(!undo.can_undo());
        assert!(state.players[0].deck.is_empty());
        assert!(
            state.players[0]
                .hand
                .iter()
                .any(|c| c.as_str() == CARD_WOUND)
        );

        // Step 2: newly drawn Wound unlocks Heal 1, empty deck omits Draw 1
        let Some(ActivePending::Choice(c2)) = &state.players[0].pending.active else {
            panic!("Expected set 1 choice pending");
        };
        assert_eq!(c2.options.len(), 2);
        assert!(matches!(c2.options[0], CardEffect::GainMove { amount: 2 }));
        assert!(matches!(c2.options[1], CardEffect::GainHealing { amount: 1 }));

        // Pick Heal 1 -> heals the Wound drawn on Step 1
        crate::effect_queue::resolve_pending_choice_with_undo(
            &mut state,
            0,
            1,
            Some(&mut undo),
        )
        .unwrap();
        assert!(
            !state.players[0]
                .hand
                .iter()
                .any(|c| c.as_str() == CARD_WOUND)
        );
        assert!(state.players[0].pending.active.is_none());
    }

    #[test]
    fn power_crystals_powered_heal_drops_dead_heal_and_draw_drops_dead_draw() {
        // Case A: Heal 2 removes the only Wound -> Step 2 omits Heal 1
        {
            let mut state = test_state();
            state.players[0].crystals.red = 1;
            state.players[0].crystals.blue = 1;
            state.players[0].crystals.green = 1;
            state.players[0].crystals.white = 1;
            state.players[0].hand = vec![CardId::from(CARD_WOUND)];
            state.players[0].deck = vec![CardId::from(CARD_MARCH), CardId::from(CARD_STAMINA)];

            let mut undo = crate::undo::UndoStack::new();
            undo.save(&state);
            crate::effect_queue::continuation::run_effects(
                &mut state,
                0,
                vec![QueuedEffect {
                    effect: CardEffect::PowerOfCrystalsPowered { move_boost: 0 },
                    source_card_id: Some(CardId::from(CARD_POWER_OF_CRYSTALS)),
                }],
                crate::effect_queue::continuation::PendingChoiceAttribution::card(CardId::from(
                    CARD_POWER_OF_CRYSTALS,
                )),
                Some(&mut undo),
            );
            crate::effect_queue::resolve_pending_choice_with_undo(
                &mut state,
                0,
                1,
                Some(&mut undo),
            )
            .unwrap();
            let Some(ActivePending::Choice(c2)) = &state.players[0].pending.active else {
                panic!("Expected set 1 choice after Heal 2");
            };
            assert_eq!(c2.options.len(), 2);
            assert!(matches!(c2.options[0], CardEffect::GainMove { amount: 2 }));
            assert!(matches!(c2.options[1], CardEffect::DrawCards { count: 1 }));
            assert!(undo.can_undo());
        }

        // Case B: Draw 2 empties the deck -> Step 2 omits Draw 1
        {
            let mut state = test_state();
            state.players[0].crystals.red = 1;
            state.players[0].crystals.blue = 1;
            state.players[0].crystals.green = 1;
            state.players[0].crystals.white = 1;
            state.players[0].hand = vec![CardId::from(CARD_WOUND)];
            state.players[0].deck = vec![CardId::from(CARD_MARCH), CardId::from(CARD_STAMINA)];

            let mut undo = crate::undo::UndoStack::new();
            undo.save(&state);
            crate::effect_queue::continuation::run_effects(
                &mut state,
                0,
                vec![QueuedEffect {
                    effect: CardEffect::PowerOfCrystalsPowered { move_boost: 0 },
                    source_card_id: Some(CardId::from(CARD_POWER_OF_CRYSTALS)),
                }],
                crate::effect_queue::continuation::PendingChoiceAttribution::card(CardId::from(
                    CARD_POWER_OF_CRYSTALS,
                )),
                Some(&mut undo),
            );
            crate::effect_queue::resolve_pending_choice_with_undo(
                &mut state,
                0,
                2,
                Some(&mut undo),
            )
            .unwrap();
            let Some(ActivePending::Choice(c2)) = &state.players[0].pending.active else {
                panic!("Expected set 1 choice after Draw 2");
            };
            assert_eq!(c2.options.len(), 2);
            assert_eq!(
                c2.card_id.as_ref().map(|c| c.as_str()),
                Some(CARD_POWER_OF_CRYSTALS)
            );
            assert!(matches!(c2.options[0], CardEffect::GainMove { amount: 2 }));
            assert!(matches!(c2.options[1], CardEffect::GainHealing { amount: 1 }));
            assert!(!undo.can_undo());

            // Pick Move 2: completes cleanly with source retained and base Draw 2 not replayed
            crate::effect_queue::resolve_pending_choice_with_undo(
                &mut state,
                0,
                0,
                Some(&mut undo),
            )
            .unwrap();
            assert_eq!(state.players[0].move_points, 2);
            assert_eq!(state.players[0].hand.len(), 3);
            assert!(state.players[0].deck.is_empty());
            assert!(state.players[0].pending.active.is_none());
        }
    }

    #[test]
    fn power_crystals_powered_auto_resolves_move_when_no_wounds_or_deck() {
        let mut state = test_state();
        state.players[0].crystals.red = 2;
        state.players[0].crystals.blue = 2;
        state.players[0].crystals.green = 2;
        state.players[0].crystals.white = 2;
        state.players[0].hand.clear();
        state.players[0].deck.clear();
        state.players[0].units.clear();

        let mut undo = crate::undo::UndoStack::new();
        undo.save(&state);

        let run = crate::effect_queue::continuation::run_effects(
            &mut state,
            0,
            vec![QueuedEffect {
                effect: CardEffect::PowerOfCrystalsPowered { move_boost: 0 },
                source_card_id: Some(CardId::from(CARD_POWER_OF_CRYSTALS)),
            }],
            crate::effect_queue::continuation::PendingChoiceAttribution::card(CardId::from(
                CARD_POWER_OF_CRYSTALS,
            )),
            Some(&mut undo),
        );
        assert_eq!(
            run,
            crate::effect_queue::continuation::ContinuationOutcome::Complete
        );
        assert_eq!(state.players[0].move_points, 8);
        assert!(state.players[0].pending.active.is_none());
        assert!(undo.can_undo());
    }

    #[test]
    fn boost_card_effect_power_crystals_powered_adds_move_boost_only() {
        let raw = CardEffect::PowerOfCrystalsPowered { move_boost: 0 };
        assert!(matches!(
            boost_card_effect(&raw, 2),
            CardEffect::PowerOfCrystalsPowered { move_boost: 2 }
        ));
        let stacked = boost_card_effect(&boost_card_effect(&raw, 2), 3);
        assert!(matches!(
            stacked,
            CardEffect::PowerOfCrystalsPowered { move_boost: 5 }
        ));

        // Wire compatibility: zero move_boost omitted on serialize, defaults to 0 on deserialize
        let json = serde_json::to_value(&raw).unwrap();
        assert_eq!(json, serde_json::json!({ "type": "power_of_crystals_powered" }));
        let roundtrip: CardEffect =
            serde_json::from_value(serde_json::json!({ "type": "power_of_crystals_powered" }))
                .unwrap();
        assert!(matches!(
            roundtrip,
            CardEffect::PowerOfCrystalsPowered { move_boost: 0 }
        ));
    }

    #[test]
    fn power_crystals_powered_will_focus_boosts_only_base_move() {
        let mut state = test_state();
        state.players[0].crystals.red = 2;
        state.players[0].crystals.blue = 2;
        state.players[0].crystals.green = 2;
        state.players[0].crystals.white = 2;
        state.players[0].hand = vec![CardId::from(CARD_WOUND)];
        state.players[0].deck = vec![CardId::from(CARD_MARCH), CardId::from(CARD_STAMINA)];

        let boosted = boost_card_effect(&CardEffect::PowerOfCrystalsPowered { move_boost: 0 }, 3);
        let mut undo = crate::undo::UndoStack::new();
        undo.save(&state);
        crate::effect_queue::continuation::run_effects(
            &mut state,
            0,
            vec![QueuedEffect {
                effect: boosted,
                source_card_id: Some(CardId::from(CARD_POWER_OF_CRYSTALS)),
            }],
            crate::effect_queue::continuation::PendingChoiceAttribution::card(CardId::from(
                CARD_POWER_OF_CRYSTALS,
            )),
            Some(&mut undo),
        );

        let Some(ActivePending::Choice(c1)) = &state.players[0].pending.active else {
            panic!("Expected base choice pending");
        };
        assert!(matches!(c1.options[0], CardEffect::GainMove { amount: 7 }));
        assert!(matches!(c1.options[1], CardEffect::GainHealing { amount: 2 }));
        assert!(matches!(c1.options[2], CardEffect::DrawCards { count: 2 }));
        assert_eq!(c1.continuation.len(), 2);

        // Pick Move 7 -> set 1 & set 2 stay unboosted at Move 2
        crate::effect_queue::resolve_pending_choice_with_undo(
            &mut state,
            0,
            0,
            Some(&mut undo),
        )
        .unwrap();
        assert_eq!(state.players[0].move_points, 7);

        let Some(ActivePending::Choice(c2)) = &state.players[0].pending.active else {
            panic!("Expected set 1 choice pending");
        };
        assert!(matches!(c2.options[0], CardEffect::GainMove { amount: 2 }));
        assert!(matches!(c2.options[1], CardEffect::GainHealing { amount: 1 }));
        assert!(matches!(c2.options[2], CardEffect::DrawCards { count: 1 }));

        // Pick Move 2 -> total 9
        crate::effect_queue::resolve_pending_choice_with_undo(
            &mut state,
            0,
            0,
            Some(&mut undo),
        )
        .unwrap();
        assert_eq!(state.players[0].move_points, 9);

        let Some(ActivePending::Choice(c3)) = &state.players[0].pending.active else {
            panic!("Expected set 2 choice pending");
        };
        assert!(matches!(c3.options[0], CardEffect::GainMove { amount: 2 }));
    }

    #[test]
    fn power_crystals_powered_maximal_effect_preserves_copy_2_continuation() {
        let mut state = test_state();
        state.players[0].crystals.red = 1;
        state.players[0].crystals.blue = 1;
        state.players[0].crystals.green = 1;
        state.players[0].crystals.white = 1;
        state.players[0].hand = vec![CardId::from(CARD_POWER_OF_CRYSTALS), CardId::from(CARD_WOUND)];
        state.players[0].deck = vec![CardId::from(CARD_MARCH), CardId::from(CARD_STAMINA)];
        state.players[0].pending.active = Some(ActivePending::MaximalEffect(
            mk_types::pending::PendingMaximalEffect {
                source_card_id: CardId::from(CARD_MAXIMAL_EFFECT),
                multiplier: 2,
                effect_kind: EffectMode::Powered,
            },
        ));

        let mut undo = crate::undo::UndoStack::new();
        undo.save(&state);
        let epoch = state.action_epoch;
        crate::action_pipeline::apply_legal_action(
            &mut state,
            &mut undo,
            0,
            &mk_types::legal_action::LegalAction::ResolveMaximalEffect { hand_index: 0 },
            epoch,
        )
        .unwrap();

        // Copy 1 base choice: continuation holds copy 1 set 1 + copy 2 PowerOfCrystalsPowered
        let Some(ActivePending::Choice(c1_base)) = &state.players[0].pending.active else {
            panic!("Expected copy 1 base choice pending");
        };
        assert_eq!(c1_base.continuation.len(), 2);
        assert!(matches!(c1_base.options[0], CardEffect::GainMove { amount: 4 }));
        assert!(matches!(
            c1_base.continuation[1].effect,
            CardEffect::PowerOfCrystalsPowered { move_boost: 0 }
        ));

        // Copy 1 base -> Move 4
        crate::effect_queue::resolve_pending_choice_with_undo(
            &mut state,
            0,
            0,
            Some(&mut undo),
        )
        .unwrap();
        // Copy 1 set 1 -> Move 2
        crate::effect_queue::resolve_pending_choice_with_undo(
            &mut state,
            0,
            0,
            Some(&mut undo),
        )
        .unwrap();
        assert_eq!(state.players[0].move_points, 6);

        // Copy 2 base choice should now be active with its own set 1 continuation
        let Some(ActivePending::Choice(c2_base)) = &state.players[0].pending.active else {
            panic!("Expected copy 2 base choice pending");
        };
        assert!(matches!(c2_base.options[0], CardEffect::GainMove { amount: 4 }));
        assert_eq!(c2_base.continuation.len(), 1);

        // Copy 2 base -> Move 4, set 1 -> Move 2
        crate::effect_queue::resolve_pending_choice_with_undo(
            &mut state,
            0,
            0,
            Some(&mut undo),
        )
        .unwrap();
        crate::effect_queue::resolve_pending_choice_with_undo(
            &mut state,
            0,
            0,
            Some(&mut undo),
        )
        .unwrap();
        assert_eq!(state.players[0].move_points, 12);
        assert!(state.players[0].pending.active.is_none());
    }

    #[test]
    fn power_crystals_powered_independent_mixed_choices_with_undo() {
        let mut state = test_state();
        state.players[0].crystals.red = 2;
        state.players[0].crystals.blue = 2;
        state.players[0].crystals.green = 2;
        state.players[0].crystals.white = 2;
        state.players[0].hand = vec![CardId::from(CARD_WOUND)];
        state.players[0].deck = vec![
            CardId::from(CARD_MARCH),
            CardId::from(CARD_STAMINA),
            CardId::from(CARD_RAGE),
        ];

        let mut undo = crate::undo::UndoStack::new();
        undo.save(&state);

        let effect = mk_data::cards::get_card(CARD_POWER_OF_CRYSTALS)
            .unwrap()
            .powered_effect;
        let run = crate::effect_queue::continuation::run_effects(
            &mut state,
            0,
            vec![QueuedEffect {
                effect,
                source_card_id: Some(CardId::from(CARD_POWER_OF_CRYSTALS)),
            }],
            crate::effect_queue::continuation::PendingChoiceAttribution::card(CardId::from(
                CARD_POWER_OF_CRYSTALS,
            )),
            Some(&mut undo),
        );
        assert_eq!(
            run,
            crate::effect_queue::continuation::ContinuationOutcome::ChoiceInstalled
        );

        // Step 1 (base): Move 4 / Heal 2 / Draw 2
        let Some(ActivePending::Choice(c1)) = &state.players[0].pending.active else {
            panic!("Expected base choice pending");
        };
        assert_eq!(c1.options.len(), 3);
        assert!(matches!(c1.options[0], CardEffect::GainMove { amount: 4 }));
        assert!(matches!(c1.options[1], CardEffect::GainHealing { amount: 2 }));
        assert!(matches!(c1.options[2], CardEffect::DrawCards { count: 2 }));
        assert_eq!(c1.continuation.len(), 2);

        // Pick Move 4 — still undoable
        crate::effect_queue::resolve_pending_choice_with_undo(
            &mut state,
            0,
            0,
            Some(&mut undo),
        )
        .unwrap();
        assert_eq!(state.players[0].move_points, 4);
        assert!(undo.can_undo());

        // Step 2 (set 1): Move 2 / Heal 1 / Draw 1
        let Some(ActivePending::Choice(c2)) = &state.players[0].pending.active else {
            panic!("Expected set 1 choice pending");
        };
        assert_eq!(c2.options.len(), 3);
        assert!(matches!(c2.options[0], CardEffect::GainMove { amount: 2 }));
        assert!(matches!(c2.options[1], CardEffect::GainHealing { amount: 1 }));
        assert!(matches!(c2.options[2], CardEffect::DrawCards { count: 1 }));
        assert_eq!(c2.continuation.len(), 1);

        // Pick Heal 1 — heals Wound, still undoable
        crate::effect_queue::resolve_pending_choice_with_undo(
            &mut state,
            0,
            1,
            Some(&mut undo),
        )
        .unwrap();
        assert!(
            !state.players[0]
                .hand
                .iter()
                .any(|c| c.as_str() == CARD_WOUND)
        );
        assert!(undo.can_undo());

        // Step 3 (set 2): Wound is gone so only Move 2 / Draw 1 remain
        let Some(ActivePending::Choice(c3)) = &state.players[0].pending.active else {
            panic!("Expected set 2 choice pending");
        };
        assert_eq!(c3.options.len(), 2);
        assert!(matches!(c3.options[0], CardEffect::GainMove { amount: 2 }));
        assert!(matches!(c3.options[1], CardEffect::DrawCards { count: 1 }));
        assert!(c3.continuation.is_empty());

        // Pick Draw 1 — draws 1 card and sets undo checkpoint
        let hand_before_draw = state.players[0].hand.len();
        crate::effect_queue::resolve_pending_choice_with_undo(
            &mut state,
            0,
            1,
            Some(&mut undo),
        )
        .unwrap();
        assert_eq!(state.players[0].move_points, 4);
        assert_eq!(state.players[0].hand.len(), hand_before_draw + 1);
        assert!(!undo.can_undo());
        assert!(state.players[0].pending.active.is_none());
    }

    #[test]
    fn power_crystals_powered_concentration_boosts_only_base_move() {
        let mut state = test_state();
        state.players[0].crystals.red = 1;
        state.players[0].crystals.blue = 1;
        state.players[0].crystals.green = 1;
        state.players[0].crystals.white = 1;
        state.players[0].hand = vec![CardId::from(CARD_WOUND)];
        state.players[0].deck = vec![CardId::from(CARD_MARCH), CardId::from(CARD_STAMINA)];

        let raw = mk_data::cards::get_card(CARD_POWER_OF_CRYSTALS)
            .unwrap()
            .powered_effect;
        let boosted = boost_card_effect(&raw, 2);

        let mut queue = EffectQueue::new();
        queue.push(boosted, Some(CardId::from(CARD_POWER_OF_CRYSTALS)));
        let DrainResult::NeedsChoice {
            options,
            continuation,
            ..
        } = queue.drain(&mut state, 0)
        else {
            panic!("Expected base choice for boosted Power of Crystals");
        };
        assert_eq!(options.len(), 3);
        assert!(matches!(options[0], CardEffect::GainMove { amount: 6 }));
        assert!(matches!(options[1], CardEffect::GainHealing { amount: 2 }));
        assert!(matches!(options[2], CardEffect::DrawCards { count: 2 }));
        assert_eq!(continuation.len(), 1);
        match &continuation[0].effect {
            CardEffect::Choice { options: set_opts } => {
                assert!(matches!(set_opts[0], CardEffect::GainMove { amount: 2 }));
                assert!(matches!(set_opts[1], CardEffect::GainHealing { amount: 1 }));
                assert!(matches!(set_opts[2], CardEffect::DrawCards { count: 1 }));
            }
            other => panic!("Expected unboosted set 1 Choice, got {:?}", other),
        }
    }

    #[test]
    fn power_crystals_basic_resolvable() {
        let state = test_state();
        assert!(is_resolvable(&state, 0, &CardEffect::PowerOfCrystalsBasic));

        let mut partial = test_state();
        partial.players[0].crystals.red = 1;
        partial.players[0].crystals.blue = 2;
        partial.players[0].crystals.green = 3;
        partial.players[0].crystals.white = 0;
        assert!(is_resolvable(&partial, 0, &CardEffect::PowerOfCrystalsBasic));

        let mut all_owned = test_state();
        all_owned.players[0].crystals.red = 1;
        all_owned.players[0].crystals.blue = 1;
        all_owned.players[0].crystals.green = 1;
        all_owned.players[0].crystals.white = 1;
        assert!(!is_resolvable(&all_owned, 0, &CardEffect::PowerOfCrystalsBasic));
    }

    // ---- Crystal Mastery ----

    #[test]
    fn crystal_mastery_basic_owned_below_max_choice() {
        let mut state = test_state();
        state.players[0].crystals.red = 1;
        state.players[0].crystals.blue = 2;
        let mut queue = EffectQueue::new();
        queue.push(CardEffect::CrystalMasteryBasic, None);
        let result = queue.drain(&mut state, 0);
        match result {
            DrainResult::NeedsChoice { options, resolution, .. } => {
                assert_eq!(options.len(), 2);
                if let ChoiceResolution::CrystalMasteryGainColor { eligible_colors } = &resolution {
                    assert!(eligible_colors.contains(&BasicManaColor::Red));
                    assert!(eligible_colors.contains(&BasicManaColor::Blue));
                }
            }
            other => panic!("Expected NeedsChoice, got {:?}", other),
        }
    }

    #[test]
    fn crystal_mastery_basic_one_eligible_auto() {
        let mut state = test_state();
        state.players[0].crystals.red = 1;
        let mut queue = EffectQueue::new();
        queue.push(CardEffect::CrystalMasteryBasic, None);
        let result = queue.drain(&mut state, 0);
        assert!(matches!(result, DrainResult::Complete));
        assert_eq!(state.players[0].crystals.red, 2);
    }

    #[test]
    fn crystal_mastery_basic_no_crystals_skips() {
        let mut state = test_state();
        let mut queue = EffectQueue::new();
        queue.push(CardEffect::CrystalMasteryBasic, None);
        let result = queue.drain(&mut state, 0);
        assert!(matches!(result, DrainResult::Complete));
    }

    #[test]
    fn crystal_mastery_basic_all_owned_at_max_skips() {
        let mut state = test_state();
        state.players[0].crystals.red = 3;
        state.players[0].crystals.blue = 3;
        let mut queue = EffectQueue::new();
        queue.push(CardEffect::CrystalMasteryBasic, None);
        let result = queue.drain(&mut state, 0);
        assert!(matches!(result, DrainResult::Complete));
    }

    #[test]
    fn crystal_mastery_basic_mixed_owned_maxed() {
        let mut state = test_state();
        state.players[0].crystals.red = 3; // owned but maxed
        state.players[0].crystals.blue = 1; // owned and below max
        let mut queue = EffectQueue::new();
        queue.push(CardEffect::CrystalMasteryBasic, None);
        let result = queue.drain(&mut state, 0);
        assert!(matches!(result, DrainResult::Complete));
        assert_eq!(state.players[0].crystals.blue, 2);
    }

    #[test]
    fn crystal_mastery_basic_choice_resolves() {
        let mut state = test_state();
        state.players[0].pending.active = Some(ActivePending::Choice(PendingChoice {
            card_id: None,
            skill_id: None,
            unit_instance_id: None,
            options: vec![CardEffect::Noop; 2],
            continuation: vec![],
            resolution: ChoiceResolution::CrystalMasteryGainColor {
                eligible_colors: vec![BasicManaColor::Red, BasicManaColor::Blue],
            },
            movement_bonus_applied: false,
        }));
        resolve_pending_choice(&mut state, 0, 0).unwrap();
        assert_eq!(state.players[0].crystals.red, 1);
    }

    #[test]
    fn crystal_mastery_powered_sets_flag() {
        let mut state = test_state();
        let mut queue = EffectQueue::new();
        queue.push(CardEffect::CrystalMasteryPowered, None);
        let result = queue.drain(&mut state, 0);
        assert!(matches!(result, DrainResult::Complete));
        assert!(state.players[0].flags.contains(PlayerFlags::CRYSTAL_MASTERY_POWERED_ACTIVE));
    }

    #[test]
    fn crystal_mastery_basic_resolvable() {
        let mut state = test_state();
        state.players[0].crystals.red = 1;
        assert!(is_resolvable(&state, 0, &CardEffect::CrystalMasteryBasic));

        let mut state2 = test_state();
        // No crystals owned
        assert!(!is_resolvable(&state2, 0, &CardEffect::CrystalMasteryBasic));

        state2.players[0].crystals.red = 3;
        // Owned but maxed
        assert!(!is_resolvable(&state2, 0, &CardEffect::CrystalMasteryBasic));
    }

    // ---- Mana Storm ----

    #[test]
    fn mana_storm_basic_multiple_dice_needs_choice() {
        let mut state = test_state();
        state.source.dice = vec![
            make_source_die("d0", ManaColor::Red),
            make_source_die("d1", ManaColor::Blue),
        ];
        let mut queue = EffectQueue::new();
        queue.push(CardEffect::ManaStormBasic, None);
        let result = queue.drain(&mut state, 0);
        match result {
            DrainResult::NeedsChoice { options, resolution, .. } => {
                assert_eq!(options.len(), 2);
                assert!(matches!(resolution, ChoiceResolution::ManaStormDieSelect { .. }));
            }
            other => panic!("Expected NeedsChoice, got {:?}", other),
        }
    }

    #[test]
    fn mana_storm_basic_one_die_auto() {
        let mut state = test_state();
        state.source.dice = vec![make_source_die("d0", ManaColor::Red)];
        let mut queue = EffectQueue::new();
        queue.push(CardEffect::ManaStormBasic, None);
        let result = queue.drain(&mut state, 0);
        assert!(matches!(result, DrainResult::Complete));
        assert_eq!(state.players[0].crystals.red, 1);
    }

    #[test]
    fn mana_storm_basic_no_basic_dice_skips() {
        let mut state = test_state();
        state.source.dice = vec![
            make_source_die("d0", ManaColor::Gold),
            make_source_die("d1", ManaColor::Black),
        ];
        let mut queue = EffectQueue::new();
        queue.push(CardEffect::ManaStormBasic, None);
        let result = queue.drain(&mut state, 0);
        assert!(matches!(result, DrainResult::Complete));
        assert_eq!(state.players[0].crystals.red, 0);
    }

    #[test]
    fn mana_storm_basic_excludes_depleted_taken() {
        let mut state = test_state();
        let mut depleted_die = make_source_die("d0", ManaColor::Red);
        depleted_die.is_depleted = true;
        let mut taken_die = make_source_die("d1", ManaColor::Blue);
        taken_die.taken_by_player_id = Some(PlayerId::from("p1"));
        state.source.dice = vec![depleted_die, taken_die];
        let mut queue = EffectQueue::new();
        queue.push(CardEffect::ManaStormBasic, None);
        let result = queue.drain(&mut state, 0);
        assert!(matches!(result, DrainResult::Complete));
    }

    #[test]
    fn mana_storm_basic_gains_crystal_and_rerolls() {
        let mut state = test_state();
        state.source.dice = vec![
            make_source_die("d0", ManaColor::Red),
            make_source_die("d1", ManaColor::Blue),
        ];
        state.players[0].pending.active = Some(ActivePending::Choice(PendingChoice {
            card_id: None,
            skill_id: None,
            unit_instance_id: None,
            options: vec![CardEffect::Noop; 2],
            continuation: vec![],
            resolution: ChoiceResolution::ManaStormDieSelect {
                die_ids: vec![SourceDieId::from("d0"), SourceDieId::from("d1")],
                die_colors: vec![BasicManaColor::Red, BasicManaColor::Blue],
            },
            movement_bonus_applied: false,
        }));
        resolve_pending_choice(&mut state, 0, 0).unwrap();
        assert_eq!(state.players[0].crystals.red, 1);
        // Die was rerolled (color may have changed, RNG consumed)
    }

    #[test]
    fn mana_storm_basic_crystal_cap() {
        let mut state = test_state();
        state.players[0].crystals.red = 3;
        state.source.dice = vec![make_source_die("d0", ManaColor::Red)];
        let mut queue = EffectQueue::new();
        queue.push(CardEffect::ManaStormBasic, None);
        queue.drain(&mut state, 0);
        assert_eq!(state.players[0].crystals.red, 3); // Stays at 3
    }

    #[test]
    fn mana_storm_powered_rerolls_all() {
        let mut state = test_state();
        state.source.dice = vec![
            make_source_die("d0", ManaColor::Red),
            make_source_die("d1", ManaColor::Blue),
            make_source_die("d2", ManaColor::Green),
        ];
        // Mark one as taken
        state.source.dice[1].taken_by_player_id = Some(PlayerId::from("p1"));
        let mut queue = EffectQueue::new();
        queue.push(CardEffect::ManaStormPowered, None);
        let result = queue.drain(&mut state, 0);
        assert!(matches!(result, DrainResult::Complete));
        // All dice rerolled (RNG consumed)
    }

    #[test]
    fn mana_storm_powered_five_modifiers() {
        let mut state = test_state();
        state.source.dice = vec![make_source_die("d0", ManaColor::Red)];
        let mut queue = EffectQueue::new();
        queue.push(CardEffect::ManaStormPowered, None);
        queue.drain(&mut state, 0);
        assert_eq!(state.active_modifiers.len(), 5);
        // 3 ExtraSourceDie
        let extra_count = state.active_modifiers.iter().filter(|m| {
            matches!(&m.effect, ModifierEffect::RuleOverride { rule: RuleOverride::ExtraSourceDie })
        }).count();
        assert_eq!(extra_count, 3);
        // 1 BlackAsAnyColor
        assert!(state.active_modifiers.iter().any(|m| {
            matches!(&m.effect, ModifierEffect::RuleOverride { rule: RuleOverride::BlackAsAnyColor })
        }));
        // 1 GoldAsAnyColor
        assert!(state.active_modifiers.iter().any(|m| {
            matches!(&m.effect, ModifierEffect::RuleOverride { rule: RuleOverride::GoldAsAnyColor })
        }));
    }

    #[test]
    fn mana_storm_powered_turn_duration() {
        let mut state = test_state();
        state.source.dice = vec![make_source_die("d0", ManaColor::Red)];
        let mut queue = EffectQueue::new();
        queue.push(CardEffect::ManaStormPowered, None);
        queue.drain(&mut state, 0);
        for m in &state.active_modifiers {
            assert!(matches!(m.duration, ModifierDuration::Turn));
            assert!(matches!(m.scope, ModifierScope::SelfScope));
        }
    }

    #[test]
    fn mana_storm_basic_resolvable() {
        let mut state = test_state();
        state.source.dice = vec![make_source_die("d0", ManaColor::Red)];
        assert!(is_resolvable(&state, 0, &CardEffect::ManaStormBasic));

        let mut state2 = test_state();
        state2.source.dice = vec![make_source_die("d0", ManaColor::Gold)];
        assert!(!is_resolvable(&state2, 0, &CardEffect::ManaStormBasic));
    }

    // ---- Spell Forge ----

    #[test]
    fn spell_forge_basic_multiple_needs_choice() {
        let mut state = test_state();
        state.offers.spells = vec![
            CardId::from(CARD_FIREBALL),      // Red
            CardId::from(CARD_SNOWSTORM),     // Blue
        ];
        let mut queue = EffectQueue::new();
        queue.push(CardEffect::SpellForgeBasic, None);
        let result = queue.drain(&mut state, 0);
        match result {
            DrainResult::NeedsChoice { options, resolution, .. } => {
                assert_eq!(options.len(), 2);
                assert!(matches!(resolution, ChoiceResolution::SpellForgeCrystal {
                    is_second: false,
                    allow_second_choice: false,
                    ..
                }));
            }
            other => panic!("Expected NeedsChoice, got {:?}", other),
        }
    }

    #[test]
    fn spell_forge_basic_choice_does_not_chain_to_second_spell() {
        let mut state = test_state();
        state.offers.spells = vec![
            CardId::from(CARD_FIREBALL),
            CardId::from(CARD_SNOWSTORM),
        ];
        let mut queue = EffectQueue::new();
        queue.push(CardEffect::SpellForgeBasic, None);
        let result = queue.drain(&mut state, 0);
        let (options, resolution) = match result {
            DrainResult::NeedsChoice { options, resolution, .. } => (options, resolution),
            other => panic!("Expected NeedsChoice, got {:?}", other),
        };
        state.players[0].pending.active = Some(ActivePending::Choice(PendingChoice {
            card_id: None,
            skill_id: None,
            unit_instance_id: None,
            options,
            continuation: vec![],
            resolution,
            movement_bonus_applied: false,
        }));

        resolve_pending_choice(&mut state, 0, 0).unwrap();

        assert_eq!(state.players[0].crystals.red, 1);
        assert!(state.players[0].pending.active.is_none());
    }

    #[test]
    fn spell_forge_basic_single_auto() {
        let mut state = test_state();
        state.offers.spells = vec![CardId::from(CARD_FIREBALL)]; // Red
        let mut queue = EffectQueue::new();
        queue.push(CardEffect::SpellForgeBasic, None);
        let result = queue.drain(&mut state, 0);
        assert!(matches!(result, DrainResult::Complete));
        assert_eq!(state.players[0].crystals.red, 1);
    }

    #[test]
    fn spell_forge_basic_empty_skips() {
        let mut state = test_state();
        state.offers.spells = vec![];
        let mut queue = EffectQueue::new();
        queue.push(CardEffect::SpellForgeBasic, None);
        let result = queue.drain(&mut state, 0);
        assert!(matches!(result, DrainResult::Complete));
    }

    #[test]
    fn spell_forge_basic_gains_crystal_of_spell_color() {
        let mut state = test_state();
        state.offers.spells = vec![CardId::from(CARD_FIREBALL), CardId::from(CARD_SNOWSTORM)];
        state.players[0].pending.active = Some(ActivePending::Choice(PendingChoice {
            card_id: None,
            skill_id: None,
            unit_instance_id: None,
            options: vec![CardEffect::Noop; 2],
            continuation: vec![],
            resolution: ChoiceResolution::SpellForgeCrystal {
                spell_entries: vec![(0, BasicManaColor::Red), (1, BasicManaColor::Blue)],
                is_second: false,
                allow_second_choice: false,
                first_spell_index: None,
            },
            movement_bonus_applied: false,
        }));
        resolve_pending_choice(&mut state, 0, 1).unwrap();
        assert_eq!(state.players[0].crystals.blue, 1);
        assert!(state.players[0].pending.active.is_none());
    }

    #[test]
    fn spell_forge_powered_chains_to_second() {
        let mut state = test_state();
        state.offers.spells = vec![
            CardId::from(CARD_FIREBALL),
            CardId::from(CARD_SNOWSTORM),
        ];
        let mut queue = EffectQueue::new();
        queue.push(CardEffect::SpellForgePowered, None);
        let (options, resolution) = match queue.drain(&mut state, 0) {
            DrainResult::NeedsChoice { options, resolution, .. } => (options, resolution),
            other => panic!("Expected powered Spell Forge choice, got {:?}", other),
        };
        state.players[0].pending.active = Some(ActivePending::Choice(PendingChoice {
            card_id: None,
            skill_id: None,
            unit_instance_id: None,
            options,
            continuation: vec![],
            resolution,
            movement_bonus_applied: false,
        }));
        resolve_pending_choice(&mut state, 0, 0).unwrap();
        assert_eq!(state.players[0].crystals.red, 1);
        // Should have a new pending for second pick
        match &state.players[0].pending.active {
            Some(ActivePending::Choice(pc)) => {
                assert!(matches!(&pc.resolution, ChoiceResolution::SpellForgeCrystal {
                    is_second: true,
                    allow_second_choice: true,
                    first_spell_index: Some(0),
                    spell_entries,
                    ..
                } if spell_entries == &vec![(1, BasicManaColor::Blue)]));
            }
            other => panic!("Expected Choice with SpellForgeCrystal second, got {:?}", other),
        }
    }

    #[test]
    fn spell_forge_powered_second_gains_crystal() {
        let mut state = test_state();
        state.players[0].pending.active = Some(ActivePending::Choice(PendingChoice {
            card_id: None,
            skill_id: None,
            unit_instance_id: None,
            options: vec![CardEffect::Noop],
            continuation: vec![],
            resolution: ChoiceResolution::SpellForgeCrystal {
                spell_entries: vec![(1, BasicManaColor::Blue)],
                is_second: true,
                allow_second_choice: true,
                first_spell_index: Some(0),
            },
            movement_bonus_applied: false,
        }));
        resolve_pending_choice(&mut state, 0, 0).unwrap();
        assert_eq!(state.players[0].crystals.blue, 1);
    }

    #[test]
    fn spell_forge_powered_single_spell_one_crystal() {
        let mut state = test_state();
        state.offers.spells = vec![CardId::from(CARD_FIREBALL)];
        let mut queue = EffectQueue::new();
        queue.push(CardEffect::SpellForgePowered, None);
        let result = queue.drain(&mut state, 0);
        assert!(matches!(result, DrainResult::Complete));
        assert_eq!(state.players[0].crystals.red, 1);
    }

    #[test]
    fn spell_forge_powered_excludes_first_pick() {
        let mut state = test_state();
        state.offers.spells = vec![
            CardId::from(CARD_FIREBALL),
            CardId::from(CARD_SNOWSTORM),
            CardId::from(CARD_RESTORATION),
        ];
        state.players[0].pending.active = Some(ActivePending::Choice(PendingChoice {
            card_id: None,
            skill_id: None,
            unit_instance_id: None,
            options: vec![CardEffect::Noop; 3],
            continuation: vec![],
            resolution: ChoiceResolution::SpellForgeCrystal {
                spell_entries: vec![
                    (0, BasicManaColor::Red),
                    (1, BasicManaColor::Blue),
                    (2, BasicManaColor::Green),
                ],
                is_second: false,
                allow_second_choice: true,
                first_spell_index: None,
            },
            movement_bonus_applied: false,
        }));
        resolve_pending_choice(&mut state, 0, 0).unwrap();
        // Second choice should exclude index 0
        match &state.players[0].pending.active {
            Some(ActivePending::Choice(pc)) => {
                if let ChoiceResolution::SpellForgeCrystal { spell_entries, .. } = &pc.resolution {
                    assert_eq!(spell_entries.len(), 2);
                    assert!(!spell_entries.iter().any(|(idx, _)| *idx == 0));
                }
            }
            _ => panic!("Expected Choice"),
        }
    }

    #[test]
    fn spell_forge_powered_same_color_spells() {
        let mut state = test_state();
        state.offers.spells = vec![
            CardId::from(CARD_SNOWSTORM),
            CardId::from(CARD_CHILL),
        ];
        // Both blue spells
        let mut queue = EffectQueue::new();
        queue.push(CardEffect::SpellForgePowered, None);
        let result = queue.drain(&mut state, 0);
        match result {
            DrainResult::NeedsChoice { resolution, .. } => {
                assert!(matches!(resolution, ChoiceResolution::SpellForgeCrystal { .. }));
            }
            other => panic!("Expected NeedsChoice, got {:?}", other),
        }
    }

    #[test]
    fn spell_forge_resolvable() {
        let mut state = test_state();
        state.offers.spells = vec![CardId::from(CARD_FIREBALL)];
        assert!(is_resolvable(&state, 0, &CardEffect::SpellForgeBasic));

        let mut state2 = test_state();
        state2.offers.spells = vec![];
        assert!(!is_resolvable(&state2, 0, &CardEffect::SpellForgeBasic));
    }

    // ---- Magic Talent ----


    #[test]
    fn magic_talent_basic_no_spells_skips() {
        let mut state = test_state();
        state.offers.spells = vec![];
        state.players[0].hand = vec![CardId::from(CARD_MARCH)];
        state.players[0].pure_mana.push(make_mana_token(ManaColor::Green));
        let mut queue = EffectQueue::new();
        queue.push(CardEffect::MagicTalentBasic, None);
        let result = queue.drain(&mut state, 0);
        assert!(matches!(result, DrainResult::Complete));
    }

    #[test]
    fn magic_talent_basic_no_colored_hand_skips() {
        let mut state = test_state();
        state.offers.spells = vec![CardId::from(CARD_MIND_READ)];
        state.players[0].hand = vec![
            CardId::from(CARD_WOUND),
            CardId::from(CARD_RUBY_RING),
        ];
        state.players[0].pure_mana.push(make_mana_token(ManaColor::White));
        assert!(!is_resolvable(&state, 0, &CardEffect::MagicTalentBasic));
        let mut queue = EffectQueue::new();
        queue.push(CardEffect::MagicTalentBasic, None);
        let result = queue.drain(&mut state, 0);
        assert!(matches!(result, DrainResult::Complete));
        assert_eq!(state.players[0].hand.len(), 2);
        assert_eq!(state.players[0].pure_mana.len(), 1);
    }

    #[test]
    fn magic_talent_basic_skips_when_only_self_or_colorless_or_unmatched_color() {
        let mut state = test_state();
        state.offers.spells = vec![CardId::from(CARD_MIST_FORM)]; // Blue
        state.players[0].pure_mana.push(make_mana_token(ManaColor::Blue));
        state.players[0].hand = vec![
            CardId::from(CARD_MAGIC_TALENT),  // Blue (excluded by hand_index 0)
            CardId::from(CARD_MARCH),    // Green (unmatched)
            CardId::from(CARD_RUBY_RING), // Artifact (colorless)
            CardId::from(CARD_WOUND),         // Wound (colorless)
        ];

        assert!(is_resolvable_excluding_hand_index(
            &state,
            0,
            &CardEffect::MagicTalentBasic,
            None,
        ));
        assert!(!is_resolvable_excluding_hand_index(
            &state,
            0,
            &CardEffect::MagicTalentBasic,
            Some(0),
        ));
    }

    #[test]
    fn magic_talent_basic_single_match_auto() {
        let mut state = test_state();
        state.combat = Some(Box::new(CombatState::default()));
        state.offers.spells = vec![CardId::from(CARD_FIREBALL)]; // Red combat spell
        state.players[0].hand = vec![CardId::from(CARD_RAGE)]; // Matching Red card
        state.players[0].pure_mana.push(make_mana_token(ManaColor::Red));
        let mut queue = EffectQueue::new();
        queue.push(CardEffect::MagicTalentBasic, None);
        let result = queue.drain(&mut state, 0);
        assert!(matches!(result, DrainResult::Complete));
        assert!(state.players[0].hand.is_empty());
        assert!(state.players[0].discard.iter().any(|c| c.as_str() == CARD_RAGE));
        assert!(state.players[0].pure_mana.is_empty());
        assert_eq!(state.players[0].combat_accumulator.attack.ranged, 5);
        assert!(state.offers.spells.iter().any(|s| s.as_str() == CARD_FIREBALL));
    }

    #[test]
    fn magic_talent_basic_multiple_needs_choice() {
        let mut state = test_state();
        state.combat = Some(Box::new(CombatState::default()));
        state.offers.spells = vec![
            CardId::from(CARD_FIREBALL),
            CardId::from(CARD_DEMOLISH),
        ];
        state.players[0].hand = vec![CardId::from(CARD_RAGE)];
        state.players[0].pure_mana.push(make_mana_token(ManaColor::Red));
        let mut queue = EffectQueue::new();
        queue.push(CardEffect::MagicTalentBasic, None);
        let result = queue.drain(&mut state, 0);
        match result {
            DrainResult::NeedsChoice { options, resolution, .. } => {
                assert_eq!(options.len(), 2);
                assert!(matches!(resolution, ChoiceResolution::MagicTalentSpellSelect { .. }));
            }
            other => panic!("Expected NeedsChoice, got {:?}", other),
        }
        // Single eligible Red card was auto-discarded before spell selection
        assert!(state.players[0].hand.is_empty());
        assert!(state.players[0].discard.iter().any(|c| c.as_str() == CARD_RAGE));
    }

    #[test]
    fn magic_talent_basic_spell_stays_in_offer() {
        let mut state = test_state();
        state.combat = Some(Box::new(CombatState::default()));
        state.offers.spells = vec![
            CardId::from(CARD_FIREBALL),
            CardId::from(CARD_FLAME_WALL),
        ];
        state.players[0].pure_mana.push(make_mana_token(ManaColor::Red));
        state.players[0].pending.active = Some(ActivePending::Choice(PendingChoice {
            card_id: None,
            skill_id: None,
            unit_instance_id: None,
            options: vec![CardEffect::Noop; 2],
            continuation: vec![],
            resolution: ChoiceResolution::MagicTalentSpellSelect {
                spell_entries: vec![
                    mk_types::pending::MagicTalentSpellEntry {
                        offer_index: 0,
                        spell_id: CardId::from(CARD_FIREBALL),
                        spell_color: BasicManaColor::Red,
                        mode: EffectMode::Basic,
                    },
                    mk_types::pending::MagicTalentSpellEntry {
                        offer_index: 1,
                        spell_id: CardId::from(CARD_FLAME_WALL),
                        spell_color: BasicManaColor::Red,
                        mode: EffectMode::Basic,
                    },
                ],
            },
            movement_bonus_applied: false,
        }));
        resolve_pending_choice(&mut state, 0, 0).unwrap();
        // Spell should still be in offer (basic just uses the effect, doesn't take the card)
        assert!(state.offers.spells.iter().any(|s| s.as_str() == CARD_FIREBALL));
        // And normal spell mana was paid
        assert!(state.players[0].pure_mana.is_empty());
        assert_eq!(state.players[0].combat_accumulator.attack.ranged, 5);
    }

    #[test]
    fn magic_talent_powered_no_matching_mana_skips() {
        let mut state = test_state();
        state.offers.spells = vec![CardId::from(CARD_FIREBALL)]; // Red
        state.players[0].pure_mana.push(make_mana_token(ManaColor::Blue)); // Wrong color
        let mut queue = EffectQueue::new();
        queue.push(CardEffect::MagicTalentPowered, None);
        let result = queue.drain(&mut state, 0);
        assert!(matches!(result, DrainResult::Complete));
    }

    #[test]
    fn magic_talent_powered_single_match_auto() {
        let mut state = test_state();
        state.offers.spells = vec![CardId::from(CARD_FIREBALL)]; // Red
        state.players[0].pure_mana.push(make_mana_token(ManaColor::Red));
        state.decks.spell_deck = vec![]; // Prevent replenish
        let mut queue = EffectQueue::new();
        queue.push(CardEffect::MagicTalentPowered, None);
        let result = queue.drain(&mut state, 0);
        assert!(matches!(result, DrainResult::Complete));
        // Token consumed
        assert!(state.players[0].pure_mana.is_empty());
        // Spell moved to discard
        assert!(state.players[0].discard.iter().any(|c| c.as_str() == CARD_FIREBALL));
        // Removed from offer
        assert!(!state.offers.spells.iter().any(|s| s.as_str() == CARD_FIREBALL));
    }

    #[test]
    fn magic_talent_powered_multiple_needs_choice() {
        let mut state = test_state();
        state.offers.spells = vec![
            CardId::from(CARD_FIREBALL),  // Red
            CardId::from(CARD_FLAME_WALL), // Red
        ];
        state.players[0].pure_mana.push(make_mana_token(ManaColor::Red));
        let mut queue = EffectQueue::new();
        queue.push(CardEffect::MagicTalentPowered, None);
        let result = queue.drain(&mut state, 0);
        match result {
            DrainResult::NeedsChoice { options, resolution, .. } => {
                assert_eq!(options.len(), 2);
                assert!(matches!(resolution, ChoiceResolution::MagicTalentGainSelect { .. }));
            }
            other => panic!("Expected NeedsChoice, got {:?}", other),
        }
    }

    #[test]
    fn magic_talent_powered_gains_spell_to_discard() {
        let mut state = test_state();
        state.offers.spells = vec![
            CardId::from(CARD_FIREBALL),
            CardId::from(CARD_FLAME_WALL),
        ];
        state.decks.spell_deck = vec![];
        state.players[0].pure_mana.push(make_mana_token(ManaColor::Red));
        state.players[0].pending.active = Some(ActivePending::Choice(PendingChoice {
            card_id: None,
            skill_id: None,
            unit_instance_id: None,
            options: vec![CardEffect::Noop; 2],
            continuation: vec![],
            resolution: ChoiceResolution::MagicTalentGainSelect {
                gain_entries: vec![
                    (0, CardId::from(CARD_FIREBALL), BasicManaColor::Red),
                    (1, CardId::from(CARD_FLAME_WALL), BasicManaColor::Red),
                ],
            },
            movement_bonus_applied: false,
        }));
        resolve_pending_choice(&mut state, 0, 0).unwrap();
        // Token consumed
        assert!(state.players[0].pure_mana.is_empty());
        // Spell in discard
        assert!(state.players[0].discard.iter().any(|c| c.as_str() == CARD_FIREBALL));
        // Removed from offer
        assert!(!state.offers.spells.iter().any(|s| s.as_str() == CARD_FIREBALL));
    }

    #[test]
    fn magic_talent_powered_offer_replenished() {
        let mut state = test_state();
        state.offers.spells = vec![CardId::from(CARD_FIREBALL)]; // Red
        state.decks.spell_deck = vec![CardId::from(CARD_RESTORATION)]; // Replenish
        state.players[0].pure_mana.push(make_mana_token(ManaColor::Red));
        let mut queue = EffectQueue::new();
        queue.push(CardEffect::MagicTalentPowered, None);
        queue.drain(&mut state, 0);
        // Offer replenished from deck
        assert!(state.offers.spells.iter().any(|s| s.as_str() == CARD_RESTORATION));
    }

    #[test]
    fn magic_talent_resolvable() {
        let mut state = test_state();
        state.offers.spells = vec![CardId::from(CARD_MIND_READ)]; // White non-combat spell
        state.players[0].hand = vec![CardId::from(CARD_PROMISE)]; // White card
        state.players[0].pure_mana.push(make_mana_token(ManaColor::White));
        assert!(is_resolvable(&state, 0, &CardEffect::MagicTalentBasic));

        // Powered: need matching mana
        let mut state2 = test_state();
        state2.offers.spells = vec![CardId::from(CARD_FIREBALL)];
        state2.players[0].pure_mana.push(make_mana_token(ManaColor::Red));
        assert!(is_resolvable(&state2, 0, &CardEffect::MagicTalentPowered));

        // Powered: no matching mana
        let mut state3 = test_state();
        state3.offers.spells = vec![CardId::from(CARD_FIREBALL)];
        state3.players[0].pure_mana.push(make_mana_token(ManaColor::Blue));
        assert!(!is_resolvable(&state3, 0, &CardEffect::MagicTalentPowered));
    }

    // ---- Blood of Ancients ----

    #[test]
    fn blood_basic_takes_wound_offers_mana() {
        let mut state = test_state();
        state.offers.advanced_actions = vec![CardId::from(CARD_BLOOD_RAGE), CardId::from(CARD_ICE_BOLT)];
        state.players[0].pure_mana.push(make_mana_token(ManaColor::Red));
        state.players[0].pure_mana.push(make_mana_token(ManaColor::Blue));
        let mut queue = EffectQueue::new();
        queue.push(CardEffect::BloodOfAncientsBasic, None);
        let result = queue.drain(&mut state, 0);
        // Wound taken to hand
        assert!(state.players[0].hand.iter().any(|c| c.as_str() == CARD_WOUND));
        assert_eq!(state.players[0].wounds_received_this_turn.hand, 1);
        // Mana choice offered
        match result {
            DrainResult::NeedsChoice { resolution, .. } => {
                assert!(matches!(resolution, ChoiceResolution::BloodBasicManaSelect { .. }));
            }
            other => panic!("Expected NeedsChoice, got {:?}", other),
        }
    }

    #[test]
    fn blood_basic_no_mana_wound_only() {
        let mut state = test_state();
        state.offers.advanced_actions = vec![CardId::from(CARD_BLOOD_RAGE)]; // Red AA
        // No mana tokens or crystals
        let mut queue = EffectQueue::new();
        queue.push(CardEffect::BloodOfAncientsBasic, None);
        let result = queue.drain(&mut state, 0);
        assert!(matches!(result, DrainResult::Complete));
        assert!(state.players[0].hand.iter().any(|c| c.as_str() == CARD_WOUND));
    }

    #[test]
    fn blood_basic_single_option_auto() {
        let mut state = test_state();
        state.offers.advanced_actions = vec![CardId::from(CARD_BLOOD_RAGE)]; // Red AA
        state.players[0].pure_mana.push(make_mana_token(ManaColor::Red));
        state.decks.advanced_action_deck = vec![];
        let mut queue = EffectQueue::new();
        queue.push(CardEffect::BloodOfAncientsBasic, None);
        let result = queue.drain(&mut state, 0);
        assert!(matches!(result, DrainResult::Complete));
        // Token consumed
        assert!(state.players[0].pure_mana.is_empty());
        // AA gained to hand
        assert!(state.players[0].hand.iter().any(|c| c.as_str() == CARD_BLOOD_RAGE));
    }

    #[test]
    fn blood_basic_mana_then_aa_chain() {
        let mut state = test_state();
        state.offers.advanced_actions = vec![
            CardId::from(CARD_BLOOD_RAGE),    // Red
            CardId::from(CARD_INTIMIDATE),    // Red
        ];
        state.players[0].pure_mana.push(make_mana_token(ManaColor::Red));
        state.players[0].pending.active = Some(ActivePending::Choice(PendingChoice {
            card_id: None,
            skill_id: None,
            unit_instance_id: None,
            options: vec![CardEffect::Noop],
            continuation: vec![],
            resolution: ChoiceResolution::BloodBasicManaSelect {
                mana_options: vec![(
                    mk_types::legal_action::ManaSourceInfo {
                        source_type: ManaSourceType::Token,
                        color: ManaColor::Red,
                        die_id: None,
                    },
                    BasicManaColor::Red,
                )],
            },
            movement_bonus_applied: false,
        }));
        resolve_pending_choice(&mut state, 0, 0).unwrap();
        // Token consumed
        assert!(state.players[0].pure_mana.is_empty());
        // Should chain to BloodBasicAaSelect since 2 matching red AAs
        match &state.players[0].pending.active {
            Some(ActivePending::Choice(pc)) => {
                assert!(matches!(&pc.resolution, ChoiceResolution::BloodBasicAaSelect { color } if *color == BasicManaColor::Red));
            }
            other => panic!("Expected BloodBasicAaSelect, got {:?}", other),
        }
    }

    #[test]
    fn blood_basic_only_matching_colors() {
        let mut state = test_state();
        state.offers.advanced_actions = vec![CardId::from(CARD_ICE_BOLT)]; // Blue AA only
        state.players[0].pure_mana.push(make_mana_token(ManaColor::Red)); // Red token
        // Red token but no red AAs → Red not in options
        let mut queue = EffectQueue::new();
        queue.push(CardEffect::BloodOfAncientsBasic, None);
        let result = queue.drain(&mut state, 0);
        // Wound taken but no matching mana+AA combo
        assert!(matches!(result, DrainResult::Complete));
    }

    #[test]
    fn blood_basic_tracks_wound() {
        let mut state = test_state();
        let mut queue = EffectQueue::new();
        queue.push(CardEffect::BloodOfAncientsBasic, None);
        queue.drain(&mut state, 0);
        assert_eq!(state.players[0].wounds_received_this_turn.hand, 1);
    }

    #[test]
    fn blood_powered_empty_offer_skips() {
        let mut state = test_state();
        state.offers.advanced_actions = vec![];
        let mut queue = EffectQueue::new();
        queue.push(CardEffect::BloodOfAncientsPowered, None);
        let result = queue.drain(&mut state, 0);
        assert!(matches!(result, DrainResult::Complete));
    }

    #[test]
    fn blood_powered_wound_destination_choice() {
        let mut state = test_state();
        state.offers.advanced_actions = vec![CardId::from(CARD_BLOOD_RAGE)];
        let mut queue = EffectQueue::new();
        queue.push(CardEffect::BloodOfAncientsPowered, None);
        let result = queue.drain(&mut state, 0);
        match result {
            DrainResult::NeedsChoice { options, resolution, .. } => {
                assert_eq!(options.len(), 2);
                assert!(matches!(resolution, ChoiceResolution::BloodPoweredWoundSelect));
            }
            other => panic!("Expected NeedsChoice, got {:?}", other),
        }
    }

    #[test]
    fn blood_powered_wound_to_hand() {
        let mut state = test_state();
        state.offers.advanced_actions = vec![CardId::from(CARD_BLOOD_RAGE)];
        state.players[0].pending.active = Some(ActivePending::Choice(PendingChoice {
            card_id: None,
            skill_id: None,
            unit_instance_id: None,
            options: vec![CardEffect::Noop; 2],
            continuation: vec![],
            resolution: ChoiceResolution::BloodPoweredWoundSelect,
            movement_bonus_applied: false,
        }));
        resolve_pending_choice(&mut state, 0, 0).unwrap();
        // Wound to hand
        assert!(state.players[0].hand.iter().any(|c| c.as_str() == CARD_WOUND));
        assert_eq!(state.players[0].wounds_received_this_turn.hand, 1);
        // Chains to BloodPoweredAaSelect
        assert!(matches!(&state.players[0].pending.active, Some(ActivePending::Choice(pc)) if matches!(&pc.resolution, ChoiceResolution::BloodPoweredAaSelect)));
    }

    #[test]
    fn blood_powered_wound_to_discard() {
        let mut state = test_state();
        state.offers.advanced_actions = vec![CardId::from(CARD_BLOOD_RAGE)];
        state.players[0].pending.active = Some(ActivePending::Choice(PendingChoice {
            card_id: None,
            skill_id: None,
            unit_instance_id: None,
            options: vec![CardEffect::Noop; 2],
            continuation: vec![],
            resolution: ChoiceResolution::BloodPoweredWoundSelect,
            movement_bonus_applied: false,
        }));
        resolve_pending_choice(&mut state, 0, 1).unwrap();
        assert!(state.players[0].discard.iter().any(|c| c.as_str() == CARD_WOUND));
        assert_eq!(state.players[0].wounds_received_this_turn.discard, 1);
    }

    #[test]
    fn blood_powered_aa_select() {
        let mut state = test_state();
        state.offers.advanced_actions = vec![
            CardId::from(CARD_BLOOD_RAGE),
            CardId::from(CARD_ICE_BOLT),
        ];
        state.players[0].pending.active = Some(ActivePending::Choice(PendingChoice {
            card_id: None,
            skill_id: None,
            unit_instance_id: None,
            options: vec![CardEffect::Noop; 2],
            continuation: vec![],
            resolution: ChoiceResolution::BloodPoweredAaSelect,
            movement_bonus_applied: false,
        }));
        resolve_pending_choice(&mut state, 0, 0).unwrap();
        // blood_rage's powered effect should have been resolved
        // blood_rage powered is Choice(Attack2, TakeWound+Attack5) — needs choice in combat
        // Without combat, the effect resolution depends on the AA's powered effect
    }

    // ---- Peaceful Moment ----

    #[test]
    fn peaceful_action_no_targets_skips() {
        // PeacefulMomentAction alone (no wounds, no spent units) → skip
        let mut state = test_state();
        let mut queue = EffectQueue::new();
        queue.push(
            CardEffect::PeacefulMomentAction { influence: 3, allow_refresh: false },
            None,
        );
        let result = queue.drain(&mut state, 0);
        assert!(matches!(result, DrainResult::Complete));
        // Influence NOT granted here (that's GainInfluence's job in the Compound)
        assert_eq!(state.players[0].influence_points, 0);
        // HAS_TAKEN_ACTION not set since nothing to convert
        assert!(!state.players[0].flags.contains(PlayerFlags::HAS_TAKEN_ACTION_THIS_TURN));
    }

    #[test]
    fn peaceful_action_sets_healing_flags() {
        let mut state = test_state();
        state.players[0].hand.push(CardId::from(CARD_WOUND));
        let mut queue = EffectQueue::new();
        queue.push(
            CardEffect::PeacefulMomentAction { influence: 3, allow_refresh: false },
            None,
        );
        let result = queue.drain(&mut state, 0);
        // Should set healing-window flags (conversion entered via BeginPeacefulMomentHealing)
        assert!(matches!(result, DrainResult::Complete));
        assert!(state.players[0].flags.contains(PlayerFlags::IS_PEACEFUL_MOMENT_HEALING));
        assert!(state.players[0].flags.contains(PlayerFlags::HAS_TAKEN_ACTION_THIS_TURN));
        assert!(!state.players[0].flags.contains(PlayerFlags::PEACEFUL_MOMENT_ALLOW_REFRESH));
    }

    #[test]
    fn peaceful_action_powered_sets_refresh_flag() {
        let mut state = test_state();
        state.players[0].hand.push(CardId::from(CARD_WOUND));
        let mut queue = EffectQueue::new();
        queue.push(
            CardEffect::PeacefulMomentAction { influence: 6, allow_refresh: true },
            None,
        );
        let result = queue.drain(&mut state, 0);
        assert!(matches!(result, DrainResult::Complete));
        assert!(state.players[0].flags.contains(PlayerFlags::IS_PEACEFUL_MOMENT_HEALING));
        assert!(state.players[0].flags.contains(PlayerFlags::PEACEFUL_MOMENT_ALLOW_REFRESH));
    }

    #[test]
    fn peaceful_action_opens_for_any_affordable_spent_unit() {
        let mut state = test_state();
        state.players[0].units.push({ let mut u = crate::make_unit("u_expensive", TEST_UNIT_ID, 2, false); u.state = UnitState::Spent; u });
        state.players[0].units.push({ let mut u = crate::make_unit("u_affordable", TEST_UNIT_ID, 1, false); u.state = UnitState::Spent; u });
        let mut queue = EffectQueue::new();
        queue.push(
            CardEffect::PeacefulMomentAction { influence: 2, allow_refresh: true },
            None,
        );

        let result = queue.drain(&mut state, 0);

        assert!(matches!(result, DrainResult::Complete));
        assert!(state.players[0].flags.contains(PlayerFlags::IS_PEACEFUL_MOMENT_HEALING));
    }

    #[test]
    fn peaceful_convert_offers_and_refreshes_later_affordable_spent_unit() {
        let mut state = test_state();
        state.players[0].units.push({ let mut u = crate::make_unit("u_expensive", TEST_UNIT_ID, 2, false); u.state = UnitState::Spent; u });
        state.players[0].units.push({ let mut u = crate::make_unit("u_affordable", TEST_UNIT_ID, 1, false); u.state = UnitState::Spent; u });
        let mut queue = EffectQueue::new();
        queue.push(
            CardEffect::PeacefulMomentConvert {
                influence_remaining: 2,
                allow_refresh: true,
                refreshed: false,
            },
            None,
        );

        let result = queue.drain(&mut state, 0);
        let DrainResult::NeedsChoice { options, continuation, resolution } = result else {
            panic!("Expected Peaceful Moment choice, got {:?}", result);
        };
        assert!(matches!(
            &resolution,
            ChoiceResolution::PeacefulMomentConversion { option_map, .. }
                if matches!(
                    option_map.get(1),
                    Some(PeacefulMomentOption::RefreshUnit { unit_index: 1 })
                )
        ));
        assert!(continuation.is_empty());
        state.players[0].pending.active = Some(ActivePending::Choice(PendingChoice {
            card_id: None,
            skill_id: None,
            unit_instance_id: None,
            options,
            continuation: vec![],
            movement_bonus_applied: false,
            resolution,
        }));

        resolve_pending_choice(&mut state, 0, 1).unwrap();

        assert_eq!(state.players[0].units[0].state, UnitState::Spent);
        assert_eq!(state.players[0].units[1].state, UnitState::Ready);
    }

    #[test]
    fn peaceful_convert_no_wounds_exits() {
        let mut state = test_state();
        // No wounds, no spent units
        let mut queue = EffectQueue::new();
        queue.push(
            CardEffect::PeacefulMomentConvert { influence_remaining: 3, allow_refresh: false, refreshed: false },
            None,
        );
        let result = queue.drain(&mut state, 0);
        // Only "Done" available → auto-exit
        assert!(matches!(result, DrainResult::Complete));
    }

    #[test]
    fn peaceful_convert_wound_offers_heal() {
        let mut state = test_state();
        state.players[0].hand.push(CardId::from(CARD_WOUND));
        let mut queue = EffectQueue::new();
        queue.push(
            CardEffect::PeacefulMomentConvert { influence_remaining: 3, allow_refresh: false, refreshed: false },
            None,
        );
        let result = queue.drain(&mut state, 0);
        match result {
            DrainResult::NeedsChoice { options, .. } => {
                assert_eq!(options.len(), 2); // Done + Heal
            }
            other => panic!("Expected NeedsChoice, got {:?}", other),
        }
    }

    #[test]
    fn peaceful_heal_removes_wound_costs_2() {
        let mut state = test_state();
        state.players[0].hand.push(CardId::from(CARD_WOUND));
        state.players[0].pending.active = Some(ActivePending::Choice(PendingChoice {
            card_id: None,
            skill_id: None,
            unit_instance_id: None,
            options: vec![CardEffect::Noop; 2],
            continuation: vec![],
            resolution: ChoiceResolution::PeacefulMomentConversion {
                influence_remaining: 4,
                allow_refresh: false,
                refreshed: false,
                option_map: vec![PeacefulMomentOption::Done, PeacefulMomentOption::HealWound],
            },
            movement_bonus_applied: false,
        }));
        resolve_pending_choice(&mut state, 0, 1).unwrap();
        // Wound removed from hand
        assert!(!state.players[0].hand.iter().any(|c| c.as_str() == CARD_WOUND));
    }

    #[test]
    fn peaceful_done_exits() {
        let mut state = test_state();
        state.players[0].hand.push(CardId::from(CARD_WOUND));
        state.players[0].pending.active = Some(ActivePending::Choice(PendingChoice {
            card_id: None,
            skill_id: None,
            unit_instance_id: None,
            options: vec![CardEffect::Noop; 2],
            continuation: vec![],
            resolution: ChoiceResolution::PeacefulMomentConversion {
                influence_remaining: 4,
                allow_refresh: false,
                refreshed: false,
                option_map: vec![PeacefulMomentOption::Done, PeacefulMomentOption::HealWound],
            },
            movement_bonus_applied: false,
        }));
        resolve_pending_choice(&mut state, 0, 0).unwrap();
        // Done → no more pending
        assert!(state.players[0].pending.active.is_none());
    }

    #[test]
    fn peaceful_heal_then_loop() {
        let mut state = test_state();
        state.players[0].hand.push(CardId::from(CARD_WOUND));
        state.players[0].hand.push(CardId::from(CARD_WOUND));
        state.players[0].pending.active = Some(ActivePending::Choice(PendingChoice {
            card_id: None,
            skill_id: None,
            unit_instance_id: None,
            options: vec![CardEffect::Noop; 2],
            continuation: vec![],
            resolution: ChoiceResolution::PeacefulMomentConversion {
                influence_remaining: 6,
                allow_refresh: false,
                refreshed: false,
                option_map: vec![PeacefulMomentOption::Done, PeacefulMomentOption::HealWound],
            },
            movement_bonus_applied: false,
        }));
        resolve_pending_choice(&mut state, 0, 1).unwrap();
        // After heal, should loop back with reduced influence
        match &state.players[0].pending.active {
            Some(ActivePending::Choice(pc)) => {
                if let ChoiceResolution::PeacefulMomentConversion { influence_remaining, .. } = &pc.resolution {
                    assert_eq!(*influence_remaining, 4);
                }
            }
            other => panic!("Expected loop continuation, got {:?}", other),
        }
    }

    #[test]
    fn peaceful_insufficient_influence_exits() {
        let mut state = test_state();
        state.players[0].hand.push(CardId::from(CARD_WOUND));
        let mut queue = EffectQueue::new();
        queue.push(
            CardEffect::PeacefulMomentConvert { influence_remaining: 1, allow_refresh: false, refreshed: false },
            None,
        );
        let result = queue.drain(&mut state, 0);
        // Only 1 influence, heal costs 2 → only Done → auto-exit
        assert!(matches!(result, DrainResult::Complete));
    }

    #[test]
    fn peaceful_powered_offers_refresh() {
        let mut state = test_state();
        state.players[0].units.push({ let mut u = crate::make_unit("u0", TEST_UNIT_ID, 1, false); u.state = UnitState::Spent; u }); // Spent unit
        let mut queue = EffectQueue::new();
        queue.push(
            CardEffect::PeacefulMomentConvert { influence_remaining: 6, allow_refresh: true, refreshed: false },
            None,
        );
        let result = queue.drain(&mut state, 0);
        match result {
            DrainResult::NeedsChoice { options, .. } => {
                // Done + Refresh (no wound so no heal)
                assert_eq!(options.len(), 2);
            }
            other => panic!("Expected NeedsChoice, got {:?}", other),
        }
    }

    #[test]
    fn peaceful_refresh_readies_unit() {
        // No wound in hand, just a spent unit — option_map correctly maps index 1 to RefreshUnit.
        // (This previously required a workaround due to hardcoded index mapping.)
        let mut state = test_state();
        state.players[0].units.push({ let mut u = crate::make_unit("u0", TEST_UNIT_ID, 1, false); u.state = UnitState::Spent; u }); // Spent unit, level 1
        state.players[0].pending.active = Some(ActivePending::Choice(PendingChoice {
            card_id: None,
            skill_id: None,
            unit_instance_id: None,
            options: vec![CardEffect::Noop; 2], // Done + Refresh
            continuation: vec![],
            resolution: ChoiceResolution::PeacefulMomentConversion {
                influence_remaining: 6,
                allow_refresh: true,
                refreshed: false,
                option_map: vec![
                    PeacefulMomentOption::Done,
                    PeacefulMomentOption::RefreshUnit { unit_index: 0 },
                ],
            },
            movement_bonus_applied: false,
        }));
        resolve_pending_choice(&mut state, 0, 1).unwrap();
        // Unit readied
        assert!(matches!(state.players[0].units[0].state, UnitState::Ready));
    }

    #[test]
    fn peaceful_refresh_level2_costs_4() {
        let mut state = test_state();
        state.players[0].units.push({ let mut u = crate::make_unit("u0", TEST_UNIT_ID, 2, false); u.state = UnitState::Spent; u }); // Level 2 spent unit
        state.players[0].hand.push(CardId::from(CARD_WOUND));
        state.players[0].pending.active = Some(ActivePending::Choice(PendingChoice {
            card_id: None,
            skill_id: None,
            unit_instance_id: None,
            options: vec![CardEffect::Noop; 3],
            continuation: vec![],
            resolution: ChoiceResolution::PeacefulMomentConversion {
                influence_remaining: 6,
                allow_refresh: true,
                refreshed: false,
                option_map: vec![
                    PeacefulMomentOption::Done,
                    PeacefulMomentOption::HealWound,
                    PeacefulMomentOption::RefreshUnit { unit_index: 0 },
                ],
            },
            movement_bonus_applied: false,
        }));
        resolve_pending_choice(&mut state, 0, 2).unwrap();
        assert!(matches!(state.players[0].units[0].state, UnitState::Ready));
        // Influence reduced by 4 (level 2 × 2). Check continuation.
        match &state.players[0].pending.active {
            Some(ActivePending::Choice(pc)) => {
                if let ChoiceResolution::PeacefulMomentConversion { influence_remaining, refreshed, .. } = &pc.resolution {
                    assert_eq!(*influence_remaining, 2); // 6 - 4
                    assert!(*refreshed);
                }
            }
            other => panic!("Expected continuation, got {:?}", other),
        }
    }

    #[test]
    fn peaceful_refresh_not_offered_twice() {
        let mut state = test_state();
        state.players[0].units.push({ let mut u = crate::make_unit("u0", TEST_UNIT_ID, 1, false); u.state = UnitState::Spent; u });
        state.players[0].hand.push(CardId::from(CARD_WOUND));
        let mut queue = EffectQueue::new();
        queue.push(
            CardEffect::PeacefulMomentConvert {
                influence_remaining: 6,
                allow_refresh: true,
                refreshed: true, // already refreshed
            },
            None,
        );
        let result = queue.drain(&mut state, 0);
        match result {
            DrainResult::NeedsChoice { options, .. } => {
                // Done + Heal only (no refresh since already refreshed)
                assert_eq!(options.len(), 2);
            }
            other => panic!("Expected NeedsChoice, got {:?}", other),
        }
    }

    #[test]
    fn peaceful_basic_no_refresh() {
        let mut state = test_state();
        state.players[0].units.push({ let mut u = crate::make_unit("u0", TEST_UNIT_ID, 1, false); u.state = UnitState::Spent; u });
        state.players[0].hand.push(CardId::from(CARD_WOUND));
        let mut queue = EffectQueue::new();
        queue.push(
            CardEffect::PeacefulMomentConvert {
                influence_remaining: 6,
                allow_refresh: false, // basic mode
                refreshed: false,
            },
            None,
        );
        let result = queue.drain(&mut state, 0);
        match result {
            DrainResult::NeedsChoice { options, .. } => {
                assert_eq!(options.len(), 2); // Done + Heal only
            }
            other => panic!("Expected NeedsChoice, got {:?}", other),
        }
    }

    #[test]
    fn peaceful_refresh_too_expensive_not_offered() {
        let mut state = test_state();
        state.players[0].units.push({ let mut u = crate::make_unit("u0", TEST_UNIT_ID, 2, false); u.state = UnitState::Spent; u }); // Level 2 costs 4
        let mut queue = EffectQueue::new();
        queue.push(
            CardEffect::PeacefulMomentConvert {
                influence_remaining: 3, // Only 3, need 4
                allow_refresh: true,
                refreshed: false,
            },
            None,
        );
        let result = queue.drain(&mut state, 0);
        // Only Done available (no wound for heal, refresh too expensive)
        assert!(matches!(result, DrainResult::Complete));
    }

    #[test]
    fn peaceful_no_wounds_no_unit_exits() {
        let mut state = test_state();
        let mut queue = EffectQueue::new();
        queue.push(
            CardEffect::PeacefulMomentConvert {
                influence_remaining: 6,
                allow_refresh: true,
                refreshed: false,
            },
            None,
        );
        let result = queue.drain(&mut state, 0);
        // No wounds, no spent units → only Done → auto-exit
        assert!(matches!(result, DrainResult::Complete));
    }

    #[test]
    fn peaceful_action_skips_in_combat() {
        // In combat (even with InfluenceCardsInCombat), PeacefulMomentAction
        // should skip — healing is not allowed in combat. The GainInfluence
        // in the Compound still fires, giving influence for the combat rule.
        let mut state = test_state();
        state.players[0].hand.push(CardId::from(CARD_WOUND));
        // Put the game in combat
        state.combat = Some(Box::new(CombatState::default()));
        let mut queue = EffectQueue::new();
        queue.push(
            CardEffect::PeacefulMomentAction { influence: 3, allow_refresh: false },
            None,
        );
        let result = queue.drain(&mut state, 0);
        // Should skip — no conversion loop, no HAS_TAKEN_ACTION
        assert!(matches!(result, DrainResult::Complete));
        assert!(!state.players[0].flags.contains(PlayerFlags::HAS_TAKEN_ACTION_THIS_TURN));
    }

    #[test]
    fn peaceful_basic_always_grants_influence_then_sets_flags() {
        // Bug: card was Choice(GainInfluence | PeacefulMomentAction).
        // Correct: always grant influence, then set healing-window flags.
        // Playing basic peaceful_moment with a wound should grant 3 influence
        // AND set IS_PEACEFUL_MOMENT_HEALING for the accumulation window.
        let mut state = test_state();
        state.players[0].hand = vec![
            CardId::from(CARD_PEACEFUL_MOMENT),
            CardId::from(CARD_WOUND),
        ];
        let card_def = mk_data::cards::get_card(CARD_PEACEFUL_MOMENT).unwrap();
        let mut queue = EffectQueue::new();
        queue.push(card_def.basic_effect.clone(), Some(CardId::from(CARD_PEACEFUL_MOMENT)));
        let result = queue.drain(&mut state, 0);
        // Should have gained 3 influence already
        assert_eq!(state.players[0].influence_points, 3, "influence should be granted before heal choice");
        // Should set healing-window flags (conversion entered via BeginPeacefulMomentHealing)
        assert!(matches!(result, DrainResult::Complete));
        assert!(state.players[0].flags.contains(PlayerFlags::IS_PEACEFUL_MOMENT_HEALING));
        assert!(state.players[0].flags.contains(PlayerFlags::HAS_TAKEN_ACTION_THIS_TURN));
    }

    #[test]
    fn peaceful_convert_offers_heal_wounded_unit() {
        // Wounded unit should appear as a conversion option.
        // Healing a level 2 wounded unit costs 4 influence (level × 2).
        let mut state = test_state();
        let mut unit = crate::make_unit("u0", TEST_UNIT_ID, 2, false);
        unit.wounded = true;
        state.players[0].units.push(unit);
        let mut queue = EffectQueue::new();
        queue.push(
            CardEffect::PeacefulMomentConvert {
                influence_remaining: 6,
                allow_refresh: false,
                refreshed: false,
            },
            None,
        );
        let result = queue.drain(&mut state, 0);
        match result {
            DrainResult::NeedsChoice { options, resolution, .. } => {
                // Should have: Done + HealUnit
                assert!(options.len() >= 2, "expected at least Done + HealUnit, got {}", options.len());
                if let ChoiceResolution::PeacefulMomentConversion { option_map, .. } = &resolution {
                    let has_heal_unit = option_map.iter().any(|o| matches!(o, PeacefulMomentOption::HealUnit { .. }));
                    assert!(has_heal_unit, "expected HealUnit option in option_map, got {:?}", option_map);
                } else {
                    panic!("Expected PeacefulMomentConversion, got {:?}", resolution);
                }
            }
            other => panic!("Expected NeedsChoice, got {:?}", other),
        }
    }

    #[test]
    fn peaceful_heal_wounded_unit_removes_wound() {
        // Resolving the HealUnit option should unwound the unit and cost level × 2 influence.
        let mut state = test_state();
        let mut unit = crate::make_unit("u0", TEST_UNIT_ID, 2, false);
        unit.wounded = true;
        state.players[0].units.push(unit);
        // Also add a wound in hand so the loop continues after healing the unit
        state.players[0].hand.push(CardId::from(CARD_WOUND));
        state.players[0].pending.active = Some(ActivePending::Choice(PendingChoice {
            card_id: None,
            skill_id: None,
            unit_instance_id: None,
            options: vec![CardEffect::Noop; 3], // Done + HealWound + HealUnit
            continuation: vec![],
            resolution: ChoiceResolution::PeacefulMomentConversion {
                influence_remaining: 6,
                allow_refresh: false,
                refreshed: false,
                option_map: vec![
                    PeacefulMomentOption::Done,
                    PeacefulMomentOption::HealWound,
                    PeacefulMomentOption::HealUnit { unit_index: 0 },
                ],
            },
            movement_bonus_applied: false,
        }));
        resolve_pending_choice(&mut state, 0, 2).unwrap();
        // Unit should no longer be wounded
        assert!(!state.players[0].units[0].wounded, "unit should be healed");
        // Should loop back with reduced influence (6 - 4 = 2) and offer wound heal
        match &state.players[0].pending.active {
            Some(ActivePending::Choice(pc)) => {
                if let ChoiceResolution::PeacefulMomentConversion { influence_remaining, .. } = &pc.resolution {
                    assert_eq!(*influence_remaining, 2, "should have 2 influence remaining (6 - level 2 × 2)");
                } else {
                    panic!("Expected PeacefulMomentConversion continuation");
                }
            }
            other => panic!("Expected continuation, got {:?}", other),
        }
    }

    #[test]
    fn enter_peaceful_moment_conversion_sets_pending() {
        // enter_peaceful_moment_conversion should read accumulated influence,
        // clear flags, and set up a PeacefulMomentConversion pending choice.
        let mut state = test_state();
        state.players[0].hand.push(CardId::from(CARD_WOUND));
        state.players[0].influence_points = 5;
        state.players[0].flags.insert(PlayerFlags::IS_PEACEFUL_MOMENT_HEALING);
        enter_peaceful_moment_conversion(&mut state, 0);
        // Flags cleared
        assert!(!state.players[0].flags.contains(PlayerFlags::IS_PEACEFUL_MOMENT_HEALING));
        assert!(!state.players[0].flags.contains(PlayerFlags::PEACEFUL_MOMENT_ALLOW_REFRESH));
        // Pending choice set with correct influence
        match &state.players[0].pending.active {
            Some(ActivePending::Choice(pc)) => {
                if let ChoiceResolution::PeacefulMomentConversion { influence_remaining, .. } = &pc.resolution {
                    assert_eq!(*influence_remaining, 5);
                } else {
                    panic!("Expected PeacefulMomentConversion resolution");
                }
            }
            other => panic!("Expected pending choice, got {:?}", other),
        }
    }

    #[test]
    fn enter_peaceful_moment_conversion_with_refresh() {
        let mut state = test_state();
        state.players[0].hand.push(CardId::from(CARD_WOUND));
        state.players[0].influence_points = 6;
        state.players[0].flags.insert(PlayerFlags::IS_PEACEFUL_MOMENT_HEALING);
        state.players[0].flags.insert(PlayerFlags::PEACEFUL_MOMENT_ALLOW_REFRESH);
        let mut unit = crate::make_unit("u0", TEST_UNIT_ID, 1, false);
        unit.state = UnitState::Spent;
        state.players[0].units.push(unit);
        enter_peaceful_moment_conversion(&mut state, 0);
        match &state.players[0].pending.active {
            Some(ActivePending::Choice(pc)) => {
                if let ChoiceResolution::PeacefulMomentConversion { allow_refresh, option_map, .. } = &pc.resolution {
                    assert!(*allow_refresh);
                    assert!(option_map.iter().any(|o| matches!(o, PeacefulMomentOption::RefreshUnit { .. })));
                } else {
                    panic!("Expected PeacefulMomentConversion resolution");
                }
            }
            other => panic!("Expected pending choice, got {:?}", other),
        }
    }

    // =========================================================================
    // Artifact effect resolver tests
    // =========================================================================

    #[test]
    fn ready_all_units_readies_all_spent() {
        let mut state = test_state();
        let mut u0 = { let mut u = crate::make_unit("u0", TEST_UNIT_ID, 1, false); u.state = UnitState::Spent; u }; // spent
        let u1 = crate::make_unit("u1", TEST_UNIT_ID, 2, false); // ready
        let mut u2 = { let mut u = crate::make_unit("u2", TEST_UNIT_ID, 3, false); u.state = UnitState::Spent; u }; // spent
        u0.state = UnitState::Spent;
        u2.state = UnitState::Spent;
        state.players[0].units.push(u0);
        state.players[0].units.push(u1);
        state.players[0].units.push(u2);
        let mut queue = EffectQueue::new();
        queue.push(CardEffect::ReadyAllUnits, None);
        let result = queue.drain(&mut state, 0);
        assert!(matches!(result, DrainResult::Complete));
        assert_eq!(state.players[0].units[0].state, UnitState::Ready);
        assert_eq!(state.players[0].units[1].state, UnitState::Ready);
        assert_eq!(state.players[0].units[2].state, UnitState::Ready);
    }

    #[test]
    fn ready_all_units_no_units_is_noop() {
        let mut state = test_state();
        let mut queue = EffectQueue::new();
        queue.push(CardEffect::ReadyAllUnits, None);
        let result = queue.drain(&mut state, 0);
        assert!(matches!(result, DrainResult::Complete));
    }

    #[test]
    fn heal_all_units_heals_all_wounded() {
        let mut state = test_state();
        let mut u0 = crate::make_unit("u0", TEST_UNIT_ID, 1, false);
        u0.wounded = true;
        let u1 = crate::make_unit("u1", TEST_UNIT_ID, 2, false); // not wounded
        let mut u2 = crate::make_unit("u2", TEST_UNIT_ID, 3, false);
        u2.wounded = true;
        state.players[0].units.push(u0);
        state.players[0].units.push(u1);
        state.players[0].units.push(u2);
        let mut queue = EffectQueue::new();
        queue.push(CardEffect::HealAllUnits, None);
        let result = queue.drain(&mut state, 0);
        assert!(matches!(result, DrainResult::Complete));
        assert!(!state.players[0].units[0].wounded);
        assert!(!state.players[0].units[1].wounded);
        assert!(!state.players[0].units[2].wounded);
    }

    #[test]
    fn activate_banner_protection_sets_flag() {
        let mut state = test_state();
        assert!(!state.players[0].flags.contains(PlayerFlags::BANNER_OF_PROTECTION_ACTIVE));
        let mut queue = EffectQueue::new();
        queue.push(CardEffect::ActivateBannerProtection, None);
        let result = queue.drain(&mut state, 0);
        assert!(matches!(result, DrainResult::Complete));
        assert!(state.players[0].flags.contains(PlayerFlags::BANNER_OF_PROTECTION_ACTIVE));
    }

    #[test]
    fn fame_per_enemy_defeated_adds_modifier() {
        let mut state = test_state();
        state.players[0].play_area.push(CardId::from(CARD_SWORD_OF_JUSTICE));
        state.combat = Some(Box::new(CombatState::default()));
        let initial_mod_count = state.active_modifiers.len();
        let mut queue = EffectQueue::new();
        queue.push(
            CardEffect::FamePerEnemyDefeated { amount: 1, exclude_summoned: false },
            None,
        );
        let result = queue.drain(&mut state, 0);
        assert!(matches!(result, DrainResult::Complete));
        assert_eq!(state.active_modifiers.len(), initial_mod_count + 1);
        assert_eq!(
            state.active_modifiers.last().unwrap().duration,
            ModifierDuration::Turn
        );
        assert!(matches!(
            &state.active_modifiers.last().unwrap().effect,
            ModifierEffect::FamePerEnemyDefeated { fame_per_enemy: 1, exclude_summoned: false }
        ));
    }

    #[test]
    fn fame_per_enemy_defeated_awards_retroactive_fame_for_earlier_defeats() {
        let mut state = test_state();
        state.players[0].play_area.push(CardId::from(CARD_SWORD_OF_JUSTICE));
        state.players[0].fame = 3;
        state.players[0].enemies_defeated_this_turn = 2;
        state.combat = Some(Box::new(CombatState {
            fame_gained: 3,
            ..CombatState::default()
        }));

        let mut queue = EffectQueue::new();
        queue.push(
            CardEffect::FamePerEnemyDefeated {
                amount: 1,
                exclude_summoned: true,
            },
            None,
        );
        let result = queue.drain(&mut state, 0);
        assert!(matches!(result, DrainResult::Complete));
        assert_eq!(state.players[0].fame, 5);
        assert_eq!(state.combat.as_ref().unwrap().fame_gained, 5);
        assert!(matches!(
            &state.active_modifiers.last().unwrap().effect,
            ModifierEffect::FamePerEnemyDefeated {
                fame_per_enemy: 1,
                exclude_summoned: true,
            }
        ));
    }

    #[test]
    fn roll_die_for_wound_produces_wounds() {
        let mut state = test_state();
        // Set up RNG to produce known results
        state.rng = mk_types::rng::RngState::new(42);
        let initial_wounds: usize = state.players[0]
            .hand
            .iter()
            .filter(|c| c.as_str() == CARD_WOUND)
            .count();
        let mut queue = EffectQueue::new();
        queue.push(CardEffect::RollDieForWound { die_count: 3 }, None);
        let result = queue.drain(&mut state, 0);
        assert!(matches!(result, DrainResult::Complete));
        // Some wounds may have been added depending on RNG
        let final_wounds: usize = state.players[0]
            .hand
            .iter()
            .filter(|c| c.as_str() == CARD_WOUND)
            .count();
        // Just verify it ran without error - exact count depends on RNG
        assert!(final_wounds >= initial_wounds);
    }

    fn find_crystal_roll_seed(predicate: impl Fn(ManaColor, ManaColor) -> bool) -> (u32, ManaColor, ManaColor) {
        for seed in 1u32..10_000 {
            let mut rng = RngState::new(seed);
            let d1 = ManaColor::roll(&mut rng);
            let d2 = ManaColor::roll(&mut rng);
            if predicate(d1, d2) {
                return (seed, d1, d2);
            }
        }
        panic!("could not find seed matching crystal roll predicate");
    }

    fn assert_four_basic_crystal_options(options: &[CardEffect]) {
        let colors: Vec<Option<BasicManaColor>> = options
            .iter()
            .map(|opt| match opt {
                CardEffect::GainCrystal { color } => *color,
                other => panic!("expected GainCrystal option, got {:?}", other),
            })
            .collect();
        assert_eq!(
            colors,
            vec![
                Some(BasicManaColor::Red),
                Some(BasicManaColor::Blue),
                Some(BasicManaColor::Green),
                Some(BasicManaColor::White),
            ]
        );
    }

    fn install_pending_choice(
        state: &mut GameState,
        player_idx: usize,
        options: Vec<CardEffect>,
        continuation: Vec<QueuedEffect>,
        resolution: ChoiceResolution,
    ) {
        let continuation = continuation
            .into_iter()
            .map(|q| ContinuationEntry {
                effect: q.effect,
                source_card_id: q.source_card_id,
            })
            .collect();
        state.players[player_idx].pending.active = Some(ActivePending::Choice(PendingChoice {
            card_id: None,
            skill_id: None,
            unit_instance_id: None,
            options,
            continuation,
            resolution,
            movement_bonus_applied: false,
        }));
    }

    fn crystal_tuple(state: &GameState, player_idx: usize) -> (u8, u8, u8, u8) {
        let c = &state.players[player_idx].crystals;
        (c.red, c.blue, c.green, c.white)
    }

    fn add_basic_crystal(counts: &mut (u8, u8, u8, u8), color: ManaColor) {
        match color {
            ManaColor::Red => counts.0 += 1,
            ManaColor::Blue => counts.1 += 1,
            ManaColor::Green => counts.2 += 1,
            ManaColor::White => counts.3 += 1,
            _ => panic!("expected basic mana color, got {:?}", color),
        }
    }

    #[test]
    fn roll_for_crystals_no_gold_completes_with_exact_gains() {
        let (seed, d1, d2) = find_crystal_roll_seed(|a, b| a != ManaColor::Gold && b != ManaColor::Gold);
        let mut state = test_state();
        state.rng = RngState::new(seed);
        let initial_fame = state.players[0].fame;
        let mut expected_crystals = crystal_tuple(&state, 0);
        let mut expected_fame = initial_fame;
        for die in [d1, d2] {
            if die == ManaColor::Black {
                expected_fame += 1;
            } else {
                add_basic_crystal(&mut expected_crystals, die);
            }
        }

        let mut queue = EffectQueue::new();
        queue.push(CardEffect::RollForCrystals { die_count: 2 }, None);
        let result = queue.drain(&mut state, 0);
        assert!(matches!(result, DrainResult::Complete));
        assert_eq!(crystal_tuple(&state, 0), expected_crystals);
        assert_eq!(state.players[0].fame, expected_fame);
        let final_crystals = crystal_tuple(&state, 0);
        let crystal_gain = (final_crystals.0 + final_crystals.1 + final_crystals.2 + final_crystals.3) as i32;
        assert_eq!(crystal_gain + (state.players[0].fame - initial_fame), 2);
    }

    #[test]
    fn roll_for_crystals_gold_first_preserves_continuation_and_allows_non_white() {
        let (seed, _d1, d2) = find_crystal_roll_seed(|a, b| {
            a == ManaColor::Gold && matches!(b, ManaColor::Red | ManaColor::Blue | ManaColor::Green | ManaColor::White)
        });
        let second_basic = match d2 {
            ManaColor::Red => BasicManaColor::Red,
            ManaColor::Blue => BasicManaColor::Blue,
            ManaColor::Green => BasicManaColor::Green,
            ManaColor::White => BasicManaColor::White,
            _ => unreachable!(),
        };
        let mut state = test_state();
        state.rng = RngState::new(seed);
        let mut queue = EffectQueue::new();
        queue.push(CardEffect::RollForCrystals { die_count: 2 }, None);

        let DrainResult::NeedsChoice { options, continuation, resolution } = queue.drain(&mut state, 0) else {
            panic!("Gold roll must pause for crystal color choice");
        };
        assert!(matches!(resolution, ChoiceResolution::Standard));
        assert_four_basic_crystal_options(&options);
        assert_eq!(continuation.len(), 1);
        assert!(matches!(
            continuation[0].effect,
            CardEffect::GainCrystal { color: Some(c) } if c == second_basic
        ));
        // Second die must not have resolved before the first choice.
        assert_eq!(crystal_tuple(&state, 0), (0, 0, 0, 0));

        install_pending_choice(&mut state, 0, options, continuation, resolution);
        // Pick Red (index 0, non-White).
        resolve_pending_choice(&mut state, 0, 0).unwrap();
        assert!(state.players[0].pending.active.is_none());

        let mut expected = (1, 0, 0, 0);
        add_basic_crystal(&mut expected, d2);
        assert_eq!(crystal_tuple(&state, 0), expected);
    }

    #[test]
    fn roll_for_crystals_gold_second_applies_first_then_pauses() {
        let (seed, d1, _d2) = find_crystal_roll_seed(|a, b| {
            matches!(a, ManaColor::Red | ManaColor::Blue | ManaColor::Green | ManaColor::White)
                && b == ManaColor::Gold
        });
        let mut state = test_state();
        state.rng = RngState::new(seed);
        let mut queue = EffectQueue::new();
        queue.push(CardEffect::RollForCrystals { die_count: 2 }, None);

        let DrainResult::NeedsChoice { options, continuation, resolution } = queue.drain(&mut state, 0) else {
            panic!("Second Gold roll must pause for crystal color choice");
        };
        assert!(matches!(resolution, ChoiceResolution::Standard));
        assert_four_basic_crystal_options(&options);
        assert!(continuation.is_empty());

        let mut expected_before_choice = (0, 0, 0, 0);
        add_basic_crystal(&mut expected_before_choice, d1);
        assert_eq!(crystal_tuple(&state, 0), expected_before_choice);

        install_pending_choice(&mut state, 0, options, continuation, resolution);
        // Pick Green (index 2, non-White).
        resolve_pending_choice(&mut state, 0, 2).unwrap();
        assert!(state.players[0].pending.active.is_none());

        let mut expected_after = expected_before_choice;
        expected_after.2 += 1;
        assert_eq!(crystal_tuple(&state, 0), expected_after);
    }

    #[test]
    fn roll_for_crystals_double_gold_two_sequential_choices() {
        let (seed, _d1, _d2) =
            find_crystal_roll_seed(|a, b| a == ManaColor::Gold && b == ManaColor::Gold);
        let mut state = test_state();
        state.rng = RngState::new(seed);
        let mut queue = EffectQueue::new();
        queue.push(CardEffect::RollForCrystals { die_count: 2 }, None);

        let DrainResult::NeedsChoice { options, continuation, resolution } = queue.drain(&mut state, 0) else {
            panic!("Double Gold roll must pause for first crystal color choice");
        };
        assert!(matches!(resolution, ChoiceResolution::Standard));
        assert_four_basic_crystal_options(&options);
        assert_eq!(continuation.len(), 1);
        assert!(matches!(
            continuation[0].effect,
            CardEffect::GainCrystal { color: None }
        ));

        install_pending_choice(&mut state, 0, options, continuation, resolution);
        // Choice #1: Red (index 0).
        resolve_pending_choice(&mut state, 0, 0).unwrap();
        assert_eq!(crystal_tuple(&state, 0), (1, 0, 0, 0));

        let Some(ActivePending::Choice(second)) = &state.players[0].pending.active else {
            panic!("Resolving first Gold must open second Gold choice");
        };
        assert!(matches!(second.resolution, ChoiceResolution::Standard));
        assert_four_basic_crystal_options(&second.options);
        assert!(second.continuation.is_empty());

        // Choice #2: Blue (index 1).
        resolve_pending_choice(&mut state, 0, 1).unwrap();
        assert!(state.players[0].pending.active.is_none());
        assert_eq!(crystal_tuple(&state, 0), (1, 1, 0, 0));
    }

    #[test]
    fn roll_for_crystals_gold_plus_black_awards_fame_and_crosses_level() {
        let (seed, _d1, _d2) =
            find_crystal_roll_seed(|a, b| a == ManaColor::Gold && b == ManaColor::Black);
        let mut state = test_state();
        state.rng = RngState::new(seed);
        state.players[0].level = 1;
        state.players[0].fame = 2; // 1 below Level 2 threshold (3)

        let mut queue = EffectQueue::new();
        queue.push(CardEffect::RollForCrystals { die_count: 2 }, None);

        let DrainResult::NeedsChoice { options, continuation, resolution } = queue.drain(&mut state, 0) else {
            panic!("Gold + Black roll must pause for crystal color choice");
        };
        assert_four_basic_crystal_options(&options);
        assert_eq!(continuation.len(), 1);
        assert!(matches!(
            continuation[0].effect,
            CardEffect::GainFame { amount: 1 }
        ));

        install_pending_choice(&mut state, 0, options, continuation, resolution);
        resolve_pending_choice(&mut state, 0, 0).unwrap();
        assert!(state.players[0].pending.active.is_none());
        assert_eq!(crystal_tuple(&state, 0), (1, 0, 0, 0));
        assert_eq!(state.players[0].fame, 3);

        crate::end_turn::process_level_ups_pub(&mut state, 0);
        assert_eq!(state.players[0].level, 2);
    }

    #[test]
    fn roll_for_crystals_gold_overflow_keeps_choice_and_grants_mana_token() {
        let (seed, _d1, _d2) =
            find_crystal_roll_seed(|a, b| a == ManaColor::Gold && b == ManaColor::Black);
        let mut state = test_state();
        state.rng = RngState::new(seed);
        state.players[0].crystals.red = MAX_CRYSTALS_PER_COLOR;

        let mut queue = EffectQueue::new();
        queue.push(CardEffect::RollForCrystals { die_count: 2 }, None);

        let DrainResult::NeedsChoice { options, continuation, resolution } = queue.drain(&mut state, 0) else {
            panic!("Gold roll must pause for crystal color choice even at crystal cap");
        };
        assert_four_basic_crystal_options(&options);

        install_pending_choice(&mut state, 0, options, continuation, resolution);
        // Choose Red while already at MAX_CRYSTALS_PER_COLOR.
        resolve_pending_choice(&mut state, 0, 0).unwrap();
        assert_eq!(state.players[0].crystals.red, MAX_CRYSTALS_PER_COLOR);
        assert_eq!(
            state.players[0].pure_mana,
            vec![ManaToken {
                color: ManaColor::Red,
                source: ManaTokenSource::Crystal,
                cannot_power_spells: false,
            }]
        );
        assert_eq!(state.players[0].fame, 1);
    }

    fn count_roll_wounds(rng: &RngState, die_count: u32) -> usize {
        let mut sim = rng.clone();
        (0..die_count)
            .filter(|_| matches!(ManaColor::roll(&mut sim), ManaColor::Black | ManaColor::Red))
            .count()
    }

    #[test]
    fn horn_of_wrath_powered_all_six_options_grant_siege_and_roll_exact_dice() {
        let horn_powered = mk_data::cards::get_card(CARD_HORN_OF_WRATH)
            .unwrap()
            .powered_effect;
        let zero_wound_seed = (1u32..1000)
            .find(|&seed| count_roll_wounds(&RngState::new(seed), 5) == 0)
            .expect("must find seed producing 0 wounds on 5 rolls");
        let multi_wound_seed = (1u32..1000)
            .find(|&seed| count_roll_wounds(&RngState::new(seed), 5) >= 2)
            .expect("must find seed producing >=2 wounds on 5 rolls");

        for seed in [zero_wound_seed, multi_wound_seed] {
            for extra in 0u32..=5 {
                let mut state = combat_state();
                state.rng = RngState::new(seed);
                let rng_counter_before = state.rng.counter;
                let expected_wounds = count_roll_wounds(&state.rng, extra);

                let mut queue = EffectQueue::new();
                queue.push(horn_powered.clone(), Some(CardId::from(CARD_HORN_OF_WRATH)));
                drain_and_set_pending(&mut queue, &mut state, 0);

                match &state.players[0].pending.active {
                    Some(ActivePending::Choice(choice)) => {
                        assert_eq!(choice.options.len(), 6);
                    }
                    other => panic!("Expected 6-option Choice, got {other:?}"),
                }

                let mut undo = crate::undo::UndoStack::new();
                let epoch = state.action_epoch;
                crate::action_pipeline::apply_legal_action(
                    &mut state,
                    &mut undo,
                    0,
                    &mk_types::legal_action::LegalAction::ResolveChoice {
                        choice_index: extra as usize,
                    },
                    epoch,
                )
                .unwrap();

                assert!(!state.players[0].pending.has_active());
                let atk = &state.players[0].combat_accumulator.attack;
                assert_eq!(atk.siege, 5 + extra, "seed={seed} extra={extra}");
                assert_eq!(atk.siege_elements.physical, 5 + extra, "seed={seed} extra={extra}");
                let wounds_in_hand = state.players[0]
                    .hand
                    .iter()
                    .filter(|c| c.as_str() == CARD_WOUND)
                    .count();
                assert_eq!(wounds_in_hand, expected_wounds, "seed={seed} extra={extra}");
                assert_eq!(
                    state.rng.counter,
                    rng_counter_before + extra,
                    "seed={seed} extra={extra}"
                );
                assert_eq!(
                    state.players[0].wounds_received_this_turn.hand,
                    expected_wounds as u32,
                    "seed={seed} extra={extra}"
                );
            }
        }
    }

    #[test]
    fn horn_of_wrath_powered_with_bow_of_starsdawn_preserves_wound_dice_continuation() {
        let horn_powered = mk_data::cards::get_card(CARD_HORN_OF_WRATH)
            .unwrap()
            .powered_effect;
        let roll_seed = (1u32..1000)
            .find(|&seed| count_roll_wounds(&RngState::new(seed), 3) >= 1)
            .expect("must find seed producing >=1 wound on 3 rolls");

        for (bow_idx, expected_siege, expected_ranged) in [(0usize, 8u32, 0u32), (1usize, 0u32, 16u32)]
        {
            let mut state = combat_state_with_bow();
            state.rng = RngState::new(roll_seed);
            let expected_wounds = count_roll_wounds(&state.rng, 3);

            let mut queue = EffectQueue::new();
            queue.push(horn_powered.clone(), Some(CardId::from(CARD_HORN_OF_WRATH)));
            drain_and_set_pending(&mut queue, &mut state, 0);

            let mut undo = crate::undo::UndoStack::new();
            let epoch = state.action_epoch;
            crate::action_pipeline::apply_legal_action(
                &mut state,
                &mut undo,
                0,
                &mk_types::legal_action::LegalAction::ResolveChoice { choice_index: 3 },
                epoch,
            )
            .unwrap();

            // Single Bow choice for the combined Siege 8 attack with RollDieForWound(3) preserved.
            match &state.players[0].pending.active {
                Some(ActivePending::Choice(choice)) => {
                    assert_eq!(choice.options.len(), 2);
                    assert!(matches!(
                        choice.options[0],
                        CardEffect::GainAttackBowResolved {
                            amount: 8,
                            combat_type: CombatType::Siege,
                            element: Element::Physical,
                        }
                    ));
                    assert!(matches!(
                        choice.options[1],
                        CardEffect::GainAttackBowResolved {
                            amount: 16,
                            combat_type: CombatType::Ranged,
                            element: Element::Physical,
                        }
                    ));
                    assert!(
                        choice
                            .continuation
                            .iter()
                            .any(|entry| matches!(
                                entry.effect,
                                CardEffect::RollDieForWound { die_count: 3 }
                            )),
                        "RollDieForWound(3) must remain in continuation while Bow choice is pending"
                    );
                }
                other => panic!("Expected Bow choice, got {other:?}"),
            }

            let epoch = state.action_epoch;
            crate::action_pipeline::apply_legal_action(
                &mut state,
                &mut undo,
                0,
                &mk_types::legal_action::LegalAction::ResolveChoice {
                    choice_index: bow_idx,
                },
                epoch,
            )
            .unwrap();

            assert!(!state.players[0].pending.has_active());
            let atk = &state.players[0].combat_accumulator.attack;
            assert_eq!(atk.siege, expected_siege);
            assert_eq!(atk.ranged, expected_ranged);
            let wounds_in_hand = state.players[0]
                .hand
                .iter()
                .filter(|c| c.as_str() == CARD_WOUND)
                .count();
            assert_eq!(wounds_in_hand, expected_wounds);
        }
    }

    #[test]
    fn horn_of_wrath_powered_wound_immunity_and_ignore_next_wound_mitigate_rolled_wounds() {
        let horn_powered = mk_data::cards::get_card(CARD_HORN_OF_WRATH)
            .unwrap()
            .powered_effect;
        let roll_seed = (1u32..1000)
            .find(|&seed| count_roll_wounds(&RngState::new(seed), 5) >= 3)
            .expect("must find seed producing >=3 wounds on 5 rolls");

        let mut state = combat_state();
        state.rng = RngState::new(roll_seed);
        let rolled_wounds = count_roll_wounds(&state.rng, 5);
        state.players[0]
            .flags
            .insert(PlayerFlags::WOUND_IMMUNITY_ACTIVE);
        let pid = state.players[0].id.clone();
        let cloak_id = crate::modifiers::push_modifier(
            &mut state,
            0,
            "cloak_horn_test",
            ModifierSource::Card {
                card_id: CardId::from(CARD_MARCH),
                player_id: pid,
            },
            ModifierDuration::Turn,
            ModifierScope::SelfScope,
            ModifierEffect::IgnoreNextWound,
        );

        let mut queue = EffectQueue::new();
        queue.push(horn_powered, Some(CardId::from(CARD_HORN_OF_WRATH)));
        drain_and_set_pending(&mut queue, &mut state, 0);

        let mut undo = crate::undo::UndoStack::new();
        let epoch = state.action_epoch;
        crate::action_pipeline::apply_legal_action(
            &mut state,
            &mut undo,
            0,
            &mk_types::legal_action::LegalAction::ResolveChoice { choice_index: 5 },
            epoch,
        )
        .unwrap();

        assert_eq!(state.players[0].combat_accumulator.attack.siege, 10);
        assert!(
            !state.players[0]
                .flags
                .contains(PlayerFlags::WOUND_IMMUNITY_ACTIVE),
            "WOUND_IMMUNITY_ACTIVE must be consumed on first rolled wound"
        );
        assert!(
            !state.active_modifiers.iter().any(|m| m.id == cloak_id),
            "IgnoreNextWound must be consumed on second rolled wound"
        );
        let wounds_in_hand = state.players[0]
            .hand
            .iter()
            .filter(|c| c.as_str() == CARD_WOUND)
            .count();
        assert_eq!(wounds_in_hand, rolled_wounds - 2);
    }

    fn is_same_color_crystal_choice(effect: &CardEffect) -> bool {
        let CardEffect::Choice { options } = effect else {
            return false;
        };
        let expected_colors = [
            BasicManaColor::Red,
            BasicManaColor::Blue,
            BasicManaColor::Green,
            BasicManaColor::White,
        ];
        options.len() == 4
            && options.iter().zip(expected_colors).all(|(opt, color)| {
                matches!(
                    opt,
                    CardEffect::Compound { effects }
                        if effects.len() == 2
                            && effects.iter().all(|e| matches!(
                                e,
                                CardEffect::GainCrystal { color: Some(c) } if *c == color
                            ))
                )
            })
    }

    fn make_hex(coord: HexCoord, terrain: Terrain) -> HexState {
        HexState {
            coord,
            terrain,
            tile_id: TileId::StartingA,
            site: None,
            rampaging_enemies: Default::default(),
            enemies: Default::default(),
            ruins_token: None,
            shield_tokens: Vec::new(),
        }
    }

    #[test]
    fn druidic_staff_powered_offers_six_choices() {
        let mut state = test_state();
        let origin = HexCoord::new(0, 0);
        state.map.hexes.insert(origin.key(), make_hex(origin, Terrain::Plains));
        let mut queue = EffectQueue::new();
        queue.push(CardEffect::DruidicStaffPowered, None);
        let result = queue.drain(&mut state, 0);
        match result {
            DrainResult::NeedsChoice { options, .. } => {
                assert_eq!(options.len(), 6);
                for opt in &options {
                    assert!(matches!(opt, CardEffect::Compound { effects } if effects.len() == 2));
                }
                let CardEffect::Compound { effects: wb } = &options[0] else {
                    unreachable!()
                };
                assert!(matches!(wb[0], CardEffect::DruidicStaffMove));
                assert!(is_same_color_crystal_choice(&wb[1]));

                let CardEffect::Compound { effects: wr } = &options[1] else {
                    unreachable!()
                };
                assert!(matches!(wr[0], CardEffect::DruidicStaffMove));
                assert!(matches!(wr[1], CardEffect::ReadyUnit { max_level: 3 }));

                let CardEffect::Compound { effects: rg } = &options[5] else {
                    unreachable!()
                };
                assert!(matches!(rg[0], CardEffect::ReadyUnit { max_level: 3 }));
                assert!(matches!(rg[1], CardEffect::GainHealing { amount: 3 }));
            }
            _ => panic!("Expected NeedsChoice with 6 options"),
        }
    }

    #[test]
    fn druidic_staff_basic_needs_cards_in_hand() {
        let mut state = test_state();
        state.players[0].hand = vec![
            CardId::from(CARD_WOUND),
            CardId::from(CARD_DRUIDIC_STAFF),
        ];
        assert!(!is_resolvable(&state, 0, &CardEffect::DruidicStaffBasic));
        let mut queue = EffectQueue::new();
        queue.push(CardEffect::DruidicStaffBasic, None);
        let result = queue.drain(&mut state, 0);
        // No eligible cards → skipped
        assert!(matches!(result, DrainResult::Complete));
    }

    #[test]
    fn druidic_staff_basic_with_cards_offers_discard_choice() {
        let mut state = test_state();
        let origin = HexCoord::new(0, 0);
        state.map.hexes.insert(origin.key(), make_hex(origin, Terrain::Plains));
        state.players[0].hand = vec![
            CardId::from(CARD_WOUND),
            CardId::from(CARD_DRUIDIC_STAFF),
            CardId::from(CARD_MARCH),
            CardId::from(CARD_STAMINA),
            CardId::from(CARD_SWIFTNESS),
            CardId::from(CARD_RAGE),
            CardId::from(CARD_RUBY_RING),
        ];
        let mut queue = EffectQueue::new();
        queue.push(CardEffect::DruidicStaffBasic, None);
        drain_and_set_pending(&mut queue, &mut state, 0);
        match &state.players[0].pending.active {
            Some(ActivePending::Choice(pending)) => {
                let options = &pending.options;
                assert!(matches!(
                    options[0],
                    CardEffect::GainHealing { amount: 3 }
                ));
                assert!(is_same_color_crystal_choice(&options[1]));
                assert!(matches!(options[2], CardEffect::DruidicStaffMove));
                assert!(matches!(
                    options[3],
                    CardEffect::ReadyUnit { max_level: 3 }
                ));
                assert!(matches!(options[4], CardEffect::Noop));
                assert!(matches!(
                    &pending.resolution,
                    ChoiceResolution::DiscardThenContinue {
                        eligible_indices,
                        destination: HandCardDestination::Discard,
                    } if eligible_indices.as_slice() == [2, 3, 4, 5, 6]
                ));

                resolve_pending_choice(&mut state, 0, 4).unwrap();
                assert_eq!(state.players[0].discard, vec![CardId::from(CARD_RUBY_RING)]);
                assert!(state.players[0]
                    .flags
                    .contains(PlayerFlags::DISCARDED_CARD_THIS_TURN));
                assert_eq!(state.players[0].hand.len(), 6);
            }
            other => panic!("Expected pending choice with DiscardThenContinue, got {other:?}"),
        }
    }

    #[test]
    fn druidic_staff_red_caps_at_level_3_and_powered_description_fixed() {
        assert_eq!(
            CardEffect::DruidicStaffPowered.describe(),
            Some("Druidic Staff (choose two)".to_string())
        );

        let mut state = test_state();
        state.players[0].hand = vec![CardId::from(CARD_RAGE)]; // Red card
        state.players[0].units.push(PlayerUnit {
            instance_id: UnitInstanceId::from(TEST_LEVEL_4_UNIT_INSTANCE),
            unit_id: UnitId::from(UNIT_ALTEM_GUARDIANS), // Level 4
            level: 4,
            state: UnitState::Spent,
            wounded: false,
            poisoned: false,
            used_resistance_this_combat: false,
            used_ability_indices: vec![],
            mana_token: None,
        });

        let mut queue = EffectQueue::new();
        queue.push(CardEffect::DruidicStaffBasic, None);
        drain_and_set_pending(&mut queue, &mut state, 0);
        resolve_pending_choice(&mut state, 0, 0).unwrap();
        assert_eq!(
            state.players[0].units[0].state,
            UnitState::Spent,
            "Druidic Staff Red must not ready a Level IV unit"
        );

        // Now add a spent Level III unit; Red must ready only the Level III unit.
        state.players[0].hand = vec![CardId::from(CARD_RAGE)];
        state.players[0].units.push(PlayerUnit {
            instance_id: UnitInstanceId::from(TEST_LEVEL_3_UNIT_INSTANCE),
            unit_id: UnitId::from(UNIT_AMOTEP_FREEZERS), // Level 3
            level: 3,
            state: UnitState::Spent,
            wounded: false,
            poisoned: false,
            used_resistance_this_combat: false,
            used_ability_indices: vec![],
            mana_token: None,
        });
        let mut queue = EffectQueue::new();
        queue.push(CardEffect::DruidicStaffBasic, None);
        drain_and_set_pending(&mut queue, &mut state, 0);
        resolve_pending_choice(&mut state, 0, 0).unwrap();
        assert_eq!(state.players[0].units[0].state, UnitState::Spent);
        assert_eq!(state.players[0].units[1].state, UnitState::Ready);
    }

    #[test]
    fn druidic_staff_blue_grants_two_same_color_crystals_with_overflow() {
        // Case 1: start at 2 Blue crystals -> 1 fills to 3, 2nd overflows to 1 Blue mana token.
        let mut state = test_state();
        state.players[0].hand = vec![CardId::from(CARD_STAMINA)]; // Blue card
        state.players[0].crystals.blue = 2;

        let mut queue = EffectQueue::new();
        queue.push(CardEffect::DruidicStaffBasic, None);
        drain_and_set_pending(&mut queue, &mut state, 0);
        resolve_pending_choice(&mut state, 0, 0).unwrap(); // discard Blue card

        match &state.players[0].pending.active {
            Some(ActivePending::Choice(choice)) => {
                assert_eq!(choice.options.len(), 4);
                assert!(matches!(choice.resolution, ChoiceResolution::Standard));
            }
            other => panic!("Expected 4-color crystal choice, got {other:?}"),
        }

        // Option 1 = Blue.
        resolve_pending_choice(&mut state, 0, 1).unwrap();
        assert_eq!(state.players[0].crystals.blue, 3);
        assert_eq!(
            state.players[0].pure_mana.iter().filter(|m| m.color == ManaColor::Blue).count(),
            1
        );

        // Case 2: start at 3 Red crystals -> both overflow to Red mana tokens.
        let mut state = test_state();
        state.players[0].hand = vec![CardId::from(CARD_STAMINA)];
        state.players[0].crystals.red = 3;

        let mut queue = EffectQueue::new();
        queue.push(CardEffect::DruidicStaffBasic, None);
        drain_and_set_pending(&mut queue, &mut state, 0);
        resolve_pending_choice(&mut state, 0, 0).unwrap();
        // Option 0 = Red.
        resolve_pending_choice(&mut state, 0, 0).unwrap();
        assert_eq!(state.players[0].crystals.red, 3);
        assert_eq!(
            state.players[0].pure_mana.iter().filter(|m| m.color == ManaColor::Red).count(),
            2
        );
    }

    #[test]
    fn druidic_staff_white_safe_space_move_0_1_2_and_reveal() {
        let origin = HexCoord::new(0, 0);
        let east = HexCoord::new(1, 0);
        let far_east = HexCoord::new(2, 0);
        let north_east = HexCoord::new(1, -1);
        let far_north = HexCoord::new(0, -2);
        let keep_hex = HexCoord::new(3, 0);

        let setup_map = || {
            let mut state = test_state();
            state.players[0].position = Some(origin);
            state.players[0].move_points = 0;
            state.players[0].units_recruited_this_interaction.push(UnitId::from(UNIT_PEASANTS));
            state.map.hexes.insert(origin.key(), make_hex(origin, Terrain::Plains));
            // Bridge hex is an unsafe Mountain with a rampager AND a wall — still bridges distance 2!
            let mut bridge = make_hex(east, Terrain::Mountain);
            bridge.rampaging_enemies.push(RampagingEnemyType::OrcMarauder);
            state.map.hexes.insert(east.key(), bridge);
            state.map.walls.insert(mk_types::hex::HexEdge::new(origin, east));
            state.map.walls.insert(mk_types::hex::HexEdge::new(east, far_east));
            state.map.hexes.insert(far_east.key(), make_hex(far_east, Terrain::Plains));
            state.map.hexes.insert(north_east.key(), make_hex(north_east, Terrain::Plains));
            // Distance 2 hex with NO revealed bridge must be excluded.
            state.map.hexes.insert(far_north.key(), make_hex(far_north, Terrain::Plains));
            // Keep adjacent to far_east (not adjacent to origin) with unrevealed garrison.
            let mut keep = make_hex(keep_hex, Terrain::Plains);
            keep.site = Some(Site {
                site_type: SiteType::Keep,
                owner: None,
                is_conquered: false,
                is_burned: false,
                is_secret: false,
                city_color: None,
                mine_color: None,
                deep_mine_colors: None,
            });
            keep.enemies.push(HexEnemy {
                token_id: EnemyTokenId::from(format_enemy_token_id(ENEMY_PROWLERS, 0)),
                color: EnemyColor::Gray,
                is_revealed: false,
            });
            state.map.hexes.insert(keep_hex.key(), keep);
            state
        };

        // 0-space stay: no HAS_MOVED_THIS_TURN, keeps units_recruited_this_interaction, undo remains available.
        {
            let mut state = setup_map();
            let mut undo = crate::undo::UndoStack::new();
            undo.save(&state);
            let mut queue = EffectQueue::new();
            queue.push(CardEffect::DruidicStaffMove, None);
            drain_and_set_pending_with_undo(&mut queue, &mut state, 0, Some(&mut undo));
            let Some(ActivePending::Choice(choice)) = &state.players[0].pending.active else {
                panic!("Expected FlightDestination choice");
            };
            let ChoiceResolution::FlightDestination { options } = &choice.resolution else {
                panic!("Expected FlightDestination resolution");
            };
            let coords: Vec<HexCoord> = options.iter().map(|o| o.coord).collect();
            assert!(coords.contains(&origin), "Must include 0-space stay");
            assert!(coords.contains(&north_east), "Must include dist-1 safe hex");
            assert!(coords.contains(&far_east), "Must include dist-2 safe hex across mountain/wall/rampager");
            assert!(!coords.contains(&east), "Must exclude unsafe rampager mountain");
            assert!(!coords.contains(&far_north), "Must exclude dist-2 hex without revealed bridge");
            assert!(options.iter().all(|o| o.move_cost == 0), "All Druidic Staff White moves cost 0");

            let stay_idx = options.iter().position(|o| o.coord == origin).unwrap();
            resolve_pending_choice_with_undo(&mut state, 0, stay_idx, Some(&mut undo)).unwrap();
            assert_eq!(state.players[0].position, Some(origin));
            assert!(!state.players[0].flags.contains(PlayerFlags::HAS_MOVED_THIS_TURN));
            assert_eq!(state.players[0].units_recruited_this_interaction.len(), 1);
            assert!(undo.can_undo(), "0-space stay must remain reversible");
        }

        // Distance-1 safe move with no reveal: moves, sets HAS_MOVED_THIS_TURN, stays undoable.
        {
            let mut state = setup_map();
            let mut undo = crate::undo::UndoStack::new();
            undo.save(&state);
            let mut queue = EffectQueue::new();
            queue.push(CardEffect::DruidicStaffMove, None);
            drain_and_set_pending_with_undo(&mut queue, &mut state, 0, Some(&mut undo));
            let Some(ActivePending::Choice(choice)) = &state.players[0].pending.active else {
                panic!("Expected FlightDestination choice");
            };
            let ChoiceResolution::FlightDestination { options } = &choice.resolution else {
                panic!("Expected FlightDestination resolution");
            };
            let ne_idx = options.iter().position(|o| o.coord == north_east).unwrap();
            resolve_pending_choice_with_undo(&mut state, 0, ne_idx, Some(&mut undo)).unwrap();
            assert_eq!(state.players[0].position, Some(north_east));
            assert_eq!(state.players[0].move_points, 0);
            assert!(state.players[0].flags.contains(PlayerFlags::HAS_MOVED_THIS_TURN));
            assert!(state.players[0].units_recruited_this_interaction.is_empty());
            assert!(undo.can_undo(), "Safe move without reveal must remain undoable");
        }

        // Distance-2 move adjacent to Keep reveals garrison and ruins, and checkpoints undo.
        {
            let mut state = setup_map();
            state.map.hexes.get_mut(&far_east.key()).unwrap().ruins_token = Some(RuinsToken {
                token_id: mk_types::ids::RuinsTokenId::from(TEST_RUINS_TOKEN_ID),
                is_revealed: false,
            });
            let mut undo = crate::undo::UndoStack::new();
            undo.save(&state);
            let mut queue = EffectQueue::new();
            queue.push(CardEffect::DruidicStaffMove, None);
            drain_and_set_pending_with_undo(&mut queue, &mut state, 0, Some(&mut undo));
            let Some(ActivePending::Choice(choice)) = &state.players[0].pending.active else {
                panic!("Expected FlightDestination choice");
            };
            let ChoiceResolution::FlightDestination { options } = &choice.resolution else {
                panic!("Expected FlightDestination resolution");
            };
            let fe_idx = options.iter().position(|o| o.coord == far_east).unwrap();
            resolve_pending_choice_with_undo(&mut state, 0, fe_idx, Some(&mut undo)).unwrap();
            assert_eq!(state.players[0].position, Some(far_east));
            assert_eq!(state.players[0].move_points, 0);
            assert!(
                state.map.hexes[&keep_hex.key()].enemies[0].is_revealed,
                "Keep garrison should be revealed"
            );
            assert!(
                state.map.hexes[&far_east.key()]
                    .ruins_token
                    .as_ref()
                    .unwrap()
                    .is_revealed,
                "Ruins token should be revealed"
            );
            assert!(!undo.can_undo(), "Reveal must checkpoint undo");
        }
    }

    #[test]
    fn druidic_staff_white_excludes_unsafe_starting_hex() {
        let mountain = HexCoord::new(0, 0);
        let safe_east = HexCoord::new(1, 0);
        let mut state = test_state();
        state.players[0].position = Some(mountain);
        state.map.hexes.insert(mountain.key(), make_hex(mountain, Terrain::Mountain));
        state.map.hexes.insert(safe_east.key(), make_hex(safe_east, Terrain::Plains));

        // Direct 0-space execution on unsafe terrain must be rejected.
        let stay_opt = mk_types::pending::FlightOption {
            coord: mountain,
            move_cost: 0,
        };
        assert!(
            crate::skills::skills_complex::execute_flight_destination(
                &mut state,
                0,
                &stay_opt,
                None,
            )
            .is_err(),
            "Must reject 0-space stay on unsafe Mountain"
        );

        // Only the adjacent safe Plains hex should be offered (single option auto-moves).
        let options = crate::skills::skills_complex::safe_space_move_destinations(
            &state,
            0,
            Some(0),
            true,
        );
        assert_eq!(options.len(), 1);
        assert_eq!(options[0].coord, safe_east);
        assert_eq!(options[0].move_cost, 0);

        let mut queue = EffectQueue::new();
        queue.push(CardEffect::DruidicStaffMove, None);
        assert!(matches!(queue.drain(&mut state, 0), DrainResult::Complete));
        assert_eq!(state.players[0].position, Some(safe_east));

        // Trapped on unsafe Mountain with no safe hexes within distance 2 -> unresolvable
        // across DruidicStaffMove, Basic (White-only hand), and Powered (no White pairs).
        state.players[0].position = Some(mountain);
        state.map.hexes.remove(&safe_east.key());
        state.players[0].hand = vec![CardId::from(CARD_SWIFTNESS)];
        assert!(!is_resolvable(&state, 0, &CardEffect::DruidicStaffMove));
        assert!(!is_resolvable(&state, 0, &CardEffect::DruidicStaffBasic));

        let mut powered_queue = EffectQueue::new();
        powered_queue.push(CardEffect::DruidicStaffPowered, None);
        match powered_queue.drain(&mut state, 0) {
            DrainResult::NeedsChoice { options, .. } => {
                assert_eq!(options.len(), 3);
                assert!(options.iter().all(|opt| {
                    matches!(
                        opt,
                        CardEffect::Compound { effects }
                            if !effects.iter().any(|e| matches!(e, CardEffect::DruidicStaffMove))
                    )
                }));
            }
            other => panic!("Expected 3 non-White powered options when trapped, got {other:?}"),
        }
    }

    #[test]
    fn druidic_staff_white_gated_when_interacting_or_after_action() {
        for flag in [
            PlayerFlags::IS_INTERACTING,
            PlayerFlags::HAS_TAKEN_ACTION_THIS_TURN,
            PlayerFlags::IS_RESTING,
            PlayerFlags::HAS_RESTED_THIS_TURN,
            PlayerFlags::PURSUIT_RESOLVED_THIS_TURN,
            PlayerFlags::MOVEMENT_ENDED_THIS_TURN,
        ] {
            let mut state = test_state();
            let origin = HexCoord::new(0, 0);
            state.map.hexes.insert(origin.key(), make_hex(origin, Terrain::Plains));
            state.players[0].flags.insert(flag);
            state.players[0].hand = vec![CardId::from(CARD_SWIFTNESS)]; // White only

            assert!(
                !is_resolvable(&state, 0, &CardEffect::DruidicStaffBasic),
                "White-only Basic must not be resolvable with {flag:?}"
            );
            assert!(
                !is_resolvable(&state, 0, &CardEffect::DruidicStaffMove),
                "DruidicStaffMove must not be resolvable with {flag:?}"
            );

            let mut queue = EffectQueue::new();
            queue.push(CardEffect::DruidicStaffPowered, None);
            match queue.drain(&mut state, 0) {
                DrainResult::NeedsChoice { options, .. } => {
                    assert_eq!(options.len(), 3, "Powered must exclude White pairs with {flag:?}");
                    assert!(options.iter().all(|opt| {
                        matches!(
                            opt,
                            CardEffect::Compound { effects }
                                if !effects.iter().any(|e| matches!(e, CardEffect::DruidicStaffMove))
                        )
                    }));
                }
                other => panic!("Expected 3 powered options with {flag:?}, got {other:?}"),
            }
        }
    }

    #[test]
    fn druidic_staff_combat_gating() {
        let mut state = test_state();
        state.combat = Some(Box::new(CombatState {
            phase: CombatPhase::RangedSiege,
            ..Default::default()
        }));

        // Only White, Green, Wound, Druidic Staff, Colorless -> Basic NOT resolvable.
        state.players[0].hand = vec![
            CardId::from(CARD_WOUND),
            CardId::from(CARD_DRUIDIC_STAFF),
            CardId::from(CARD_SWIFTNESS), // White
            CardId::from(CARD_MARCH),     // Green
            CardId::from(CARD_RUBY_RING), // Colorless
        ];
        assert!(!is_resolvable(&state, 0, &CardEffect::DruidicStaffBasic));

        // Add Blue and Red -> Basic ONLY offers Blue and Red.
        state.players[0].hand.push(CardId::from(CARD_STAMINA)); // Blue (idx 5)
        state.players[0].hand.push(CardId::from(CARD_RAGE));    // Red  (idx 6)
        assert!(is_resolvable(&state, 0, &CardEffect::DruidicStaffBasic));
        let mut queue = EffectQueue::new();
        queue.push(CardEffect::DruidicStaffBasic, None);
        drain_and_set_pending(&mut queue, &mut state, 0);
        match &state.players[0].pending.active {
            Some(ActivePending::Choice(choice)) => {
                assert!(matches!(
                    &choice.resolution,
                    ChoiceResolution::DiscardThenContinue {
                        eligible_indices,
                        destination: HandCardDestination::Discard,
                    } if eligible_indices.as_slice() == [5, 6]
                ));
                assert!(is_same_color_crystal_choice(&choice.options[0]));
                assert!(matches!(choice.options[1], CardEffect::ReadyUnit { max_level: 3 }));
            }
            other => panic!("Expected Blue/Red-only DiscardThenContinue in combat, got {other:?}"),
        }

        // Powered in combat auto-decomposes directly to Blue + Red (pauses on Blue 4-color choice, with ReadyUnit continuation).
        state.players[0].pending.active = None;
        let mut queue = EffectQueue::new();
        queue.push(CardEffect::DruidicStaffPowered, None);
        match queue.drain(&mut state, 0) {
            DrainResult::NeedsChoice {
                options,
                continuation,
                resolution,
            } => {
                assert!(matches!(resolution, ChoiceResolution::Standard));
                assert_eq!(options.len(), 4, "Should jump directly into 4-color Blue crystal choice");
                assert!(continuation.iter().any(|e| matches!(e.effect, CardEffect::ReadyUnit { max_level: 3 })));
            }
            other => panic!("Expected auto-decomposed Blue choice + ReadyUnit continuation in combat, got {other:?}"),
        }
    }

    #[test]
    fn druidic_staff_powered_white_blue_continuation_order() {
        let origin = HexCoord::new(0, 0);
        let east = HexCoord::new(1, 0);
        let mut state = test_state();
        state.players[0].position = Some(origin);
        state.map.hexes.insert(origin.key(), make_hex(origin, Terrain::Plains));
        state.map.hexes.insert(east.key(), make_hex(east, Terrain::Plains));

        let mut queue = EffectQueue::new();
        queue.push(CardEffect::DruidicStaffPowered, None);
        drain_and_set_pending(&mut queue, &mut state, 0);

        // Step 1: Choose White + Blue (index 0).
        resolve_pending_choice(&mut state, 0, 0).unwrap();

        // Step 2: Must pause on FlightDestination first.
        let dest_idx = match &state.players[0].pending.active {
            Some(ActivePending::Choice(choice)) => match &choice.resolution {
                ChoiceResolution::FlightDestination { options } => {
                    assert_eq!(choice.continuation.len(), 1);
                    assert!(is_same_color_crystal_choice(&choice.continuation[0].effect));
                    options.iter().position(|o| o.coord == east).unwrap()
                }
                other => panic!("Expected FlightDestination, got {other:?}"),
            },
            other => panic!("Expected FlightDestination pending, got {other:?}"),
        };

        // Pick east -> moves to east and resumes into 4-color Blue crystal choice.
        resolve_pending_choice(&mut state, 0, dest_idx).unwrap();
        assert_eq!(state.players[0].position, Some(east));
        match &state.players[0].pending.active {
            Some(ActivePending::Choice(choice)) => {
                assert!(matches!(choice.resolution, ChoiceResolution::Standard));
                assert_eq!(choice.options.len(), 4);
            }
            other => panic!("Expected Blue 4-color crystal choice after FlightDestination, got {other:?}"),
        }

        // Pick Green (index 2) -> gains 2 Green crystals.
        resolve_pending_choice(&mut state, 0, 2).unwrap();
        assert_eq!(state.players[0].crystals.green, 2);
        assert!(state.players[0].pending.active.is_none());
    }

    #[test]
    fn mysterious_box_reveals_artifact_and_offers_choices() {
        let mut state = test_state();
        // Put ruby_ring on top of artifact_deck
        state.decks.artifact_deck.push(CardId::from(CARD_RUBY_RING));
        state.decks.artifact_deck_initialized = true;
        let mut queue = EffectQueue::new();
        queue.push(CardEffect::MysteriousBox, None);
        let result = queue.drain(&mut state, 0);
        // Should return NeedsChoice with 3 options (basic, powered, skip)
        assert!(matches!(result, DrainResult::NeedsChoice { .. }));
        if let DrainResult::NeedsChoice { options, resolution, .. } = &result {
            assert_eq!(options.len(), 3, "Should have basic, powered, and skip options");
            assert!(matches!(resolution, ChoiceResolution::MysteriousBoxUse { .. }));
            // Last option should be Noop (skip)
            assert!(matches!(options[2], CardEffect::Noop));
        }
        // mysterious_box_state should be set
        assert!(state.players[0].mysterious_box_state.is_some());
        let box_state = state.players[0].mysterious_box_state.as_ref().unwrap();
        assert_eq!(box_state.revealed_artifact_id.as_str(), CARD_RUBY_RING);
        assert!(matches!(box_state.used_as, MysteriousBoxUsage::Unused));
        // Artifact should have been removed from deck
        assert!(state.decks.artifact_deck.is_empty());
    }

    /// Helper: drain queue and convert NeedsChoice to pending (like card_play does).
    fn drain_and_set_pending(queue: &mut EffectQueue, state: &mut GameState, player_idx: usize) {
        drain_and_set_pending_with_undo(queue, state, player_idx, None);
    }

    fn drain_and_set_pending_with_undo(
        queue: &mut EffectQueue,
        state: &mut GameState,
        player_idx: usize,
        undo: Option<&mut crate::undo::UndoStack>,
    ) {
        use mk_types::pending::{ActivePending, PendingChoice, ContinuationEntry};
        let result = queue.drain_with_undo(state, player_idx, undo);
        if let DrainResult::NeedsChoice { options, continuation, resolution } = result {
            state.players[player_idx].pending.active = Some(ActivePending::Choice(PendingChoice {
                card_id: None,
                skill_id: None,
                unit_instance_id: None,
                options,
                continuation: continuation
                    .into_iter()
                    .map(|q| ContinuationEntry {
                        effect: q.effect,
                        source_card_id: q.source_card_id,
                    })
                    .collect(),
                movement_bonus_applied: false,
                resolution,
            }));
        }
    }

    #[test]
    fn mysterious_box_basic_choice_grants_fame_and_effect() {
        let mut state = test_state();
        state.decks.artifact_deck.push(CardId::from(CARD_RUBY_RING));
        state.decks.artifact_deck_initialized = true;
        let mut queue = EffectQueue::new();
        queue.push(CardEffect::MysteriousBox, None);
        drain_and_set_pending(&mut queue, &mut state, 0);
        // Choose basic (index 0)
        let resolve_result = crate::effect_queue::choice_resolution::resolve_pending_choice(
            &mut state, 0, 0,
        );
        assert!(resolve_result.is_ok());
        // Should have gained fame (ruby ring basic gives fame + mana + crystal, plus Box +1 fame)
        assert!(state.players[0].fame > 0);
        // mysterious_box_state should be set to Basic
        let box_state = state.players[0].mysterious_box_state.as_ref().unwrap();
        assert!(matches!(box_state.used_as, MysteriousBoxUsage::Basic));
    }

    #[test]
    fn mysterious_box_powered_choice_sets_powered_usage() {
        let mut state = test_state();
        state.decks.artifact_deck.push(CardId::from(CARD_RUBY_RING));
        state.decks.artifact_deck_initialized = true;
        let mut queue = EffectQueue::new();
        queue.push(CardEffect::MysteriousBox, None);
        drain_and_set_pending(&mut queue, &mut state, 0);
        // Choose powered (index 1)
        let resolve_result = crate::effect_queue::choice_resolution::resolve_pending_choice(
            &mut state, 0, 1,
        );
        assert!(resolve_result.is_ok());
        // mysterious_box_state should be set to Powered
        let box_state = state.players[0].mysterious_box_state.as_ref().unwrap();
        assert!(matches!(box_state.used_as, MysteriousBoxUsage::Powered));
        // Should have gained fame
        assert!(state.players[0].fame > 0);
    }

    #[test]
    fn mysterious_box_skip_choice_no_fame() {
        let mut state = test_state();
        state.decks.artifact_deck.push(CardId::from(CARD_RUBY_RING));
        state.decks.artifact_deck_initialized = true;
        let initial_fame = state.players[0].fame;
        let mut queue = EffectQueue::new();
        queue.push(CardEffect::MysteriousBox, None);
        drain_and_set_pending(&mut queue, &mut state, 0);
        // Choose skip (index 2)
        let resolve_result = crate::effect_queue::choice_resolution::resolve_pending_choice(
            &mut state, 0, 2,
        );
        assert!(resolve_result.is_ok());
        // mysterious_box_state should stay Unused
        let box_state = state.players[0].mysterious_box_state.as_ref().unwrap();
        assert!(matches!(box_state.used_as, MysteriousBoxUsage::Unused));
        // No fame gained
        assert_eq!(state.players[0].fame, initial_fame);
        // Artifact removed from deck (revealed), held in mysterious_box_state for end-of-turn return
        assert!(state.decks.artifact_deck.is_empty());
        assert_eq!(box_state.revealed_artifact_id.as_str(), CARD_RUBY_RING);
    }

    #[test]
    fn mysterious_box_empty_artifacts_skipped() {
        let mut state = test_state();
        // Exhausted artifact deck
        state.decks.artifact_deck.clear();
        state.decks.artifact_deck_initialized = true;
        let mut queue = EffectQueue::new();
        queue.push(CardEffect::MysteriousBox, None);
        let result = queue.drain(&mut state, 0);
        assert!(matches!(result, DrainResult::Complete));
        assert!(state.players[0].mysterious_box_state.is_none());
    }

    #[test]
    fn book_of_wisdom_sets_pending() {
        let mut state = test_state();
        // Need a colored card in hand (not wound, not book_of_wisdom)
        state.players[0].hand.push(CardId::from(CARD_MARCH));
        state.players[0].play_area.push(CardId::from(CARD_BOOK_OF_WISDOM));
        let mut queue = EffectQueue::new();
        queue.push(
            CardEffect::BookOfWisdom {
                mode: mk_types::pending::EffectMode::Basic,
            },
            None,
        );
        let result = queue.drain(&mut state, 0);
        assert!(matches!(result, DrainResult::PendingSet));
        assert!(state.players[0].pending.has_active());
    }

    #[test]
    fn book_of_wisdom_no_eligible_cards_skipped() {
        for mode in [mk_types::pending::EffectMode::Basic, mk_types::pending::EffectMode::Powered] {
            let mut state = test_state();
            state.players[0].hand = vec![CardId::from(CARD_WOUND), CardId::from(CARD_FIREBALL)];
            let mut queue = EffectQueue::new();
            queue.push(CardEffect::BookOfWisdom { mode }, None);
            assert!(matches!(queue.drain(&mut state, 0), DrainResult::Complete));
            assert!(!state.players[0].pending.has_active());
        }
    }

    #[test]
    fn colored_hand_card_scopes_match_artifact_rules() {
        let hand = vec![
            CardId::from(CARD_MARCH),
            CardId::from(CARD_FIREBALL),
            CardId::from(CARD_WOUND),
            CardId::from(CARD_BOOK_OF_WISDOM),
        ];

        let action_cards = eligible_colored_hand_cards(
            &hand,
            Some(CARD_BOOK_OF_WISDOM),
            None,
            ColoredHandCardScope::ActionCards,
        );
        assert_eq!(action_cards.len(), 1);
        assert_eq!(hand[action_cards[0].0].as_str(), CARD_MARCH);

        let all_colored = eligible_colored_hand_cards(
            &hand,
            None,
            Some(0),
            ColoredHandCardScope::AllColored,
        );
        assert_eq!(all_colored, vec![(1, BasicManaColor::Red)]);
    }

    #[test]
    fn colored_card_offer_entries_preserve_indices_and_filter_uncolored_cards() {
        let offer = vec![
            CardId::from(CARD_FIREBALL),
            CardId::from(CARD_RUBY_RING),
            CardId::from(CARD_SNOWSTORM),
        ];

        let entries = colored_card_offer_entries(&offer, mk_data::cards::get_spell_color);

        assert_eq!(
            entries,
            vec![
                (0, CardId::from(CARD_FIREBALL), BasicManaColor::Red),
                (2, CardId::from(CARD_SNOWSTORM), BasicManaColor::Blue),
            ]
        );
    }

    #[test]
    fn eligible_action_hand_cards_excludes_spells_wounds_artifacts_and_unknown_cards() {
        let hand = vec![
            CardId::from(CARD_MARCH),
            CardId::from(CARD_AMBUSH),
            CardId::from(CARD_FIREBALL),
            CardId::from(CARD_WOUND),
            CardId::from(CARD_RUBY_RING),
            CardId::from(TEST_UNKNOWN_CARD_ID),
        ];

        let eligible_indices = eligible_action_hand_indices(&hand);

        assert_eq!(eligible_indices, vec![0, 1]);
    }

    #[test]
    fn colored_hand_card_selection_uses_requested_destination() {
        let mut player = test_player();
        player.hand = vec![CardId::from(CARD_MARCH), CardId::from(CARD_MARCH)];

        let (_, march_color) = select_colored_hand_card(
            &mut player,
            0,
            CARD_BOOK_OF_WISDOM,
            ColoredHandCardScope::ActionCards,
            HandCardDestination::Removed,
        )
        .expect("march is an eligible action card");
        assert_eq!(Some(march_color), mk_data::cards::get_card_color(CARD_MARCH));
        assert_eq!(player.removed_cards, vec![CardId::from(CARD_MARCH)]);
        assert!(player.discard.is_empty());

        let (_, discard_color) = select_colored_hand_card(
            &mut player,
            0,
            CARD_TOME_OF_ALL_SPELLS,
            ColoredHandCardScope::ActionCards,
            HandCardDestination::Discard,
        )
        .expect("march is an eligible action card");
        assert_eq!(Some(discard_color), mk_data::cards::get_card_color(CARD_MARCH));
        assert_eq!(player.discard, vec![CardId::from(CARD_MARCH)]);
        assert_eq!(player.hand.len(), 0);
    }

    #[test]
    fn resolvability_artifact_effects() {
        let mut state = test_state();
        // ReadyAllUnits: need spent units
        assert!(!is_resolvable(&state, 0, &CardEffect::ReadyAllUnits));
        state.players[0].units.push({ let mut u = crate::make_unit("u0", TEST_UNIT_ID, 1, false); u.state = UnitState::Spent; u });
        assert!(is_resolvable(&state, 0, &CardEffect::ReadyAllUnits));

        // HealAllUnits: need wounded units
        assert!(!is_resolvable(&state, 0, &CardEffect::HealAllUnits));
        state.players[0].units[0].wounded = true;
        assert!(is_resolvable(&state, 0, &CardEffect::HealAllUnits));

        // ActivateBannerProtection: always
        assert!(is_resolvable(&state, 0, &CardEffect::ActivateBannerProtection));

        // FamePerEnemyDefeated: need combat
        assert!(!is_resolvable(
            &state,
            0,
            &CardEffect::FamePerEnemyDefeated { amount: 1, exclude_summoned: false }
        ));
        state.combat = Some(Box::new(CombatState::default()));
        assert!(is_resolvable(
            &state,
            0,
            &CardEffect::FamePerEnemyDefeated { amount: 1, exclude_summoned: false }
        ));

        // RollDieForWound: always
        assert!(is_resolvable(&state, 0, &CardEffect::RollDieForWound { die_count: 1 }));

        // RollForCrystals: always
        assert!(is_resolvable(&state, 0, &CardEffect::RollForCrystals { die_count: 2 }));

        // MysteriousBox: requires available artifacts in artifact_deck (uninitialized or non-empty)
        state.decks.artifact_deck.clear();
        state.decks.artifact_deck_initialized = true;
        assert!(!is_resolvable(&state, 0, &CardEffect::MysteriousBox));
        state.decks.artifact_deck_initialized = false;
        let rng_before = state.rng;
        assert!(is_resolvable(&state, 0, &CardEffect::MysteriousBox));
        assert_eq!(state.rng, rng_before);
        assert!(state.decks.artifact_deck.is_empty());
        assert!(!state.decks.artifact_deck_initialized);
        state.decks.artifact_deck.push(CardId::from(CARD_RUBY_RING));
        state.decks.artifact_deck_initialized = true;
        assert!(is_resolvable(&state, 0, &CardEffect::MysteriousBox));
    }

    #[test]
    fn ready_unit_is_resolvable_with_spent_unit() {
        let mut state = test_state();
        assert!(!is_resolvable(&state, 0, &CardEffect::ReadyUnit { max_level: 3 }));
        state.players[0].units.push({ let mut u = crate::make_unit("u0", TEST_UNIT_ID, 2, false); u.state = UnitState::Spent; u });
        assert!(is_resolvable(&state, 0, &CardEffect::ReadyUnit { max_level: 3 }));
        // Level filter: spent level 2 unit is NOT resolvable for max_level 1
        assert!(!is_resolvable(&state, 0, &CardEffect::ReadyUnit { max_level: 1 }));
    }

    #[test]
    fn heal_unit_is_resolvable_with_wounded_unit() {
        let mut state = test_state();
        assert!(!is_resolvable(&state, 0, &CardEffect::HealUnit { max_level: 3 }));
        state.players[0].units.push(crate::make_unit("u0", TEST_UNIT_ID, 2, false));
        // Ready but not wounded → not resolvable
        assert!(!is_resolvable(&state, 0, &CardEffect::HealUnit { max_level: 3 }));
        state.players[0].units[0].wounded = true;
        assert!(is_resolvable(&state, 0, &CardEffect::HealUnit { max_level: 3 }));
        // Level filter: wounded level 2 unit is NOT resolvable for max_level 1
        assert!(!is_resolvable(&state, 0, &CardEffect::HealUnit { max_level: 1 }));
    }

    #[test]
    fn rejuvenate_choice_filters_ready_unit_when_no_spent_units() {
        // Simulates Rejuvenate basic: Choice of Heal 1, Draw 1, Green mana, ReadyUnit(2)
        // With no units, ReadyUnit should be filtered out → 3 options remain
        let mut state = test_state();
        state.players[0].hand.push(CardId::from(CARD_WOUND)); // so healing is useful
        let mut queue = EffectQueue::new();
        queue.push(
            CardEffect::Choice {
                options: vec![
                    CardEffect::GainHealing { amount: 1 },
                    CardEffect::DrawCards { count: 1 },
                    CardEffect::GainMana { color: ManaColor::Green, amount: 1 },
                    CardEffect::ReadyUnit { max_level: 2 },
                ],
            },
            None,
        );
        let result = queue.drain(&mut state, 0);
        match result {
            DrainResult::NeedsChoice { options, .. } => {
                assert_eq!(options.len(), 3, "ReadyUnit should be filtered out");
                assert!(!options.iter().any(|o| matches!(o, CardEffect::ReadyUnit { .. })));
            }
            _ => panic!("Expected NeedsChoice with 3 options, got {:?}", result),
        }
    }

    #[test]
    fn rejuvenate_choice_includes_ready_unit_when_spent_units_exist() {
        let mut state = test_state();
        state.players[0].hand.push(CardId::from(CARD_WOUND));
        state.players[0].units.push({ let mut u = crate::make_unit("u0", TEST_UNIT_ID, 1, false); u.state = UnitState::Spent; u }); // spent level 1
        let mut queue = EffectQueue::new();
        queue.push(
            CardEffect::Choice {
                options: vec![
                    CardEffect::GainHealing { amount: 1 },
                    CardEffect::DrawCards { count: 1 },
                    CardEffect::GainMana { color: ManaColor::Green, amount: 1 },
                    CardEffect::ReadyUnit { max_level: 2 },
                ],
            },
            None,
        );
        let result = queue.drain(&mut state, 0);
        match result {
            DrainResult::NeedsChoice { options, .. } => {
                assert_eq!(options.len(), 4, "ReadyUnit should be included");
            }
            _ => panic!("Expected NeedsChoice with 4 options"),
        }
    }

    // =========================================================================
    // Step 1: BowAttackTransformation tests
    // =========================================================================

    fn combat_state_with_bow() -> GameState {
        use mk_types::modifier::*;
        use mk_types::ids::ModifierId;
        let mut state = combat_state();
        let pid = state.players[0].id.clone();
        state.active_modifiers.push(ActiveModifier {
            id: ModifierId::from("bow_1"),
            source: ModifierSource::Card {
                card_id: CardId::from(CARD_BOW_OF_STARSDAWN),
                player_id: pid.clone(),
            },
            duration: ModifierDuration::Turn,
            scope: ModifierScope::SelfScope,
            effect: ModifierEffect::BowAttackTransformation,
            created_at_round: 1,
            created_by_player_id: pid,
        });
        state
    }

    #[test]
    fn bow_ranged_attack_presents_choice() {
        let mut state = combat_state_with_bow();
        let mut queue = EffectQueue::new();
        queue.push(
            CardEffect::GainAttack {
                amount: 3,
                combat_type: CombatType::Ranged,
                element: Element::Physical,
            },
            None,
        );
        let result = queue.drain(&mut state, 0);
        // Should present a choice: doubled ranged (6) or converted siege (3)
        match result {
            DrainResult::NeedsChoice { options, .. } => {
                assert_eq!(options.len(), 2);
                match &options[0] {
                    CardEffect::GainAttackBowResolved {
                        amount,
                        combat_type,
                        ..
                    } => {
                        assert_eq!(*amount, 6); // doubled
                        assert_eq!(*combat_type, CombatType::Ranged);
                    }
                    other => panic!("Expected GainAttackBowResolved, got {:?}", other),
                }
                match &options[1] {
                    CardEffect::GainAttackBowResolved {
                        amount,
                        combat_type,
                        ..
                    } => {
                        assert_eq!(*amount, 3); // converted
                        assert_eq!(*combat_type, CombatType::Siege);
                    }
                    other => panic!("Expected GainAttackBowResolved, got {:?}", other),
                }
            }
            other => panic!("Expected NeedsChoice, got {:?}", other),
        }
    }

    #[test]
    fn bow_siege_attack_presents_choice() {
        let mut state = combat_state_with_bow();
        let mut queue = EffectQueue::new();
        queue.push(
            CardEffect::GainAttack {
                amount: 4,
                combat_type: CombatType::Siege,
                element: Element::Fire,
            },
            None,
        );
        let result = queue.drain(&mut state, 0);
        match result {
            DrainResult::NeedsChoice { options, .. } => {
                assert_eq!(options.len(), 2);
                // opt0: unchanged siege (4)
                match &options[0] {
                    CardEffect::GainAttackBowResolved {
                        amount,
                        combat_type,
                        element,
                    } => {
                        assert_eq!(*amount, 4);
                        assert_eq!(*combat_type, CombatType::Siege);
                        assert_eq!(*element, Element::Fire);
                    }
                    other => panic!("Expected GainAttackBowResolved, got {:?}", other),
                }
                // opt1: doubled ranged (8)
                match &options[1] {
                    CardEffect::GainAttackBowResolved {
                        amount,
                        combat_type,
                        element,
                    } => {
                        assert_eq!(*amount, 8);
                        assert_eq!(*combat_type, CombatType::Ranged);
                        assert_eq!(*element, Element::Fire);
                    }
                    other => panic!("Expected GainAttackBowResolved, got {:?}", other),
                }
            }
            other => panic!("Expected NeedsChoice, got {:?}", other),
        }
    }

    #[test]
    fn bow_melee_attack_no_choice() {
        let mut state = combat_state_with_bow();
        let mut queue = EffectQueue::new();
        queue.push(
            CardEffect::GainAttack {
                amount: 5,
                combat_type: CombatType::Melee,
                element: Element::Physical,
            },
            None,
        );
        let result = queue.drain(&mut state, 0);
        assert!(matches!(result, DrainResult::Complete));
        assert_eq!(state.players[0].combat_accumulator.attack.normal, 5);
    }

    #[test]
    fn bow_no_modifier_ranged_passes_through() {
        let mut state = combat_state(); // no bow modifier
        let mut queue = EffectQueue::new();
        queue.push(
            CardEffect::GainAttack {
                amount: 3,
                combat_type: CombatType::Ranged,
                element: Element::Physical,
            },
            None,
        );
        let result = queue.drain(&mut state, 0);
        assert!(matches!(result, DrainResult::Complete));
        assert_eq!(state.players[0].combat_accumulator.attack.ranged, 3);
    }

    #[test]
    fn bow_resolved_writes_to_accumulator() {
        let mut state = combat_state_with_bow();
        let mut queue = EffectQueue::new();
        queue.push(
            CardEffect::GainAttackBowResolved {
                amount: 6,
                combat_type: CombatType::Ranged,
                element: Element::Ice,
            },
            None,
        );
        let result = queue.drain(&mut state, 0);
        assert!(matches!(result, DrainResult::Complete));
        assert_eq!(state.players[0].combat_accumulator.attack.ranged, 6);
    }

    #[test]
    fn bow_not_active_during_block_phase() {
        let mut state = combat_state_with_bow();
        state.combat.as_mut().unwrap().phase = CombatPhase::Block;
        let mut queue = EffectQueue::new();
        queue.push(
            CardEffect::GainAttack {
                amount: 3,
                combat_type: CombatType::Ranged,
                element: Element::Physical,
            },
            None,
        );
        let result = queue.drain(&mut state, 0);
        // Should pass through without choice since not RangedSiege or Attack phase
        assert!(matches!(result, DrainResult::Complete));
        assert_eq!(state.players[0].combat_accumulator.attack.ranged, 3);
    }

    #[test]
    fn bow_active_during_attack_phase_for_ranged_and_siege() {
        let mut state = combat_state_with_bow();
        state.combat.as_mut().unwrap().phase = CombatPhase::Attack;

        let mut ranged_q = EffectQueue::new();
        ranged_q.push(
            CardEffect::GainAttack {
                amount: 3,
                combat_type: CombatType::Ranged,
                element: Element::Ice,
            },
            None,
        );
        match ranged_q.drain(&mut state, 0) {
            DrainResult::NeedsChoice { options, .. } => {
                assert_eq!(options.len(), 2);
                assert!(matches!(
                    options[0],
                    CardEffect::GainAttackBowResolved {
                        amount: 6,
                        combat_type: CombatType::Ranged,
                        element: Element::Ice,
                    }
                ));
                assert!(matches!(
                    options[1],
                    CardEffect::GainAttackBowResolved {
                        amount: 3,
                        combat_type: CombatType::Siege,
                        element: Element::Ice,
                    }
                ));
            }
            other => panic!("Expected NeedsChoice for Ranged in Attack phase, got {other:?}"),
        }

        let mut siege_q = EffectQueue::new();
        siege_q.push(
            CardEffect::GainAttack {
                amount: 4,
                combat_type: CombatType::Siege,
                element: Element::Fire,
            },
            None,
        );
        match siege_q.drain(&mut state, 0) {
            DrainResult::NeedsChoice { options, .. } => {
                assert_eq!(options.len(), 2);
                assert!(matches!(
                    options[0],
                    CardEffect::GainAttackBowResolved {
                        amount: 4,
                        combat_type: CombatType::Siege,
                        element: Element::Fire,
                    }
                ));
                assert!(matches!(
                    options[1],
                    CardEffect::GainAttackBowResolved {
                        amount: 8,
                        combat_type: CombatType::Ranged,
                        element: Element::Fire,
                    }
                ));
            }
            other => panic!("Expected NeedsChoice for Siege in Attack phase, got {other:?}"),
        }
    }

    #[test]
    fn sword_and_bow_powered_use_turn_duration() {
        let sword = mk_data::cards::get_card(CARD_SWORD_OF_JUSTICE).unwrap();
        match &sword.powered_effect {
            CardEffect::Compound { effects } => {
                let durations: Vec<_> = effects
                    .iter()
                    .filter_map(|e| match e {
                        CardEffect::ApplyModifier { effect, duration, .. } => {
                            Some((effect, *duration))
                        }
                        _ => None,
                    })
                    .collect();
                assert_eq!(durations.len(), 2);
                assert!(matches!(
                    durations[0],
                    (ModifierEffect::DoublePhysicalAttacks, ModifierDuration::Turn)
                ));
                assert!(matches!(
                    durations[1],
                    (ModifierEffect::RemovePhysicalResistance, ModifierDuration::Turn)
                ));
            }
            other => panic!("Expected Sword powered Compound, got {other:?}"),
        }

        let bow = mk_data::cards::get_card(CARD_BOW_OF_STARSDAWN).unwrap();
        assert!(matches!(
            bow.powered_effect,
            CardEffect::ApplyModifier {
                effect: ModifierEffect::BowAttackTransformation,
                duration: ModifierDuration::Turn,
                ..
            }
        ));
    }

    // =========================================================================
    // Golden Grail — healing hook tests
    // =========================================================================

    #[test]
    fn golden_grail_fame_tracking_awards_fame_on_heal() {
        use mk_types::modifier::*;
        use mk_types::ids::ModifierId;

        let mut state = test_state();
        let pid = state.players[0].id.clone();

        // Add 3 wounds to hand
        state.players[0].hand.push(CardId::from(CARD_WOUND));
        state.players[0].hand.push(CardId::from(CARD_WOUND));
        state.players[0].hand.push(CardId::from(CARD_WOUND));

        // Add GoldenGrailFameTracking modifier (e.g. from basic play: heal 2, track 2)
        state.active_modifiers.push(ActiveModifier {
            id: ModifierId::from("gg_fame"),
            source: ModifierSource::Card {
                card_id: CardId::from(CARD_GOLDEN_GRAIL),
                player_id: pid.clone(),
            },
            duration: ModifierDuration::Turn,
            scope: ModifierScope::SelfScope,
            effect: ModifierEffect::GoldenGrailFameTracking {
                remaining_healing_points: 2,
            },
            created_at_round: 1,
            created_by_player_id: pid,
        });

        let initial_fame = state.players[0].fame;

        // Heal 2 wounds
        let mut queue = EffectQueue::new();
        queue.push(CardEffect::GainHealing { amount: 2 }, None);
        queue.drain(&mut state, 0);

        // 2 wounds healed → +2 fame from tracker
        assert_eq!(state.players[0].fame, initial_fame + 2);
        // Tracker should be consumed (removed) since 2 remaining - 2 healed = 0
        assert!(!state.active_modifiers.iter().any(|m|
            matches!(&m.effect, ModifierEffect::GoldenGrailFameTracking { .. })
        ));
    }

    #[test]
    fn golden_grail_fame_tracking_partial_consumption() {
        use mk_types::modifier::*;
        use mk_types::ids::ModifierId;

        let mut state = test_state();
        let pid = state.players[0].id.clone();

        // Add 1 wound
        state.players[0].hand.push(CardId::from(CARD_WOUND));

        state.active_modifiers.push(ActiveModifier {
            id: ModifierId::from("gg_partial"),
            source: ModifierSource::Card {
                card_id: CardId::from(CARD_GOLDEN_GRAIL),
                player_id: pid.clone(),
            },
            duration: ModifierDuration::Turn,
            scope: ModifierScope::SelfScope,
            effect: ModifierEffect::GoldenGrailFameTracking {
                remaining_healing_points: 3,
            },
            created_at_round: 1,
            created_by_player_id: pid,
        });

        let initial_fame = state.players[0].fame;

        // Heal 1 (only 1 wound available)
        let mut queue = EffectQueue::new();
        queue.push(CardEffect::GainHealing { amount: 3 }, None);
        queue.drain(&mut state, 0);

        // Only 1 wound healed → +1 fame
        assert_eq!(state.players[0].fame, initial_fame + 1);
        // Tracker remaining: 3 - 1 = 2 (still active)
        let remaining = state.active_modifiers.iter().find_map(|m| {
            if let ModifierEffect::GoldenGrailFameTracking { remaining_healing_points } = &m.effect {
                Some(*remaining_healing_points)
            } else {
                None
            }
        });
        assert_eq!(remaining, Some(2));
    }

    #[test]
    fn golden_grail_fame_tracking_no_wounds_no_fame() {
        use mk_types::modifier::*;
        use mk_types::ids::ModifierId;

        let mut state = test_state();
        let pid = state.players[0].id.clone();

        // No wounds in hand
        state.players[0].hand.clear();

        state.active_modifiers.push(ActiveModifier {
            id: ModifierId::from("gg_nw"),
            source: ModifierSource::Card {
                card_id: CardId::from(CARD_GOLDEN_GRAIL),
                player_id: pid.clone(),
            },
            duration: ModifierDuration::Turn,
            scope: ModifierScope::SelfScope,
            effect: ModifierEffect::GoldenGrailFameTracking {
                remaining_healing_points: 2,
            },
            created_at_round: 1,
            created_by_player_id: pid,
        });

        let initial_fame = state.players[0].fame;

        let mut queue = EffectQueue::new();
        queue.push(CardEffect::GainHealing { amount: 2 }, None);
        queue.drain(&mut state, 0);

        // No wounds healed → no fame
        assert_eq!(state.players[0].fame, initial_fame);
        // Tracker still intact
        assert!(state.active_modifiers.iter().any(|m|
            matches!(&m.effect, ModifierEffect::GoldenGrailFameTracking { .. })
        ));
    }

    #[test]
    fn golden_grail_fame_tracking_scoped_to_owner_player() {
        let mut state = crate::setup::create_two_player_game(42, Hero::Arythea, Hero::Tovak);
        let p0_id = state.players[0].id.clone();
        state.players[0].hand.push(CardId::from(CARD_WOUND));
        state.players[1].hand.push(CardId::from(CARD_WOUND));

        state.active_modifiers.push(ActiveModifier {
            id: mk_types::ids::ModifierId::from("gg_p0_only"),
            source: ModifierSource::Card {
                card_id: CardId::from(CARD_GOLDEN_GRAIL),
                player_id: p0_id.clone(),
            },
            duration: ModifierDuration::Turn,
            scope: ModifierScope::SelfScope,
            effect: ModifierEffect::GoldenGrailFameTracking {
                remaining_healing_points: 2,
            },
            created_at_round: 1,
            created_by_player_id: p0_id,
        });

        let p0_initial_fame = state.players[0].fame;
        let p1_initial_fame = state.players[1].fame;

        // Player 1 healing must not gain Fame or consume player 0's tracker.
        let mut q1 = EffectQueue::new();
        q1.push(CardEffect::GainHealing { amount: 1 }, None);
        q1.drain(&mut state, 1);

        assert!(!state.players[1].hand.iter().any(|c| c.as_str() == CARD_WOUND));
        assert_eq!(state.players[1].wounds_healed_from_hand_this_turn, 1);
        assert_eq!(state.players[1].fame, p1_initial_fame);
        let remaining_after_p1 = state.active_modifiers.iter().find_map(|m| {
            if let ModifierEffect::GoldenGrailFameTracking { remaining_healing_points } = &m.effect {
                Some(*remaining_healing_points)
            } else {
                None
            }
        });
        assert_eq!(remaining_after_p1, Some(2));

        // Player 0 healing consumes 1 point from their own tracker and awards +1 Fame.
        let mut q0 = EffectQueue::new();
        q0.push(CardEffect::GainHealing { amount: 1 }, None);
        q0.drain(&mut state, 0);

        assert_eq!(state.players[0].fame, p0_initial_fame + 1);
        let remaining_after_p0 = state.active_modifiers.iter().find_map(|m| {
            if let ModifierEffect::GoldenGrailFameTracking { remaining_healing_points } = &m.effect {
                Some(*remaining_healing_points)
            } else {
                None
            }
        });
        assert_eq!(remaining_after_p0, Some(1));
    }

    #[test]
    fn golden_grail_fame_tracking_drains_stacked_owner_trackers_preserving_opponent() {
        let mut state = crate::setup::create_two_player_game(42, Hero::Arythea, Hero::Tovak);
        let p0_id = state.players[0].id.clone();
        let p1_id = state.players[1].id.clone();

        state.players[0].hand.extend([
            CardId::from(CARD_WOUND),
            CardId::from(CARD_WOUND),
            CardId::from(CARD_WOUND),
        ]);

        let push_tracker = |state: &mut GameState, id: &str, owner: &PlayerId, remaining: u32| {
            state.active_modifiers.push(ActiveModifier {
                id: mk_types::ids::ModifierId::from(id),
                source: ModifierSource::Card {
                    card_id: CardId::from(CARD_GOLDEN_GRAIL),
                    player_id: owner.clone(),
                },
                duration: ModifierDuration::Turn,
                scope: ModifierScope::SelfScope,
                effect: ModifierEffect::GoldenGrailFameTracking {
                    remaining_healing_points: remaining,
                },
                created_at_round: 1,
                created_by_player_id: owner.clone(),
            });
        };

        push_tracker(&mut state, "gg_p0_first", &p0_id, 1);
        push_tracker(&mut state, "gg_p1_other", &p1_id, 2);
        push_tracker(&mut state, "gg_p0_second", &p0_id, 2);

        let initial_fame = state.players[0].fame;
        let tracker_remaining = |state: &GameState, id: &str| {
            state.active_modifiers.iter().find_map(|m| {
                if m.id.as_str() == id {
                    match &m.effect {
                        ModifierEffect::GoldenGrailFameTracking { remaining_healing_points } => {
                            Some(*remaining_healing_points)
                        }
                        _ => None,
                    }
                } else {
                    None
                }
            })
        };

        // Healing 2 drains gg_p0_first (1) and 1 from gg_p0_second, leaving gg_p1_other untouched.
        let mut q1 = EffectQueue::new();
        q1.push(CardEffect::GainHealing { amount: 2 }, None);
        q1.drain(&mut state, 0);

        assert_eq!(state.players[0].wounds_healed_from_hand_this_turn, 2);
        assert_eq!(
            state.players[0].hand.iter().filter(|c| c.as_str() == CARD_WOUND).count(),
            1
        );
        assert_eq!(state.players[0].fame, initial_fame + 2);
        assert_eq!(tracker_remaining(&state, "gg_p0_first"), None);
        assert_eq!(tracker_remaining(&state, "gg_p0_second"), Some(1));
        assert_eq!(tracker_remaining(&state, "gg_p1_other"), Some(2));

        // Healing the 3rd wound exhausts gg_p0_second while still preserving gg_p1_other.
        let mut q2 = EffectQueue::new();
        q2.push(CardEffect::GainHealing { amount: 1 }, None);
        q2.drain(&mut state, 0);

        assert_eq!(state.players[0].wounds_healed_from_hand_this_turn, 3);
        assert!(!state.players[0].hand.iter().any(|c| c.as_str() == CARD_WOUND));
        assert_eq!(state.players[0].fame, initial_fame + 3);
        assert_eq!(tracker_remaining(&state, "gg_p0_first"), None);
        assert_eq!(tracker_remaining(&state, "gg_p0_second"), None);
        assert_eq!(tracker_remaining(&state, "gg_p1_other"), Some(2));
    }

    #[test]
    fn golden_grail_draw_on_heal_draws_cards() {
        use mk_types::modifier::*;
        use mk_types::ids::ModifierId;

        let mut state = test_state();
        let pid = state.players[0].id.clone();

        // Add 2 wounds to hand
        state.players[0].hand.push(CardId::from(CARD_WOUND));
        state.players[0].hand.push(CardId::from(CARD_WOUND));
        // Add cards to deck so draw doesn't fail
        state.players[0].deck.push(CardId::from(CARD_MARCH));
        state.players[0].deck.push(CardId::from(CARD_RAGE));

        // Add GoldenGrailDrawOnHeal modifier (from powered play)
        state.active_modifiers.push(ActiveModifier {
            id: ModifierId::from("gg_draw"),
            source: ModifierSource::Card {
                card_id: CardId::from(CARD_GOLDEN_GRAIL),
                player_id: pid.clone(),
            },
            duration: ModifierDuration::Turn,
            scope: ModifierScope::SelfScope,
            effect: ModifierEffect::GoldenGrailDrawOnHeal,
            created_at_round: 1,
            created_by_player_id: pid,
        });

        let initial_hand_size = state.players[0].hand.len();
        let initial_deck_size = state.players[0].deck.len();

        let mut queue = EffectQueue::new();
        queue.push(CardEffect::GainHealing { amount: 2 }, None);
        queue.drain(&mut state, 0);

        // 2 wounds removed, 2 cards drawn → net hand size change: -2 + 2 = 0
        assert_eq!(state.players[0].hand.len(), initial_hand_size);
        // Deck decreased by 2 (cards drawn into hand)
        assert_eq!(state.players[0].deck.len(), initial_deck_size - 2);
    }

    #[test]
    fn golden_grail_draw_on_heal_no_draw_without_wounds() {
        use mk_types::modifier::*;
        use mk_types::ids::ModifierId;

        let mut state = test_state();
        let pid = state.players[0].id.clone();

        // No wounds in hand
        state.players[0].hand.clear();
        state.players[0].deck.push(CardId::from(CARD_MARCH));

        state.active_modifiers.push(ActiveModifier {
            id: ModifierId::from("gg_d2"),
            source: ModifierSource::Card {
                card_id: CardId::from(CARD_GOLDEN_GRAIL),
                player_id: pid.clone(),
            },
            duration: ModifierDuration::Turn,
            scope: ModifierScope::SelfScope,
            effect: ModifierEffect::GoldenGrailDrawOnHeal,
            created_at_round: 1,
            created_by_player_id: pid,
        });

        let initial_deck_size = state.players[0].deck.len();

        let mut queue = EffectQueue::new();
        queue.push(CardEffect::GainHealing { amount: 3 }, None);
        queue.drain(&mut state, 0);

        // No wounds healed → no draw triggered
        assert_eq!(state.players[0].deck.len(), initial_deck_size);
    }

    #[test]
    fn golden_grail_fame_and_draw_together() {
        use mk_types::modifier::*;
        use mk_types::ids::ModifierId;

        let mut state = test_state();
        let pid = state.players[0].id.clone();

        // 2 wounds + 2 deck cards
        state.players[0].hand.push(CardId::from(CARD_WOUND));
        state.players[0].hand.push(CardId::from(CARD_WOUND));
        state.players[0].deck.push(CardId::from(CARD_MARCH));
        state.players[0].deck.push(CardId::from(CARD_RAGE));

        // Both modifiers active
        state.active_modifiers.push(ActiveModifier {
            id: ModifierId::from("gg_f"),
            source: ModifierSource::Card {
                card_id: CardId::from(CARD_GOLDEN_GRAIL),
                player_id: pid.clone(),
            },
            duration: ModifierDuration::Turn,
            scope: ModifierScope::SelfScope,
            effect: ModifierEffect::GoldenGrailFameTracking {
                remaining_healing_points: 5,
            },
            created_at_round: 1,
            created_by_player_id: pid.clone(),
        });
        state.active_modifiers.push(ActiveModifier {
            id: ModifierId::from("gg_doh"),
            source: ModifierSource::Card {
                card_id: CardId::from(CARD_GOLDEN_GRAIL),
                player_id: pid.clone(),
            },
            duration: ModifierDuration::Turn,
            scope: ModifierScope::SelfScope,
            effect: ModifierEffect::GoldenGrailDrawOnHeal,
            created_at_round: 1,
            created_by_player_id: pid,
        });

        let initial_fame = state.players[0].fame;

        let mut queue = EffectQueue::new();
        queue.push(CardEffect::GainHealing { amount: 2 }, None);
        queue.drain(&mut state, 0);

        // Fame: +2, Draw: 2 cards from deck
        assert_eq!(state.players[0].fame, initial_fame + 2);
        // test_player starts with 3 deck cards + 2 we added = 5; draw 2 = 3 remaining
        assert_eq!(state.players[0].deck.len(), 3);
    }

    // =========================================================================
    // Cross-system: Golden Grail compound healing interactions
    // =========================================================================

    #[test]
    fn golden_grail_compound_two_heals_shares_tracking() {
        use mk_types::modifier::*;
        use mk_types::ids::ModifierId;

        let mut state = test_state();
        let pid = state.players[0].id.clone();

        // Add 4 wounds to hand
        for _ in 0..4 {
            state.players[0].hand.push(CardId::from(CARD_WOUND));
        }

        // Fame tracking: remaining=3
        state.active_modifiers.push(ActiveModifier {
            id: ModifierId::from("gg_compound"),
            source: ModifierSource::Card {
                card_id: CardId::from(CARD_GOLDEN_GRAIL),
                player_id: pid.clone(),
            },
            duration: ModifierDuration::Turn,
            scope: ModifierScope::SelfScope,
            effect: ModifierEffect::GoldenGrailFameTracking {
                remaining_healing_points: 3,
            },
            created_at_round: 1,
            created_by_player_id: pid,
        });

        let initial_fame = state.players[0].fame;

        // Compound with two GainHealing sub-effects
        let mut queue = EffectQueue::new();
        queue.push(
            CardEffect::Compound {
                effects: vec![
                    CardEffect::GainHealing { amount: 2 },
                    CardEffect::GainHealing { amount: 2 },
                ],
            },
            None,
        );
        queue.drain(&mut state, 0);

        // First heal: 2 wounds healed → 2 fame (remaining: 3→1)
        // Second heal: 2 wounds healed → 1 fame (remaining: 1→0, modifier removed)
        // Total: 3 fame, 4 wounds healed
        assert_eq!(state.players[0].fame, initial_fame + 3);
        // Tracker should be fully consumed
        assert!(
            !state.active_modifiers.iter().any(|m|
                matches!(&m.effect, ModifierEffect::GoldenGrailFameTracking { .. })
            ),
            "Fame tracker should be removed after exhaustion"
        );
    }

    #[test]
    fn golden_grail_draw_decomposes_correctly_inside_compound() {
        use mk_types::modifier::*;
        use mk_types::ids::ModifierId;

        let mut state = test_state();
        let pid = state.players[0].id.clone();

        // 1 wound in hand, cards in deck for draw
        state.players[0].hand.push(CardId::from(CARD_WOUND));
        state.players[0].deck.push(CardId::from("extra_card"));

        // GoldenGrailDrawOnHeal active
        state.active_modifiers.push(ActiveModifier {
            id: ModifierId::from("gg_draw_compound"),
            source: ModifierSource::Card {
                card_id: CardId::from(CARD_GOLDEN_GRAIL),
                player_id: pid.clone(),
            },
            duration: ModifierDuration::Turn,
            scope: ModifierScope::SelfScope,
            effect: ModifierEffect::GoldenGrailDrawOnHeal,
            created_at_round: 1,
            created_by_player_id: pid,
        });

        // Enter combat so GainAttack resolves
        let tokens = vec![mk_types::ids::EnemyTokenId::from(format_enemy_token_id(ENEMY_PROWLERS, 1))];
        crate::combat::execute_enter_combat(
            &mut state, 0, &tokens, false, None, Default::default(),
        ).unwrap();

        let initial_deck = state.players[0].deck.len();

        // Compound: heal 1, then gain attack 3
        let mut queue = EffectQueue::new();
        queue.push(
            CardEffect::Compound {
                effects: vec![
                    CardEffect::GainHealing { amount: 1 },
                    CardEffect::GainAttack {
                        amount: 3,
                        combat_type: CombatType::Melee,
                        element: Element::Physical,
                    },
                ],
            },
            None,
        );
        queue.drain(&mut state, 0);

        // Draw decomposed from healing: deck decreased by 1
        assert_eq!(state.players[0].deck.len(), initial_deck - 1);
        // GainAttack still resolved: 3 melee attack in accumulator
        assert_eq!(state.players[0].combat_accumulator.attack.normal, 3);
    }

    #[test]
    fn golden_grail_fame_tracker_exhausted_and_removed() {
        use mk_types::modifier::*;
        use mk_types::ids::ModifierId;

        let mut state = test_state();
        let pid = state.players[0].id.clone();

        // 3 wounds in hand
        for _ in 0..3 {
            state.players[0].hand.push(CardId::from(CARD_WOUND));
        }

        // Fame tracking: remaining=1 (will exhaust after 1 heal point)
        state.active_modifiers.push(ActiveModifier {
            id: ModifierId::from("gg_exhaust"),
            source: ModifierSource::Card {
                card_id: CardId::from(CARD_GOLDEN_GRAIL),
                player_id: pid.clone(),
            },
            duration: ModifierDuration::Turn,
            scope: ModifierScope::SelfScope,
            effect: ModifierEffect::GoldenGrailFameTracking {
                remaining_healing_points: 1,
            },
            created_at_round: 1,
            created_by_player_id: pid,
        });

        let initial_fame = state.players[0].fame;

        let mut queue = EffectQueue::new();
        queue.push(CardEffect::GainHealing { amount: 3 }, None);
        queue.drain(&mut state, 0);

        // 3 wounds healed, but only 1 fame (tracker had remaining=1)
        assert_eq!(state.players[0].fame, initial_fame + 1);
        // Modifier should be removed
        assert!(
            !state.active_modifiers.iter().any(|m|
                matches!(&m.effect, ModifierEffect::GoldenGrailFameTracking { .. })
            ),
            "Exhausted fame tracker should be removed"
        );
        // All 3 wounds still healed despite tracker exhaustion
        let wounds_in_hand = state.players[0].hand.iter()
            .filter(|c| c.as_str() == CARD_WOUND)
            .count();
        assert_eq!(wounds_in_hand, 0, "All 3 wounds should be healed");
    }

    // =========================================================================
    // Endless Mana / Ring fame tests
    // =========================================================================

    #[test]
    fn ring_fame_at_end_turn_counts_matching_color_spells() {
        // Test the ring fame bonus logic directly.
        // When a ring's EndlessMana modifier is active and spells of matching color
        // were cast, the player gets fame per spell at end of turn.
        // This is tested in end_turn.rs, but we verify the modifier structure here.
        use mk_types::modifier::*;
        use mk_types::ids::ModifierId;

        let mut state = test_state();
        let pid = state.players[0].id.clone();

        // Sapphire ring: blue + black endless mana
        state.active_modifiers.push(ActiveModifier {
            id: ModifierId::from("sapphire"),
            source: ModifierSource::Card {
                card_id: CardId::from(CARD_SAPPHIRE_RING),
                player_id: pid.clone(),
            },
            duration: ModifierDuration::Turn,
            scope: ModifierScope::SelfScope,
            effect: ModifierEffect::EndlessMana {
                colors: vec![ManaColor::Blue, ManaColor::Black],
            },
            created_at_round: 1,
            created_by_player_id: pid,
        });

        // Verify the modifier is correctly formed
        let m = &state.active_modifiers[0];
        if let ModifierEffect::EndlessMana { colors } = &m.effect {
            assert!(colors.contains(&ManaColor::Blue));
            assert!(colors.contains(&ManaColor::Black));
            assert_eq!(colors.len(), 2);
        } else {
            panic!("Expected EndlessMana modifier");
        }
    }

    #[test]
    fn endless_mana_modifier_player_scoped() {
        // EndlessMana modifier should only apply to the player who owns it.
        use mk_types::modifier::*;
        use mk_types::ids::ModifierId;

        let mut state = test_state();
        let pid = state.players[0].id.clone();

        state.active_modifiers.push(ActiveModifier {
            id: ModifierId::from("ring_r"),
            source: ModifierSource::Card {
                card_id: CardId::from(CARD_RUBY_RING),
                player_id: pid.clone(),
            },
            duration: ModifierDuration::Turn,
            scope: ModifierScope::SelfScope,
            effect: ModifierEffect::EndlessMana {
                colors: vec![ManaColor::Red, ManaColor::Black],
            },
            created_at_round: 1,
            created_by_player_id: pid.clone(),
        });

        // Modifier belongs to pid ("p1")
        assert_eq!(state.active_modifiers[0].created_by_player_id, pid);
        // A second player would not match
        let other_pid = PlayerId::from("p2");
        assert_ne!(state.active_modifiers[0].created_by_player_id, other_pid);
    }

    #[test]
    fn multiple_ring_modifiers_stack_colors() {
        // Multiple EndlessMana modifiers provide union of all colors.
        use mk_types::modifier::*;
        use mk_types::ids::ModifierId;

        let mut state = test_state();
        let pid = state.players[0].id.clone();

        // Ruby ring: Red + Black
        state.active_modifiers.push(ActiveModifier {
            id: ModifierId::from("ruby"),
            source: ModifierSource::Card {
                card_id: CardId::from(CARD_RUBY_RING),
                player_id: pid.clone(),
            },
            duration: ModifierDuration::Turn,
            scope: ModifierScope::SelfScope,
            effect: ModifierEffect::EndlessMana {
                colors: vec![ManaColor::Red, ManaColor::Black],
            },
            created_at_round: 1,
            created_by_player_id: pid.clone(),
        });

        // Sapphire ring: Blue + Black
        state.active_modifiers.push(ActiveModifier {
            id: ModifierId::from("sapphire"),
            source: ModifierSource::Card {
                card_id: CardId::from(CARD_SAPPHIRE_RING),
                player_id: pid.clone(),
            },
            duration: ModifierDuration::Turn,
            scope: ModifierScope::SelfScope,
            effect: ModifierEffect::EndlessMana {
                colors: vec![ManaColor::Blue, ManaColor::Black],
            },
            created_at_round: 1,
            created_by_player_id: pid,
        });

        // Collect all endless mana colors
        let all_colors: Vec<ManaColor> = state.active_modifiers.iter().flat_map(|m| {
            if let ModifierEffect::EndlessMana { colors } = &m.effect {
                colors.clone()
            } else {
                vec![]
            }
        }).collect();

        assert!(all_colors.contains(&ManaColor::Red));
        assert!(all_colors.contains(&ManaColor::Blue));
        assert!(all_colors.contains(&ManaColor::Black));
        // Deduplicated set has 3 unique colors
        let mut unique: Vec<ManaColor> = all_colors.clone();
        unique.sort_by_key(|c| *c as u8);
        unique.dedup();
        assert_eq!(unique.len(), 3);
    }

    #[test]
    fn gain_healing_removes_wounds_from_hand() {
        let mut state = test_state();
        state.players[0].hand = vec![
            CardId::from(CARD_MARCH),
            CardId::from(CARD_WOUND),
            CardId::from(CARD_WOUND),
            CardId::from(CARD_RAGE),
        ];

        let mut queue = EffectQueue::new();
        queue.push(CardEffect::GainHealing { amount: 1 }, None);
        queue.drain(&mut state, 0);

        // 1 wound removed, 3 cards remain
        assert_eq!(state.players[0].hand.len(), 3);
        let wound_count = state.players[0].hand.iter().filter(|c| c.as_str() == CARD_WOUND).count();
        assert_eq!(wound_count, 1); // 1 wound left (had 2, removed 1)
    }

    #[test]
    fn gain_healing_excess_goes_to_healing_points() {
        let mut state = test_state();
        state.players[0].hand = vec![CardId::from(CARD_WOUND)];

        let mut queue = EffectQueue::new();
        queue.push(CardEffect::GainHealing { amount: 3 }, None);
        queue.drain(&mut state, 0);

        // 1 wound removed, 2 excess → healing points
        assert!(state.players[0].hand.is_empty());
        assert_eq!(state.players[0].healing_points, 2);
    }

    #[test]
    fn gain_healing_tracks_wounds_healed_from_hand() {
        let mut state = test_state();
        state.players[0].hand = vec![
            CardId::from(CARD_WOUND),
            CardId::from(CARD_WOUND),
        ];

        let mut queue = EffectQueue::new();
        queue.push(CardEffect::GainHealing { amount: 2 }, None);
        queue.drain(&mut state, 0);

        assert_eq!(state.players[0].wounds_healed_from_hand_this_turn, 2);
    }

    #[test]
    fn call_to_arms_eligibility_matches_resolvability_and_choice() {
        let mut state = test_state();
        state.offers.units = vec![
            UnitId::from(UNIT_MAGIC_FAMILIARS),
            UnitId::from(TEST_CALL_TO_ARMS_UNIT_ID),
        ];

        assert!(is_resolvable(&state, 0, &CardEffect::CallToArms));
        let mut queue = EffectQueue::new();
        queue.push(CardEffect::CallToArms, None);
        match queue.drain(&mut state, 0) {
            DrainResult::NeedsChoice { options, resolution, .. } => {
                assert_eq!(options.len(), 1);
                assert!(matches!(
                    resolution,
                    ChoiceResolution::CallToArmsUnitSelect { eligible_unit_indices }
                        if eligible_unit_indices == vec![1]
                ));
            }
            other => panic!("Expected Call to Arms choice, got {:?}", other),
        }

        let mut restricted_only = test_state();
        restricted_only.offers.units = vec![UnitId::from(UNIT_MAGIC_FAMILIARS)];
        assert!(!is_resolvable(&restricted_only, 0, &CardEffect::CallToArms));

        // Attack/Block-only units have nothing usable outside combat.
        let mut combat_only = test_state();
        combat_only.offers.units = vec![UnitId::from(TEST_COMBAT_ONLY_UNIT_ID)];
        assert!(!is_resolvable(&combat_only, 0, &CardEffect::CallToArms));
    }

    #[test]
    fn call_to_arms_is_not_resolvable_during_assign_damage() {
        // Shocktroops' Weaken targets an enemy in any combat phase, so only the
        // Assign Damage gate keeps it from being borrowed there.
        let mut state = test_state();
        state.offers.units = vec![UnitId::from(TEST_ANY_PHASE_UNIT_ID)];
        state.combat = Some(Box::new(CombatState {
            phase: CombatPhase::Block,
            enemies: vec![make_combat_enemy("enemy_0", ENEMY_PROWLERS, false)],
            ..CombatState::default()
        }));
        assert!(is_resolvable(&state, 0, &CardEffect::CallToArms));

        state.combat.as_mut().unwrap().phase = CombatPhase::AssignDamage;
        assert!(!is_resolvable(&state, 0, &CardEffect::CallToArms));
    }

    #[test]
    fn card_select_enemy_only_targets_enemies_the_player_faces() {
        // Cooperative assault: p1 faces only enemy_0, so a card's enemy
        // selection auto-resolves on it instead of offering enemy_1 too.
        let mut state = test_state();
        state.combat = Some(Box::new(CombatState {
            enemies: vec![
                make_combat_enemy("enemy_0", ENEMY_PROWLERS, false),
                make_combat_enemy("enemy_1", ENEMY_PROWLERS, false),
            ],
            enemy_assignments: Some(std::collections::BTreeMap::from([(
                "p1".to_string(),
                vec!["enemy_0".to_string()],
            )])),
            ..CombatState::default()
        }));

        let mut queue = EffectQueue::new();
        queue.push(
            CardEffect::SelectCombatEnemy {
                template: mk_types::pending::SelectEnemyTemplate {
                    skip_attack: true,
                    ..mk_types::pending::SelectEnemyTemplate::new()
                },
            },
            None,
        );
        assert!(matches!(queue.drain(&mut state, 0), DrainResult::Complete));
        assert!(!state.players[0].pending.has_active());
        assert!(state.active_modifiers.iter().any(|m| matches!(
            &m.scope,
            mk_types::modifier::ModifierScope::OneEnemy { enemy_id } if enemy_id == "enemy_0"
        )));
    }

    #[test]
    fn free_recruit_eligibility_matches_resolvability() {
        let mut state = test_state();
        state.offers.units = vec![UnitId::from(TEST_FREE_RECRUIT_UNIT_ID)];
        assert!(is_resolvable(&state, 0, &CardEffect::FreeRecruit));

        // Fill the 1 available level-1 command slot with a disbandable unit -> still resolvable (disband-first)
        state.players[0].units.push(crate::make_unit("u0", TEST_UNIT_ID, 1, false));
        assert!(is_resolvable(&state, 0, &CardEffect::FreeRecruit));

        // If the only unit is bound to Bonds of Loyalty, it cannot be disbanded -> unresolvable
        state.players[0].bonds_of_loyalty_unit_instance_id =
            Some(mk_types::ids::UnitInstanceId::from("u0"));
        assert!(!is_resolvable(&state, 0, &CardEffect::FreeRecruit));

        state.players[0].bonds_of_loyalty_unit_instance_id = None;
        state.players[0].units.clear();
        state.offers.units = vec![UnitId::from(UNIT_MAGIC_FAMILIARS)];
        assert!(!is_resolvable(&state, 0, &CardEffect::FreeRecruit));

        state.offers.units = vec![UnitId::from(mk_data::units::UNIT_DELPHANA_MASTERS)];
        assert!(!is_resolvable(&state, 0, &CardEffect::FreeRecruit));
    }

    #[test]
    fn free_recruit_auto_resolves_one_eligible_unit() {
        let mut state = test_state();
        state.offers.units = vec![UnitId::from(TEST_FREE_RECRUIT_UNIT_ID)];

        let mut queue = EffectQueue::new();
        queue.push(CardEffect::FreeRecruit, None);
        assert!(matches!(queue.drain(&mut state, 0), DrainResult::Complete));
        assert_eq!(state.players[0].units.len(), 1);
        assert!(state.offers.units.is_empty());
    }

    #[test]
    fn free_recruit_presents_choice_for_multiple_eligible_units() {
        let mut state = test_state();
        state.offers.units = vec![
            UnitId::from(TEST_FREE_RECRUIT_UNIT_ID),
            UnitId::from(TEST_FREE_RECRUIT_UNIT_ID),
        ];

        let mut queue = EffectQueue::new();
        queue.push(CardEffect::FreeRecruit, None);
        match queue.drain(&mut state, 0) {
            DrainResult::NeedsChoice { options, resolution, .. } => {
                assert_eq!(options.len(), 2);
                assert!(matches!(
                    resolution,
                    ChoiceResolution::FreeRecruitTarget { eligible_unit_indices }
                        if eligible_unit_indices == vec![0, 1]
                ));
            }
            other => panic!("Expected Free Recruit choice, got {:?}", other),
        }
    }

    #[test]
    fn issue_1210_draw_one_card_draws_from_top_of_deck() {
        let mut state = test_state();
        state.players[0].hand.clear();
        state.players[0].deck = vec![CardId::from("top_card"), CardId::from("bottom_card")];

        assert!(super::utils::draw_one_card(&mut state.players[0]));
        assert_eq!(
            state.players[0].hand,
            vec![CardId::from("top_card")],
            "draw_one_card must draw from index 0 (top of deck)"
        );
    }

    #[test]
    fn issue_1210_blood_of_ancients_single_mana_multi_aa_presents_choice() {
        let mut state = test_state();
        state.offers.advanced_actions = vec![
            CardId::from(CARD_BLOOD_RAGE),   // Red
            CardId::from(CARD_INTIMIDATE),   // Red
        ];
        state.players[0].pure_mana.clear();
        state.players[0].crystals = Crystals {
            red: 1,
            blue: 0,
            green: 0,
            white: 0,
        };

        let mut queue = EffectQueue::new();
        queue.push(CardEffect::BloodOfAncientsBasic, None);
        match queue.drain(&mut state, 0) {
            DrainResult::NeedsChoice {
                options,
                resolution,
                ..
            } => {
                assert_eq!(options.len(), 2);
                assert!(matches!(
                    resolution,
                    ChoiceResolution::BloodBasicAaSelect {
                        color: BasicManaColor::Red
                    }
                ));
            }
            other => panic!(
                "Expected BloodBasicAaSelect choice for 1 mana option + 2 matching AAs, got {:?}",
                other
            ),
        }
    }

    #[test]
    fn issue_1210_has_cumbersome_enemy_checks_granted_ability_modifier() {
        let mut state = test_state();
        let enemy = make_combat_enemy("enemy_0", ENEMY_PROWLERS, false);
        state.combat = Some(Box::new(CombatState {
            phase: CombatPhase::Block,
            enemies: vec![enemy],
            ..CombatState::default()
        }));
        state.active_modifiers.push(ActiveModifier {
            id: mk_types::ids::ModifierId::from("m_cumb"),
            source: ModifierSource::Skill {
                skill_id: mk_types::ids::SkillId::from(SKILL_BRAEVALAR_NATURES_VENGEANCE),
                player_id: state.players[0].id.clone(),
            },
            duration: ModifierDuration::Combat,
            scope: ModifierScope::OneEnemy {
                enemy_id: "enemy_0".to_string(),
            },
            effect: ModifierEffect::GrantEnemyAbility {
                ability: EnemyAbilityType::Cumbersome,
            },
            created_at_round: 1,
            created_by_player_id: state.players[0].id.clone(),
        });

        let mut queue = EffectQueue::new();
        queue.push(
            CardEffect::Choice {
                options: vec![
                    CardEffect::GainMove { amount: 2 },
                    CardEffect::GainBlock {
                        amount: 2,
                        element: Element::Physical,
                    },
                ],
            },
            None,
        );
        match queue.drain(&mut state, 0) {
            DrainResult::NeedsChoice { options, .. } => {
                assert_eq!(
                    options.len(),
                    2,
                    "GainMove must remain usable in Block phase when enemy has granted Cumbersome"
                );
            }
            other => panic!(
                "Expected NeedsChoice with both GainMove and GainBlock, got {:?}",
                other
            ),
        }
    }

    #[test]
    fn bow_transformed_attack_respects_altem_mages_coldfire_and_siege_modifiers() {
        const MOD_CF: &str = "altem_cf";
        const MOD_SIEGE: &str = "altem_siege";

        let mut state = combat_state_with_bow();
        let pid = state.players[0].id.clone();
        for (mod_id, effect) in [
            (MOD_CF, ModifierEffect::TransformAttacksColdFire),
            (MOD_SIEGE, ModifierEffect::AddSiegeToAttacks),
        ] {
            state.active_modifiers.push(ActiveModifier {
                id: mk_types::ids::ModifierId::from(mod_id),
                source: ModifierSource::Card {
                    card_id: CardId::from(UNIT_ALTEM_MAGES),
                    player_id: pid.clone(),
                },
                duration: ModifierDuration::Combat,
                scope: ModifierScope::SelfScope,
                effect,
                created_at_round: 1,
                created_by_player_id: pid.clone(),
            });
        }

        let mut queue = EffectQueue::new();
        queue.push(
            CardEffect::GainAttack {
                amount: 3,
                combat_type: CombatType::Ranged,
                element: Element::Physical,
            },
            None,
        );
        let DrainResult::NeedsChoice {
            options,
            continuation,
            resolution,
        } = queue.drain(&mut state, 0)
        else {
            panic!("Expected Bow transformation choice");
        };
        state.players[0].pending.active = Some(ActivePending::Choice(PendingChoice {
            card_id: Some(CardId::from(CARD_BOW_OF_STARSDAWN)),
            skill_id: None,
            unit_instance_id: None,
            options,
            continuation: continuation
                .into_iter()
                .map(|q| mk_types::pending::ContinuationEntry {
                    effect: q.effect,
                    source_card_id: q.source_card_id,
                })
                .collect(),
            movement_bonus_applied: false,
            resolution,
        }));

        // Option 0: doubled ranged 6; TransformAttacksColdFire -> ColdFire; AddSiegeToAttacks -> routed directly to siege.
        resolve_pending_choice(&mut state, 0, 0).unwrap();
        let atk = &state.players[0].combat_accumulator.attack;
        assert_eq!(atk.ranged, 0);
        assert_eq!(atk.ranged_elements.cold_fire, 0);
        assert_eq!(atk.ranged_elements.physical, 0);
        assert_eq!(atk.siege, 6);
        assert_eq!(atk.siege_elements.cold_fire, 6);
        assert_eq!(atk.siege_elements.physical, 0);
    }

    #[test]
    fn call_to_arms_parks_continuation_behind_unit_ability_choice_and_select_enemy() {
        let trailing = mk_types::pending::ContinuationEntry {
            effect: CardEffect::GainMove { amount: 2 },
            source_card_id: None,
        };

        // 1. UnitAbilityChoice (Altem Mages ColdFire ability 1) parks continuation on PendingQueue.
        let mut state_uac = test_state();
        state_uac.offers.units = vec![UnitId::from(UNIT_ALTEM_MAGES)];
        state_uac.combat = Some(Box::new(CombatState {
            phase: CombatPhase::Attack,
            enemies: vec![make_combat_enemy(TEST_ENEMY_INSTANCE_0, ENEMY_PROWLERS, false)],
            ..CombatState::default()
        }));
        let choice_uac = PendingChoice {
            card_id: None,
            skill_id: None,
            unit_instance_id: None,
            options: vec![CardEffect::Noop],
            continuation: vec![trailing.clone()],
            movement_bonus_applied: false,
            resolution: ChoiceResolution::CallToArmsAbilitySelect {
                unit_id: UnitId::from(UNIT_ALTEM_MAGES),
                ability_indices: vec![1],
            },
        };
        super::call_to_arms::resolve_choice(&mut state_uac, 0, 0, choice_uac, None).unwrap();
        assert!(matches!(
            state_uac.players[0].pending.active,
            Some(ActivePending::UnitAbilityChoice { .. })
        ));
        assert_eq!(state_uac.players[0].pending.continuation.len(), 1);
        assert!(matches!(
            state_uac.players[0].pending.continuation[0].effect,
            CardEffect::GainMove { amount: 2 }
        ));

        // 2. SelectCombatEnemy (Shocktroops Weaken ability 1 with 2 enemies) parks continuation on SelectCombatEnemy.
        let mut state_sce = test_state();
        state_sce.offers.units = vec![UnitId::from(UNIT_SHOCKTROOPS)];
        state_sce.combat = Some(Box::new(CombatState {
            phase: CombatPhase::Block,
            enemies: vec![
                make_combat_enemy(TEST_ENEMY_INSTANCE_0, ENEMY_PROWLERS, false),
                make_combat_enemy(TEST_ENEMY_INSTANCE_1, ENEMY_PROWLERS, false),
            ],
            ..CombatState::default()
        }));
        let choice_sce = PendingChoice {
            card_id: None,
            skill_id: None,
            unit_instance_id: None,
            options: vec![CardEffect::Noop],
            continuation: vec![trailing],
            movement_bonus_applied: false,
            resolution: ChoiceResolution::CallToArmsAbilitySelect {
                unit_id: UnitId::from(UNIT_SHOCKTROOPS),
                ability_indices: vec![1],
            },
        };
        super::call_to_arms::resolve_choice(&mut state_sce, 0, 0, choice_sce, None).unwrap();
        match &state_sce.players[0].pending.active {
            Some(ActivePending::SelectCombatEnemy { continuation, .. }) => {
                assert_eq!(continuation.len(), 1);
                assert!(matches!(
                    continuation[0].effect,
                    CardEffect::GainMove { amount: 2 }
                ));
            }
            other => panic!("Expected SelectCombatEnemy pending, got {:?}", other),
        }
    }

    #[test]
    fn call_to_arms_unit_select_with_no_borrowable_ability_errors_without_resuming_continuation() {
        let mut state = test_state();
        state.offers.units = vec![UnitId::from(TEST_COMBAT_ONLY_UNIT_ID)];
        state.players[0].move_points = 0;
        state.players[0].pending.active = Some(ActivePending::Choice(PendingChoice {
            card_id: None,
            skill_id: None,
            unit_instance_id: None,
            options: vec![CardEffect::Noop],
            continuation: vec![mk_types::pending::ContinuationEntry {
                effect: CardEffect::GainMove { amount: 2 },
                source_card_id: None,
            }],
            movement_bonus_applied: false,
            resolution: ChoiceResolution::CallToArmsUnitSelect {
                eligible_unit_indices: vec![0],
            },
        }));

        let err = resolve_pending_choice(&mut state, 0, 0).unwrap_err();
        assert_eq!(
            err,
            ResolveChoiceError::InternalError(format!(
                "Call to Arms: offered unit '{TEST_COMBAT_ONLY_UNIT_ID}' has no borrowable ability"
            ))
        );
        assert_eq!(
            state.players[0].move_points, 0,
            "broken invariant must not silently resume continuation"
        );
    }

    #[test]
    fn call_to_arms_ability_select_enforces_bounds_and_mana_invariants_in_execution() {
        use mk_data::units::UNIT_GUARDIAN_GOLEMS;

        let mut state = test_state();
        state.offers.units = vec![
            UnitId::from(UNIT_ALTEM_MAGES),
            UnitId::from(UNIT_GUARDIAN_GOLEMS),
        ];
        state.combat = Some(Box::new(CombatState {
            phase: CombatPhase::Attack,
            enemies: vec![make_combat_enemy(TEST_ENEMY_INSTANCE_0, ENEMY_PROWLERS, false)],
            ..CombatState::default()
        }));
        state.source.dice.clear();
        state.players[0].pure_mana.clear();

        // Out-of-bounds ability_index in CallToArmsAbilitySelect returns InvalidChoiceIndex.
        let oob_choice = PendingChoice {
            card_id: None,
            skill_id: None,
            unit_instance_id: None,
            options: vec![CardEffect::Noop],
            continuation: Vec::new(),
            movement_bonus_applied: false,
            resolution: ChoiceResolution::CallToArmsAbilitySelect {
                unit_id: UnitId::from(UNIT_ALTEM_MAGES),
                ability_indices: vec![99],
            },
        };
        assert_eq!(
            super::call_to_arms::resolve_choice(&mut state, 0, 0, oob_choice, None).unwrap_err(),
            ResolveChoiceError::InvalidChoiceIndex
        );

        // Unpayable Altem Mages black-mana modifier fails through execute_unit_ability.
        let black_mana_choice = PendingChoice {
            card_id: None,
            skill_id: None,
            unit_instance_id: None,
            options: vec![CardEffect::Noop],
            continuation: Vec::new(),
            movement_bonus_applied: false,
            resolution: ChoiceResolution::CallToArmsAbilitySelect {
                unit_id: UnitId::from(UNIT_ALTEM_MAGES),
                ability_indices: vec![2],
            },
        };
        assert_eq!(
            super::call_to_arms::resolve_choice(&mut state, 0, 0, black_mana_choice, None)
                .unwrap_err(),
            ResolveChoiceError::InternalError(
                "Call to Arms: InternalError(\"AltemMagesAttackModifier: no black mana available\")"
                    .to_string()
            )
        );

        // Unpayable mana-costed slot (Guardian Golems Block 4 Fire, Red mana) fails through execute_unit_ability.
        let costed_choice = PendingChoice {
            card_id: None,
            skill_id: None,
            unit_instance_id: None,
            options: vec![CardEffect::Noop],
            continuation: Vec::new(),
            movement_bonus_applied: false,
            resolution: ChoiceResolution::CallToArmsAbilitySelect {
                unit_id: UnitId::from(UNIT_GUARDIAN_GOLEMS),
                ability_indices: vec![2],
            },
        };
        assert_eq!(
            super::call_to_arms::resolve_choice(&mut state, 0, 0, costed_choice, None).unwrap_err(),
            ResolveChoiceError::InternalError(
                "Call to Arms: InternalError(\"ActivateUnit: cannot afford mana cost Red\")"
                    .to_string()
            )
        );

        // Artificial phase mismatch for AttackOrBlockWoundSelf fails through execute_unit_ability.
        use mk_data::units::UNIT_UTEM_SWORDSMEN;
        state.combat.as_mut().unwrap().phase = CombatPhase::RangedSiege;
        let phase_mismatch_choice = PendingChoice {
            card_id: None,
            skill_id: None,
            unit_instance_id: None,
            options: vec![CardEffect::Noop],
            continuation: Vec::new(),
            movement_bonus_applied: false,
            resolution: ChoiceResolution::CallToArmsAbilitySelect {
                unit_id: UnitId::from(UNIT_UTEM_SWORDSMEN),
                ability_indices: vec![2],
            },
        };
        assert_eq!(
            super::call_to_arms::resolve_choice(&mut state, 0, 0, phase_mismatch_choice, None)
                .unwrap_err(),
            ResolveChoiceError::InternalError(
                "Call to Arms: InternalError(\"ActivateUnit: AttackOrBlockWoundSelf not usable in phase Some(RangedSiege)\")"
                    .to_string()
            )
        );
    }

    #[test]
    fn borrowed_unit_execute_unit_ability_returns_internal_error_without_black_mana() {
        const BORROWED_UNIT_ID: &str = "call_to_arms_test_unit";

        let mut state = test_state();
        state.combat = Some(Box::new(CombatState {
            phase: CombatPhase::Attack,
            enemies: vec![make_combat_enemy(TEST_ENEMY_INSTANCE_0, ENEMY_PROWLERS, false)],
            ..CombatState::default()
        }));
        state.source.dice.clear();
        state.players[0].pure_mana.clear();

        let borrowed_id = UnitInstanceId::from(BORROWED_UNIT_ID);
        let slot = &mk_data::units::get_unit(UNIT_ALTEM_MAGES).unwrap().abilities[2];
        let err = crate::unit_abilities::execute_unit_ability(
            &mut state,
            0,
            crate::unit_abilities::UnitAbilityActor {
                instance_id: &borrowed_id,
                unit_idx: None,
                unit_id: UNIT_ALTEM_MAGES,
            },
            slot,
            None,
        )
        .unwrap_err();
        assert_eq!(
            format!("{err:?}"),
            "InternalError(\"AltemMagesAttackModifier: no black mana available\")"
        );
    }

    fn make_test_pvp_combat(
        p0: PlayerId,
        p1: PlayerId,
        phase: PvpCombatPhase,
        sub_phase: PvpSubPhase,
    ) -> Box<PvpCombatState> {
        Box::new(PvpCombatState {
            aggressor_id: p0.clone(),
            aggressor_idx: 0,
            defender_id: p1.clone(),
            defender_idx: 1,
            combat_hex_coord: HexCoord::new(0, 0),
            aggressor_origin: None,
            is_at_fortified_site: false,
            phase,
            sub_phase,
            current_attacker_id: Some(p0),
            defender_attendance: Some(PvpDefenderAttendance::Full),
            consecutive_passes: 0,
            pre_attendance_plunder_checked: true,
            pending_attack: None,
            swiftness_removed: false,
            current_attack_unit_ids: vec![],
            current_attack_unit_pools: Default::default(),
            current_block_unit_ids: vec![],
            current_attack_mana_spent: 0,
            last_block_reduced_to_zero_by: None,
            blocked_units_by_player: Default::default(),
            blocked_enemy_counts_by_player: Default::default(),
            possessed_attacks: Default::default(),
            deferred_melee_attacks: Default::default(),
            wounds_to_hand_by_player: Default::default(),
            non_enemy_wounds_to_hand_pre_attack: Default::default(),
        })
    }

    #[test]
    fn banner_of_fortitude_powered_heals_without_readying() {
        let mut state = test_state();
        let mut unit = crate::make_unit("u0", TEST_UNIT_ID, 1, true);
        unit.state = UnitState::Spent;
        unit.apply_poison_wound();
        let unit_iid = unit.instance_id.clone();
        state.players[0].units.push(unit);

        let def = mk_data::cards::get_artifact_card(CARD_BANNER_OF_FORTITUDE).unwrap();
        let mut queue = EffectQueue::new();
        queue.push(def.powered_effect, None);
        let result = queue.drain(&mut state, 0);
        assert!(matches!(result, DrainResult::Complete));
        assert_eq!(state.players[0].units[0].wound_count(), 0);
        assert!(!state.players[0].units[0].wounded);
        assert!(!state.players[0].units[0].poisoned);
        assert_eq!(state.players[0].units[0].state, UnitState::Spent);
        assert!(state.players[0].units_healed_this_turn.contains(&unit_iid));
    }

    #[test]
    fn ready_all_units_and_heal_all_units_blocked_in_pve_and_pvp_combat() {
        let pve_phases = [
            CombatPhase::RangedSiege,
            CombatPhase::Block,
            CombatPhase::AssignDamage,
            CombatPhase::Attack,
        ];
        for phase in pve_phases {
            let mut state = test_state();
            let mut unit = crate::make_unit("u0", TEST_UNIT_ID, 1, true);
            unit.state = UnitState::Spent;
            unit.apply_poison_wound();
            state.players[0].units.push(unit);
            state.combat = Some(Box::new(CombatState {
                phase,
                enemies: vec![make_combat_enemy(TEST_ENEMY_INSTANCE_0, ENEMY_PROWLERS, false)],
                ..CombatState::default()
            }));

            assert!(
                !is_resolvable(&state, 0, &CardEffect::ReadyAllUnits),
                "ReadyAllUnits must be unresolvable in PvE {phase:?}"
            );
            assert!(
                !is_resolvable(&state, 0, &CardEffect::HealAllUnits),
                "HealAllUnits must be unresolvable in PvE {phase:?}"
            );

            let fame_before = state.players[0].fame;
            let mut queue = EffectQueue::new();
            queue.push(CardEffect::ReadyAllUnits, None);
            queue.push(CardEffect::HealAllUnits, None);
            queue.push(CardEffect::GainFame { amount: 1 }, None);
            assert!(matches!(queue.drain(&mut state, 0), DrainResult::Complete));
            assert_eq!(state.players[0].fame, fame_before + 1);
            assert_eq!(state.players[0].units[0].state, UnitState::Spent);
            assert_eq!(state.players[0].units[0].wound_count(), 2);
            assert!(state.players[0].units_healed_this_turn.is_empty());

            assert!(matches!(
                super::artifacts::apply_ready_all_units(&mut state, 0),
                ResolveResult::Skipped
            ));
            assert!(matches!(
                super::artifacts::apply_heal_all_units(&mut state, 0),
                ResolveResult::Skipped
            ));
            assert_eq!(state.players[0].units[0].state, UnitState::Spent);
            assert_eq!(state.players[0].units[0].wound_count(), 2);
            assert!(state.players[0].units_healed_this_turn.is_empty());
        }

        let pvp_phases = [
            (PvpCombatPhase::RangedSiege, PvpSubPhase::Attack),
            (PvpCombatPhase::RangedSiege, PvpSubPhase::Block),
            (PvpCombatPhase::RangedSiege, PvpSubPhase::AssignDamage),
            (PvpCombatPhase::Melee, PvpSubPhase::Attack),
            (PvpCombatPhase::Melee, PvpSubPhase::Block),
            (PvpCombatPhase::Melee, PvpSubPhase::AssignDamage),
        ];
        for (phase, sub_phase) in pvp_phases {
            let mut state = test_state();
            let mut unit = crate::make_unit("u0", TEST_UNIT_ID, 1, true);
            unit.state = UnitState::Spent;
            unit.apply_poison_wound();
            state.players[0].units.push(unit);
            let p0 = state.players[0].id.clone();
            let p1 = PlayerId::from("player_1");
            state.pvp_combat = Some(make_test_pvp_combat(p0, p1, phase, sub_phase));

            assert!(
                !is_resolvable(&state, 0, &CardEffect::ReadyAllUnits),
                "ReadyAllUnits must be unresolvable in PvP {phase:?}/{sub_phase:?}"
            );
            assert!(
                !is_resolvable(&state, 0, &CardEffect::HealAllUnits),
                "HealAllUnits must be unresolvable in PvP {phase:?}/{sub_phase:?}"
            );

            let fame_before = state.players[0].fame;
            let mut queue = EffectQueue::new();
            queue.push(CardEffect::ReadyAllUnits, None);
            queue.push(CardEffect::HealAllUnits, None);
            queue.push(CardEffect::GainFame { amount: 1 }, None);
            assert!(matches!(queue.drain(&mut state, 0), DrainResult::Complete));
            assert_eq!(state.players[0].fame, fame_before + 1);
            assert_eq!(state.players[0].units[0].state, UnitState::Spent);
            assert_eq!(state.players[0].units[0].wound_count(), 2);
            assert!(state.players[0].units_healed_this_turn.is_empty());

            assert!(matches!(
                super::artifacts::apply_ready_all_units(&mut state, 0),
                ResolveResult::Skipped
            ));
            assert!(matches!(
                super::artifacts::apply_heal_all_units(&mut state, 0),
                ResolveResult::Skipped
            ));
            assert_eq!(state.players[0].units[0].state, UnitState::Spent);
            assert_eq!(state.players[0].units[0].wound_count(), 2);
            assert!(state.players[0].units_healed_this_turn.is_empty());
        }
    }

    #[test]
    fn flame_wave_pve_scaling_and_phase_option_pruning() {
        use crate::action_pipeline::apply_legal_action;
        use crate::legal_actions::enumerate_legal_actions_with_undo;
        use crate::undo::UndoStack;
        use mk_types::legal_action::LegalAction;
        use mk_types::pending::ActivePending;

        let make_state = |enemy_count: usize, phase: CombatPhase| {
            let mut state = test_state();
            state.time_of_day = TimeOfDay::Night;
            state.round_phase = RoundPhase::PlayerTurns;
            state.source.dice.clear();
            state.players[0].hand = vec![CardId::from(CARD_FLAME_WALL)];
            state.players[0].pure_mana.push(make_mana_token(ManaColor::Red));
            state.players[0].pure_mana.push(make_mana_token(ManaColor::Black));
            let enemies = (0..enemy_count)
                .map(|i| {
                    let instance = format!("enemy_{i}");
                    make_combat_enemy(&instance, ENEMY_PROWLERS, false)
                })
                .collect();
            state.combat = Some(Box::new(CombatState {
                phase,
                enemies,
                ..CombatState::default()
            }));
            state
        };

        // RangedSiege: Flame Wave is dominated (matches basic Flame Wall).
        let rs_state = make_state(2, CombatPhase::RangedSiege);
        let rs_undo = UndoStack::new();
        let rs_actions = enumerate_legal_actions_with_undo(&rs_state, 0, &rs_undo);
        assert!(
            !rs_actions.actions.iter().any(|a| matches!(
                a,
                LegalAction::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_FLAME_WALL
            )),
            "Flame Wave must be dominated in RangedSiege"
        );

        // PvE 1, 2, 3 live enemies -> Attack (7, 9, 11) and Block (9, 11, 13).
        for n in 1..=3usize {
            let expected_attack = 5 + 2 * n as u32;
            let expected_block = 7 + 2 * n as u32;

            // Attack phase: PlayCardPowered is enumerated; choice options show scaled values; only index 0 is legal.
            let mut atk_state = make_state(n, CombatPhase::Attack);
            let mut atk_undo = UndoStack::new();
            let atk_play_actions = enumerate_legal_actions_with_undo(&atk_state, 0, &atk_undo);
            assert!(
                atk_play_actions.actions.iter().any(|a| matches!(
                    a,
                    LegalAction::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_FLAME_WALL
                )),
                "Flame Wave PlayCardPowered must be legal in Attack phase for n={n}"
            );
            let epoch = atk_state.action_epoch;
            apply_legal_action(
                &mut atk_state,
                &mut atk_undo,
                0,
                &LegalAction::PlayCardPowered {
                    hand_index: 0,
                    card_id: CardId::from(CARD_FLAME_WALL),
                    mana_color: Some(BasicManaColor::Red),
                },
                epoch,
            )
            .unwrap();
            match atk_state.players[0].pending.active.as_ref() {
                Some(ActivePending::Choice(choice)) => {
                    assert!(matches!(
                        choice.options.as_slice(),
                        [
                            CardEffect::GainAttack {
                                amount,
                                combat_type: CombatType::Melee,
                                element: Element::Fire,
                            },
                            CardEffect::GainBlock {
                                amount: blk,
                                element: Element::Fire,
                            },
                        ] if *amount == expected_attack && *blk == expected_block
                    ));
                }
                other => panic!("Expected scaled Choice in Attack for n={n}, got {other:?}"),
            }
            let atk_choices: Vec<usize> =
                enumerate_legal_actions_with_undo(&atk_state, 0, &atk_undo)
                    .actions
                    .into_iter()
                    .filter_map(|a| match a {
                        LegalAction::ResolveChoice { choice_index } => Some(choice_index),
                        _ => None,
                    })
                    .collect();
            assert_eq!(atk_choices, vec![0], "Attack phase must offer only Fire Attack");
            let epoch = atk_state.action_epoch;
            apply_legal_action(
                &mut atk_state,
                &mut atk_undo,
                0,
                &LegalAction::ResolveChoice { choice_index: 0 },
                epoch,
            )
            .unwrap();
            assert_eq!(
                atk_state.players[0].combat_accumulator.attack.normal_elements.fire,
                expected_attack
            );

            // Block phase: PlayCardPowered is enumerated; choice options show scaled values; only index 1 is legal.
            let mut blk_state = make_state(n, CombatPhase::Block);
            let mut blk_undo = UndoStack::new();
            let blk_play_actions = enumerate_legal_actions_with_undo(&blk_state, 0, &blk_undo);
            assert!(
                blk_play_actions.actions.iter().any(|a| matches!(
                    a,
                    LegalAction::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_FLAME_WALL
                )),
                "Flame Wave PlayCardPowered must be legal in Block phase for n={n}"
            );
            let epoch = blk_state.action_epoch;
            apply_legal_action(
                &mut blk_state,
                &mut blk_undo,
                0,
                &LegalAction::PlayCardPowered {
                    hand_index: 0,
                    card_id: CardId::from(CARD_FLAME_WALL),
                    mana_color: Some(BasicManaColor::Red),
                },
                epoch,
            )
            .unwrap();
            match blk_state.players[0].pending.active.as_ref() {
                Some(ActivePending::Choice(choice)) => {
                    assert!(matches!(
                        choice.options.as_slice(),
                        [
                            CardEffect::GainAttack {
                                amount,
                                combat_type: CombatType::Melee,
                                element: Element::Fire,
                            },
                            CardEffect::GainBlock {
                                amount: blk,
                                element: Element::Fire,
                            },
                        ] if *amount == expected_attack && *blk == expected_block
                    ));
                }
                other => panic!("Expected scaled Choice in Block for n={n}, got {other:?}"),
            }
            let blk_choices: Vec<usize> =
                enumerate_legal_actions_with_undo(&blk_state, 0, &blk_undo)
                    .actions
                    .into_iter()
                    .filter_map(|a| match a {
                        LegalAction::ResolveChoice { choice_index } => Some(choice_index),
                        _ => None,
                    })
                    .collect();
            assert_eq!(blk_choices, vec![1], "Block phase must offer only Fire Block");
            let epoch = blk_state.action_epoch;
            apply_legal_action(
                &mut blk_state,
                &mut blk_undo,
                0,
                &LegalAction::ResolveChoice { choice_index: 1 },
                epoch,
            )
            .unwrap();
            assert_eq!(blk_state.players[0].combat_accumulator.block, expected_block);
            assert_eq!(
                blk_state.players[0].combat_accumulator.block_elements.fire,
                expected_block
            );
        }
    }

    #[test]
    fn flame_wave_excludes_defeated_summoned_and_unassigned_enemies() {
        let powered = mk_data::cards::get_card(CARD_FLAME_WALL)
            .unwrap()
            .powered_effect;

        // 4 entries: 2 live, 1 defeated, 1 summoned -> N = 2 -> Fire Attack 9 / Fire Block 11.
        // (Also distinguishes scaling from the old hardcoded 7/9 values.)
        let mut state = test_state();
        let mut summoned = make_combat_enemy("enemy_3", ENEMY_PROWLERS, false);
        summoned.summoned_by_instance_id = Some(CombatInstanceId::from(TEST_ENEMY_INSTANCE_0));
        state.combat = Some(Box::new(CombatState {
            phase: CombatPhase::Attack,
            enemies: vec![
                make_combat_enemy(TEST_ENEMY_INSTANCE_0, ENEMY_PROWLERS, false),
                make_combat_enemy(TEST_ENEMY_INSTANCE_1, ENEMY_PROWLERS, false),
                make_combat_enemy("enemy_2", ENEMY_PROWLERS, true),
                summoned,
            ],
            ..CombatState::default()
        }));
        let mut queue = EffectQueue::new();
        queue.push(powered.clone(), Some(CardId::from(CARD_FLAME_WALL)));
        let DrainResult::NeedsChoice { options, .. } = queue.drain(&mut state, 0) else {
            panic!("Expected NeedsChoice for Flame Wave with defeated and summoned enemies");
        };
        assert!(matches!(
            options.as_slice(),
            [
                CardEffect::GainAttack { amount: 9, combat_type: CombatType::Melee, element: Element::Fire },
                CardEffect::GainBlock { amount: 11, element: Element::Fire },
            ]
        ));

        // 3 entries: 1 live, 1 defeated, 1 summoned -> N = 1 -> Fire Attack 7 / Fire Block 9.
        let mut one_live_state = test_state();
        let mut summoned_one = make_combat_enemy("enemy_2", ENEMY_PROWLERS, false);
        summoned_one.summoned_by_instance_id = Some(CombatInstanceId::from(TEST_ENEMY_INSTANCE_0));
        one_live_state.combat = Some(Box::new(CombatState {
            phase: CombatPhase::Attack,
            enemies: vec![
                make_combat_enemy(TEST_ENEMY_INSTANCE_0, ENEMY_PROWLERS, false),
                make_combat_enemy(TEST_ENEMY_INSTANCE_1, ENEMY_PROWLERS, true),
                summoned_one,
            ],
            ..CombatState::default()
        }));
        let mut one_live_queue = EffectQueue::new();
        one_live_queue.push(powered.clone(), Some(CardId::from(CARD_FLAME_WALL)));
        let DrainResult::NeedsChoice { options, .. } = one_live_queue.drain(&mut one_live_state, 0) else {
            panic!("Expected NeedsChoice for Flame Wave with 1 live enemy");
        };
        assert!(matches!(
            options.as_slice(),
            [
                CardEffect::GainAttack { amount: 7, combat_type: CombatType::Melee, element: Element::Fire },
                CardEffect::GainBlock { amount: 9, element: Element::Fire },
            ]
        ));

        // Cooperative Assault: 3 live enemies, 2 assigned to p1 and 1 to p2 -> N = 2 -> 9 / 11.
        let mut coop_state = test_state();
        coop_state.combat = Some(Box::new(CombatState {
            phase: CombatPhase::Block,
            enemies: vec![
                make_combat_enemy(TEST_ENEMY_INSTANCE_0, ENEMY_PROWLERS, false),
                make_combat_enemy(TEST_ENEMY_INSTANCE_1, ENEMY_PROWLERS, false),
                make_combat_enemy("enemy_2", ENEMY_PROWLERS, false),
            ],
            enemy_assignments: Some(std::collections::BTreeMap::from([
                (
                    "p1".to_string(),
                    vec![TEST_ENEMY_INSTANCE_0.to_string(), TEST_ENEMY_INSTANCE_1.to_string()],
                ),
                ("p2".to_string(), vec!["enemy_2".to_string()]),
            ])),
            ..CombatState::default()
        }));
        let mut coop_queue = EffectQueue::new();
        coop_queue.push(powered, Some(CardId::from(CARD_FLAME_WALL)));
        let DrainResult::NeedsChoice { options, .. } = coop_queue.drain(&mut coop_state, 0) else {
            panic!("Expected NeedsChoice for Flame Wave in Cooperative Assault");
        };
        assert!(matches!(
            options.as_slice(),
            [
                CardEffect::GainAttack { amount: 9, combat_type: CombatType::Melee, element: Element::Fire },
                CardEffect::GainBlock { amount: 11, element: Element::Fire },
            ]
        ));
    }

    #[test]
    fn discard_for_crystal_ring_artifact_offers_four_colors() {
        for ring_id in [
            CARD_RUBY_RING,
            CARD_SAPPHIRE_RING,
            CARD_DIAMOND_RING,
            CARD_EMERALD_RING,
        ] {
            let mut state = test_state();
            state.players[0].hand = vec![CardId::from(ring_id)];
            let mut queue = EffectQueue::new();
            queue.push(CardEffect::DiscardForCrystal { optional: false }, None);

            match queue.drain(&mut state, 0) {
                DrainResult::NeedsChoice { options, .. } => {
                    assert!(
                        matches!(
                            options.as_slice(),
                            [
                                CardEffect::GainCrystal { color: Some(BasicManaColor::Red) },
                                CardEffect::GainCrystal { color: Some(BasicManaColor::Blue) },
                                CardEffect::GainCrystal { color: Some(BasicManaColor::Green) },
                                CardEffect::GainCrystal { color: Some(BasicManaColor::White) },
                            ]
                        ),
                        "Expected 4-color crystal choice for {ring_id}"
                    );
                }
                other => panic!("Expected 4-color crystal choice for {ring_id}, got {other:?}"),
            }
            assert_eq!(state.players[0].discard, vec![CardId::from(ring_id)]);
            assert!(state.players[0].flags.contains(PlayerFlags::DISCARDED_CARD_THIS_TURN));
            assert_eq!(state.players[0].crystals.red, 0);
            assert_eq!(state.players[0].crystals.blue, 0);
            assert_eq!(state.players[0].crystals.green, 0);
            assert_eq!(state.players[0].crystals.white, 0);
        }
    }

    #[test]
    fn discard_for_crystal_multi_card_ring_artifact_offers_four_colors_and_non_artifact_is_fixed() {
        // Multi-card choice: discarding Ruby Ring opens 4-color crystal choice; pick Blue -> Blue crystal.
        let mut state = test_state();
        state.players[0].hand = vec![CardId::from(CARD_RUBY_RING), CardId::from(CARD_MARCH)];
        let mut queue = EffectQueue::new();
        queue.push(CardEffect::DiscardForCrystal { optional: true }, None);

        let DrainResult::NeedsChoice { options, resolution, continuation } =
            queue.drain(&mut state, 0)
        else {
            panic!("Expected NeedsChoice for multi-card DiscardForCrystal");
        };
        state.players[0].pending.active = Some(ActivePending::Choice(PendingChoice {
            card_id: None,
            skill_id: None,
            unit_instance_id: None,
            options,
            continuation: continuation
                .into_iter()
                .map(|q| ContinuationEntry {
                    effect: q.effect,
                    source_card_id: q.source_card_id,
                })
                .collect(),
            movement_bonus_applied: false,
            resolution,
        }));

        // index 0 = Skip, index 1 = CARD_RUBY_RING
        resolve_pending_choice(&mut state, 0, 1).unwrap();
        assert_eq!(state.players[0].crystals.red, 0);
        match &state.players[0].pending.active {
            Some(ActivePending::Choice(choice)) => {
                assert!(matches!(
                    choice.options.as_slice(),
                    [
                        CardEffect::GainCrystal { color: Some(BasicManaColor::Red) },
                        CardEffect::GainCrystal { color: Some(BasicManaColor::Blue) },
                        CardEffect::GainCrystal { color: Some(BasicManaColor::Green) },
                        CardEffect::GainCrystal { color: Some(BasicManaColor::White) },
                    ]
                ));
            }
            other => panic!("Expected 4-color crystal choice after discarding Ruby Ring, got {other:?}"),
        }
        // Pick index 1 = Blue
        resolve_pending_choice(&mut state, 0, 1).unwrap();
        assert_eq!(state.players[0].crystals.blue, 1);
        assert_eq!(state.players[0].crystals.red, 0);
        assert!(state.players[0].pending.active.is_none());

        // Non-artifact colored card (March = Green) immediately grants Green crystal.
        let mut non_art_state = test_state();
        non_art_state.players[0].hand = vec![CardId::from(CARD_MARCH), CardId::from(CARD_RAGE)];
        let mut q2 = EffectQueue::new();
        q2.push(CardEffect::DiscardForCrystal { optional: true }, None);
        let DrainResult::NeedsChoice { options, resolution, .. } = q2.drain(&mut non_art_state, 0)
        else {
            panic!("Expected NeedsChoice");
        };
        non_art_state.players[0].pending.active = Some(ActivePending::Choice(PendingChoice {
            card_id: None,
            skill_id: None,
            unit_instance_id: None,
            options,
            continuation: Vec::new(),
            movement_bonus_applied: false,
            resolution,
        }));
        resolve_pending_choice(&mut non_art_state, 0, 1).unwrap();
        assert_eq!(non_art_state.players[0].crystals.green, 1);
        assert!(non_art_state.players[0].pending.active.is_none());
    }

    #[test]
    fn terrain_based_block_mountain_lake_ocean_and_scaling() {
        let cases = [
            (Terrain::Mountain, TimeOfDay::Day, 0, Some((5, Element::Fire))),
            (Terrain::Mountain, TimeOfDay::Night, 0, Some((5, Element::Ice))),
            (Terrain::Lake, TimeOfDay::Day, 0, Some((2, Element::Fire))),
            (Terrain::Lake, TimeOfDay::Night, 0, Some((2, Element::Ice))),
            (Terrain::Plains, TimeOfDay::Day, 0, Some((2, Element::Fire))),
            (Terrain::Plains, TimeOfDay::Night, 0, Some((2, Element::Ice))),
            (Terrain::Ocean, TimeOfDay::Day, 0, None),
            (Terrain::Ocean, TimeOfDay::Night, 0, None),
            (Terrain::Mountain, TimeOfDay::Day, 2, Some((7, Element::Fire))),
            (Terrain::Lake, TimeOfDay::Night, 3, Some((5, Element::Ice))),
        ];

        for (terrain, time_of_day, bonus, expected) in cases {
            let mut state = test_state();
            state.time_of_day = time_of_day;
            let pos = HexCoord::new(0, 0);
            state.players[0].position = Some(pos);
            state.map.hexes.insert(pos.key(), make_hex(pos, terrain));
            state.combat = Some(Box::new(CombatState {
                phase: CombatPhase::Block,
                enemies: vec![make_combat_enemy(TEST_ENEMY_INSTANCE_0, ENEMY_PROWLERS, false)],
                ..CombatState::default()
            }));

            let mut queue = EffectQueue::new();
            queue.push(
                CardEffect::TerrainBasedBlock { bonus },
                Some(CardId::from(CARD_BRAEVALAR_ONE_WITH_THE_LAND)),
            );
            let result = queue.drain(&mut state, 0);
            assert!(matches!(result, DrainResult::Complete));
            match expected {
                Some((amount, Element::Fire)) => {
                    assert_eq!(state.players[0].combat_accumulator.block, amount);
                    assert_eq!(state.players[0].combat_accumulator.block_elements.fire, amount);
                }
                Some((amount, Element::Ice)) => {
                    assert_eq!(state.players[0].combat_accumulator.block, amount);
                    assert_eq!(state.players[0].combat_accumulator.block_elements.ice, amount);
                }
                None => {
                    assert_eq!(
                        state.players[0].combat_accumulator.block, 0,
                        "Ocean must skip TerrainBasedBlock"
                    );
                }
                Some((_, other)) => panic!("unexpected element {other:?}"),
            }
        }

        // Both boost_card_effect and scale_effect increment TerrainBasedBlock.bonus.
        let base = CardEffect::TerrainBasedBlock { bonus: 1 };
        assert!(matches!(
            boost_card_effect(&base, 2),
            CardEffect::TerrainBasedBlock { bonus: 3 }
        ));
        assert!(matches!(
            scale_effect(&base, 3),
            CardEffect::TerrainBasedBlock { bonus: 4 }
        ));
    }

    #[test]
    fn one_with_the_land_boost_element_tokens_and_wound_auto_resolve() {
        use crate::action_pipeline::apply_legal_action;
        use crate::undo::UndoStack;
        use mk_data::faction_tokens::{FIRE_GEM, ICE_SHARD};
        use mk_types::ids::FactionTokenId;
        use mk_types::legal_action::LegalAction;

        let setup_owtl = |terrain: Terrain, time_of_day: TimeOfDay| -> (GameState, UndoStack) {
            let mut state = test_state();
            state.time_of_day = time_of_day;
            state
                .scenario_config
                .enabled_expansions
                .push(mk_types::scoring::ExpansionId::ShadesOfTezla);
            let pos = HexCoord::new(0, 0);
            state.players[0].position = Some(pos);
            state.map.hexes.insert(pos.key(), make_hex(pos, terrain));
            state.combat = Some(Box::new(CombatState {
                phase: CombatPhase::Block,
                enemies: vec![make_combat_enemy(TEST_ENEMY_INSTANCE_0, ENEMY_PROWLERS, false)],
                ..CombatState::default()
            }));
            (state, UndoStack::new())
        };

        // 1. Concentration powered (+2) targeting One With The Land on Mountain at Day -> Fire Block 7.
        {
            let (mut state, mut undo) = setup_owtl(Terrain::Mountain, TimeOfDay::Day);
            state.players[0].hand = vec![
                CardId::from(CARD_CONCENTRATION),
                CardId::from(CARD_BRAEVALAR_ONE_WITH_THE_LAND),
            ];
            state.players[0].pure_mana.push(ManaToken {
                color: ManaColor::Green,
                source: ManaTokenSource::Effect,
                cannot_power_spells: false,
            });
            let epoch = state.action_epoch;
            apply_legal_action(
                &mut state,
                &mut undo,
                0,
                &LegalAction::PlayCardPowered {
                    hand_index: 0,
                    card_id: CardId::from(CARD_CONCENTRATION),
                    mana_color: Some(BasicManaColor::Green),
                },
                epoch,
            )
            .unwrap();
            assert!(state.players[0].pending.active.is_none());
            assert_eq!(state.players[0].combat_accumulator.block, 7);
            assert_eq!(state.players[0].combat_accumulator.block_elements.fire, 7);
        }

        // 2. Will Focus powered (+3) targeting One With The Land on Lake at Night -> Ice Block 5.
        {
            let (mut state, mut undo) = setup_owtl(Terrain::Lake, TimeOfDay::Night);
            state.players[0].hand = vec![
                CardId::from(CARD_GOLDYX_WILL_FOCUS),
                CardId::from(CARD_BRAEVALAR_ONE_WITH_THE_LAND),
            ];
            state.players[0].pure_mana.push(ManaToken {
                color: ManaColor::Green,
                source: ManaTokenSource::Effect,
                cannot_power_spells: false,
            });
            let epoch = state.action_epoch;
            apply_legal_action(
                &mut state,
                &mut undo,
                0,
                &LegalAction::PlayCardPowered {
                    hand_index: 0,
                    card_id: CardId::from(CARD_GOLDYX_WILL_FOCUS),
                    mana_color: Some(BasicManaColor::Green),
                },
                epoch,
            )
            .unwrap();
            assert!(state.players[0].pending.active.is_none());
            assert_eq!(state.players[0].combat_accumulator.block, 5);
            assert_eq!(state.players[0].combat_accumulator.block_elements.ice, 5);
        }

        // 3. Fire Gem + One With The Land powered at Night on Plains -> ColdFire Block 2 & consumed.
        //    (Plains night_cost() is 2; see mk-types/src/enums.rs:195.)
        {
            let (mut state, mut undo) = setup_owtl(Terrain::Plains, TimeOfDay::Night);
            state.players[0].hand = vec![CardId::from(CARD_BRAEVALAR_ONE_WITH_THE_LAND)];
            state.players[0].pure_mana.push(ManaToken {
                color: ManaColor::Green,
                source: ManaTokenSource::Effect,
                cannot_power_spells: false,
            });
            state.players[0].faction_tokens.push(OwnedFactionToken {
                token_id: FactionTokenId::from(FIRE_GEM),
                acquired_this_turn: false,
            });
            let epoch = state.action_epoch;
            apply_legal_action(
                &mut state,
                &mut undo,
                0,
                &LegalAction::UseFactionToken {
                    token_id: FactionTokenId::from(FIRE_GEM),
                },
                epoch,
            )
            .unwrap();
            let epoch = state.action_epoch;
            apply_legal_action(
                &mut state,
                &mut undo,
                0,
                &LegalAction::PlayCardPowered {
                    hand_index: 0,
                    card_id: CardId::from(CARD_BRAEVALAR_ONE_WITH_THE_LAND),
                    mana_color: Some(BasicManaColor::Green),
                },
                epoch,
            )
            .unwrap();
            assert_eq!(state.players[0].combat_accumulator.block, 2);
            assert_eq!(state.players[0].combat_accumulator.block_elements.cold_fire, 2);
            assert!(
                !state
                    .active_modifiers
                    .iter()
                    .any(|m| matches!(m.effect, ModifierEffect::SingleCardElement { .. })),
                "Fire Gem SingleCardElement must be consumed"
            );
        }

        // 4. Ice Shard + One With The Land powered at Day on Mountain -> ColdFire Block 5 & consumed.
        {
            let (mut state, mut undo) = setup_owtl(Terrain::Mountain, TimeOfDay::Day);
            state.players[0].hand = vec![CardId::from(CARD_BRAEVALAR_ONE_WITH_THE_LAND)];
            state.players[0].pure_mana.push(ManaToken {
                color: ManaColor::Green,
                source: ManaTokenSource::Effect,
                cannot_power_spells: false,
            });
            state.players[0].faction_tokens.push(OwnedFactionToken {
                token_id: FactionTokenId::from(ICE_SHARD),
                acquired_this_turn: false,
            });
            let epoch = state.action_epoch;
            apply_legal_action(
                &mut state,
                &mut undo,
                0,
                &LegalAction::UseFactionToken {
                    token_id: FactionTokenId::from(ICE_SHARD),
                },
                epoch,
            )
            .unwrap();
            let epoch = state.action_epoch;
            apply_legal_action(
                &mut state,
                &mut undo,
                0,
                &LegalAction::PlayCardPowered {
                    hand_index: 0,
                    card_id: CardId::from(CARD_BRAEVALAR_ONE_WITH_THE_LAND),
                    mana_color: Some(BasicManaColor::Green),
                },
                epoch,
            )
            .unwrap();
            assert_eq!(state.players[0].combat_accumulator.block, 5);
            assert_eq!(state.players[0].combat_accumulator.block_elements.cold_fire, 5);
            assert!(
                !state
                    .active_modifiers
                    .iter()
                    .any(|m| matches!(m.effect, ModifierEffect::SingleCardElement { .. })),
                "Ice Shard SingleCardElement must be consumed"
            );
        }

        // 5. With a Wound in hand during Block, GainHealing is filtered out and Block auto-resolves.
        {
            let (mut state, mut undo) = setup_owtl(Terrain::Mountain, TimeOfDay::Day);
            state.players[0].hand = vec![
                CardId::from(CARD_BRAEVALAR_ONE_WITH_THE_LAND),
                CardId::from(CARD_WOUND),
            ];
            state.players[0].pure_mana.push(ManaToken {
                color: ManaColor::Green,
                source: ManaTokenSource::Effect,
                cannot_power_spells: false,
            });
            let epoch = state.action_epoch;
            apply_legal_action(
                &mut state,
                &mut undo,
                0,
                &LegalAction::PlayCardPowered {
                    hand_index: 0,
                    card_id: CardId::from(CARD_BRAEVALAR_ONE_WITH_THE_LAND),
                    mana_color: Some(BasicManaColor::Green),
                },
                epoch,
            )
            .unwrap();
            assert!(
                state.players[0].pending.active.is_none(),
                "Healing option must be filtered out in combat so TerrainBasedBlock auto-resolves"
            );
            assert_eq!(state.players[0].combat_accumulator.block, 5);
            assert_eq!(state.players[0].combat_accumulator.block_elements.fire, 5);
            assert_eq!(
                state.players[0]
                    .hand
                    .iter()
                    .filter(|c| c.as_str() == CARD_WOUND)
                    .count(),
                1,
                "Wound in hand must not be healed"
            );
        }
    }

    #[test]
    fn card_boost_attributes_source_card_id_to_boosted_card() {
        use crate::action_pipeline::apply_legal_action;
        use crate::undo::UndoStack;
        use mk_types::legal_action::LegalAction;

        let concentration_powered = || LegalAction::PlayCardPowered {
            hand_index: 0,
            card_id: CardId::from(CARD_CONCENTRATION),
            mana_color: Some(BasicManaColor::Green),
        };

        let setup_boost_state = |hand: &[&str]| -> (GameState, UndoStack) {
            let mut state = test_state();
            state.players[0].hand = hand.iter().map(|id| CardId::from(*id)).collect();
            state.players[0].pure_mana.push(ManaToken {
                color: ManaColor::Green,
                source: ManaTokenSource::Effect,
                cannot_power_spells: false,
            });
            (state, UndoStack::new())
        };

        // 1. Single-target auto-resolve: Concentration boosting Crystal Joy schedules
        //    CardEndTurnEffect attributed to Crystal Joy, not Concentration.
        {
            let (mut state, mut undo) =
                setup_boost_state(&[CARD_CONCENTRATION, CARD_GOLDYX_CRYSTAL_JOY]);
            let epoch = state.action_epoch;
            apply_legal_action(&mut state, &mut undo, 0, &concentration_powered(), epoch).unwrap();
            match &state.players[0].pending.active {
                Some(ActivePending::Choice(choice)) => {
                    assert_eq!(
                        choice.card_id,
                        Some(CardId::from(CARD_GOLDYX_CRYSTAL_JOY)),
                        "single-target CardBoost must attribute Crystal Joy's color PendingChoice to Crystal Joy"
                    );
                }
                other => panic!("expected Choice pending from Crystal Joy, got {other:?}"),
            }
            let epoch = state.action_epoch;
            apply_legal_action(
                &mut state,
                &mut undo,
                0,
                &LegalAction::ResolveChoice { choice_index: 0 },
                epoch,
            )
            .unwrap();
            let scheduled = &state.players[0].scheduled_card_effects;
            assert_eq!(scheduled.len(), 1);
            assert_eq!(
                scheduled[0].source_card_id,
                CardId::from(CARD_GOLDYX_CRYSTAL_JOY),
                "single-target CardBoost must attribute CardEndTurnEffect to Crystal Joy"
            );
        }

        // 2. Single-target auto-resolve: Concentration boosting One With The Land (with Wound in
        //    hand so Choice stays interactive outside combat) attributes PendingChoice.card_id
        //    to One With The Land, not Concentration.
        {
            let (mut state, mut undo) = setup_boost_state(&[
                CARD_CONCENTRATION,
                CARD_BRAEVALAR_ONE_WITH_THE_LAND,
                CARD_WOUND,
            ]);
            let epoch = state.action_epoch;
            apply_legal_action(&mut state, &mut undo, 0, &concentration_powered(), epoch).unwrap();
            match &state.players[0].pending.active {
                Some(ActivePending::Choice(choice)) => {
                    assert_eq!(
                        choice.card_id,
                        Some(CardId::from(CARD_BRAEVALAR_ONE_WITH_THE_LAND)),
                        "single-target CardBoost must attribute PendingChoice.card_id to One With The Land"
                    );
                }
                other => panic!("expected Choice pending from One With The Land, got {other:?}"),
            }
        }

        // 3. Multi-target BoostTarget: Concentration boosting Crystal Joy (with March in hand)
        //    schedules CardEndTurnEffect attributed to Crystal Joy.
        {
            let (mut state, mut undo) =
                setup_boost_state(&[CARD_CONCENTRATION, CARD_GOLDYX_CRYSTAL_JOY, CARD_MARCH]);
            let epoch = state.action_epoch;
            apply_legal_action(&mut state, &mut undo, 0, &concentration_powered(), epoch).unwrap();
            let epoch = state.action_epoch;
            apply_legal_action(
                &mut state,
                &mut undo,
                0,
                &LegalAction::ResolveChoice { choice_index: 0 },
                epoch,
            )
            .unwrap();
            match &state.players[0].pending.active {
                Some(ActivePending::Choice(choice)) => {
                    assert_eq!(
                        choice.card_id,
                        Some(CardId::from(CARD_GOLDYX_CRYSTAL_JOY)),
                        "multi-target BoostTarget must attribute Crystal Joy's color PendingChoice to Crystal Joy"
                    );
                }
                other => panic!("expected Choice pending from Crystal Joy, got {other:?}"),
            }
            let epoch = state.action_epoch;
            apply_legal_action(
                &mut state,
                &mut undo,
                0,
                &LegalAction::ResolveChoice { choice_index: 0 },
                epoch,
            )
            .unwrap();
            let scheduled = &state.players[0].scheduled_card_effects;
            assert_eq!(scheduled.len(), 1);
            assert_eq!(
                scheduled[0].source_card_id,
                CardId::from(CARD_GOLDYX_CRYSTAL_JOY),
                "multi-target BoostTarget must attribute CardEndTurnEffect to Crystal Joy"
            );
        }

        // 4. Multi-target BoostTarget: Concentration boosting One With The Land (with March +
        //    Wound in hand) attributes PendingChoice.card_id to One With The Land.
        {
            let (mut state, mut undo) = setup_boost_state(&[
                CARD_CONCENTRATION,
                CARD_BRAEVALAR_ONE_WITH_THE_LAND,
                CARD_MARCH,
                CARD_WOUND,
            ]);
            let epoch = state.action_epoch;
            apply_legal_action(&mut state, &mut undo, 0, &concentration_powered(), epoch).unwrap();
            let epoch = state.action_epoch;
            apply_legal_action(
                &mut state,
                &mut undo,
                0,
                &LegalAction::ResolveChoice { choice_index: 0 },
                epoch,
            )
            .unwrap();
            match &state.players[0].pending.active {
                Some(ActivePending::Choice(choice)) => {
                    assert_eq!(
                        choice.card_id,
                        Some(CardId::from(CARD_BRAEVALAR_ONE_WITH_THE_LAND)),
                        "multi-target BoostTarget must attribute PendingChoice.card_id to One With The Land"
                    );
                }
                other => panic!("expected Choice pending from One With The Land, got {other:?}"),
            }
        }
    }

    #[test]
    fn repeated_card_boost_preserves_concentration_source_on_second_boost_target() {
        let mut state = test_state();
        state.players[0].hand = vec![
            CardId::from(CARD_MARCH),
            CardId::from(CARD_STAMINA),
            CardId::from(CARD_SWIFTNESS),
        ];
        let mut undo = UndoStack::new();
        let outcome = super::continuation::run_effect(
            &mut state,
            0,
            QueuedEffect {
                effect: CardEffect::CardBoost { bonus: 2 },
                source_card_id: Some(CardId::from(CARD_CONCENTRATION)),
            },
            vec![mk_types::pending::ContinuationEntry {
                effect: CardEffect::CardBoost { bonus: 2 },
                source_card_id: Some(CardId::from(CARD_CONCENTRATION)),
            }],
            super::continuation::PendingChoiceAttribution::card(CardId::from(CARD_CONCENTRATION)),
            Some(&mut undo),
        );
        assert_eq!(outcome, super::continuation::ContinuationOutcome::ChoiceInstalled);
        match &state.players[0].pending.active {
            Some(ActivePending::Choice(choice)) => {
                assert!(matches!(choice.resolution, ChoiceResolution::BoostTarget { .. }));
                assert_eq!(choice.card_id, Some(CardId::from(CARD_CONCENTRATION)));
            }
            other => panic!("expected first BoostTarget Choice pending, got {other:?}"),
        }

        // Select March for the first boost; the second BoostTarget prompt must still
        // identify Concentration rather than leaking March from the first boost.
        resolve_pending_choice_with_undo(&mut state, 0, 0, Some(&mut undo)).unwrap();
        assert_eq!(state.players[0].move_points, 6);
        match &state.players[0].pending.active {
            Some(ActivePending::Choice(choice)) => {
                assert!(matches!(choice.resolution, ChoiceResolution::BoostTarget { .. }));
                assert_eq!(
                    choice.card_id,
                    Some(CardId::from(CARD_CONCENTRATION)),
                    "second repeated BoostTarget must retain Concentration attribution"
                );
            }
            other => panic!("expected second BoostTarget Choice pending, got {other:?}"),
        }
    }

    #[test]
    fn issue_1876_deferring_mana_enhancement_collects_actual_colors_without_inline_trigger() {
        for (effect, color, expected_deferred) in [
            (
                CardEffect::ConvertManaToCrystal,
                ManaColor::Blue,
                vec![ManaColor::Blue],
            ),
            (
                CardEffect::PureMagic { amount: 4 },
                ManaColor::Green,
                vec![ManaColor::Green],
            ),
            (
                CardEffect::ManaBolt { base_value: 8 },
                ManaColor::Red,
                vec![ManaColor::Red],
            ),
        ] {
            let mut state = test_state();
            state.players[0].hero = Hero::Krang;
            state.players[0].skills = vec![mk_types::ids::SkillId::from(
                mk_data::skills::SKILL_KRANG_MANA_ENHANCEMENT,
            )];
            state.players[0].crystals = Crystals::default();
            state.players[0].pure_mana = vec![ManaToken {
                color,
                source: ManaTokenSource::Effect,
                cannot_power_spells: false,
            }];
            state.source.dice.clear();
            if matches!(effect, CardEffect::ManaBolt { .. }) {
                state.combat = Some(Box::new(CombatState {
                    phase: CombatPhase::Attack,
                    enemies: vec![make_combat_enemy("enemy_0", ENEMY_PROWLERS, false)],
                    ..CombatState::default()
                }));
            }

            let mut queue = EffectQueue::new();
            queue.push(effect, None);
            let drain = queue.drain_with_undo_deferring_mana_enhancement(&mut state, 0, None);
            assert!(matches!(drain, DrainResult::Complete));
            assert_eq!(
                queue.take_deferred_mana_enhancement_colors(),
                expected_deferred
            );
            assert!(
                state.interactive_skill_center.is_empty(),
                "deferred drain must not trigger Mana Enhancement inline"
            );
        }
    }
