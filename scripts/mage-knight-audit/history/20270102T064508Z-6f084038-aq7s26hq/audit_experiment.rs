use mk_data::cards::{CARD_MANA_CLAIM, CARD_MANA_STORM, CARD_MARCH, CARD_WOUND};
use mk_data::scenarios::{apply_higher_level_variant, full_conquest_2p, SCENARIO_FULL_CONQUEST_2P};
use mk_data::tactics::{TACTIC_EARLY_BIRD, TACTIC_GREAT_START};
use mk_engine::action_pipeline::apply_checked_action;
use mk_engine::legal_actions::enumerate_legal_actions_with_undo;
use mk_engine::setup::{create_multiplayer_game, create_two_player_game, place_initial_tiles};
use mk_engine::undo::UndoStack;
use mk_types::enums::{BasicManaColor, Hero, ManaColor, RoundPhase, TimeOfDay};
use mk_types::ids::{CardId, SourceDieId, TacticId};
use mk_types::legal_action::{HigherLevelDraftAction, LegalAction};
use mk_types::pending::{ActivePending, CardManaSource, ChoiceResolution};
use mk_types::state::{Crystals, GameState, ManaToken, ManaTokenSource, SourceDie};

fn apply_ok(state: &mut GameState, undo: &mut UndoStack, pidx: usize, action: &LegalAction) {
    let epoch = state.action_epoch;
    apply_checked_action(state, undo, pidx, action, epoch)
        .unwrap_or_else(|err| panic!("checked action {action:?} for p{pidx} failed: {err:?}"));
}

fn active_pidx(state: &GameState, undo: &UndoStack) -> Option<usize> {
    (0..state.players.len())
        .find(|&i| !enumerate_legal_actions_with_undo(state, i, undo).actions.is_empty())
}

/// Passing control: paying a basic-color card (March Powered Green) with an ordinary basic Green
/// Source die under Green Mana Curse deals 1 Wound.
#[test]
fn control_1882_ordinary_basic_payment_triggers_mana_curse() {
    let mut state = create_two_player_game(42, Hero::Arythea, Hero::Tovak);
    let mut undo = UndoStack::new();
    let first_sel = state.current_tactic_selector.clone().unwrap();
    let first_idx = state.players.iter().position(|p| p.id == first_sel).unwrap();
    let second_idx = 1 - first_idx;
    apply_ok(&mut state, &mut undo, first_idx, &LegalAction::SelectTactic { tactic_id: TacticId::from(TACTIC_EARLY_BIRD) });
    apply_ok(&mut state, &mut undo, second_idx, &LegalAction::SelectTactic { tactic_id: TacticId::from(TACTIC_GREAT_START) });
    state.time_of_day = TimeOfDay::Night;

    let caster_id = state.turn_order[state.current_player_index as usize].clone();
    let caster_idx = state.players.iter().position(|p| p.id == caster_id).unwrap();
    let target_idx = 1 - caster_idx;

    state.players[caster_idx].hand = vec![CardId::from(CARD_MANA_CLAIM), CardId::from(CARD_MARCH)];
    state.players[caster_idx].deck = vec![CardId::from(CARD_MARCH); 8];
    state.players[caster_idx].pure_mana = vec![
        ManaToken { color: ManaColor::Blue, source: ManaTokenSource::Effect, cannot_power_spells: false },
        ManaToken { color: ManaColor::Black, source: ManaTokenSource::Effect, cannot_power_spells: false },
    ];
    state.source.dice = vec![
        SourceDie { id: SourceDieId::from("d_green_claim"), color: ManaColor::Green, is_depleted: false, taken_by_player_id: None },
        SourceDie { id: SourceDieId::from("d_green_pay"), color: ManaColor::Green, is_depleted: false, taken_by_player_id: None },
    ];

    let cast = enumerate_legal_actions_with_undo(&state, caster_idx, &undo)
        .actions
        .into_iter()
        .find(|a| matches!(a, LegalAction::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_MANA_CLAIM))
        .unwrap();
    apply_ok(&mut state, &mut undo, caster_idx, &cast);
    while state.players[caster_idx].pending.has_active() {
        apply_ok(&mut state, &mut undo, caster_idx, &LegalAction::ResolveChoice { choice_index: 0 });
    }
    apply_ok(&mut state, &mut undo, caster_idx, &LegalAction::EndTurn);

    state.players[target_idx].hand = vec![CardId::from(CARD_MARCH)];
    state.players[target_idx].pure_mana.clear();
    state.players[target_idx].crystals = Crystals::default();
    let wounds_before = state.players[target_idx].hand.iter().filter(|c| c.as_str() == CARD_WOUND).count();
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
    let wounds_after = state.players[target_idx].hand.iter().filter(|c| c.as_str() == CARD_WOUND).count();
    assert_eq!(wounds_after, wounds_before + 1, "ordinary basic Green payment must trigger Green Mana Curse");
}

/// Zero-injection `from_setup` failing check for #1882:
/// 2P Full Conquest + Starting at Level 7 (seed 76): P0 legally drafts Mana Claim + Blue crystal,
/// P1 legally drafts Mana Storm + White crystal. On Round 2 Night, P0 casts Mana Claim Powered on Red,
/// P1 casts Mana Storm Powered (BlackAsAnyColor) and powers Improvisation (Red) using a Black Source die.
/// Expected: +1 Wound from Red Mana Curse; Actual on HEAD: 0 Wounds.
#[test]
fn bug_1882_from_setup_black_as_any_color_card_payment_skips_mana_curse() {
    let mut cfg = full_conquest_2p();
    apply_higher_level_variant(&mut cfg, 7, None).unwrap();
    let mut s = create_multiplayer_game(76, &[Hero::Tovak, Hero::Arythea], cfg, SCENARIO_FULL_CONQUEST_2P);
    place_initial_tiles(&mut s);
    let mut undo = UndoStack::new();

    let mut p0_bought_mc = false;
    let mut p0_bought_blue = false;
    let mut p1_bought_ms = false;
    let mut p1_bought_white = false;
    while s.round_phase != RoundPhase::PlayerTurns {
        let pidx = active_pidx(&s, &undo).expect("active setup player");
        if pidx == 0 {
            if let Some(ActivePending::HigherLevelDraft(d)) = &s.players[0].pending.active {
                if !p0_bought_mc {
                    let si = d.drawn_spells.iter().position(|c| c.as_str() == CARD_MANA_CLAIM).unwrap();
                    apply_ok(&mut s, &mut undo, 0, &LegalAction::ResolveHigherLevelDraft { action: HigherLevelDraftAction::BuySpell { index: si, use_crystal: false } });
                    p0_bought_mc = true;
                    continue;
                } else if !p0_bought_blue && d.free_aas_remaining == 0 && d.influence_remaining >= 3 {
                    apply_ok(&mut s, &mut undo, 0, &LegalAction::ResolveHigherLevelDraft { action: HigherLevelDraftAction::BuyCrystal { color: BasicManaColor::Blue } });
                    p0_bought_blue = true;
                    continue;
                }
            }
        } else if pidx == 1 {
            if let Some(ActivePending::HigherLevelDraft(d)) = &s.players[1].pending.active {
                if !p1_bought_ms {
                    let ai = d.drawn_aas.iter().position(|c| c.as_str() == CARD_MANA_STORM).unwrap();
                    let act = if d.free_aas_remaining > 0 {
                        HigherLevelDraftAction::ClaimFreeAdvancedAction { index: ai }
                    } else {
                        HigherLevelDraftAction::BuyAdvancedAction { index: ai }
                    };
                    apply_ok(&mut s, &mut undo, 1, &LegalAction::ResolveHigherLevelDraft { action: act });
                    p1_bought_ms = true;
                    continue;
                } else if !p1_bought_white && d.free_aas_remaining == 0 && d.influence_remaining >= 3 {
                    apply_ok(&mut s, &mut undo, 1, &LegalAction::ResolveHigherLevelDraft { action: HigherLevelDraftAction::BuyCrystal { color: BasicManaColor::White } });
                    p1_bought_white = true;
                    continue;
                }
            }
        }
        let acts = enumerate_legal_actions_with_undo(&s, pidx, &undo).actions;
        let pick = acts
            .iter()
            .find(|a| matches!(a, LegalAction::ResolveHigherLevelDraft { action: HigherLevelDraftAction::Finish }))
            .or_else(|| acts.iter().find(|a| matches!(a, LegalAction::ResolveHigherLevelDraft { action: HigherLevelDraftAction::ClaimFreeAdvancedAction { .. } })))
            .or_else(|| acts.iter().find(|a| matches!(a, LegalAction::SelectTactic { .. })))
            .or_else(|| acts.iter().find(|a| !matches!(a, LegalAction::Undo)))
            .unwrap()
            .clone();
        apply_ok(&mut s, &mut undo, pidx, &pick);
    }

    // Advance passively through Round 1 (Day) to Round 2 (Night).
    while !(s.time_of_day == TimeOfDay::Night && s.round_phase == RoundPhase::PlayerTurns) {
        let pidx = active_pidx(&s, &undo).unwrap();
        let acts = enumerate_legal_actions_with_undo(&s, pidx, &undo).actions;
        let pick = acts
            .iter()
            .find(|a| matches!(a, LegalAction::SubsetConfirm | LegalAction::ResolveChoice { .. } | LegalAction::SelectTactic { .. } | LegalAction::AnnounceEndOfRound | LegalAction::ForfeitTurn | LegalAction::EndTurn | LegalAction::CompleteRest { .. } | LegalAction::DeclareRest))
            .or_else(|| acts.iter().find(|a| matches!(a, LegalAction::PlayCardSideways { .. } | LegalAction::PlayCardBasic { .. })))
            .or_else(|| acts.iter().find(|a| !matches!(a, LegalAction::Undo)))
            .unwrap()
            .clone();
        apply_ok(&mut s, &mut undo, pidx, &pick);
    }

    let mut cursed_color: Option<BasicManaColor> = None;
    for _ in 0..180 {
        let pidx = active_pidx(&s, &undo).unwrap();
        let acts = enumerate_legal_actions_with_undo(&s, pidx, &undo).actions;
        if pidx == 0 && cursed_color.is_none() {
            if let Some(cast_mc) = acts.iter().find(|a| matches!(a, LegalAction::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_MANA_CLAIM)).cloned() {
                apply_ok(&mut s, &mut undo, 0, &cast_mc);
                while s.players[0].pending.has_active() {
                    let pa = enumerate_legal_actions_with_undo(&s, 0, &undo).actions;
                    apply_ok(&mut s, &mut undo, 0, &pa[0]);
                }
                cursed_color = s.active_modifiers.iter().find_map(|m| match m.effect {
                    mk_types::modifier::ModifierEffect::ManaCurse { color, .. } => Some(color),
                    _ => None,
                });
                continue;
            }
        }
        if pidx == 1 {
            if let Some(cc) = cursed_color {
                let has_black_wild = s.active_modifiers.iter().any(|m| matches!(m.effect, mk_types::modifier::ModifierEffect::RuleOverride { rule: mk_types::modifier::RuleOverride::BlackAsAnyColor }));
                if !has_black_wild {
                    if let Some(cast_ms) = acts.iter().find(|a| matches!(a, LegalAction::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_MANA_STORM)).cloned() {
                        apply_ok(&mut s, &mut undo, 1, &cast_ms);
                        while s.players[1].pending.has_active() {
                            let pa = enumerate_legal_actions_with_undo(&s, 1, &undo).actions;
                            apply_ok(&mut s, &mut undo, 1, &pa[0]);
                        }
                        continue;
                    }
                } else if s.source.dice.iter().any(|d| d.color == ManaColor::Black && d.taken_by_player_id.is_none()) {
                    if let Some(play_cc) = acts.iter().find(|a| matches!(a, LegalAction::PlayCardPowered { mana_color: Some(mc), .. } if *mc == cc)).cloned() {
                        let wounds_before = s.players[1].hand.iter().filter(|c| c.as_str() == CARD_WOUND).count();
                        let black_taken_before = s.source.dice.iter().filter(|d| d.color == ManaColor::Black && d.taken_by_player_id.as_ref() == Some(&s.players[1].id)).count();
                        apply_ok(&mut s, &mut undo, 1, &play_cc);
                        let mut used_black_die = true;
                        if let Some(ActivePending::Choice(ch)) = &s.players[1].pending.active {
                            if let ChoiceResolution::ManaSourceSelect { payments, .. } = &ch.resolution {
                                if let Some(bi) = payments.iter().position(|p| matches!(p.colored_source(), CardManaSource::Spend(info) if info.color == ManaColor::Black)) {
                                    apply_ok(&mut s, &mut undo, 1, &LegalAction::ResolveChoice { choice_index: bi });
                                } else {
                                    used_black_die = false;
                                }
                            }
                        } else {
                            let black_taken_after = s.source.dice.iter().filter(|d| d.color == ManaColor::Black && d.taken_by_player_id.as_ref() == Some(&s.players[1].id)).count();
                            used_black_die = black_taken_after > black_taken_before;
                        }
                        if used_black_die {
                            let wounds_after = s.players[1].hand.iter().filter(|c| c.as_str() == CARD_WOUND).count();
                            assert_eq!(
                                wounds_after,
                                wounds_before + 1,
                                "from_setup seed 76 ({cc:?} ManaCurse, {play_cc:?}): BlackAsAnyColor card payment skipped ManaCurse! wounds {wounds_before} -> {wounds_after}"
                            );
                            return;
                        }
                    }
                }
            }
        }
        let pick = acts
            .iter()
            .find(|a| matches!(a, LegalAction::SubsetConfirm | LegalAction::ResolveChoice { .. } | LegalAction::EndTurn | LegalAction::ForfeitTurn | LegalAction::AnnounceEndOfRound | LegalAction::CompleteRest { .. } | LegalAction::DeclareRest))
            .or_else(|| acts.iter().find(|a| match a {
                LegalAction::PlayCardSideways { card_id, .. } | LegalAction::PlayCardBasic { card_id, .. } => {
                    card_id.as_str() != CARD_MANA_CLAIM && card_id.as_str() != CARD_MANA_STORM
                }
                _ => false,
            }))
            .or_else(|| acts.iter().find(|a| !matches!(a, LegalAction::Undo)))
            .unwrap()
            .clone();
        apply_ok(&mut s, &mut undo, pidx, &pick);
    }
    panic!("seed 76 failed to execute BlackAsAnyColor card payment under ManaCurse");
}
