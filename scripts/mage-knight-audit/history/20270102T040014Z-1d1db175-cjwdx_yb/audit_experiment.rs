use mk_data::cards::{
    CARD_BLOOD_OF_ANCIENTS, CARD_BLOOD_RAGE, CARD_CRYSTALLIZE, CARD_EMERALD_RING, CARD_FIREBALL,
    CARD_MANA_CLAIM, CARD_MANA_DRAW, CARD_MANA_STORM, CARD_MARCH, CARD_RESTORATION, CARD_RUBY_RING,
    CARD_WOUND,
};
use mk_data::skills::SKILL_ARYTHEA_INVOCATION;
use mk_data::tactics::{TACTIC_EARLY_BIRD, TACTIC_GREAT_START};
use mk_engine::action_pipeline::{apply_checked_action, CheckedApplyError};
use mk_engine::legal_actions::enumerate_legal_actions_with_undo;
use mk_engine::setup::{create_solo_game, create_two_player_game};
use mk_engine::undo::UndoStack;
use mk_types::enums::{
    BasicManaColor, Hero, ManaColor, ManaSourceType, RoundPhase, SiteType, TimeOfDay,
};
use mk_types::hex::HexCoord;
use mk_types::ids::{CardId, RuinsTokenId, SkillId, SourceDieId, TacticId};
use mk_types::legal_action::LegalAction;
use mk_types::pending::{ActivePending, CardManaSource, ChoiceResolution};
use mk_types::state::{
    Crystals, GameState, ManaToken, ManaTokenSource, PlayerFlags, RuinsToken, Site, SourceDie,
};

const ALTAR_GREEN_ID: &str = "altar_green";

fn apply_ok(
    state: &mut GameState,
    undo: &mut UndoStack,
    player_idx: usize,
    action: &LegalAction,
) {
    let epoch = state.action_epoch;
    apply_checked_action(state, undo, player_idx, action, epoch).unwrap_or_else(|err| {
        panic!("expected legal action {action:?} to succeed, got {err:?}")
    });
}

fn finish_tactics_solo(state: &mut GameState, undo: &mut UndoStack, tactic_id: &str) {
    let action = LegalAction::SelectTactic {
        tactic_id: TacticId::from(tactic_id),
    };
    apply_ok(state, undo, 0, &action);
    assert_eq!(state.round_phase, RoundPhase::PlayerTurns);
}

fn make_die(id: &str, color: ManaColor, time_of_day: TimeOfDay) -> SourceDie {
    SourceDie {
        id: SourceDieId::from(id),
        color,
        is_depleted: matches!(
            (time_of_day, color),
            (TimeOfDay::Day, ManaColor::Black) | (TimeOfDay::Night, ManaColor::Gold)
        ),
        taken_by_player_id: None,
    }
}

fn place_site_at_player(state: &mut GameState, player_idx: usize, site_type: SiteType, conquered: bool) -> HexCoord {
    let pos = state.players[player_idx].position.expect("player position");
    let hex = state.map.hexes.get_mut(&pos.key()).expect("player hex");
    hex.enemies.clear();
    hex.site = Some(Site {
        site_type,
        owner: conquered.then(|| state.players[player_idx].id.clone()),
        is_conquered: conquered,
        is_burned: false,
        is_secret: false,
        city_color: None,
        mine_color: None,
        deep_mine_colors: None,
    });
    pos
}

fn invoke_for_color(
    state: &mut GameState,
    undo: &mut UndoStack,
    player_idx: usize,
    target_color: ManaColor,
) {
    apply_ok(
        state,
        undo,
        player_idx,
        &LegalAction::UseSkill {
            skill_id: SkillId::from(SKILL_ARYTHEA_INVOCATION),
        },
    );
    if let Some(ActivePending::Choice(choice)) = &state.players[player_idx].pending.active {
        let idx = match &choice.resolution {
            ChoiceResolution::InvocationDiscard { options } => options
                .iter()
                .position(|opt| opt.mana_color == target_color)
                .unwrap_or_else(|| {
                    panic!("no Invocation option for {target_color:?} in {options:?}")
                }),
            other => panic!("expected InvocationDiscard choice, got {other:?}"),
        };
        apply_ok(
            state,
            undo,
            player_idx,
            &LegalAction::ResolveChoice { choice_index: idx },
        );
    }
    assert!(
        state.players[player_idx]
            .pure_mana
            .iter()
            .any(|t| t.is_immediate_spend() && t.color == target_color),
        "expected Immediate {target_color:?} token after Invocation"
    );
}

#[test]
fn control_payment_rejection_undo_and_reroll_conservation() {
    let mut state = create_solo_game(42, Hero::Arythea);
    let mut undo = UndoStack::new();
    finish_tactics_solo(&mut state, &mut undo, TACTIC_EARLY_BIRD);

    state.time_of_day = TimeOfDay::Day;
    state.players[0].hand = vec![
        CardId::from(CARD_MARCH),
        CardId::from(CARD_MANA_DRAW),
        CardId::from(CARD_MARCH),
        CardId::from(CARD_MARCH),
        CardId::from(CARD_MARCH),
    ];
    state.players[0].deck = vec![CardId::from(CARD_MARCH); 10];
    state.players[0].crystals = Crystals::default();
    state.players[0].pure_mana.clear();
    state.source.dice = vec![
        make_die("d_green", ManaColor::Green, TimeOfDay::Day),
        make_die("d_gold", ManaColor::Gold, TimeOfDay::Day),
        make_die("d_white", ManaColor::White, TimeOfDay::Day),
    ];

    // 1. Exact color + legal Gold payment via ManaSourceSelect, then Undo restores ownership.
    let play_march = LegalAction::PlayCardPowered {
        hand_index: 0,
        card_id: CardId::from(CARD_MARCH),
        mana_color: Some(BasicManaColor::Green),
    };
    apply_ok(&mut state, &mut undo, 0, &play_march);

    let (green_idx, gold_idx) = match &state.players[0].pending.active {
        Some(ActivePending::Choice(choice)) => match &choice.resolution {
            ChoiceResolution::ManaSourceSelect { payments, .. } => {
                let g = payments
                    .iter()
                    .position(|p| matches!(p.colored_source(), CardManaSource::Spend(info) if info.color == ManaColor::Green))
                    .expect("Green die payment");
                let gold = payments
                    .iter()
                    .position(|p| matches!(p.colored_source(), CardManaSource::Spend(info) if info.color == ManaColor::Gold))
                    .expect("Gold die payment");
                (g, gold)
            }
            other => panic!("expected ManaSourceSelect, got {other:?}"),
        },
        other => panic!("expected pending choice, got {other:?}"),
    };

    // Spend Gold die -> verify ownership -> Undo back to ManaSourceSelect.
    apply_ok(&mut state, &mut undo, 0, &LegalAction::ResolveChoice { choice_index: gold_idx });
    assert_eq!(state.source.dice[1].taken_by_player_id, Some(state.players[0].id.clone()));
    assert_eq!(state.players[0].used_die_ids, vec![SourceDieId::from("d_gold")]);
    apply_ok(&mut state, &mut undo, 0, &LegalAction::Undo);
    assert!(state.source.dice[1].taken_by_player_id.is_none());
    assert!(state.players[0].used_die_ids.is_empty());
    assert!(!state.players[0].flags.contains(PlayerFlags::USED_MANA_FROM_SOURCE));

    // Spend exact Green die -> Undo twice back to turn start.
    apply_ok(&mut state, &mut undo, 0, &LegalAction::ResolveChoice { choice_index: green_idx });
    assert_eq!(state.source.dice[0].taken_by_player_id, Some(state.players[0].id.clone()));
    assert_eq!(state.players[0].used_die_ids, vec![SourceDieId::from("d_green")]);
    apply_ok(&mut state, &mut undo, 0, &LegalAction::Undo);
    apply_ok(&mut state, &mut undo, 0, &LegalAction::Undo);
    assert_eq!(state.players[0].hand.len(), 5);
    assert!(state.source.dice.iter().all(|d| d.taken_by_player_id.is_none()));

    // 2. Disallowed substitutes rejected without mutating state:
    // 2a. Friendly Mana blocks Gold die during Day when matching Green die is in Source.
    state.scenario_config.friendly_mana = true;
    apply_ok(&mut state, &mut undo, 0, &play_march);
    // Only exact Green die is legal, so March auto-resolves without ManaSourceSelect using d_green.
    assert!(state.players[0].pending.active.is_none());
    assert_eq!(state.players[0].used_die_ids, vec![SourceDieId::from("d_green")]);
    assert!(state.source.dice[1].taken_by_player_id.is_none());
    apply_ok(&mut state, &mut undo, 0, &LegalAction::Undo);
    state.scenario_config.friendly_mana = false;

    // 2b. Gold at Night rejected cleanly.
    let mut night = state.clone();
    night.time_of_day = TimeOfDay::Night;
    night.source.dice = vec![make_die("d_gold_n", ManaColor::Gold, TimeOfDay::Night)];
    let before = night.clone();
    let mut night_undo = UndoStack::new();
    let night_epoch = night.action_epoch;
    let err = apply_checked_action(&mut night, &mut night_undo, 0, &play_march, night_epoch);
    assert!(matches!(err, Err(CheckedApplyError::ActionNotLegal)));
    assert_eq!(night.source.dice, before.source.dice);
    assert_eq!(night.players[0].hand, before.players[0].hand);

    // 2c. cannot_power_spells token rejected for Strong Spell (Fireball Powered = Red + Black).
    let mut spell_state = state.clone();
    spell_state.time_of_day = TimeOfDay::Night;
    spell_state.players[0].hand = vec![CardId::from(CARD_FIREBALL)];
    spell_state.source.dice = vec![make_die("d_black_n", ManaColor::Black, TimeOfDay::Night)];
    spell_state.players[0].pure_mana = vec![ManaToken {
        color: ManaColor::Red,
        source: ManaTokenSource::Effect,
        cannot_power_spells: true,
    }];
    let strong_fireball = LegalAction::PlayCardPowered {
        hand_index: 0,
        card_id: CardId::from(CARD_FIREBALL),
        mana_color: Some(BasicManaColor::Red),
    };
    let mut spell_undo = UndoStack::new();
    let spell_epoch = spell_state.action_epoch;
    let err = apply_checked_action(
        &mut spell_state,
        &mut spell_undo,
        0,
        &strong_fireball,
        spell_epoch,
    );
    assert!(matches!(err, Err(CheckedApplyError::ActionNotLegal)));
    assert_eq!(spell_state.players[0].pure_mana.len(), 1);
    assert!(spell_state.source.dice[0].taken_by_player_id.is_none());

    // 3. Reroll conservation at EndTurn: ManaDrawTakeDie returns unrerolled (color preserved),
    //    while normal used_die_ids die rerolls once.
    state.players[0].pure_mana = vec![ManaToken {
        color: ManaColor::White,
        source: ManaTokenSource::Effect,
        cannot_power_spells: false,
    }];
    // Power Mana Draw with White token -> take d_green and set it to Blue (unrerolled at EndTurn).
    let play_md = LegalAction::PlayCardPowered {
        hand_index: 1,
        card_id: CardId::from(CARD_MANA_DRAW),
        mana_color: Some(BasicManaColor::White),
    };
    apply_ok(&mut state, &mut undo, 0, &play_md);
    // Pick White token in ManaSourceSelect (leaving Source dice untouched).
    let white_tok_idx = match &state.players[0].pending.active {
        Some(ActivePending::Choice(c)) => match &c.resolution {
            ChoiceResolution::ManaSourceSelect { payments, .. } => payments
                .iter()
                .position(|p| matches!(p.colored_source(), CardManaSource::Spend(i) if i.source_type == ManaSourceType::Token))
                .expect("White token payment"),
            other => panic!("expected ManaSourceSelect, got {other:?}"),
        },
        other => panic!("expected pending choice, got {other:?}"),
    };
    apply_ok(&mut state, &mut undo, 0, &LegalAction::ResolveChoice { choice_index: white_tok_idx });
    // Choose d_green for ManaDrawDieSelect.
    let md_die_idx = match &state.players[0].pending.active {
        Some(ActivePending::Choice(c)) => match &c.resolution {
            ChoiceResolution::ManaDrawDieSelect { die_ids, .. } => die_ids
                .iter()
                .position(|id| id.as_str() == "d_green")
                .expect("d_green in ManaDrawDieSelect"),
            other => panic!("expected ManaDrawDieSelect, got {other:?}"),
        },
        other => panic!("expected ManaDrawDieSelect, got {other:?}"),
    };
    apply_ok(&mut state, &mut undo, 0, &LegalAction::ResolveChoice { choice_index: md_die_idx });
    // Set d_green to Blue (option index 1 in [Red, Blue, Green, White, Black]).
    apply_ok(&mut state, &mut undo, 0, &LegalAction::ResolveChoice { choice_index: 1 });
    assert_eq!(state.source.dice[0].color, ManaColor::Blue);
    assert_eq!(state.players[0].mana_draw_die_ids, vec![SourceDieId::from("d_green")]);

    // Also spend d_gold normally to power March (leaving d_white unused in Source).
    let march_idx = state.players[0]
        .hand
        .iter()
        .position(|c| c.as_str() == CARD_MARCH)
        .expect("March in hand");
    apply_ok(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PlayCardPowered {
            hand_index: march_idx,
            card_id: CardId::from(CARD_MARCH),
            mana_color: Some(BasicManaColor::Green),
        },
    );
    // Only d_gold can pay Green now, so March auto-resolves using d_gold.
    assert_eq!(state.players[0].used_die_ids, vec![SourceDieId::from("d_gold")]);

    // EndTurn: d_green (ManaDraw) must return as Blue without reroll; d_gold rerolls once; d_white stays White.
    state.dummy_player = None;
    let rng_before = state.rng.counter;
    apply_ok(&mut state, &mut undo, 0, &LegalAction::EndTurn);
    assert_eq!(state.source.dice[0].color, ManaColor::Blue, "ManaDraw die must keep Blue face");
    assert!(state.source.dice[0].taken_by_player_id.is_none());
    assert!(state.source.dice[1].taken_by_player_id.is_none());
    assert_eq!(state.source.dice[2].color, ManaColor::White, "unused die must stay White");
    assert_eq!(
        state.rng.counter - rng_before,
        1,
        "exactly 1 RNG roll for the single normal used_die_ids die (0 for ManaDraw die)"
    );
}

#[test]
fn control_invocation_without_endless_mana_consumes_immediate_token() {
    // Part A: BuySpell at conquered Mage Tower without Emerald Ring consumes Immediate Green token.
    let mut state = create_solo_game(42, Hero::Arythea);
    let mut undo = UndoStack::new();
    finish_tactics_solo(&mut state, &mut undo, TACTIC_EARLY_BIRD);

    state.players[0].skills.push(SkillId::from(SKILL_ARYTHEA_INVOCATION));
    state.players[0].hand = vec![CardId::from(CARD_MARCH)];
    state.players[0].pure_mana.clear();
    state.players[0].crystals = Crystals::default();
    state.source.dice = vec![make_die("d_blue", ManaColor::Blue, TimeOfDay::Day)];
    place_site_at_player(&mut state, 0, SiteType::MageTower, true);
    state.offers.spells = vec![CardId::from(CARD_RESTORATION)];
    state.players[0].influence_points = 7;
    state.players[0].flags.insert(PlayerFlags::IS_INTERACTING);

    invoke_for_color(&mut state, &mut undo, 0, ManaColor::Green);
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo).actions;
    assert!(!legal.contains(&LegalAction::EndTurn), "EndTurn blocked during immediate spend");
    let buy = LegalAction::BuySpell {
        card_id: CardId::from(CARD_RESTORATION),
        offer_index: 0,
        mana_color: BasicManaColor::Green,
    };
    assert!(legal.contains(&buy), "BuySpell must be legal during immediate Green spend");
    apply_ok(&mut state, &mut undo, 0, &buy);

    assert!(
        !state.players[0].has_immediate_spend_mana(),
        "Control: BuySpell without EndlessMana consumes Immediate Green token"
    );
    let post_legal = enumerate_legal_actions_with_undo(&state, 0, &undo).actions;
    assert!(post_legal.contains(&LegalAction::EndTurn), "Control: EndTurn is legal after spending Immediate token");

    // Part B: AltarTribute without Emerald Ring consumes Immediate Green token.
    let mut altar_state = create_solo_game(42, Hero::Arythea);
    let mut altar_undo = UndoStack::new();
    finish_tactics_solo(&mut altar_state, &mut altar_undo, TACTIC_EARLY_BIRD);

    altar_state.players[0].skills.push(SkillId::from(SKILL_ARYTHEA_INVOCATION));
    altar_state.players[0].hand = vec![CardId::from(CARD_MARCH)];
    altar_state.players[0].pure_mana.clear();
    altar_state.players[0].crystals = Crystals { green: 2, ..Default::default() };
    altar_state.source.dice = vec![make_die("d_blue", ManaColor::Blue, TimeOfDay::Day)];
    let pos = place_site_at_player(&mut altar_state, 0, SiteType::AncientRuins, false);
    altar_state.map.hexes.get_mut(&pos.key()).unwrap().ruins_token = Some(RuinsToken {
        token_id: RuinsTokenId::from(ALTAR_GREEN_ID),
        is_revealed: true,
    });

    invoke_for_color(&mut altar_state, &mut altar_undo, 0, ManaColor::Green);
    let altar_legal = enumerate_legal_actions_with_undo(&altar_state, 0, &altar_undo).actions;
    let tribute = altar_legal
        .iter()
        .find(|a| matches!(a, LegalAction::AltarTribute { .. }))
        .cloned()
        .expect("AltarTribute must be legal during immediate Green spend");
    apply_ok(&mut altar_state, &mut altar_undo, 0, &tribute);

    assert!(
        !altar_state.players[0].has_immediate_spend_mana(),
        "Control: AltarTribute without EndlessMana consumes Immediate Green token"
    );
    let post_altar = enumerate_legal_actions_with_undo(&altar_state, 0, &altar_undo).actions;
    assert!(post_altar.contains(&LegalAction::EndTurn));

    // Part C: Crystallize Basic without Ruby Ring consumes Immediate Red token.
    let mut cryst_state = create_solo_game(42, Hero::Arythea);
    let mut cryst_undo = UndoStack::new();
    finish_tactics_solo(&mut cryst_state, &mut cryst_undo, TACTIC_EARLY_BIRD);
    cryst_state.players[0].skills.push(SkillId::from(SKILL_ARYTHEA_INVOCATION));
    cryst_state.players[0].hand = vec![CardId::from(CARD_WOUND), CardId::from(CARD_CRYSTALLIZE)];
    cryst_state.players[0].pure_mana.clear();
    cryst_state.players[0].crystals = Crystals::default();
    cryst_state.source.dice = vec![make_die("d_blue", ManaColor::Blue, TimeOfDay::Day)];

    invoke_for_color(&mut cryst_state, &mut cryst_undo, 0, ManaColor::Red);
    let play_cryst = LegalAction::PlayCardBasic {
        hand_index: 0,
        card_id: CardId::from(CARD_CRYSTALLIZE),
    };
    apply_ok(&mut cryst_state, &mut cryst_undo, 0, &play_cryst);
    assert!(!cryst_state.players[0].has_immediate_spend_mana());
    assert_eq!(cryst_state.players[0].crystals.red, 1);
}

#[test]
fn bug_invocation_plus_endless_mana_buy_spell_softlocks_without_consuming_immediate() {
    // Identical to Control Part A except one variable: Emerald Ring powered is active.
    let mut state = create_solo_game(42, Hero::Arythea);
    let mut undo = UndoStack::new();
    finish_tactics_solo(&mut state, &mut undo, TACTIC_EARLY_BIRD);

    state.players[0].skills.push(SkillId::from(SKILL_ARYTHEA_INVOCATION));
    state.players[0].hand = vec![CardId::from(CARD_EMERALD_RING), CardId::from(CARD_MARCH)];
    state.players[0].pure_mana.clear();
    state.players[0].crystals = Crystals::default();
    state.source.dice = vec![make_die("d_blue", ManaColor::Blue, TimeOfDay::Day)];
    place_site_at_player(&mut state, 0, SiteType::MageTower, true);
    state.offers.spells = vec![CardId::from(CARD_RESTORATION)];
    state.decks.spell_deck.clear();
    state.players[0].influence_points = 7;
    state.players[0].flags.insert(PlayerFlags::IS_INTERACTING);

    // Play Emerald Ring powered -> EndlessMana { Green, Black }.
    apply_ok(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PlayCardPowered {
            hand_index: 0,
            card_id: CardId::from(CARD_EMERALD_RING),
            mana_color: None,
        },
    );

    // Activate Invocation discarding March -> Immediate Green token.
    invoke_for_color(&mut state, &mut undo, 0, ManaColor::Green);

    // Execute legal BuySpell for Restoration (Green).
    let buy = LegalAction::BuySpell {
        card_id: CardId::from(CARD_RESTORATION),
        offer_index: 0,
        mana_color: BasicManaColor::Green,
    };
    apply_ok(&mut state, &mut undo, 0, &buy);

    let post_legal = enumerate_legal_actions_with_undo(&state, 0, &undo).actions;
    assert!(
        !state.players[0].has_immediate_spend_mana(),
        "BuySpell advertised as an Immediate-mana consumer MUST consume the Immediate Green token \
         instead of paying with EndlessMana; remaining pure_mana={:?}, legal_actions={:?}",
        state.players[0].pure_mana,
        post_legal
    );
    assert!(
        post_legal.contains(&LegalAction::EndTurn),
        "player must not be softlocked after BuySpell checkpoints Undo; legal_actions={:?}",
        post_legal
    );
}

#[test]
fn bug_invocation_plus_endless_mana_altar_tribute_softlocks_without_consuming_immediate() {
    // Identical to Control Part B except one variable: Emerald Ring powered is active.
    let mut state = create_solo_game(42, Hero::Arythea);
    let mut undo = UndoStack::new();
    finish_tactics_solo(&mut state, &mut undo, TACTIC_EARLY_BIRD);

    state.players[0].skills.push(SkillId::from(SKILL_ARYTHEA_INVOCATION));
    state.players[0].hand = vec![CardId::from(CARD_EMERALD_RING), CardId::from(CARD_MARCH)];
    state.players[0].pure_mana.clear();
    state.players[0].crystals = Crystals { green: 2, ..Default::default() };
    state.source.dice = vec![make_die("d_blue", ManaColor::Blue, TimeOfDay::Day)];
    let pos = place_site_at_player(&mut state, 0, SiteType::AncientRuins, false);
    state.map.hexes.get_mut(&pos.key()).unwrap().ruins_token = Some(RuinsToken {
        token_id: RuinsTokenId::from(ALTAR_GREEN_ID),
        is_revealed: true,
    });

    // Play Emerald Ring powered -> EndlessMana { Green, Black }.
    apply_ok(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PlayCardPowered {
            hand_index: 0,
            card_id: CardId::from(CARD_EMERALD_RING),
            mana_color: None,
        },
    );

    // Activate Invocation discarding March -> Immediate Green token.
    invoke_for_color(&mut state, &mut undo, 0, ManaColor::Green);

    // Execute legal AltarTribute.
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo).actions;
    let tribute = legal
        .iter()
        .find(|a| matches!(a, LegalAction::AltarTribute { .. }))
        .cloned()
        .expect("AltarTribute must be legal during immediate Green spend");
    apply_ok(&mut state, &mut undo, 0, &tribute);

    let post_legal = enumerate_legal_actions_with_undo(&state, 0, &undo).actions;
    assert!(
        !state.players[0].has_immediate_spend_mana(),
        "AltarTribute advertised as an Immediate-mana consumer MUST consume the Immediate Green token \
         instead of paying all 3 slots with EndlessMana; remaining pure_mana={:?}, legal_actions={:?}",
        state.players[0].pure_mana,
        post_legal
    );
    assert!(
        post_legal.contains(&LegalAction::EndTurn),
        "player must not be softlocked after AltarTribute checkpoints Undo; legal_actions={:?}",
        post_legal
    );
}

#[test]
fn bug_invocation_plus_endless_mana_crystallize_allows_respend_of_immediate_token() {
    // Crystallize Basic with Ruby Ring powered leaves Immediate Red token unspent,
    // allowing a second immediate-only consumer (Blood of Ancients) to fire off the same token.
    let mut state = create_solo_game(42, Hero::Arythea);
    let mut undo = UndoStack::new();
    finish_tactics_solo(&mut state, &mut undo, TACTIC_EARLY_BIRD);

    state.players[0].skills.push(SkillId::from(SKILL_ARYTHEA_INVOCATION));
    state.players[0].hand = vec![
        CardId::from(CARD_RUBY_RING),
        CardId::from(CARD_WOUND),
        CardId::from(CARD_CRYSTALLIZE),
        CardId::from(CARD_BLOOD_OF_ANCIENTS),
    ];
    state.players[0].pure_mana.clear();
    state.players[0].crystals = Crystals::default();
    state.source.dice = vec![make_die("d_blue", ManaColor::Blue, TimeOfDay::Day)];
    state.offers.advanced_actions = vec![CardId::from(CARD_BLOOD_OF_ANCIENTS)];
    state.decks.advanced_action_deck = vec![CardId::from(CARD_MANA_STORM)];

    // Play Ruby Ring powered -> EndlessMana { Red, Black }.
    apply_ok(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PlayCardPowered {
            hand_index: 0,
            card_id: CardId::from(CARD_RUBY_RING),
            mana_color: None,
        },
    );

    // Invoke discarding Wound -> Immediate Red token.
    invoke_for_color(&mut state, &mut undo, 0, ManaColor::Red);

    // Spend Immediate Red token on Crystallize Basic.
    let cryst_idx = state.players[0]
        .hand
        .iter()
        .position(|c| c.as_str() == CARD_CRYSTALLIZE)
        .expect("Crystallize in hand");
    apply_ok(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PlayCardBasic {
            hand_index: cryst_idx,
            card_id: CardId::from(CARD_CRYSTALLIZE),
        },
    );

    assert!(
        !state.players[0].has_immediate_spend_mana(),
        "Crystallize Basic must consume the Immediate Red token instead of leaving it unspent via EndlessMana; \
         pure_mana={:?}, crystals={:?}",
        state.players[0].pure_mana,
        state.players[0].crystals
    );
}

#[test]
fn bug_invocation_plus_endless_mana_blood_of_ancients_softlocks_without_consuming_immediate() {
    let mut boa = create_solo_game(42, Hero::Arythea);
    let mut boa_undo = UndoStack::new();
    finish_tactics_solo(&mut boa, &mut boa_undo, TACTIC_EARLY_BIRD);
    boa.players[0].skills.push(SkillId::from(SKILL_ARYTHEA_INVOCATION));
    boa.players[0].hand = vec![
        CardId::from(CARD_RUBY_RING),
        CardId::from(CARD_WOUND),
        CardId::from(CARD_BLOOD_OF_ANCIENTS),
    ];
    boa.players[0].pure_mana.clear();
    boa.players[0].crystals = Crystals::default();
    boa.source.dice = vec![make_die("d_blue", ManaColor::Blue, TimeOfDay::Day)];
    boa.offers.advanced_actions = vec![CardId::from(CARD_BLOOD_RAGE)];
    boa.decks.advanced_action_deck = vec![CardId::from(CARD_MANA_STORM)];

    apply_ok(
        &mut boa,
        &mut boa_undo,
        0,
        &LegalAction::PlayCardPowered {
            hand_index: 0,
            card_id: CardId::from(CARD_RUBY_RING),
            mana_color: None,
        },
    );
    invoke_for_color(&mut boa, &mut boa_undo, 0, ManaColor::Red);
    let boa_idx = boa.players[0]
        .hand
        .iter()
        .position(|c| c.as_str() == CARD_BLOOD_OF_ANCIENTS)
        .expect("Blood of Ancients in hand");
    apply_ok(
        &mut boa,
        &mut boa_undo,
        0,
        &LegalAction::PlayCardBasic {
            hand_index: boa_idx,
            card_id: CardId::from(CARD_BLOOD_OF_ANCIENTS),
        },
    );
    let boa_post_legal = enumerate_legal_actions_with_undo(&boa, 0, &boa_undo).actions;
    assert!(
        !boa.players[0].has_immediate_spend_mana(),
        "Blood of Ancients Basic must consume Immediate Red token; pure_mana={:?}, legal_actions={:?}",
        boa.players[0].pure_mana,
        boa_post_legal
    );
}

#[test]
fn bug_black_as_any_color_card_payment_skips_mana_curse_trigger() {
    // 2-player game: first player casts Mana Curse (Red) under Night rules, then second player
    // (with Mana Storm Powered active: BlackAsAnyColor + ExtraSourceDie) powers Rage using a Black Source die.
    let mut state = create_two_player_game(42, Hero::Arythea, Hero::Tovak);
    let mut undo = UndoStack::new();
    let first_selector = state.current_tactic_selector.clone().unwrap();
    let first_idx = state.players.iter().position(|p| p.id == first_selector).unwrap();
    let second_idx = 1 - first_idx;
    apply_ok(
        &mut state,
        &mut undo,
        first_idx,
        &LegalAction::SelectTactic {
            tactic_id: TacticId::from(TACTIC_EARLY_BIRD),
        },
    );
    apply_ok(
        &mut state,
        &mut undo,
        second_idx,
        &LegalAction::SelectTactic {
            tactic_id: TacticId::from(TACTIC_GREAT_START),
        },
    );
    assert_eq!(state.round_phase, RoundPhase::PlayerTurns);
    state.time_of_day = TimeOfDay::Night;

    // Ensure whoever goes first (caster_idx) casts Mana Claim Powered (Mana Curse) on a Green die.
    let caster_id = state.turn_order[state.current_player_index as usize].clone();
    let caster_idx = state.players.iter().position(|p| p.id == caster_id).unwrap();
    let target_idx = 1 - caster_idx;

    state.players[caster_idx].hand = vec![CardId::from(CARD_MANA_CLAIM), CardId::from(CARD_MARCH)];
    state.players[caster_idx].deck = vec![CardId::from(CARD_MARCH); 8];
    state.players[caster_idx].pure_mana = vec![
        ManaToken {
            color: ManaColor::Blue,
            source: ManaTokenSource::Effect,
            cannot_power_spells: false,
        },
        ManaToken {
            color: ManaColor::Black,
            source: ManaTokenSource::Effect,
            cannot_power_spells: false,
        },
    ];
    state.source.dice = vec![
        make_die("d_green_claim", ManaColor::Green, TimeOfDay::Night),
        make_die("d_black_wild", ManaColor::Black, TimeOfDay::Night),
    ];

    let cast_curse = enumerate_legal_actions_with_undo(&state, caster_idx, &undo)
        .actions
        .into_iter()
        .find(|a| {
            matches!(
                a,
                LegalAction::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_MANA_CLAIM
            )
        })
        .expect("Mana Claim powered must be legal at Night");
    apply_ok(&mut state, &mut undo, caster_idx, &cast_curse);
    // If ManaSourceSelect appeared (because d_black_wild is also in Source), pick the token+token payment.
    if let Some(ActivePending::Choice(c)) = &state.players[caster_idx].pending.active {
        if let ChoiceResolution::ManaSourceSelect { payments, .. } = &c.resolution {
            let tok_pair = payments
                .iter()
                .position(|p| {
                    p.sources()
                        .all(|s| matches!(s, CardManaSource::Spend(i) if i.source_type == ManaSourceType::Token))
                })
                .expect("token+token payment");
            apply_ok(
                &mut state,
                &mut undo,
                caster_idx,
                &LegalAction::ResolveChoice {
                    choice_index: tok_pair,
                },
            );
        }
    }
    // Only 1 basic die (d_green_claim), so ManaClaimModeSelect opens: pick index 0 (Burst).
    apply_ok(
        &mut state,
        &mut undo,
        caster_idx,
        &LegalAction::ResolveChoice { choice_index: 0 },
    );
    // End caster's turn -> advance to target_idx.
    apply_ok(&mut state, &mut undo, caster_idx, &LegalAction::EndTurn);

    // Target's turn: activate Mana Storm Powered (grants BlackAsAnyColor + ExtraSourceDie).
    state.players[target_idx].hand = vec![CardId::from(CARD_MANA_STORM), CardId::from(CARD_MARCH)];
    state.players[target_idx].pure_mana = vec![ManaToken {
        color: ManaColor::White,
        source: ManaTokenSource::Effect,
        cannot_power_spells: false,
    }];
    state.players[target_idx].crystals = Crystals::default();

    apply_ok(
        &mut state,
        &mut undo,
        target_idx,
        &LegalAction::PlayCardPowered {
            hand_index: 0,
            card_id: CardId::from(CARD_MANA_STORM),
            mana_color: Some(BasicManaColor::White),
        },
    );
    // Pin the free Source die to Black after Mana Storm Powered's reroll so BlackAsAnyColor pays March.
    for die in &mut state.source.dice {
        if die.taken_by_player_id.is_none() {
            die.color = ManaColor::Black;
            die.is_depleted = false;
        }
    }
    // Control on a clone: paying a Green-cost AltarTribute with the same Black wild Source die DOES trigger Green ManaCurse.
    let mut altar_control = state.clone();
    let mut altar_undo = UndoStack::new();
    // Move the other player off the starting hex so target_idx does not share a non-exempt hex.
    let other_hex = altar_control
        .map
        .hexes
        .keys()
        .find(|k| *k != &altar_control.players[target_idx].position.unwrap().key())
        .cloned()
        .expect("another hex");
    altar_control.players[caster_idx].position = Some(altar_control.map.hexes[&other_hex].coord);
    altar_control.players[target_idx].crystals = Crystals { green: 2, ..Default::default() };
    let pos = place_site_at_player(&mut altar_control, target_idx, SiteType::AncientRuins, false);
    altar_control.map.hexes.get_mut(&pos.key()).unwrap().ruins_token = Some(RuinsToken {
        token_id: RuinsTokenId::from(ALTAR_GREEN_ID),
        is_revealed: true,
    });
    let altar_action = enumerate_legal_actions_with_undo(&altar_control, target_idx, &altar_undo)
        .actions
        .into_iter()
        .find(|a| matches!(a, LegalAction::AltarTribute { .. }))
        .expect("AltarTribute must be legal with Black wild die + 2 Green crystals");
    let wounds_before_ctrl = altar_control.players[target_idx]
        .hand
        .iter()
        .filter(|c| c.as_str() == CARD_WOUND)
        .count();
    apply_ok(&mut altar_control, &mut altar_undo, target_idx, &altar_action);
    let wounds_after_ctrl = altar_control.players[target_idx]
        .hand
        .iter()
        .filter(|c| c.as_str() == CARD_WOUND)
        .count();
    assert_eq!(
        wounds_after_ctrl,
        wounds_before_ctrl + 1,
        "Control: BlackAsAnyColor paying Green AltarTribute triggers Green ManaCurse"
    );

    // Now test PlayCardPowered(March) paid with the same Black wild Source die under Green ManaCurse.
    let wounds_before = state.players[target_idx]
        .hand
        .iter()
        .filter(|c| c.as_str() == CARD_WOUND)
        .count();
    apply_ok(
        &mut state,
        &mut undo,
        target_idx,
        &LegalAction::PlayCardPowered {
            hand_index: 0,
            card_id: CardId::from(CARD_MARCH),
            mana_color: Some(BasicManaColor::Green),
        },
    );
    let wounds_after = state.players[target_idx]
        .hand
        .iter()
        .filter(|c| c.as_str() == CARD_WOUND)
        .count();
    assert_eq!(
        wounds_after,
        wounds_before + 1,
        "Paying Green card March with a Black wild Source die under BlackAsAnyColor must trigger Green ManaCurse \
         (just like Gold-as-wild and non-card BlackAsAnyColor spends)"
    );
}
