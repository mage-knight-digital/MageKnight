//! Checked transitions in 2-player Full Conquest. Only the starting hands, mana,
//! location and turn order relevant to each test are arranged.
use mk_data::cards::*;
use mk_data::scenarios::{full_conquest_2p, SCENARIO_FULL_CONQUEST_2P};
use mk_data::tactics::*;
use mk_engine::action_pipeline::apply_checked_action;
use mk_engine::legal_actions::{active_player_id, enumerate_legal_actions_with_undo};
use mk_engine::setup::{create_multiplayer_game, place_initial_tiles};
use mk_engine::undo::UndoStack;
use mk_types::enums::{Hero, ManaColor, RoundPhase, TimeOfDay};
use mk_types::ids::{CardId, TacticId};
use mk_types::legal_action::LegalAction as A;
use mk_types::modifier::ModifierEffect;
use mk_types::state::{GameState, PlayerFlags};

struct Table(GameState, UndoStack);
impl Table {
    fn fixture(seed: u32, night: bool, hand: &[&str]) -> Self {
        let mut s = create_multiplayer_game(
            seed,
            &[Hero::Arythea, Hero::Tovak],
            full_conquest_2p(),
            SCENARIO_FULL_CONQUEST_2P,
        );
        place_initial_tiles(&mut s);
        s.round = if night { 2 } else { 3 };
        s.time_of_day = if night {
            TimeOfDay::Night
        } else {
            TimeOfDay::Day
        };
        s.round_phase = RoundPhase::PlayerTurns;
        s.turn_order = vec![s.players[1].id.clone(), s.players[0].id.clone()];
        s.current_player_index = 1;
        // P0 goes second in cyclic initiative, after P1.
        s.players[0].selected_tactic = Some(TacticId::from(if night {
            TACTIC_MANA_SEARCH
        } else {
            TACTIC_THE_RIGHT_MOMENT
        }));
        s.players[1].selected_tactic = Some(TacticId::from(if night {
            TACTIC_FROM_THE_DUSK
        } else {
            TACTIC_EARLY_BIRD
        }));
        s.players[0].hand = hand.iter().map(|c| CardId::from(*c)).collect();
        s.players[1].hand = [
            CARD_MARCH,
            CARD_MARCH,
            CARD_RAGE,
            CARD_SWIFTNESS,
            CARD_STAMINA,
        ]
        .map(CardId::from)
        .to_vec();
        // Enough cards for multiple draw-ups, no duplicate starting cards.
        for p in &mut s.players {
            p.deck = mk_data::heroes::build_starting_deck(p.hero);
            for c in &p.hand {
                if let Some(index) = p.deck.iter().position(|k| k == c) {
                    p.deck.remove(index);
                }
            }
        }
        // Source contains no substitute for Blue. One Black die pays for Time Bending at night.
        for (i, d) in s.source.dice.iter_mut().enumerate() {
            d.color = match i {
                0 => ManaColor::Red,
                1 => ManaColor::Green,
                2 => ManaColor::White,
                _ if night => ManaColor::Black,
                _ => ManaColor::Green,
            };
            d.is_depleted = false;
        }
        s.players[0].crystals.blue = if night { 2 } else { 1 };
        Self(s, UndoStack::new())
    }
    fn step(&mut self, i: usize, a: A) {
        let e = self.0.action_epoch;
        println!("epoch={e} P{i} {a:?}");
        if let Err(err) = apply_checked_action(&mut self.0, &mut self.1, i, &a, e) {
            panic!(
                "action error {err:?} menu={:?} pending={:?}",
                enumerate_legal_actions_with_undo(&self.0, i, &self.1).actions,
                self.0.players[i].pending.active
            );
        }
    }
    fn basic(&mut self, i: usize, c: &str) {
        let j = self.0.players[i]
            .hand
            .iter()
            .position(|x| x.as_str() == c)
            .unwrap();
        self.step(
            i,
            A::PlayCardBasic {
                hand_index: j,
                card_id: CardId::from(c),
            },
        )
    }
    fn powered(&mut self, c: &str) {
        let a = enumerate_legal_actions_with_undo(&self.0, 0, &self.1)
            .actions
            .into_iter()
            .find(|a| matches!(a,A::PlayCardPowered{card_id,..} if card_id.as_str()==c))
            .unwrap();
        self.step(0, a);
    }
    fn choice(&mut self, j: usize) {
        self.step(0, A::ResolveChoice { choice_index: j })
    }
    fn rival(&mut self) {
        self.basic(1, CARD_MARCH);
        self.step(1, A::EndTurn)
    }
    fn turn(&self) {
        assert_eq!(active_player_id(&self.0), Some(&self.0.players[0].id));
    }
}

fn claim(extra: bool, night: bool) {
    let mut t = Table::fixture(
        978,
        night,
        &[
            CARD_MANA_CLAIM,
            if night {
                CARD_SPACE_BENDING
            } else {
                CARD_STAMINA
            },
            CARD_MARCH,
            CARD_RAGE,
            CARD_SWIFTNESS,
        ],
    );
    t.basic(0, CARD_MANA_CLAIM);
    t.choice(0);
    t.choice(1);
    assert!(t.0.players[0].pure_mana.is_empty());
    if extra {
        if night {
            t.powered(CARD_SPACE_BENDING);
        } else {
            t.step(0, A::ActivateTactic);
        }
    }
    t.step(0, A::EndTurn);
    if !extra {
        t.rival();
    }
    t.turn();
    let color =
        t.0.active_modifiers
            .iter()
            .find_map(|m| match m.effect {
                ModifierEffect::ManaClaimSustained { color, .. } => Some(ManaColor::from(color)),
                _ => None,
            })
            .expect("sustained die still held");
    assert!(t
        .0
        .source
        .dice
        .iter()
        .any(|d| d.color == color && d.taken_by_player_id.as_ref() == Some(&t.0.players[0].id)));
    println!(
        "extra={extra} night={night} claimed={color:?} balance={:?}",
        t.0.players[0].pure_mana
    );
    assert_eq!(
        t.0.players[0]
            .pure_mana
            .iter()
            .filter(|m| m.color == color)
            .count(),
        1,
        "next turn grants one token"
    );
}
#[test]
fn ordinary_turn_gets_token() {
    claim(false, false)
}
#[test]
fn right_moment_gets_token() {
    claim(true, false)
}
#[test]
fn time_bending_gets_token() {
    claim(true, true)
}

fn hand_limit(use_portal: bool) {
    let mut t = Table::fixture(
        38,
        false,
        &[
            CARD_TEMPORAL_PORTAL,
            CARD_MARCH,
            CARD_MARCH,
            CARD_RAGE,
            CARD_SWIFTNESS,
        ],
    );
    t.basic(
        0,
        if use_portal {
            CARD_TEMPORAL_PORTAL
        } else {
            CARD_MARCH
        },
    );
    t.step(0, A::EndTurn);
    println!(
        "first draw {} base {}",
        t.0.players[0].hand.len(),
        t.0.players[0].hand_limit
    );
    assert_eq!(t.0.players[0].hand.len(), if use_portal { 6 } else { 5 });
    t.rival();
    t.turn();
    t.basic(0, CARD_MARCH);
    t.step(0, A::EndTurn);
    println!(
        "second draw {} base {}",
        t.0.players[0].hand.len(),
        t.0.players[0].hand_limit
    );
    assert_eq!(t.0.players[0].hand.len(), 5, "bonus already consumed");
}
#[test]
fn control_base_hand_limit() {
    hand_limit(false)
}
#[test]
fn portal_once_only() {
    hand_limit(true)
}

fn time_bend(magic: bool) {
    let origin = if magic {
        CARD_MAGIC_TALENT
    } else {
        CARD_SPACE_BENDING
    };
    let mut t = Table::fixture(
        740,
        true,
        &[origin, CARD_STAMINA, CARD_MARCH, CARD_RAGE, CARD_SWIFTNESS],
    );
    if magic {
        t.0.offers.spells = [CARD_SPACE_BENDING, CARD_FIREBALL, CARD_CALL_TO_ARMS]
            .map(CardId::from)
            .to_vec();
        t.basic(0, CARD_MAGIC_TALENT);
        t.choice(0);
        t.choice(1);
        assert!(t.0.players[0].discard.contains(&CardId::from(CARD_STAMINA)));
        assert!(t
            .0
            .offers
            .spells
            .contains(&CardId::from(CARD_SPACE_BENDING)));
    } else {
        t.powered(CARD_SPACE_BENDING);
    }
    t.step(0, A::EndTurn);
    t.turn();
    let p = &t.0.players[0];
    assert!(p.flags.contains(PlayerFlags::IS_TIME_BENT_TURN));
    println!(
        "magic={magic} hand={:?} aside={:?}",
        p.hand, p.time_bending_set_aside_cards
    );
    assert_eq!(p.time_bending_set_aside_cards, vec![CardId::from(origin)]);
}
#[test]
fn direct_time_bending_sets_aside() {
    time_bend(false)
}
#[test]
fn borrowed_time_bending_sets_aside() {
    time_bend(true)
}

fn teleport_table(seed: u32) -> Table {
    Table::fixture(
        seed,
        false,
        &[
            CARD_SPACE_BENDING,
            CARD_MARCH,
            CARD_MARCH,
            CARD_RAGE,
            CARD_SWIFTNESS,
        ],
    )
}
fn moves(t: &Table) -> Vec<A> {
    enumerate_legal_actions_with_undo(&t.0, 0, &t.1)
        .actions
        .into_iter()
        .filter(|a| matches!(a, A::Move { .. }))
        .collect()
}

#[test]
fn space_bending_distance_bound() {
    let mut bad_maps = 0;
    let mut available = 0;
    let mut bad_steps = 0;
    for seed in 0..32 {
        let mut t = teleport_table(seed);
        t.basic(0, CARD_MARCH);
        let start = t.0.players[0].position.unwrap();
        assert!(moves(&t)
            .iter()
            .all(|a| matches!(a,A::Move{target,..} if target.distance(start)==1)));
        t.basic(0, CARD_SPACE_BENDING);
        let mut invalid = false;
        for a in moves(&t) {
            let A::Move { target, cost } = a else {
                unreachable!()
            };
            let mut s = t.0.clone();
            let mut u = UndoStack::new();
            let e = s.action_epoch;
            apply_checked_action(&mut s, &mut u, 0, &a, e).unwrap();
            assert_eq!(s.players[0].position, Some(target));
            if target.distance(start) > 2 {
                bad_steps += 1;
                invalid = true;
                println!(
                    "seed={seed} moved {start:?} -> {target:?} distance={} cost={cost}",
                    start.distance(target)
                );
            }
            available += 1;
        }
        bad_maps += usize::from(invalid);
    }
    println!("maps with illegal steps={bad_maps}/32, illegal steps={bad_steps}/{available}");
    assert_eq!(bad_steps, 0);
}
#[test]
fn space_bending_pvp() {
    for seed in 0..32 {
        let mut t = teleport_table(seed);
        let start = t.0.players[0].position.unwrap();
        let target = t.0.map.hexes.values().find(|hex| {
            hex.coord.distance(start) > 2
                && hex.site.is_none()
                && hex.terrain == mk_types::enums::Terrain::Plains
                && hex.rampaging_enemies.is_empty()
        });
        let Some(dest) = target.map(|h| h.coord) else {
            continue;
        };
        t.0.players[1].position = Some(dest);
        t.basic(0, CARD_MARCH);
        let leap = A::Move {
            target: dest,
            cost: 2,
        };
        assert!(!moves(&t).contains(&leap));
        t.basic(0, CARD_SPACE_BENDING);
        if !moves(&t).contains(&leap) {
            continue;
        }
        t.step(0, leap);
        let victim = t.0.players[1].id.clone();
        t.step(
            0,
            A::InitiatePvp {
                target_player_id: victim,
            },
        );
        assert!(t.0.pvp_combat.is_some());
        println!(
            "seed={seed}, PvP initiated from {start:?} onto {dest:?}, distance={}, Move left={}",
            start.distance(dest),
            t.0.players[0].move_points
        );
        assert!(start.distance(dest) <= 2, "overlong PvP initiation");
    }
}

#[test]
fn space_bending_explore() {
    use mk_types::hex::{HexCoord, TILE_HEX_OFFSETS};
    let mut t = teleport_table(0);
    t.basic(0, CARD_MARCH);
    t.basic(0, CARD_SPACE_BENDING);
    // A revealed countryside tile edge, one hex behind the adjacent explorer.
    let (near, dist, target) =
        t.0.map
            .hexes
            .values()
            .filter(|h| {
                h.enemies.is_empty()
                    && h.rampaging_enemies.is_empty()
                    && !matches!(
                        h.terrain,
                        mk_types::enums::Terrain::Lake | mk_types::enums::Terrain::Mountain
                    )
            })
            .find_map(|h| {
                let mut s = t.0.clone();
                s.players[0].position = Some(h.coord);
                enumerate_legal_actions_with_undo(&s, 0, &t.1)
                    .actions
                    .iter()
                    .find_map(|a| {
                        let A::Explore { target_center } = a else {
                            return None;
                        };
                        t.0.map
                            .hexes
                            .values()
                            .filter(|k| {
                                k.coord.distance(h.coord) == 1
                                    && k.enemies.is_empty()
                                    && k.rampaging_enemies.is_empty()
                                    && !matches!(
                                        k.terrain,
                                        mk_types::enums::Terrain::Lake
                                            | mk_types::enums::Terrain::Mountain
                                    )
                            })
                            .find(|k| {
                                TILE_HEX_OFFSETS
                                    .iter()
                                    .map(|v| {
                                        k.coord.distance(HexCoord::new(
                                            target_center.q + v.q,
                                            target_center.r + v.r,
                                        ))
                                    })
                                    .min()
                                    == Some(2)
                            })
                            .map(|k| (h.coord, k.coord, *target_center))
                    })
            })
            .expect("suitable two-space explore");
    println!("one away {near:?} two away {dist:?} center {target:?}");
    let mut control = Table(t.0.clone(), UndoStack::new());
    control.0.players[0].position = Some(near);
    control.step(
        0,
        A::Explore {
            target_center: target,
        },
    );
    t.0.players[0].position = Some(dist);
    t.step(
        0,
        A::Explore {
            target_center: target,
        },
    );
}

// Unmodified Solo Conquest with the level 2 starting draft. Buy the spell,
// use the three remaining Influence for a blue crystal and draw with Great Start.
fn spell_start(seed: u32) -> Option<Table> {
    use mk_data::scenarios::{apply_higher_level_variant, solo_conquest, SCENARIO_SOLO_CONQUEST};
    use mk_types::{
        enums::BasicManaColor, legal_action::HigherLevelDraftAction as D, pending::ActivePending,
    };
    let mut cfg = solo_conquest();
    apply_higher_level_variant(&mut cfg, 2, None).unwrap();
    let mut s = mk_engine::setup::create_solo_game_with_scenario(
        seed,
        Hero::Tovak,
        cfg,
        SCENARIO_SOLO_CONQUEST,
    );
    place_initial_tiles(&mut s);
    let mut u = UndoStack::new();
    let e = s.action_epoch;
    apply_checked_action(
        &mut s,
        &mut u,
        0,
        &A::ChooseLevelUpSkill {
            skill_index: 0,
            from_common_pool: false,
        },
        e,
    )
    .unwrap();
    let Some(ActivePending::HigherLevelDraft(d)) = &s.players[0].pending.active else {
        panic!()
    };
    let index = d
        .drawn_spells
        .iter()
        .position(|x| x.as_str() == CARD_SPACE_BENDING)?;
    for a in [
        A::ResolveHigherLevelDraft {
            action: D::BuySpell {
                index,
                use_crystal: false,
            },
        },
        A::ResolveHigherLevelDraft {
            action: D::BuyCrystal {
                color: BasicManaColor::Blue,
            },
        },
        A::ResolveHigherLevelDraft { action: D::Finish },
        A::SelectTactic {
            tactic_id: TACTIC_GREAT_START.into(),
        },
    ] {
        let e = s.action_epoch;
        apply_checked_action(&mut s, &mut u, 0, &a, e).unwrap();
    }
    if ![CARD_SPACE_BENDING, CARD_MARCH]
        .iter()
        .all(|x| s.players[0].hand.iter().any(|c| c.as_str() == *x))
    {
        return None;
    }
    println!(
        "seed {seed}, spell index={index}, opening={:?}",
        s.players[0].hand
    );
    let mut t = Table(s, u);
    t.basic(0, CARD_MARCH);
    t.basic(0, CARD_SPACE_BENDING);
    if enumerate_legal_actions_with_undo(&t.0, 0, &t.1)
        .actions
        .contains(&A::ResolveChoice { choice_index: 0 })
    {
        t.choice(0);
    }
    Some(t)
}
#[test]
fn unmodified_space_bending() {
    let mut t = (1..1000).find_map(spell_start).unwrap();
    let start = t.0.players[0].position.unwrap();
    let illegal = moves(&t)
        .into_iter()
        .find(|a| matches!(a,A::Move{target,..} if target.distance(start)>2));
    if let Some(a) = illegal {
        t.step(0, a);
    }
    let end = t.0.players[0].position.unwrap();
    println!(
        "start {start:?} end {end:?} cost deducted, remaining {}",
        t.0.players[0].move_points
    );
    assert!(end.distance(start) <= 2);
}
#[test]
fn sustained_claim_from_draft() {
    use mk_data::scenarios::apply_higher_level_variant;
    use mk_types::{legal_action::HigherLevelDraftAction as D, pending::ActivePending};
    for seed in 0..2000 {
        let mut cfg = full_conquest_2p();
        apply_higher_level_variant(&mut cfg, 2, None).unwrap();
        let mut s = create_multiplayer_game(
            seed,
            &[Hero::Tovak, Hero::Goldyx],
            cfg,
            SCENARIO_FULL_CONQUEST_2P,
        );
        place_initial_tiles(&mut s);
        let mut u = UndoStack::new();
        let e = s.action_epoch;
        let skill = A::ChooseLevelUpSkill {
            skill_index: 0,
            from_common_pool: false,
        };
        apply_checked_action(&mut s, &mut u, 0, &skill, e).unwrap();
        let Some(ActivePending::HigherLevelDraft(d)) = &s.players[0].pending.active else {
            panic!()
        };
        let Some(index) = d
            .drawn_spells
            .iter()
            .position(|x| x.as_str() == CARD_MANA_CLAIM)
        else {
            continue;
        };
        let done = A::ResolveHigherLevelDraft { action: D::Finish };
        for (i, a) in [
            (
                0,
                A::ResolveHigherLevelDraft {
                    action: D::BuySpell {
                        index,
                        use_crystal: false,
                    },
                },
            ),
            (0, done.clone()),
            (1, skill),
            (1, done),
        ] {
            let e = s.action_epoch;
            apply_checked_action(&mut s, &mut u, i, &a, e).unwrap();
        }
        if !s.players[0]
            .hand
            .iter()
            .any(|c| c.as_str() == CARD_MANA_CLAIM)
        {
            continue;
        }
        println!("Claim seed={seed}, index {index}");
        let mut t = Table(s, u);
        for _ in 0..2 {
            let sel = if t.0.current_tactic_selector.as_ref() == Some(&t.0.players[0].id) {
                0
            } else {
                1
            };
            t.step(
                sel,
                A::SelectTactic {
                    tactic_id: if sel == 0 {
                        TACTIC_THE_RIGHT_MOMENT
                    } else {
                        TACTIC_EARLY_BIRD
                    }
                    .into(),
                },
            );
        }
        let a = enumerate_legal_actions_with_undo(&t.0, 1, &t.1)
            .actions
            .into_iter()
            .find(|a| matches!(a, A::PlayCardSideways { .. }))
            .unwrap();
        t.step(1, a);
        t.step(1, A::EndTurn);
        t.turn();
        t.basic(0, CARD_MANA_CLAIM);
        while enumerate_legal_actions_with_undo(&t.0, 0, &t.1)
            .actions
            .contains(&A::ResolveChoice { choice_index: 0 })
        {
            let mut next = t.0.clone();
            let mut undo = t.1.clone();
            let e = next.action_epoch;
            apply_checked_action(
                &mut next,
                &mut undo,
                0,
                &A::ResolveChoice { choice_index: 1 },
                e,
            )
            .unwrap();
            if next
                .active_modifiers
                .iter()
                .any(|m| matches!(m.effect, ModifierEffect::ManaClaimSustained { .. }))
            {
                t.choice(1);
                break;
            }
            t.choice(0);
        }
        assert!(t
            .0
            .active_modifiers
            .iter()
            .any(|m| matches!(m.effect, ModifierEffect::ManaClaimSustained { .. })));
        t.step(0, A::ActivateTactic);
        t.step(0, A::EndTurn);
        t.turn();
        let color = t
            .0
            .active_modifiers
            .iter()
            .find_map(|m| match m.effect {
                ModifierEffect::ManaClaimSustained { color, .. } => Some(ManaColor::from(color)),
                _ => None,
            })
            .unwrap();
        println!(
            "extra turn {}, sustained={color:?}, mana={:?}",
            t.0.turn_number, t.0.players[0].pure_mana
        );
        assert_eq!(
            t.0.players[0]
                .pure_mana
                .iter()
                .filter(|m| m.color == color)
                .count(),
            1
        );
        return;
    }
    panic!("no draft");
}
