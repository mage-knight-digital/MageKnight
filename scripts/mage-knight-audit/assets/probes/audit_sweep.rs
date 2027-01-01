// Adapted from 2026-12-30 audit sweep with new state, score and rejection invariants.
use mk_data::scenarios::*;
use mk_engine::{
    action_pipeline::apply_checked_action,
    legal_actions::enumerate_legal_actions_with_undo as legal, setup::*, undo::UndoStack,
};
use mk_types::{
    enums::{Hero, Team},
    legal_action::LegalAction as L,
    rng::RngState,
    scoring::ExpansionId::*,
};
fn weight(a: &L) -> usize {
    match a {
        L::Undo => 0,
        L::Explore { .. }
        | L::InitiatePvp { .. }
        | L::EnterSite
        | L::EnterMazePath { .. }
        | L::RecruitUnit { .. }
        | L::UseSkill { .. }
        | L::ActivateUnit { .. }
        | L::ChallengeRampaging { .. }
        | L::ProposeCooperativeAssault { .. } => 48,
        L::Move { .. }
        | L::BeginInteraction
        | L::PlayCardPowered { .. }
        | L::DeclareBlock { .. }
        | L::AssignDamageToUnit { .. }
        | L::SubsetConfirm
        | L::ConfirmRampagingChallenge
        | L::ResolveAttack => 11,
        L::EndTurn
        | L::DeclareRest
        | L::EndCombatPhase
        | L::AnnounceEndOfRound
        | L::PlayCardSideways { .. }
        | L::EndMovement => 1,
        L::SubsetSelect { .. } => 3,
        _ => 5,
    }
}
fn walk(id: &str, seed: u32) {
    let mut cfg = get_scenario(id).unwrap();
    let mut r = RngState::new(seed + 2034);
    let mut heroes = vec![Hero::Arythea, Hero::Tovak, Hero::Goldyx, Hero::Norowas];
    if cfg.min_players > 4 || seed % 2 == 0 {
        cfg.enabled_expansions = vec![LostLegion, Krang, ShadesOfTezla];
        heroes.extend([Hero::Wolfhawk, Hero::Krang, Hero::Braevalar]);
    }
    let shift = r.random_index(heroes.len()).unwrap();
    heroes.rotate_left(shift);
    let n = if cfg.teams_enabled {
        4
    } else if seed % 3 == 0 {
        cfg.max_players.min(heroes.len() as u32)
    } else {
        cfg.min_players
    } as usize;
    let team = [Team::TeamA, Team::TeamB, Team::TeamA, Team::TeamB];
    let init = if n == 1 {
        try_create_solo_game_with_scenario(seed, heroes[0], cfg, id)
    } else {
        try_create_multiplayer_game_with_teams(
            seed,
            &heroes[..n],
            cfg.teams_enabled.then_some(&team[..]),
            cfg,
            id,
        )
    };
    let mut s = match init {
        Ok(s) => s,
        Err(e) => {
            println!("SKIP {id} {seed} {e:?}");
            return;
        }
    };
    place_initial_tiles(&mut s);
    let mut u = UndoStack::new();
    println!(
        "SETUP {id} {seed} n={n} artifacts={}",
        s.decks.artifact_deck.len()
    );
    let mut replay = s.clone();
    let mut tape = UndoStack::new();
    let (mut compares, mut score_checks, mut rejected) = (0, 0, 0);
    let mut probes = 0;
    let mut errors = 0;
    let mut alerts = 0;
    let detail = std::env::var("DETAIL").is_ok();
    let mut done = "limit";
    let mut steps = 0;
    for step in 0..1100 {
        steps = step;
        if s.game_ended {
            done = "end";
            break;
        }
        if n == 1 {
            let live = mk_engine::scoring::calculate_solo_live_score(&s);
            let final_score = mk_engine::scoring::calculate_final_scores(&s);
            let pr = &final_score.player_results[0];
            score_checks += 1;
            if live.total_score != pr.total_score {
                println!(
                    "SCORE {id} {seed} {step} {} vs {}",
                    live.total_score, pr.total_score
                );
            }
        }
        for p in &s.players {
            for count in [
                p.crystals.white,
                p.crystals.blue,
                p.crystals.green,
                p.crystals.red,
            ] {
                assert!(count <= 3);
            }
        }
        let mut opts = vec![];
        for i in 0..n {
            let set = legal(&s, i, &u);
            for a in set.actions {
                opts.push((i, a));
            }
        }
        let total = opts.iter().map(|(_, a)| weight(a)).sum::<usize>();
        if total == 0 {
            println!(
                "STUCK {id} {seed} {step} round={} phase={:?} opts={opts:?}",
                s.round, s.round_phase
            );
            done = "stuck";
            break;
        }
        let mut k = r.random_index(total).unwrap();
        let mut chosen = opts
            .iter()
            .position(|(_, a)| {
                if k < weight(a) {
                    true
                } else {
                    k -= weight(a);
                    false
                }
            })
            .unwrap();
        let mut next = None;
        for (j, (i, a)) in opts.iter().enumerate() {
            if j != chosen && !detail && step % 3 != 0 && opts.len() > 5 {
                continue;
            }
            if opts[..j].contains(&(*i, a.clone())) && alerts < 4 {
                println!("DUP {id} {seed} {step} {i} {a:?}");
                alerts += 1;
            }
            let mut t = s.clone();
            let mut v = u.clone();
            probes += 1;
            match apply_checked_action(&mut t, &mut v, *i, a, s.action_epoch) {
                Ok(res) => {
                    if alerts < 8
                        && !matches!(a, L::Undo)
                        && v.can_undo()
                        && (s.rng != t.rng || t.players[*i].deck.len() < s.players[*i].deck.len())
                    {
                        println!(
                            "REVEAL {id} {seed} {step} {i} {a:?} rng={} deck={}→{} undo={}",
                            s.rng != t.rng,
                            s.players[*i].deck.len(),
                            t.players[*i].deck.len(),
                            v.depth()
                        );
                        alerts += 1;
                    }
                    if t.action_epoch != s.action_epoch + 1 || t.game_ended != res.game_ended {
                        println!(
                            "RESULT {id} {seed} {step} {a:?} {} {} {} {}",
                            s.action_epoch, t.action_epoch, t.game_ended, res.game_ended
                        );
                    }
                    if j == chosen {
                        next = Some((t, v));
                    }
                }
                Err(e) => {
                    if errors < 8 {
                        println!(
                            "ERROR {id} {seed} {step} {i} {a:?} {e:?} changed={} undo={}→{}",
                            serde_json::to_vec(&s).unwrap() != serde_json::to_vec(&t).unwrap(),
                            u.depth(),
                            v.depth()
                        );
                    }
                    errors += 1;
                    if j == chosen {
                        chosen += 1;
                    }
                }
            }
        }
        if let Some((t, v)) = next {
            if detail {
                println!(
                    "STEP {step} r{} {:?} p{} {:?} hand={:?} opts={}",
                    s.round,
                    s.round_phase,
                    opts[chosen].0,
                    opts[chosen].1,
                    s.players[opts[chosen].0].hand,
                    opts.len()
                );
            }
            let (i, a) = &opts[chosen];
            if step % 31 == 0 {
                let pre = serde_json::to_vec(&replay).unwrap();
                let depth = tape.depth();
                let invalid = [s.action_epoch.checked_sub(1), s.action_epoch.checked_add(1)];
                for epoch in invalid.into_iter().flatten() {
                    assert!(apply_checked_action(&mut replay, &mut tape, *i, a, epoch).is_err());
                    assert_eq!(depth, tape.depth());
                    assert!(pre == serde_json::to_vec(&replay).unwrap());
                }
                // Count sampled positions, including the first when no older epoch exists.
                rejected += 1;
            }
            apply_checked_action(&mut replay, &mut tape, *i, a, s.action_epoch).unwrap();
            assert_eq!(t.rng, replay.rng);
            if step % 31 == 0 || t.game_ended {
                assert_eq!(v.depth(), tape.depth());
                assert!(serde_json::to_vec(&t).unwrap() == serde_json::to_vec(&replay).unwrap());
                compares += 1;
            }
            s = t;
            u = v;
        } else {
            done = "failed";
            break;
        }
    }
    println!(
        "DONE {id} {seed} {steps} {probes} {errors} {done} n={n} round={} {compares} {score_checks} {rejected}",
        s.round
    );
}
fn main() {
    let args: Vec<_> = std::env::args().collect();
    if args.len() == 3 {
        println!("EXPECTED 1");
        walk(&args[1], args[2].parse().unwrap());
        return;
    }
    println!("EXPECTED {}", ALL_SCENARIO_IDS.len() * 4);
    let threads: Vec<_> = (0..5)
        .map(|idx| {
            std::thread::Builder::new()
                .stack_size(16 << 20)
                .spawn(move || {
                    for seed in 110..=113 {
                        for (j, id) in ALL_SCENARIO_IDS.iter().enumerate() {
                            if j % 5 == idx && std::panic::catch_unwind(|| walk(id, seed)).is_err()
                            {
                                println!("PANIC {id} {seed}");
                            }
                        }
                    }
                })
                .unwrap()
        })
        .collect();
    for t in threads {
        t.join().unwrap();
    }
}
