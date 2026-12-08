//! Shared, index-preserving descriptions of pending choices.

use mk_data::enemies::get_enemy;
use mk_types::enums::{BasicManaColor, CombatType, Element};
use mk_types::ids::CardId;
use mk_types::pending::{ActivePending, ChoiceResolution};
use mk_types::state::{GameState, PlayerState};

/// An option retains its original action index when other options are filtered.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChoiceOptionDescription {
    pub choice_index: usize,
    /// The corresponding action identity, independent of current legality.
    pub action: Option<mk_types::legal_action::LegalAction>,
    pub label: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PendingDescription {
    pub label: String,
    pub options: Vec<ChoiceOptionDescription>,
    /// Legacy tactic metadata carried in the client options array, not action choices.
    pub transport_payload: Vec<String>,
}

/// Describe pending state without changing legal-action enumeration or visibility.
pub fn describe_pending(
    active: &ActivePending,
    player: &PlayerState,
    state: &GameState,
) -> PendingDescription {
    let labels = pending_options(active, player, state);
    let (labels, transport_payload) = if matches!(active, ActivePending::TacticDecision(_)) {
        (Vec::new(), labels)
    } else {
        (labels, Vec::new())
    };
    PendingDescription {
        label: pending_label(active).to_string(),
        transport_payload,
        options: labels
            .into_iter()
            .enumerate()
            .map(|(choice_index, label)| ChoiceOptionDescription {
                choice_index,
                action: crate::choice_identity::option_action_identity(
                    active,
                    player,
                    choice_index,
                ),
                label,
            })
            .collect(),
    }
}

/// Describe one ResolveChoice action by its original index.
pub fn describe_choice_option(
    active: &ActivePending,
    player: &PlayerState,
    state: &GameState,
    index: usize,
) -> Option<String> {
    match active {
        ActivePending::Choice(choice) => {
            let effect = choice.options.get(index)?;
            let player_idx = state
                .players
                .iter()
                .position(|candidate| candidate.id == player.id);
            let label = player_idx
                .and_then(|idx| describe_choice_resolution(&choice.resolution, index, state, idx))
                .or_else(|| effect.describe())
                .unwrap_or_else(|| effect_summary(effect));
            if matches!(
                choice.resolution,
                ChoiceResolution::PureMagicConsume { .. }
                    | ChoiceResolution::DiscardThenContinue { .. }
            ) {
                Some(effect.describe().map_or(label.clone(), |description| {
                    format!("{} → {}", label, description)
                }))
            } else {
                Some(label)
            }
        }
        ActivePending::UnitAbilityChoice { options, .. } => {
            options.get(index).map(describe_unit_choice)
        }
        ActivePending::SelectCombatEnemy {
            eligible_enemy_ids, ..
        } => eligible_enemy_ids
            .get(index)
            .map(|id| format!("Target {}", enemy_name_from_instance(id, state))),
        ActivePending::DeepMineChoice { colors } => colors
            .get(index)
            .map(|color| format!("{:?} crystal", color)),
        // All other pending kinds use different legal action types.
        _ => None,
    }
}

/// A short heading that does not require formatting individual options.
pub fn pending_label(active: &ActivePending) -> &'static str {
    match active {
        ActivePending::Choice(choice) => {
            if matches!(
                choice.resolution,
                ChoiceResolution::DiscardThenContinue { .. }
            ) {
                "Choose a card to discard"
            } else {
                "Choose an option"
            }
        }
        ActivePending::DiscardForBonus(_) => "Discard for bonus",
        ActivePending::Decompose(_) => "Decompose a card",
        ActivePending::MaximalEffect(_) => "Maximal effect choice",
        ActivePending::BookOfWisdom(bow) => match bow.phase {
            mk_types::pending::BookOfWisdomPhase::SelectCard => {
                "Book of Wisdom: Choose a card to throw away"
            }
            mk_types::pending::BookOfWisdomPhase::SelectFromOffer => match bow.mode {
                mk_types::pending::EffectMode::Basic => "Book of Wisdom: Choose an Advanced Action",
                mk_types::pending::EffectMode::Powered => "Book of Wisdom: Choose a Spell",
            },
        },
        ActivePending::Training(t) => match t.phase {
            mk_types::pending::BookOfWisdomPhase::SelectCard => {
                "Training: Choose a card to throw away"
            }
            mk_types::pending::BookOfWisdomPhase::SelectFromOffer => match t.mode {
                mk_types::pending::EffectMode::Basic => {
                    "Training: Choose an Advanced Action (to discard)"
                }
                mk_types::pending::EffectMode::Powered => {
                    "Training: Choose an Advanced Action (to hand)"
                }
            },
        },
        ActivePending::TacticDecision(_) => "Tactic decision",
        ActivePending::LevelUpReward(_) => "Level-up reward",
        ActivePending::DeepMineChoice { .. } => "Deep mine crystal",
        ActivePending::GladeWoundChoice => "Glade wound location",
        ActivePending::BannerProtectionChoice => "Banner of Protection",
        ActivePending::SourceOpeningReroll { .. } => "Source opening reroll",
        ActivePending::Meditation(_) => "Meditation",
        ActivePending::PlunderDecision => "Plunder decision",
        ActivePending::UnitMaintenance(_) => "Unit maintenance",
        ActivePending::TerrainCostReduction(_) => "Terrain cost reduction",
        ActivePending::CardEndTurnEffect(pending) => match pending.effect {
            mk_types::effect::CardEndTurnEffect::OfferDiscardReclaim { .. } => {
                "Crystal joy reclaim"
            }
            mk_types::effect::CardEndTurnEffect::OfferDeckPlacement { .. } => {
                "Card end-turn effect"
            }
        },
        ActivePending::UnitAbilityChoice { .. } => "Unit ability choice",
        ActivePending::SubsetSelection(ss) => match &ss.kind {
            mk_types::pending::SubsetSelectionKind::ManaSearch { .. } => "Select dice to reroll",
            mk_types::pending::SubsetSelectionKind::AttackTargets { .. } => "Select attack targets",
            mk_types::pending::SubsetSelectionKind::RestWoundDiscard { .. } => {
                "Select wounds to discard"
            }
            mk_types::pending::SubsetSelectionKind::Rethink
            | mk_types::pending::SubsetSelectionKind::MidnightMeditation => "Select cards",
        },
        ActivePending::SelectCombatEnemy { .. } => "Select combat enemy",
        ActivePending::SiteRewardChoice { reward, .. } => match reward {
            mk_types::pending::SiteReward::Spell { .. } => "Select a spell from the offer",
            mk_types::pending::SiteReward::AdvancedAction { .. } => {
                "Select an advanced action from the offer"
            }
            mk_types::pending::SiteReward::Unit => "Select a unit reward",
            mk_types::pending::SiteReward::Artifact { .. }
            | mk_types::pending::SiteReward::CrystalRoll { .. }
            | mk_types::pending::SiteReward::Fame { .. }
            | mk_types::pending::SiteReward::Compound { .. }
            | mk_types::pending::SiteReward::DungeonRoll => "Select reward",
        },
        ActivePending::TomeOfAllSpells(_) => "Tome of All Spells",
        ActivePending::CircletOfProficiency(_) => "Circlet of Proficiency",
        ActivePending::ArtifactSelection(_) => "Select artifact to keep",
        ActivePending::CrystalRollColorChoice { .. } => "Choose crystal color",
    }
}

fn pending_options(active: &ActivePending, player: &PlayerState, state: &GameState) -> Vec<String> {
    match active {
        ActivePending::Choice(choice) => (0..choice.options.len())
            .map(|index| {
                describe_choice_option(active, player, state, index)
                    .unwrap_or_else(|| format!("Choose option {}", index + 1))
            })
            .collect(),
        ActivePending::UnitAbilityChoice { options, .. } => (0..options.len())
            .map(|index| {
                describe_choice_option(active, player, state, index)
                    .unwrap_or_else(|| format!("Choose option {}", index + 1))
            })
            .collect(),
        ActivePending::SelectCombatEnemy {
            eligible_enemy_ids, ..
        } => (0..eligible_enemy_ids.len())
            .map(|index| {
                describe_choice_option(active, player, state, index)
                    .unwrap_or_else(|| format!("Choose option {}", index + 1))
            })
            .collect(),
        ActivePending::DeepMineChoice { colors } => (0..colors.len())
            .map(|index| {
                describe_choice_option(active, player, state, index)
                    .unwrap_or_else(|| format!("Choose option {}", index + 1))
            })
            .collect(),
        ActivePending::TacticDecision(mk_types::pending::PendingTacticDecision::SparingPower) => {
            vec![player.tactic_state.sparing_power_stored.len().to_string()]
        }
        ActivePending::TacticDecision(mk_types::pending::PendingTacticDecision::LongNight {
            draw_limit,
        }) => {
            vec![draw_limit.to_string()]
        }
        ActivePending::BannerProtectionChoice => {
            let wounds = player.wounds_received_this_turn;
            let total = wounds.hand + wounds.discard;
            vec![
                format!(
                    "Remove all {} wound{} (destroy Banner of Protection)",
                    total,
                    if total == 1 { "" } else { "s" }
                ),
                "Keep wounds (keep Banner of Protection)".to_string(),
            ]
        }
        ActivePending::Training(t) => match t.phase {
            mk_types::pending::BookOfWisdomPhase::SelectCard => player
                .hand
                .iter()
                .map(|cid| format!("Throw away {}", card_display_name(cid)))
                .collect(),
            mk_types::pending::BookOfWisdomPhase::SelectFromOffer => t
                .available_offer_cards
                .iter()
                .map(|cid| format!("Gain {}", card_display_name(cid)))
                .collect(),
        },
        ActivePending::BookOfWisdom(bow) => match bow.phase {
            mk_types::pending::BookOfWisdomPhase::SelectCard => player
                .hand
                .iter()
                .map(|cid| format!("Throw away {}", card_display_name(cid)))
                .collect(),
            mk_types::pending::BookOfWisdomPhase::SelectFromOffer => bow
                .available_offer_cards
                .iter()
                .map(|cid| format!("Gain {}", card_display_name(cid)))
                .collect(),
        },
        ActivePending::SubsetSelection(ss) => match &ss.kind {
            mk_types::pending::SubsetSelectionKind::ManaSearch {
                rerollable_die_indices,
            } => rerollable_die_indices
                .iter()
                .map(|&die_idx| {
                    state
                        .source
                        .dice
                        .get(die_idx)
                        .map(|die| {
                            if die.is_depleted {
                                format!("{:?} die (depleted)", die.color)
                            } else {
                                format!("{:?} die", die.color)
                            }
                        })
                        .unwrap_or_else(|| format!("Die {}", die_idx + 1))
                })
                .collect(),
            mk_types::pending::SubsetSelectionKind::Rethink
            | mk_types::pending::SubsetSelectionKind::MidnightMeditation
            | mk_types::pending::SubsetSelectionKind::AttackTargets { .. }
            | mk_types::pending::SubsetSelectionKind::RestWoundDiscard { .. } => Vec::new(),
        },
        // These pending kinds use other action identities and expose no indexed labels.
        ActivePending::DiscardForBonus(_)
        | ActivePending::Decompose(_)
        | ActivePending::MaximalEffect(_)
        | ActivePending::TacticDecision(
            mk_types::pending::PendingTacticDecision::ManaSteal
            | mk_types::pending::PendingTacticDecision::Preparation { .. },
        )
        | ActivePending::LevelUpReward(_)
        | ActivePending::GladeWoundChoice
        | ActivePending::SourceOpeningReroll { .. }
        | ActivePending::Meditation(_)
        | ActivePending::PlunderDecision
        | ActivePending::UnitMaintenance(_)
        | ActivePending::TerrainCostReduction(_)
        | ActivePending::CardEndTurnEffect(_)
        | ActivePending::SiteRewardChoice { .. }
        | ActivePending::TomeOfAllSpells(_)
        | ActivePending::CircletOfProficiency(_)
        | ActivePending::ArtifactSelection(_)
        | ActivePending::CrystalRollColorChoice { .. } => Vec::new(),
    }
}

fn card_display_name(card_id: &CardId) -> String {
    mk_data::cards::get_card(card_id.as_str())
        .map(|def| def.name.to_string())
        .unwrap_or_else(|| card_id.to_string())
}

fn enemy_name_from_instance(instance_id: &str, state: &GameState) -> String {
    let enemy = state.combat.as_ref().and_then(|combat| {
        combat
            .enemies
            .iter()
            .find(|enemy| enemy.instance_id.as_str() == instance_id)
    });
    match enemy {
        Some(enemy) if enemy.is_summoner_hidden => "hidden enemy".to_string(),
        Some(enemy) => get_enemy(enemy.enemy_id.as_str())
            .map(|definition| definition.name.to_string())
            .unwrap_or_else(|| instance_id.to_string()),
        None => instance_id.to_string(),
    }
}

fn effect_summary(effect: &mk_types::effect::CardEffect) -> String {
    use mk_types::effect::CardEffect;
    match effect {
        CardEffect::GainMove { amount } => format!("+{} Move", amount),
        CardEffect::GainInfluence { amount } => format!("+{} Influence", amount),
        CardEffect::GainAttack {
            amount,
            combat_type,
            element,
        } => {
            let ct = match combat_type {
                CombatType::Melee => "",
                CombatType::Ranged => "Ranged ",
                CombatType::Siege => "Siege ",
            };
            format!("+{} {}Attack {:?}", amount, ct, element)
        }
        CardEffect::GainBlock { amount, element } => format!("+{} Block {:?}", amount, element),
        CardEffect::GainHealing { amount } => format!("+{} Heal", amount),
        CardEffect::GainMana { color, amount } => format!("Gain {} {:?} mana", amount, color),
        CardEffect::DrawCards { count } => format!("Draw {} cards", count),
        CardEffect::GainFame { amount } => format!("Gain {} fame", amount),
        CardEffect::ChangeReputation { amount } => format!("Rep {:+}", amount),
        CardEffect::GainCrystal { color } => match color {
            Some(c) => format!("Gain {:?} crystal", c),
            None => "Gain crystal".into(),
        },
        CardEffect::TakeWound => "Take wound".into(),
        CardEffect::ConvertManaToCrystal => "Crystallize".into(),
        CardEffect::Noop => "Nothing".into(),
        other => format!("{:?}", other),
    }
}

fn altem_mana_cost(cost: mk_types::pending::AltemMagesManaScaling) -> &'static str {
    use mk_types::pending::AltemMagesManaScaling;
    match cost {
        AltemMagesManaScaling::Free => "free",
        AltemMagesManaScaling::Blue => "spend Blue mana",
        AltemMagesManaScaling::Red => "spend Red mana",
        AltemMagesManaScaling::Both => "spend Blue and Red mana",
    }
}

pub(crate) fn describe_unit_choice(option: &mk_types::pending::UnitAbilityChoiceOption) -> String {
    use mk_types::pending::UnitAbilityChoiceOption;
    fn elem(e: &Element) -> &str {
        match e {
            Element::Physical => "Physical",
            Element::Fire => "Fire",
            Element::Ice => "Ice",
            Element::ColdFire => "ColdFire",
        }
    }
    fn color(c: &BasicManaColor) -> &str {
        match c {
            BasicManaColor::White => "White",
            BasicManaColor::Blue => "Blue",
            BasicManaColor::Red => "Red",
            BasicManaColor::Green => "Green",
        }
    }
    match option {
        UnitAbilityChoiceOption::GainMove { value } => format!("Move {}", value),
        UnitAbilityChoiceOption::GainInfluence { value } => format!("Influence {}", value),
        UnitAbilityChoiceOption::GainAttack { value, element } => {
            format!("Attack {} {}", value, elem(element))
        }
        UnitAbilityChoiceOption::GainBlock { value, element } => {
            format!("Block {} {}", value, elem(element))
        }
        UnitAbilityChoiceOption::GainManaToken { color: c } => format!("Gain {} Mana", color(c)),
        UnitAbilityChoiceOption::GainColdFireAttack { value, mana_cost } => {
            format!(
                "ColdFire Attack {} ({})",
                value,
                altem_mana_cost(*mana_cost)
            )
        }
        UnitAbilityChoiceOption::GainColdFireBlock { value, mana_cost } => {
            format!("ColdFire Block {} ({})", value, altem_mana_cost(*mana_cost))
        }
        UnitAbilityChoiceOption::TransformAttacksToColdFire => {
            "Transform Attacks to ColdFire".into()
        }
        UnitAbilityChoiceOption::AddSiegeToAllAttacks => "Add Siege to All Attacks".into(),
        UnitAbilityChoiceOption::ScoutPeekHex {
            coord, enemy_index, ..
        } => {
            format!(
                "Scout enemy {} at ({}, {})",
                enemy_index + 1,
                coord.q,
                coord.r
            )
        }
        UnitAbilityChoiceOption::ScoutPeekPile { color, .. } => {
            format!("Scout {:?} draw pile", color)
        }
    }
}

/// Describe specialized resolutions before falling back to their effect descriptions.
pub(crate) fn describe_choice_resolution(
    resolution: &mk_types::pending::ChoiceResolution,
    choice_index: usize,
    state: &GameState,
    player_idx: usize,
) -> Option<String> {
    use mk_types::pending::ChoiceResolution;
    match resolution {
        ChoiceResolution::BloodBasicManaSelect { .. }
        | ChoiceResolution::BloodBasicAaSelect { .. }
        | ChoiceResolution::BloodPoweredWoundSelect
        | ChoiceResolution::BloodPoweredAaSelect => {
            crate::effect_queue::describe_blood_of_ancients_choice(resolution, choice_index, state)
        }
        ChoiceResolution::PowerOfCrystalsGainColor { eligible_colors }
        | ChoiceResolution::CrystalMasteryGainColor { eligible_colors } => eligible_colors
            .get(choice_index)
            .map(|c| format!("Gain {:?} crystal", c)),
        ChoiceResolution::ManaMeltdownColorSelect { available_colors } => available_colors
            .get(choice_index)
            .map(|c| format!("Sacrifice {:?} crystals", c)),
        ChoiceResolution::UniversalPowerMana { available_colors } => available_colors
            .get(choice_index)
            .map(|c| format!("Spend {:?} mana", c)),
        ChoiceResolution::ManaStormDieSelect { die_colors, .. } => die_colors
            .get(choice_index)
            .map(|c| crate::effect_queue::describe_mana_storm_die(*c)),
        ChoiceResolution::ManaClaimDieSelect { die_colors, .. } => die_colors
            .get(choice_index)
            .map(|c| format!("Claim {:?} die", c)),
        ChoiceResolution::SpellForgeCrystal { spell_entries, .. } => spell_entries
            .get(choice_index)
            .map(|(_, c)| crate::effect_queue::describe_spell_forge_crystal(*c)),
        ChoiceResolution::ReadyUnitTarget {
            eligible_unit_indices,
        } => eligible_unit_indices.get(choice_index).and_then(|&idx| {
            state.players[player_idx]
                .units
                .get(idx)
                .map(|u| format!("Ready {}", u.unit_id))
        }),
        ChoiceResolution::HealUnitTarget {
            eligible_unit_indices,
        } => eligible_unit_indices.get(choice_index).and_then(|&idx| {
            state.players[player_idx]
                .units
                .get(idx)
                .map(|u| format!("Heal {}", u.unit_id))
        }),
        ChoiceResolution::EnergyFlowTarget {
            eligible_unit_indices,
            ..
        }
        | ChoiceResolution::SelectUnitModifier {
            eligible_unit_indices,
        } => eligible_unit_indices.get(choice_index).and_then(|&idx| {
            state.players[player_idx]
                .units
                .get(idx)
                .map(|u| format!("Select {}", u.unit_id))
        }),
        ChoiceResolution::ReadyUnitsBudgetSelect {
            eligible_unit_indices,
            remaining_levels,
        } => {
            if choice_index == 0 {
                Some("Done".to_string())
            } else {
                eligible_unit_indices
                    .get(choice_index - 1)
                    .and_then(|&idx| {
                        state.players[player_idx]
                            .units
                            .get(idx)
                            .map(|u| format!("Ready {} (budget: {})", u.unit_id, remaining_levels))
                    })
            }
        }
        ChoiceResolution::CallToArmsUnitSelect {
            eligible_unit_indices,
        }
        | ChoiceResolution::FreeRecruitTarget {
            eligible_unit_indices,
        } => eligible_unit_indices.get(choice_index).and_then(|&idx| {
            state
                .offers
                .units
                .get(idx)
                .map(|offered_unit_id| format!("Select {}", offered_unit_id))
        }),
        ChoiceResolution::CallToArmsAbilitySelect { ability_entries } => ability_entries
            .get(choice_index)
            .map(|(_, effect)| {
                effect.describe().unwrap_or_else(|| {
                    crate::effect_queue::describe_call_to_arms_ability(effect)
                })
            }),
        ChoiceResolution::DuelingTarget { eligible_enemy_ids }
        | ChoiceResolution::KnowYourPreyTarget { eligible_enemy_ids }
        | ChoiceResolution::NaturesVengeanceTarget {
            eligible_enemy_ids, ..
        } => eligible_enemy_ids
            .get(choice_index)
            .map(|id| format!("Target {}", enemy_name_from_instance(id, state))),
        ChoiceResolution::CurseTarget { eligible_enemy_ids } => eligible_enemy_ids
            .get(choice_index)
            .map(|id| format!("Curse {}", enemy_name_from_instance(id, state))),
        ChoiceResolution::PossessEnemyTarget { eligible_enemy_ids } => eligible_enemy_ids
            .get(choice_index)
            .map(|id| format!("Possess {}", enemy_name_from_instance(id, state))),
        ChoiceResolution::ForkedLightningTarget {
            remaining,
            already_targeted,
        } => {
            if let Some(ref combat) = state.combat {
                let eligible: Vec<String> = combat
                    .enemies
                    .iter()
                    .filter(|e| {
                        !e.is_defeated
                            && !already_targeted.contains(&e.instance_id.as_str().to_string())
                    })
                    .map(|e| e.instance_id.as_str().to_string())
                    .collect();
                if *remaining < 3 && choice_index == eligible.len() {
                    Some("Done".to_string())
                } else {
                    eligible
                        .get(choice_index)
                        .map(|id| format!("Target {}", enemy_name_from_instance(id, state)))
                }
            } else {
                None
            }
        }
        ChoiceResolution::WingsOfNightTarget {
            eligible_enemy_ids,
            targets_so_far,
        } => {
            if *targets_so_far > 0 && choice_index == 0 {
                Some("Done".to_string())
            } else {
                let offset = if *targets_so_far > 0 { 1 } else { 0 };
                eligible_enemy_ids
                    .get(choice_index - offset)
                    .map(|id| format!("Target {}", enemy_name_from_instance(id, state)))
            }
        }
        // Card-targeting resolutions
        ChoiceResolution::BoostTarget {
            eligible_hand_indices,
        } => eligible_hand_indices.get(choice_index).and_then(|&idx| {
            state.players[player_idx]
                .hand
                .get(idx)
                .map(|cid| format!("Boost {}", cid))
        }),
        ChoiceResolution::DiscardThenContinue { eligible_indices } => {
            eligible_indices.get(choice_index).and_then(|&idx| {
                state.players[player_idx]
                    .hand
                    .get(idx)
                    .map(|cid| format!("Discard {}", card_display_name(cid)))
            })
        }
        ChoiceResolution::ShapeshiftCardSelect { options } => options
            .get(choice_index)
            .map(|opt| format!("Transform {}", opt.card_id)),
        ChoiceResolution::DiscardForCrystalSelect {
            eligible_card_ids,
            optional,
        } => {
            if *optional && choice_index == 0 {
                Some("Skip".to_string())
            } else {
                let offset = if *optional { 1 } else { 0 };
                eligible_card_ids
                    .get(choice_index - offset)
                    .map(|cid| format!("Discard {}", cid))
            }
        }
        ChoiceResolution::InvocationDiscard { options } => options
            .get(choice_index)
            .map(|opt| {
                let action = if opt.is_wound { "Throw away" } else { "Discard" };
                format!("{} {} for {:?} mana", action, opt.card_id, opt.mana_color)
            }),
        ChoiceResolution::MagicTalentSpellSelect { spell_entries } => {
            crate::effect_queue::describe_magic_talent_spell(spell_entries, choice_index)
        }
        ChoiceResolution::MagicTalentGainSelect { gain_entries } => {
            crate::effect_queue::describe_magic_talent_gain(gain_entries, choice_index)
        }
        // Mana/token-targeting resolutions
        ChoiceResolution::PureMagicConsume { token_colors } => token_colors
            .get(choice_index)
            .map(|c| format!("Spend {:?} mana", c)),
        ChoiceResolution::ManaBoltTokenSelect { token_options } => token_options
            .get(choice_index)
            .map(|(color, combat_type, element, amount)| {
                format!(
                    "Spend {:?} mana → {} {:?} {:?} Attack",
                    color, amount, combat_type, element
                )
            }),
        ChoiceResolution::SacrificePairSelect { pair_options } => pair_options
            .get(choice_index)
            .map(|(a, b, combat_type, element, amount, count)| {
                format!(
                    "Sacrifice {} {:?}+{:?} pair(s) → {} {:?} {:?} Attack",
                    count,
                    a,
                    b,
                    amount * count,
                    combat_type,
                    element
                )
            }),
        ChoiceResolution::RegenerateMana { sources, .. } => {
            sources.get(choice_index).map(|src| match src {
                mk_types::pending::RegenerateManaSource::Token(c) => format!("Spend {:?} token", c),
                mk_types::pending::RegenerateManaSource::Crystal(c) => {
                    format!("Spend {:?} crystal", c)
                }
                mk_types::pending::RegenerateManaSource::SourceDie(c) => {
                    format!("Take {:?} die", c)
                }
            })
        }
        ChoiceResolution::ManaSourceSelect { payments, .. } => payments
            .get(choice_index)
            .map(mk_types::pending::CardManaPayment::describe),
        ChoiceResolution::PolarizationConvert { options } => options.get(choice_index).map(|opt| {
            format!(
                "{:?} {:?} → {:?}",
                opt.source_type, opt.source_color, opt.target_color
            )
        }),
        ChoiceResolution::MindReadColorSelect { eligible_colors } => eligible_colors
            .get(choice_index)
            .map(|color| format!("Gain {:?} crystal", color)),
        ChoiceResolution::ManaClaimModeSelect { color, .. } => Some(if choice_index == 0 {
            format!("Burst: gain 3 {:?} tokens", color)
        } else {
            format!("Sustained: gain 1 {:?} token/turn", color)
        }),
        ChoiceResolution::SecretWaysLake | ChoiceResolution::SongOfWindLake => {
            Some(if choice_index == 0 {
                "Skip".to_string()
            } else {
                "Pay Blue mana for lake movement".to_string()
            })
        }
        ChoiceResolution::RitualOfPainDiscard { .. } => Some(if choice_index == 0 {
            "Skip".to_string()
        } else {
            format!("Discard {} wound(s)", choice_index)
        }),
        ChoiceResolution::CurseMode { .. } => Some(if choice_index == 0 {
            "Attack -2".to_string()
        } else {
            "Armor -1".to_string()
        }),
        ChoiceResolution::CurseAttackIndex { .. } => {
            Some(format!("Target attack {}", choice_index + 1))
        }
        ChoiceResolution::PuppetMasterSelectToken { token_indices } => {
            token_indices.get(choice_index).and_then(|&idx| {
                state.players[player_idx]
                    .kept_enemy_tokens
                    .get(idx)
                    .map(|eid| format!("Use {} token", eid.name))
            })
        }
        ChoiceResolution::PuppetMasterUseMode {
            attack_value,
            attack_element,
            block_value,
            block_element,
            ..
        } => Some(if choice_index == 0 {
            format!("{} {:?} Attack", attack_value, attack_element)
        } else {
            format!("{} {:?} Block", block_value, block_element)
        }),
        ChoiceResolution::ShapeshiftTypeSelect {
            original_type,
            amount,
            ..
        } => {
            use mk_types::modifier::ShapeshiftTarget;
            let all = [
                ShapeshiftTarget::Move,
                ShapeshiftTarget::Attack,
                ShapeshiftTarget::Block,
            ];
            let available: Vec<_> = all.iter().filter(|&&t| t != *original_type).collect();
            available
                .get(choice_index)
                .map(|t| format!("{} {:?}", amount, t))
        }
        ChoiceResolution::KnowYourPreyOption { options, .. } => {
            options.get(choice_index).map(ToString::to_string)
        }
        ChoiceResolution::SourceOpeningDieSelect { die_ids } => {
            if choice_index == 0 {
                Some("Skip".to_string())
            } else {
                die_ids.get(choice_index - 1).and_then(|die_id| {
                    state
                        .source
                        .dice
                        .iter()
                        .find(|d| d.id.as_str() == die_id.as_str())
                        .map(|die| format!("Reroll {:?} die", die.color))
                })
            }
        }
        ChoiceResolution::PeacefulMomentConversion { option_map, .. } => {
            crate::effect_queue::describe_peaceful_moment_choice(
                option_map,
                choice_index,
                state,
                player_idx,
            )
        }
        ChoiceResolution::MysteriousBoxUse {
            revealed_artifact_id,
        } => Some(match choice_index {
            0 => format!("Use {} (basic)", revealed_artifact_id),
            1 => format!("Use {} (powered)", revealed_artifact_id),
            _ => format!("Skip {}", revealed_artifact_id),
        }),
        ChoiceResolution::Standard
        | ChoiceResolution::CrystallizeConsume
        | ChoiceResolution::ManaDrawTakeDie { .. }
        | ChoiceResolution::ManaOverloadColorSelect
        | ChoiceResolution::MasterOfChaosGoldChoice => None,
    }
}
