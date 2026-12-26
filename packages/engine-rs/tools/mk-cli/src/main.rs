use std::env;
use std::io::{self, Write};
use std::path::PathBuf;

use dialoguer::{theme::ColorfulTheme, Select};
use serde::{Deserialize, Serialize};

use mk_data::cards::{get_card, CARD_WOUND};
use mk_data::enemies::get_enemy;
use mk_data::units::get_unit;
use mk_engine::action_pipeline::{apply_legal_action, initial_events};
use mk_engine::client_state::to_client_state;
use mk_engine::legal_actions::{enumerate_legal_actions, enumerate_legal_actions_with_undo};
use mk_engine::setup::{create_solo_game, place_initial_tiles};
use mk_engine::undo::UndoStack;
use mk_types::enums::*;
use mk_types::legal_action::{LegalAction, TacticDecisionData};
use mk_types::pending::{ActivePending, PendingTacticDecision, SubsetSelectionKind};
use mk_types::state::*;

const HEROES: [(&str, Hero); 7] = [
    ("Arythea", Hero::Arythea),
    ("Tovak", Hero::Tovak),
    ("Goldyx", Hero::Goldyx),
    ("Norowas", Hero::Norowas),
    ("Wolfhawk", Hero::Wolfhawk),
    ("Krang", Hero::Krang),
    ("Braevalar", Hero::Braevalar),
];

// =============================================================================
// CLI args
// =============================================================================

struct CliArgs {
    hero: Hero,
    hero_name: &'static str,
    seed: u32,
    replay: Option<PathBuf>,
    step: bool,
    from_step: Option<usize>,
    to_artifact: Option<PathBuf>,
}

fn parse_args() -> CliArgs {
    let args: Vec<String> = env::args().collect();
    let mut hero: Option<(Hero, &'static str)> = None;
    let mut seed: Option<u32> = None;
    let mut replay: Option<PathBuf> = None;
    let mut step = false;
    let mut from_step: Option<usize> = None;
    let mut to_artifact: Option<PathBuf> = None;

    let mut i = 1;
    while i < args.len() {
        match args[i].as_str() {
            "--hero" | "-h" => {
                i += 1;
                if i < args.len() {
                    let name = args[i].to_lowercase();
                    for &(hname, h) in &HEROES {
                        if hname.to_lowercase() == name {
                            hero = Some((h, hname));
                            break;
                        }
                    }
                }
            }
            "--seed" | "-s" => {
                i += 1;
                if i < args.len() {
                    seed = args[i].parse().ok();
                }
            }
            "--replay" => {
                i += 1;
                if i < args.len() {
                    replay = Some(PathBuf::from(&args[i]));
                }
            }
            "--step" => {
                step = true;
            }
            "--from-step" => {
                i += 1;
                if i < args.len() {
                    from_step = args[i].parse().ok();
                }
            }
            "--to-artifact" => {
                i += 1;
                if i < args.len() {
                    to_artifact = Some(PathBuf::from(&args[i]));
                }
            }
            _ => {}
        }
        i += 1;
    }
    CliArgs {
        hero: hero.map(|(h, _)| h).unwrap_or(Hero::Arythea),
        hero_name: hero.map(|(_, n)| n).unwrap_or("Arythea"),
        seed: seed.unwrap_or(42),
        replay,
        step,
        from_step,
        to_artifact,
    }
}

// =============================================================================
// Replay mode
// =============================================================================

#[derive(Deserialize)]
struct ReplayFile {
    seed: u32,
    hero: String,
    actions: Vec<usize>,
    #[serde(default)]
    steps: Option<usize>,
    #[serde(default)]
    fame: Option<u32>,
    #[serde(default)]
    episode: Option<u64>,
}

fn parse_replay_hero(name: &str) -> Hero {
    match name.to_lowercase().as_str() {
        "arythea" => Hero::Arythea,
        "tovak" => Hero::Tovak,
        "goldyx" => Hero::Goldyx,
        "norowas" => Hero::Norowas,
        "wolfhawk" => Hero::Wolfhawk,
        "krang" => Hero::Krang,
        "braevalar" => Hero::Braevalar,
        _ => {
            eprintln!("  Unknown hero '{}', defaulting to Arythea", name);
            Hero::Arythea
        }
    }
}

fn hero_display_name(hero: Hero) -> &'static str {
    for &(name, h) in &HEROES {
        if h == hero {
            return name;
        }
    }
    "Unknown"
}

fn run_replay(replay_path: PathBuf, step_mode: bool, from_step: Option<usize>) {
    let file_content = match std::fs::read_to_string(&replay_path) {
        Ok(c) => c,
        Err(e) => {
            eprintln!("  Failed to read {}: {}", replay_path.display(), e);
            std::process::exit(1);
        }
    };

    let replay: ReplayFile = match serde_json::from_str(&file_content) {
        Ok(r) => r,
        Err(e) => {
            eprintln!("  Failed to parse replay JSON: {}", e);
            std::process::exit(1);
        }
    };

    let hero = parse_replay_hero(&replay.hero);
    let hero_name = hero_display_name(hero);

    println!(
        "  Replaying: seed={} hero={} actions={}",
        replay.seed,
        hero_name,
        replay.actions.len()
    );
    if let Some(s) = replay.steps {
        print!("  (recorded steps={}", s);
        if let Some(f) = replay.fame {
            print!(", fame={}", f);
        }
        if let Some(ep) = replay.episode {
            print!(", episode={}", ep);
        }
        println!(")");
    }

    let interactive_from = if step_mode {
        0
    } else {
        from_step.unwrap_or(usize::MAX)
    };

    println!();

    let mut state = create_solo_game(replay.seed, hero);
    place_initial_tiles(&mut state);
    let mut undo = UndoStack::new();
    let player_idx = 0;

    for (step_num, &action_index) in replay.actions.iter().enumerate() {
        if state.game_ended {
            println!("\n  === GAME OVER at step {} ===", step_num);
            display_score(&state);
            return;
        }

        let action_set = enumerate_legal_actions(&state, player_idx);

        if action_set.actions.is_empty() {
            println!("  Step {}: No legal actions — game stuck!", step_num);
            display_state(&state, player_idx);
            return;
        }

        if action_index >= action_set.actions.len() {
            println!(
                "  Step {}: action index {} out of range (0..{})",
                step_num,
                action_index,
                action_set.actions.len()
            );
            display_state(&state, player_idx);
            return;
        }

        let action = action_set.actions[action_index].clone();
        let epoch = action_set.epoch;

        if step_num >= interactive_from {
            println!("  ── Step {} ──", step_num);
            display_state(&state, player_idx);
            println!("  Candidates ({}):", action_set.actions.len());
            for (i, a) in action_set.actions.iter().enumerate() {
                let marker = if i == action_index { ">>" } else { "  " };
                // lgtm[rust/cleartext-logging] — local interactive CLI; game state displayed intentionally to the operator
                println!("  {} [{:>3}] {}", marker, i, format_action(a, &state, player_idx));
            }
            println!();
            print!("  Press Enter to continue (q to quit)...");
            io::stdout().flush().unwrap();
            let mut input = String::new();
            io::stdin().read_line(&mut input).unwrap();
            if input.trim().eq_ignore_ascii_case("q") {
                println!("  Stopped at step {}.", step_num);
                return;
            }
        }

        match apply_legal_action(&mut state, &mut undo, player_idx, &action, epoch) {
            Ok(result) if result.game_ended => {
                println!("\n  === GAME OVER at step {} ===", step_num + 1);
                display_score(&state);
                return;
            }
            Ok(_) => {}
            Err(e) => {
                println!("  Step {}: ERROR: {:?}", step_num, e);
                display_state(&state, player_idx);
                return;
            }
        }
    }

    // All actions exhausted
    println!("\n  === REPLAY COMPLETE ({} actions) ===", replay.actions.len());
    println!(
        "  Round {} | Fame {} | Game ended: {}",
        state.round,
        state.players[player_idx].fame,
        state.game_ended
    );
    display_score(&state);
}

// =============================================================================
// Artifact generation
// =============================================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
enum ReplayOutcome {
    Ended,
    InProgress,
    Stuck,
    Error,
}

impl ReplayOutcome {
    fn is_failure(self) -> bool {
        matches!(self, Self::Stuck | Self::Error)
    }
}

fn record_stuck(step_num: usize) -> ReplayOutcome {
    eprintln!("  Step {}: No legal actions — game stuck!", step_num);
    ReplayOutcome::Stuck
}

const REPLAY_ARTIFACT_VERSION: u32 = 2;

#[derive(Serialize)]
struct ArtifactFile {
    artifact_version: u32,
    run: ArtifactRun,
    #[serde(rename = "messageLog")]
    message_log: Vec<ArtifactMessage>,
}

#[derive(Serialize)]
struct ArtifactRun {
    seed: u32,
    outcome: ReplayOutcome,
    steps: usize,
    run_index: u32,
    game_id: String,
}

#[derive(Serialize)]
struct ArtifactMessage {
    player_id: String,
    message_type: String,
    payload: ArtifactPayload,
}

#[derive(Serialize)]
struct ArtifactPayload {
    events: Vec<mk_types::events::GameEvent>,
    state: mk_types::client_state::ClientGameState,
    #[serde(skip_serializing_if = "Option::is_none")]
    legal_actions: Option<Vec<LegalAction>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    chosen_action_index: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    chosen_action: Option<LegalAction>,
}

fn build_replay_artifact(replay: &ReplayFile) -> (ArtifactFile, i32) {
    let hero = parse_replay_hero(&replay.hero);
    let mut state = create_solo_game(replay.seed, hero);
    place_initial_tiles(&mut state);
    build_replay_artifact_from_state(state, replay.seed, hero, &replay.actions)
}

fn build_replay_artifact_from_state(
    mut state: GameState,
    seed: u32,
    hero: Hero,
    actions: &[usize],
) -> (ArtifactFile, i32) {
    let mut undo = UndoStack::new();
    let player_idx = 0;
    let player_id = state.players[player_idx].id.clone();
    let player_id_str = player_id.as_str().to_string();

    let mut message_log = Vec::new();

    // Initial frame
    let init_events = initial_events(&state, seed, hero);
    let init_client = to_client_state(&state, &player_id);
    message_log.push(ArtifactMessage {
        player_id: player_id_str.clone(),
        message_type: "state_update".to_string(),
        payload: ArtifactPayload {
            events: init_events,
            state: init_client,
            legal_actions: None,
            chosen_action_index: None,
            chosen_action: None,
        },
    });

    let mut failure_outcome: Option<ReplayOutcome> = None;

    for (step_num, &action_index) in actions.iter().enumerate() {
        if state.game_ended {
            break;
        }

        let action_set = enumerate_legal_actions(&state, player_idx);

        if action_set.actions.is_empty() {
            failure_outcome = Some(record_stuck(step_num));
            break;
        }

        if action_index >= action_set.actions.len() {
            eprintln!(
                "  Step {}: action index {} out of range (0..{})",
                step_num, action_index, action_set.actions.len()
            );
            failure_outcome = Some(ReplayOutcome::Error);
            break;
        }

        let action = action_set.actions[action_index].clone();
        let epoch = action_set.epoch;

        match apply_legal_action(&mut state, &mut undo, player_idx, &action, epoch) {
            Ok(result) => {
                let client = to_client_state(&state, &player_id);
                message_log.push(ArtifactMessage {
                    player_id: player_id_str.clone(),
                    message_type: "state_update".to_string(),
                    payload: ArtifactPayload {
                        events: result.events,
                        state: client,
                        legal_actions: Some(action_set.actions),
                        chosen_action_index: Some(action_index),
                        chosen_action: Some(action),
                    },
                });
            }
            Err(e) => {
                eprintln!("  Step {}: ERROR: {:?}", step_num, e);
                failure_outcome = Some(ReplayOutcome::Error);
                break;
            }
        }
    }

    let steps = message_log.len().saturating_sub(1); // subtract initial frame
    let outcome = match failure_outcome {
        Some(failure) => failure,
        None if state.game_ended => ReplayOutcome::Ended,
        None => {
            if enumerate_legal_actions(&state, player_idx).actions.is_empty() {
                record_stuck(steps)
            } else {
                ReplayOutcome::InProgress
            }
        }
    };

    let artifact = ArtifactFile {
        artifact_version: REPLAY_ARTIFACT_VERSION,
        run: ArtifactRun {
            seed,
            outcome,
            steps,
            run_index: 0,
            game_id: format!("replay-{}", seed),
        },
        message_log,
    };

    (artifact, state.players[player_idx].fame)
}

fn run_replay_to_artifact(replay_path: PathBuf, artifact_path: PathBuf) {
    let file_content = match std::fs::read_to_string(&replay_path) {
        Ok(c) => c,
        Err(e) => {
            eprintln!("  Failed to read {}: {}", replay_path.display(), e);
            std::process::exit(1);
        }
    };

    let replay: ReplayFile = match serde_json::from_str(&file_content) {
        Ok(r) => r,
        Err(e) => {
            eprintln!("  Failed to parse replay JSON: {}", e);
            std::process::exit(1);
        }
    };

    let hero_name = hero_display_name(parse_replay_hero(&replay.hero));

    println!(
        "  Generating artifact: seed={} hero={} actions={}",
        replay.seed, hero_name, replay.actions.len()
    );

    let (artifact, final_fame) = build_replay_artifact(&replay);
    let outcome = artifact.run.outcome;

    let serialized = match serde_json::to_string(&artifact) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("  Failed to serialize artifact: {}", e);
            std::process::exit(1);
        }
    };

    match std::fs::write(&artifact_path, serialized) {
        Ok(()) => {
            println!("  Wrote artifact to {}", artifact_path.display());
            println!(
                "  Outcome: {:?}, Frames: {}, Final fame: {}",
                outcome,
                artifact.run.steps,
                final_fame
            );
        }
        Err(e) => {
            eprintln!("  Failed to write artifact: {}", e);
            std::process::exit(1);
        }
    }

    if outcome.is_failure() {
        std::process::exit(1);
    }
}

// =============================================================================
// Main
// =============================================================================

fn main() {
    println!("\n  =============================");
    println!("    M A G E   K N I G H T");
    println!("  =============================\n");

    let cli = parse_args();

    // Replay mode
    if let Some(replay_path) = cli.replay {
        if let Some(artifact_path) = cli.to_artifact {
            run_replay_to_artifact(replay_path, artifact_path);
        } else {
            run_replay(replay_path, cli.step, cli.from_step);
        }
        return;
    }

    // Interactive mode
    let is_tty = is_terminal();

    let (hero, hero_name, seed) = if is_tty {
        let hero_names: Vec<&str> = HEROES.iter().map(|(n, _)| *n).collect();
        let hero_idx = Select::with_theme(&ColorfulTheme::default())
            .with_prompt("Choose your hero")
            .items(&hero_names)
            .default(0)
            .interact()
            .unwrap();
        let (hname, h) = HEROES[hero_idx];

        print!("Enter seed (or Enter for 42): ");
        io::stdout().flush().unwrap();
        let mut input = String::new();
        io::stdin().read_line(&mut input).unwrap();
        let s: u32 = input.trim().parse().unwrap_or(42);
        (h, hname, s)
    } else {
        (cli.hero, cli.hero_name, cli.seed)
    };

    let mut state = create_solo_game(seed, hero);
    let mut undo = UndoStack::new();
    let player_idx = 0;

    println!("\n  >> playing as {}, seed {}\n", hero_name, seed);

    loop {
        if state.game_ended {
            println!("\n  === GAME OVER ===");
            display_score(&state);
            break;
        }

        display_state(&state, player_idx);

        let action_set = enumerate_legal_actions_with_undo(&state, player_idx, &undo);

        if action_set.actions.is_empty() {
            println!("  No legal actions available!");
            break;
        }

        let action_strings: Vec<String> = action_set
            .actions
            .iter()
            .map(|a| format_action(a, &state, player_idx))
            .collect();

        let selection = Select::with_theme(&ColorfulTheme::default())
            .with_prompt(format!("{} actions", action_strings.len()))
            .items(&action_strings)
            .default(0)
            .interact_opt()
            .unwrap();

        let Some(idx) = selection else {
            println!("\n  Goodbye!");
            break;
        };

        let action = action_set.actions[idx].clone();
        let epoch = action_set.epoch;

        match apply_legal_action(&mut state, &mut undo, player_idx, &action, epoch) {
            Ok(result) if result.game_ended => {
                println!("\n  === GAME OVER ===");
                display_score(&state);
                break;
            }
            Ok(_) => {}
            Err(e) => {
                println!("  ERROR: {:?}", e);
            }
        }
    }
}

// =============================================================================
// State display
// =============================================================================

fn display_state(state: &GameState, player_idx: usize) {
    let player = &state.players[player_idx];
    let time = match state.time_of_day {
        TimeOfDay::Day => "Day",
        TimeOfDay::Night => "Night",
    };

    println!("  ─────────────────────────────────────────");
    println!(
        "  Round {} | {} | Turn {}",
        state.round, time, state.current_player_index + 1
    );
    println!(
        "  Lv{} | Fame {} | Rep {} | Armor {}",
        player.level, player.fame, player.reputation, player.armor
    );

    if let Some(pos) = player.position {
        let terrain = state
            .map
            .hexes
            .get(&pos.key())
            .map(|h| format!("{:?}", h.terrain))
            .unwrap_or_else(|| "?".into());
        println!("  Position: ({},{}) {}", pos.q, pos.r, terrain);
    }

    // Resources
    let mut res = Vec::new();
    if player.move_points > 0 {
        res.push(format!("Move:{}", player.move_points));
    }
    if player.influence_points > 0 {
        res.push(format!("Influence:{}", player.influence_points));
    }
    if player.healing_points > 0 {
        res.push(format!("Heal:{}", player.healing_points));
    }
    if !res.is_empty() {
        println!("  {}", res.join("  "));
    }

    // Crystals
    let c = &player.crystals;
    if c.red + c.blue + c.green + c.white > 0 {
        println!(
            "  Crystals: R:{} B:{} G:{} W:{}",
            c.red, c.blue, c.green, c.white
        );
    }

    // Mana tokens
    if !player.pure_mana.is_empty() {
        let tokens: Vec<String> = player.pure_mana.iter().map(|t| mana_color_str(t.color)).collect();
        println!("  Mana tokens: {}", tokens.join(", "));
    }

    // Hand
    println!("  ── Hand ({}) ──", player.hand.len());
    for (i, card_id) in player.hand.iter().enumerate() {
        println!("    {}. {}", i + 1, card_display(card_id.as_str()));
    }

    // Play area
    if !player.play_area.is_empty() {
        let played: Vec<String> = player
            .play_area
            .iter()
            .map(|c| card_name(c.as_str()))
            .collect();
        println!("  Played: {}", played.join(", "));
    }

    // Units
    if !player.units.is_empty() {
        println!("  ── Units ──");
        for u in player.units.iter() {
            println!("    {}", format_unit_row(u, &player.attached_banners));
        }
    }

    // Mana source
    let available: Vec<String> = state
        .source
        .dice
        .iter()
        .filter(|d| !d.is_depleted && d.taken_by_player_id.is_none())
        .map(|d| mana_color_str(d.color))
        .collect();
    if !available.is_empty() {
        println!("  Source: {}", available.join(" "));
    }

    // Combat
    if let Some(ref combat) = state.combat {
        display_combat(combat, player);
    }

    // Pending
    if let Some(ref active) = player.pending.active {
        println!("  ── Pending: {} ──", mk_engine::choice_description::pending_label(active));
    }

    // Tactic
    if let Some(ref tactic) = player.selected_tactic {
        let flipped = if player.flags.contains(PlayerFlags::TACTIC_FLIPPED) {
            " (flipped)"
        } else {
            ""
        };
        println!("  Tactic: {}{}", tactic_display(tactic.as_str()), flipped);
    }

    println!();
}

/// Render a CLI unit row, including any banners attached to that unit.
fn format_unit_row(unit: &PlayerUnit, attached_banners: &[BannerAttachment]) -> String {
    let name = get_unit(unit.unit_id.as_str())
        .map(|d| d.name)
        .unwrap_or("?");
    let status = match (unit.state, unit.wounded) {
        (UnitState::Ready, false) => "Ready",
        (UnitState::Ready, true) => "Ready (wounded)",
        (UnitState::Spent, false) => "Spent",
        (UnitState::Spent, true) => "Spent (wounded)",
    };
    let banners: Vec<String> = attached_banners
        .iter()
        .filter(|b| b.unit_instance_id == unit.instance_id)
        .map(|b| {
            let banner_name = get_card(b.banner_id.as_str())
                .map(|c| c.name)
                .unwrap_or(b.banner_id.as_str());
            if b.is_used_this_round {
                format!("{} (used)", banner_name)
            } else {
                banner_name.to_string()
            }
        })
        .collect();
    if banners.is_empty() {
        format!("{} [{}]", name, status)
    } else {
        format!("{} [{}] ({})", name, status, banners.join(", "))
    }
}

fn display_combat(combat: &CombatState, player: &PlayerState) {
    let phase = match combat.phase {
        CombatPhase::RangedSiege => "Ranged/Siege",
        CombatPhase::Block => "Block",
        CombatPhase::AssignDamage => "Assign Damage",
        CombatPhase::Attack => "Attack",
    };
    println!("  ── Combat ({}) ──", phase);
    for enemy in &combat.enemies {
        if enemy.is_defeated {
            continue;
        }
        if enemy.is_summoner_hidden {
            continue;
        }
        let def = get_enemy(enemy.enemy_id.as_str());
        let name = def.map(|d| d.name).unwrap_or("???");
        let armor = def.map(|d| d.armor).unwrap_or(0);
        let atk = def.map(|d| d.attack).unwrap_or(0);
        let elem = def
            .map(|d| element_str(d.attack_element))
            .unwrap_or("?");
        let blocked = if enemy.is_blocked { " [blocked]" } else { "" };
        println!(
            "    {} (atk:{} {} / armor:{}){}", name, atk, elem, armor, blocked
        );
    }

    // Show player's accumulated combat values
    let acc = &player.combat_accumulator;
    let mut parts = Vec::new();
    format_attack_part(&mut parts, "Melee", acc.attack.normal, &acc.attack.normal_elements);
    format_attack_part(&mut parts, "Ranged", acc.attack.ranged, &acc.attack.ranged_elements);
    format_attack_part(&mut parts, "Siege", acc.attack.siege, &acc.attack.siege_elements);
    format_block_part(&mut parts, "Block", &acc.block_elements);
    format_block_part(&mut parts, "Swift Block", &acc.swift_block_elements);
    if !parts.is_empty() {
        println!("  Player: {}", parts.join(" | "));
    }
}

fn format_attack_part(parts: &mut Vec<String>, label: &str, total: u32, elements: &ElementalValues) {
    if total == 0 {
        return;
    }
    let elem = dominant_element_str(elements);
    parts.push(format!("{} {} {}", label, total, elem));
}

fn format_block_part(parts: &mut Vec<String>, label: &str, elements: &ElementalValues) {
    let total = elements.total();
    if total == 0 {
        return;
    }
    let elem = dominant_element_str(elements);
    parts.push(format!("{} {} {}", label, total, elem));
}

fn dominant_element_str(ev: &ElementalValues) -> &'static str {
    if ev.cold_fire > 0 { "cold-fire" }
    else if ev.fire > 0 { "fire" }
    else if ev.ice > 0 { "ice" }
    else { "physical" }
}

fn display_score(state: &GameState) {
    for p in &state.players {
        println!(
            "  {} - Fame: {}, Level: {}, Rep: {}",
            p.hero_name(),
            p.fame,
            p.level,
            p.reputation
        );
    }
}

// =============================================================================
// Action formatting
// =============================================================================

fn format_action(action: &LegalAction, state: &GameState, player_idx: usize) -> String {
    match action {
        LegalAction::SelectTactic { tactic_id } => {
            format!("Select tactic: {}", tactic_display(tactic_id.as_str()))
        }
        LegalAction::RemoveTactic { tactic_id } => {
            format!("Remove tactic: {}", tactic_display(tactic_id.as_str()))
        }
        LegalAction::PlayCardBasic { card_id, .. } => {
            format!("Play {} (basic)", card_name(card_id.as_str()))
        }
        LegalAction::PlayCardPowered {
            card_id,
            mana_color,
            ..
        } => {
            if let Some(color) = mana_color {
                format!(
                    "Play {} (powered, {} mana)",
                    card_name(card_id.as_str()),
                    basic_color_str(*color)
                )
            } else {
                format!("Play {} (powered, free)", card_name(card_id.as_str()))
            }
        }
        LegalAction::PlayCardSideways {
            card_id,
            sideways_as,
            ..
        } => {
            let as_str = match sideways_as {
                SidewaysAs::Move => "Move 1",
                SidewaysAs::Influence => "Influence 1",
                SidewaysAs::Attack => "Attack 1",
                SidewaysAs::Block => "Block 1",
            };
            format!(
                "Play {} sideways as {}",
                card_name(card_id.as_str()),
                as_str
            )
        }
        LegalAction::Move { target, cost } => {
            let terrain = state
                .map
                .hexes
                .get(&target.key())
                .map(|h| format!("{:?}", h.terrain))
                .unwrap_or_else(|| "?".into());
            format!("Move to ({},{}) {} [cost:{}]", target.q, target.r, terrain, cost)
        }
        LegalAction::Explore { target_center } => {
            format!("Explore to ({},{})", target_center.q, target_center.r)
        }
        LegalAction::ResolveChoice { choice_index } => {
            format_resolve_choice(*choice_index, state, player_idx)
        }
        LegalAction::ResolveDiscardForBonus {
            choice_index,
            discard_count,
        } => {
            format!("Discard {} cards (option {})", discard_count, choice_index + 1)
        }
        LegalAction::ResolveDecompose { hand_index } => {
            let player = &state.players[player_idx];
            let name = player
                .hand
                .get(*hand_index)
                .map(|c| card_name(c.as_str()))
                .unwrap_or_else(|| "?".into());
            format!("Decompose {}", name)
        }
        LegalAction::ChallengeRampaging { hex } => {
            format!("Challenge rampaging enemies at ({},{})", hex.q, hex.r)
        }
        LegalAction::AddRampagingHex { hex } => {
            format!("Add rampaging enemies at ({},{}) to combat", hex.q, hex.r)
        }
        LegalAction::ConfirmRampagingChallenge => {
            "Confirm rampaging challenge and enter combat".into()
        }
        LegalAction::DeclareBlock {
            enemy_instance_id,
            attack_index,
        } => {
            let enemy_name = combat_enemy_name(state, enemy_instance_id.as_str());
            format!("Block {} attack #{}", enemy_name, attack_index + 1)
        }
        LegalAction::SpendMoveOnCumbersome { enemy_instance_id } => {
            let name = combat_enemy_name(state, enemy_instance_id.as_str());
            format!("Spend move on {} (cumbersome)", name)
        }
        LegalAction::ResolveTacticDecision { data } => format_tactic_decision(data, state, player_idx),
        LegalAction::ActivateTactic => "Activate tactic".into(),
        LegalAction::InitiateManaSearch => "Mana Search (reroll dice)".into(),
        LegalAction::BeginInteraction => {
            let site_name = player_site_name(state, player_idx);
            format!("Begin interaction with {}", site_name)
        }
        LegalAction::BeginPeacefulMomentHealing => "Begin Peaceful Moment healing".into(),
        LegalAction::EnterMazePath { path } => {
            format!("Enter {:?} path ({} Move)", path, path.move_cost())
        }
        LegalAction::AbandonMazeEntry => "Abandon Maze/Labyrinth entry".to_string(),
        LegalAction::EnterSite => {
            let site_name = player_site_name(state, player_idx);
            format!("Enter {}", site_name)
        }
        LegalAction::ActivateMagicalGlade {
            replace_player: Some(opp_id),
        } => {
            format!("Activate Magical Glade (replace {})", opp_id.as_str())
        }
        LegalAction::ActivateMagicalGlade {
            replace_player: None,
        } => "Activate Magical Glade (place shield)".into(),
        LegalAction::PerformIncantation => "Perform Incantation".into(),
        LegalAction::PursueStragglers { target } => {
            format!("Hunt Stragglers ({target:?})")
        }
        LegalAction::InteractSite { healing } => {
            format!("Interact with site (heal {} wounds)", healing)
        }
        LegalAction::HealUnitAtSite { unit_instance_id } => {
            let unit_label = state.players[player_idx]
                .units
                .iter()
                .find(|u| u.instance_id == *unit_instance_id)
                .map(|u| {
                    let name = get_unit(u.unit_id.as_str()).map(|d| d.name).unwrap_or("?");
                    format!("{} (Lv {}, {} HP)", name, u.level, u.level)
                })
                .unwrap_or_else(|| unit_instance_id.as_str().to_string());
            format!("Heal unit at site: {}", unit_label)
        }
        LegalAction::SpendHealingOnUnit { unit_instance_id } => {
            let unit_label = state.players[player_idx]
                .units
                .iter()
                .find(|u| u.instance_id == *unit_instance_id)
                .map(|u| {
                    let name = get_unit(u.unit_id.as_str()).map(|d| d.name).unwrap_or("?");
                    format!("{} (Lv {}, {} HP)", name, u.level, u.level)
                })
                .unwrap_or_else(|| unit_instance_id.as_str().to_string());
            format!("Spend healing points on unit: {}", unit_label)
        }
        LegalAction::PlunderSite => "Plunder site".into(),
        LegalAction::ResolveVolkareAttack { decision } => {
            mk_engine::choice_description::volkare_attack_label(*decision).into()
        }
        LegalAction::DeclinePlunder => "Decline plunder".into(),
        LegalAction::ResolveGladeWound { choice } => {
            format!("Remove wound from {:?}", choice)
        }
        LegalAction::ResolvePityWound { remove_wound } => {
            if *remove_wound {
                "Envy & Pity: remove 1 Wound from deck".into()
            } else {
                "Envy & Pity: keep all Wounds".into()
            }
        }
        LegalAction::PickAuctionHero { hero } => format!("Auction: pick {hero:?}"),
        LegalAction::BidHeroAuction { fame } => format!("Auction: bid {fame} Fame"),
        LegalAction::PassHeroAuction => "Auction: pass / agree".into(),
        LegalAction::RecruitUnit {
            unit_id,
            influence_cost,
            use_bonds_of_loyalty,
            ..
        } => {
            let name = get_unit(unit_id.as_str())
                .map(|d| d.name)
                .unwrap_or("?");
            if *use_bonds_of_loyalty {
                format!(
                    "Recruit {} (cost: {} influence) [Bonds of Loyalty]",
                    name, influence_cost
                )
            } else {
                format!("Recruit {} (cost: {} influence)", name, influence_cost)
            }
        }
        LegalAction::ActivateUnit {
            unit_instance_id,
            ability_index,
        } => format_activate_unit(state, player_idx, unit_instance_id.as_str(), *ability_index),
        LegalAction::UseSkill { skill_id } => {
            format!("Use skill: {}", skill_id.as_str())
        }
        LegalAction::RotateMasterOfChaosFree => "Master of Chaos: free clockwise advance".into(),
        LegalAction::ChooseLevelUpSkill {
            skill_index,
            from_common_pool,
        } => {
            let source = if *from_common_pool { "common" } else { "drawn" };
            format!("Level up: pick skill #{} ({})", skill_index + 1, source)
        }
        LegalAction::ChooseLevelUpAdvancedAction { advanced_action_id } => {
            format!("Level up: pick AA {}", card_name(advanced_action_id.as_str()))
        }
        LegalAction::EndTurn => "End turn".into(),
        LegalAction::DeclareRest => "Declare rest".into(),
        LegalAction::CompleteRest {
            discard_hand_index,
        } => match discard_hand_index {
            Some(idx) => {
                let player = &state.players[player_idx];
                let name = player
                    .hand
                    .get(*idx)
                    .map(|c| card_name(c.as_str()))
                    .unwrap_or_else(|| "?".into());
                format!("Complete rest (discard {})", name)
            }
            None => "Complete rest".into(),
        },
        LegalAction::SubsetSelect { index } => {
            let player = &state.players[player_idx];
            if let Some(ActivePending::SubsetSelection(ref ss)) = player.pending.active {
                match &ss.kind {
                    SubsetSelectionKind::AttackTargets { eligible_instance_ids, .. } => {
                        let name = eligible_instance_ids.get(*index)
                            .and_then(|iid| state.combat.as_ref()
                                .and_then(|c| c.enemies.iter().find(|e| &e.instance_id == iid))
                                .and_then(|e| get_enemy(e.enemy_id.as_str()))
                                .map(|d| d.name))
                            .unwrap_or("???");
                        format!("Target {}", name)
                    }
                    _ => format!("Select #{}", index + 1),
                }
            } else {
                format!("Select #{}", index + 1)
            }
        }
        LegalAction::SubsetConfirm => "Confirm selection".into(),
        LegalAction::ResolveAttack => "Resolve attack".into(),
        LegalAction::EndCombatPhase => "End combat phase".into(),
        LegalAction::AssignDamageToHero { enemy_index, attack_index } => {
            let enemy_name = state.combat.as_ref()
                .and_then(|c| c.enemies.get(*enemy_index))
                .and_then(|e| get_enemy(e.enemy_id.as_str()))
                .map(|d| d.name)
                .unwrap_or("???");
            format!("Assign {} (attack {}) damage to hero", enemy_name, attack_index)
        }
        LegalAction::AssignDamageToUnit { enemy_index, attack_index, unit_instance_id } => {
            let enemy_name = state.combat.as_ref()
                .and_then(|c| c.enemies.get(*enemy_index))
                .and_then(|e| get_enemy(e.enemy_id.as_str()))
                .map(|d| d.name)
                .unwrap_or("???");
            let unit_name = state.players[player_idx].units.iter()
                .find(|u| u.instance_id == *unit_instance_id)
                .and_then(|u| get_unit(u.unit_id.as_str()))
                .map(|d| d.name)
                .unwrap_or("???");
            format!("Assign {} (attack {}) damage to {}", enemy_name, attack_index, unit_name)
        }
        LegalAction::ResolveCardEndTurnEffect { decision } => match decision {
            mk_types::legal_action::CardEndTurnDecision::Accept => "Place card on deck".into(),
            mk_types::legal_action::CardEndTurnDecision::Skip => "Skip card end-turn effect".into(),
            mk_types::legal_action::CardEndTurnDecision::SelectDiscard { discard_index } => match discard_index {
                Some(i) => format!("Reclaim card from discard (index {})", i),
                None => "Skip card reclaim".into(),
            },
        }
        LegalAction::ResolveBannerProtection { remove_all } => {
            if *remove_all { "Remove all wounds (Banner of Protection)".into() } else { "Keep wounds".into() }
        }
        LegalAction::ReturnInteractiveSkill { skill_id } => {
            format!("Return interactive skill: {}", skill_id.as_str())
        }
        LegalAction::FlipSkillBack { skill_id } => {
            format!("Flip skill back: {}", skill_id.as_str())
        }
        LegalAction::AnnounceEndOfRound => "Announce end of round".into(),
        LegalAction::ForfeitTurn => "Forfeit turn (no cards)".into(),
        LegalAction::Undo => "Undo".into(),
        LegalAction::ResolveSourceOpeningReroll { reroll } => {
            if *reroll { "Reroll extra die (Source Opening)".into() } else { "Skip reroll (Source Opening)".into() }
        }
        LegalAction::ResolveTraining { selection_index } => {
            format!("Training: select card #{}", selection_index + 1)
        }
        LegalAction::ResolveMaximalEffect { hand_index } => {
            let player = &state.players[player_idx];
            let name = player
                .hand
                .get(*hand_index)
                .map(|c| card_name(c.as_str()))
                .unwrap_or_else(|| "?".into());
            format!("Maximal Effect: select {}", name)
        }
        LegalAction::ResolveMeditation {
            selection_index,
            place_on_top,
        } => {
            let player = &state.players[player_idx];
            match place_on_top {
                Some(on_top) => {
                    let dest = if *on_top { "top" } else { "bottom" };
                    if let Some(mk_types::pending::ActivePending::Meditation(ref med)) =
                        player.pending.active
                    {
                        if let Some(first) = med.selected_card_ids.get(*selection_index) {
                            if med.selected_card_ids.len() == 2 {
                                let second = &med.selected_card_ids[1 - *selection_index];
                                format!(
                                    "Meditation: place {} then {} on {} of deck",
                                    card_name(first.as_str()),
                                    card_name(second.as_str()),
                                    dest
                                )
                            } else {
                                format!(
                                    "Meditation: place {} on {} of deck",
                                    card_name(first.as_str()),
                                    dest
                                )
                            }
                        } else {
                            format!("Meditation: place card {} on {} of deck", selection_index, dest)
                        }
                    } else {
                        format!("Meditation: place card {} on {} of deck", selection_index, dest)
                    }
                }
                None => {
                    let name = player
                        .discard
                        .get(*selection_index)
                        .map(|c| card_name(c.as_str()))
                        .unwrap_or_else(|| "?".into());
                    format!("Meditation: select {} (discard #{})", name, selection_index)
                }
            }
        }
        LegalAction::MeditationDoneSelecting => "Meditation: done selecting".to_string(),
        LegalAction::ProposeCooperativeAssault { .. } => "Propose cooperative assault".into(),
        LegalAction::RespondToCooperativeProposal { accept } => {
            if *accept { "Accept cooperative assault".into() } else { "Decline cooperative assault".into() }
        }
        LegalAction::CancelCooperativeProposal => "Cancel cooperative assault".into(),
        LegalAction::BuySpell { card_id, mana_color, .. } => {
            format!("Buy spell: {} (pay {:?} mana)", card_name(card_id.as_str()), mana_color)
        }
        LegalAction::LearnAdvancedAction { card_id, .. } => {
            format!("Learn AA: {}", card_name(card_id.as_str()))
        }
        LegalAction::BuyArtifact => "Buy artifact (red city, draw 2 pick 1)".into(),
        LegalAction::BuyCityAdvancedAction { card_id, .. } => {
            format!("Buy city AA: {}", card_name(card_id.as_str()))
        }
        LegalAction::BuyCityAdvancedActionFromDeck => "Buy AA blind from deck (green city)".into(),
        LegalAction::AddEliteToOffer => "Add elite unit to offer (white city)".into(),
        LegalAction::AddRegularUnitToOffer => {
            "Add regular unit to offer (Volkare's Camp, 1 Influence)".into()
        }
        LegalAction::SelectArtifact { card_id } => {
            format!("Select artifact: {}", card_name(card_id.as_str()))
        }
        LegalAction::BurnMonastery => "Burn monastery".into(),
        LegalAction::AltarTribute { .. } => "Pay altar tribute".into(),
        LegalAction::SealGraveyard { mana_source } => {
            format!("Seal graveyard ({:?} {:?})", mana_source.color, mana_source.source_type)
        }
        LegalAction::SkipFreeExplore => "Skip free explore".into(),
        LegalAction::SelectReward { card_id, unit_id, .. } => {
            if let Some(reward_unit_id) = unit_id {
                format!("Select reward unit: {}", reward_unit_id.as_str())
            } else {
                format!("Select reward: {}", card_name(card_id.as_str()))
            }
        }
        LegalAction::ResolveBookOfWisdom { selection_index } => {
            format!("Book of Wisdom: select #{}", selection_index + 1)
        }
        LegalAction::ResolveTomeOfAllSpells { selection_index } => {
            format!("Tome of All Spells: select #{}", selection_index + 1)
        }
        LegalAction::ResolveCircletOfProficiency { selection_index } => {
            format!("Circlet of Proficiency: select #{}", selection_index + 1)
        }
        LegalAction::AssignBanner { card_id, unit_instance_id, .. } => {
            format!("Assign {} to unit {}", card_name(card_id.as_str()), unit_instance_id)
        }
        LegalAction::UseBannerCourage { unit_instance_id } => {
            format!("Use Banner of Courage (unit {})", unit_instance_id)
        }
        LegalAction::UseBannerFear { unit_instance_id, enemy_instance_id, .. } => {
            format!("Use Banner of Fear (unit {} → enemy {})", unit_instance_id, enemy_instance_id)
        }
        LegalAction::ConvertMoveToAttack { move_points, attack_type } => {
            format!("Convert {} move → {:?} attack", move_points, attack_type)
        }
        LegalAction::ConvertInfluenceToBlock { influence_points, element } => {
            format!("Convert {} influence → {:?} block", influence_points, element)
        }
        LegalAction::ApplyBlockBoost { element } => {
            format!("Apply +1 block boost to {:?}", element)
        }
        LegalAction::PayHeroesAssaultInfluence => {
            "Pay 2 influence for Heroes assault".into()
        }
        LegalAction::PayThugsDamageInfluence { unit_instance_id } => {
            format!("Pay 2 influence for Thugs {} damage", unit_instance_id)
        }
        LegalAction::ResolveUnitMaintenance { unit_instance_id, keep_unit, crystal_color, new_mana_token_color } => {
            if *keep_unit {
                format!("Keep unit {} (pay {:?} crystal, new {:?} token)", unit_instance_id, crystal_color, new_mana_token_color)
            } else {
                format!("Disband unit {}", unit_instance_id)
            }
        }
        LegalAction::EndMovement => "End movement (resolve pursuing enemies)".into(),
        LegalAction::ResolvePursuitMove { target } => {
            format!("Move pursuing enemy to ({},{})", target.q, target.r)
        }
        LegalAction::UndergroundTravel { target, cost } => {
            format!("Underground travel to ({},{}) [cost {cost}]", target.q, target.r)
        }
        LegalAction::SelectSecretSiteHex { coord } => {
            format!("Place secret site at ({},{})", coord.q, coord.r)
        }
        LegalAction::ResolveControlOverOffers {
            remove_middle_aa,
            remove_middle_spell,
        } => match (*remove_middle_aa, *remove_middle_spell) {
            (false, false) => "Refresh offers (bottom cards only)".into(),
            (true, false) => "Refresh offers (also remove middle AA)".into(),
            (false, true) => "Refresh offers (also remove middle Spell)".into(),
            (true, true) => "Refresh offers (also remove middle AA & Spell)".into(),
        },
        LegalAction::ResolveHexCostReduction { coordinate } => {
            format!("Reduce cost at hex ({},{})", coordinate.q, coordinate.r)
        }
        LegalAction::ResolveTerrainCostReduction { terrain } => {
            format!("Reduce cost for {:?} terrain", terrain)
        }
        LegalAction::ResolveCrystalRollColor { color } => {
            format!("Choose {:?} crystal", color)
        }
        LegalAction::ForfeitUnitReward => "Forfeit unit reward".into(),
        LegalAction::DisbandUnitForReward { unit_instance_id, reward_unit_id } => {
            format!("Disband {} to take {}", unit_instance_id.as_str(), reward_unit_id.as_str())
        }
        LegalAction::UseFactionToken { token_id } => {
            format!("Use faction token {}", token_id.as_str())
        }
        LegalAction::DiscardFactionTokenForBonus { token_id, bonus } => {
            format!("Discard faction token {} for {:?}", token_id.as_str(), bonus)
        }
        LegalAction::InitiatePvp { target_player_id } => {
            format!("Initiate PvP against {}", target_player_id.as_str())
        }
        LegalAction::ChoosePvpAttendance { attendance } => {
            format!("Choose PvP attendance: {:?}", attendance)
        }
        LegalAction::AssignPvpDamageToHero => "Assign PvP damage to rival hero".into(),
        LegalAction::AssignPvpDamageToUnit { unit_instance_id } => {
            format!("Assign PvP damage to rival unit {}", unit_instance_id.as_str())
        }
        LegalAction::StealPvpArtifact {
            card_id, location, ..
        } => format!(
            "Steal PvP artifact {} from {:?}",
            card_id.as_str(),
            location
        ),
        LegalAction::ForcePvpRetreat { destination, cost } => format!(
            "Force PvP retreat to ({}, {}) (cost {})",
            destination.q, destination.r, cost
        ),
        LegalAction::RemoveMagicalSeal { row, mana_color } => {
            format!("Remove Magical Seal on row {row} ({mana_color:?} mana)")
        }
        LegalAction::ResolveHigherLevelDraft { action } => match action {
            mk_types::legal_action::HigherLevelDraftAction::ClaimFreeAdvancedAction { index } => {
                format!("Draft: claim free AA #{index}")
            }
            mk_types::legal_action::HigherLevelDraftAction::BuyAdvancedAction { index } => {
                format!("Draft: buy AA #{index} (6 Inf)")
            }
            mk_types::legal_action::HigherLevelDraftAction::BuyUnit { index } => {
                format!("Draft: recruit unit #{index}")
            }
            mk_types::legal_action::HigherLevelDraftAction::BuySpell { index, use_crystal } => {
                if *use_crystal {
                    format!("Draft: buy spell #{index} (7 Inf + crystal)")
                } else {
                    format!("Draft: buy spell #{index} (9 Inf)")
                }
            }
            mk_types::legal_action::HigherLevelDraftAction::BuyArtifact { index } => {
                format!("Draft: buy artifact #{index} (12 Inf)")
            }
            mk_types::legal_action::HigherLevelDraftAction::BuyCrystal { color } => {
                format!("Draft: buy {color:?} crystal (3 Inf)")
            }
            mk_types::legal_action::HigherLevelDraftAction::Finish => {
                "Draft: finish higher-level draft".into()
            }
        },
        LegalAction::ResolveActionUpgrades { action } => match action {
            mk_types::legal_action::ActionUpgradesAction::PickAdvancedAction { aa_index } => {
                format!("Action Upgrades: pick AA #{aa_index}")
            }
            mk_types::legal_action::ActionUpgradesAction::ThrowAwayCard { card_index } => {
                format!("Action Upgrades: throw away card #{card_index}")
            }
            mk_types::legal_action::ActionUpgradesAction::Skip => "Action Upgrades: skip".into(),
        },
        LegalAction::ResolveInitialAaDraft { selection_index } => {
            format!("Draft AA #{selection_index}")
        }
        LegalAction::ResolveDraftedAaInsert { selection_index } => {
            format!("Shuffle drafted AA #{selection_index} into deck")
        },
        LegalAction::ProposeVolkareCoop { distribution, .. } => {
            let summary = distribution
                .iter()
                .map(|e| format!("P{}:{}E/{}C", e.player_idx, e.elite_count, e.common_count))
                .collect::<Vec<_>>()
                .join(", ");
            format!("Propose Volkare coop ({summary})")
        }
        LegalAction::RespondToVolkareCoop { accept } => {
            if *accept {
                "Accept Volkare cooperative combat".into()
            } else {
                "Decline Volkare cooperative combat".into()
            }
        }
        LegalAction::CancelVolkareCoop => "Cancel Volkare cooperative proposal".into(),
        LegalAction::DeclineVolkareCoopDefense => "Decline Volkare cooperative defense".into(),
        LegalAction::ResolveGhostlyAttack { decision } => {
            mk_engine::choice_description::ghostly_attack_label(*decision).into()
        }
        LegalAction::SelectInteractiveCombatColor { color } => {
            format!("Interactive Combat die: {color:?}")
        }
    }
}

fn format_resolve_choice(
    choice_index: usize,
    state: &GameState,
    player_idx: usize,
) -> String {
    let player = &state.players[player_idx];
    player.pending.active.as_ref()
        .and_then(|pending| mk_engine::choice_description::describe_choice_option(pending, player, state, choice_index))
        .unwrap_or_else(|| format!("Choose option {}", choice_index + 1))
}

fn format_tactic_decision(data: &TacticDecisionData, state: &GameState, player_idx: usize) -> String {
    match data {
        TacticDecisionData::ManaSteal { die_index } => {
            let color = state
                .source
                .dice
                .get(*die_index)
                .map(|d| mana_color_str(d.color))
                .unwrap_or_else(|| "?".into());
            format!("Mana Steal: take {} die", color)
        }
        TacticDecisionData::Preparation { deck_card_index } => {
            let name = preparation_card_name(state, player_idx, *deck_card_index);
            format!("Preparation: take {}", name)
        }
        TacticDecisionData::SparingPowerStash => "Sparing Power: stash top card".into(),
        TacticDecisionData::SparingPowerTake => "Sparing Power: take all stored cards".into(),
        TacticDecisionData::LongNightActivate => {
            "Long Night: shuffle discard (up to 3 to deck) and continue drawing".into()
        }
        TacticDecisionData::LongNightSkip => "Long Night: skip and finish turn".into(),
    }
}

fn preparation_card_name(state: &GameState, player_idx: usize, deck_card_index: usize) -> String {
    if let Some(ActivePending::TacticDecision(PendingTacticDecision::Preparation {
        ref deck_snapshot,
    })) = state.players[player_idx].pending.active
    {
        if let Some(cid) = deck_snapshot.get(deck_card_index) {
            return card_name(cid.as_str());
        }
    }
    format!("card #{}", deck_card_index + 1)
}

fn format_activate_unit(
    state: &GameState,
    player_idx: usize,
    instance_id: &str,
    ability_index: usize,
) -> String {
    let player = &state.players[player_idx];
    let unit = player.units.iter().find(|u| u.instance_id.as_str() == instance_id);
    if let Some(unit) = unit {
        let def = get_unit(unit.unit_id.as_str());
        let name = def.map(|d| d.name).unwrap_or("?");
        if let Some(def) = def {
            if let Some(slot) = def.abilities.get(ability_index) {
                let cost = slot
                    .mana_cost
                    .map(|c| format!(" [{}]", basic_color_str(c)))
                    .unwrap_or_default();
                return format!("{}: {}{}", name, unit_ability_str(&slot.ability), cost);
            }
        }
        return format!("{}: ability #{}", name, ability_index + 1);
    }
    format!("Activate unit ability #{}", ability_index + 1)
}

// =============================================================================
// Helpers
// =============================================================================

fn card_name(id: &str) -> String {
    if id == CARD_WOUND {
        return "Wound".into();
    }
    get_card(id)
        .map(|c| c.name.to_string())
        .unwrap_or_else(|| titlecase(id))
}

fn card_display(id: &str) -> String {
    if id == CARD_WOUND {
        return "Wound".into();
    }
    let def = get_card(id);
    match def {
        Some(c) => {
            let color = match c.color {
                CardColor::Red => "R",
                CardColor::Blue => "B",
                CardColor::Green => "G",
                CardColor::White => "W",
                CardColor::Wound => "wound",
                CardColor::Colorless => "-",
            };
            format!("{} ({})", c.name, color)
        }
        None => titlecase(id),
    }
}

fn titlecase(s: &str) -> String {
    s.split('_')
        .map(|w| {
            let mut chars = w.chars();
            match chars.next() {
                None => String::new(),
                Some(c) => c.to_uppercase().to_string() + chars.as_str(),
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

fn mana_color_str(c: ManaColor) -> String {
    match c {
        ManaColor::Red => "Red".into(),
        ManaColor::Blue => "Blue".into(),
        ManaColor::Green => "Green".into(),
        ManaColor::White => "White".into(),
        ManaColor::Gold => "Gold".into(),
        ManaColor::Black => "Black".into(),
    }
}

fn basic_color_str(c: BasicManaColor) -> &'static str {
    match c {
        BasicManaColor::Red => "Red",
        BasicManaColor::Blue => "Blue",
        BasicManaColor::Green => "Green",
        BasicManaColor::White => "White",
    }
}

fn element_str(e: Element) -> &'static str {
    match e {
        Element::Physical => "physical",
        Element::Fire => "fire",
        Element::Ice => "ice",
        Element::ColdFire => "cold-fire",
    }
}

fn tactic_display(id: &str) -> String {
    titlecase(id)
}

fn combat_enemy_name(state: &GameState, instance_id: &str) -> String {
    if let Some(ref combat) = state.combat {
        for enemy in &combat.enemies {
            if enemy.instance_id.as_str() == instance_id {
                return get_enemy(enemy.enemy_id.as_str())
                    .map(|d| d.name.to_string())
                    .unwrap_or_else(|| "???".into());
            }
        }
    }
    "???".into()
}

fn player_site_name(state: &GameState, player_idx: usize) -> String {
    let player = &state.players[player_idx];
    if let Some(pos) = player.position {
        if let Some(hex) = state.map.hexes.get(&pos.key()) {
            if let Some(ref site) = hex.site {
                return format!("{:?}", site.site_type);
            }
        }
    }
    "site".into()
}

fn unit_ability_str(ability: &mk_data::units::UnitAbility) -> String {
    use mk_data::units::UnitAbility;
    match ability {
        UnitAbility::Attack { value, element } => {
            format!("Attack {} {}", value, element_str(*element))
        }
        UnitAbility::Block { value, element } => {
            format!("Block {} {}", value, element_str(*element))
        }
        UnitAbility::RangedAttack { value, element } => {
            format!("Ranged {} {}", value, element_str(*element))
        }
        UnitAbility::SiegeAttack { value, element } => {
            format!("Siege {} {}", value, element_str(*element))
        }
        UnitAbility::Move { value } => format!("Move {}", value),
        UnitAbility::Influence { value } => format!("Influence {}", value),
        UnitAbility::Heal { value } => format!("Heal {}", value),
        UnitAbility::GainMana { color } => format!("{} mana", basic_color_str(*color)),
        UnitAbility::GainCrystal { color } => format!("{} crystal", basic_color_str(*color)),
        UnitAbility::GainManaAndCrystal { color } => {
            format!("{} mana + crystal", basic_color_str(*color))
        }
        UnitAbility::AttackWithRepCost {
            value,
            element,
            rep_change,
        } => format!("Attack {} {} (rep {:+})", value, element_str(*element), rep_change),
        UnitAbility::InfluenceWithRepCost { value, rep_change } => {
            format!("Influence {} (rep {:+})", value, rep_change)
        }
        UnitAbility::MoveOrInfluence { value } => format!("Move or Influence {}", value),
        UnitAbility::AttackOrBlockWoundSelf { value, element } => {
            format!("Attack/Block {} {} (wound self)", value, element_str(*element))
        }
        UnitAbility::ReadyUnit { max_level } => format!("Ready unit (lv<={})", max_level),
        UnitAbility::GrantAllResistances => "Grant all resistances".into(),
        UnitAbility::SelectCombatEnemy(_) => "Target enemy ability".into(),
        UnitAbility::CoordinatedFire {
            ranged_value,
            element,
            ..
        } => format!("Ranged {} {} + unit bonus", ranged_value, element_str(*element)),
        UnitAbility::MoveWithTerrainReduction { move_value, .. } => {
            format!("Move {} + terrain reduction", move_value)
        }
        UnitAbility::GainManaChoose { count } => format!("Gain {} mana (choose color)", count),
        UnitAbility::AltemMagesColdFire { base, both_value, .. } => {
            format!("ColdFire Attack/Block {}-{}", base, both_value)
        }
        UnitAbility::AltemMagesAttackModifier => "Attack modifier (black mana)".into(),
        UnitAbility::ScoutPeek { distance, fame_bonus } => {
            format!("Scout Peek (range {}, +{} fame)", distance, fame_bonus)
        }
        UnitAbility::MoveWithExtendedExplore { move_value } => {
            format!("Move {} + extended explore", move_value)
        }
        UnitAbility::Other { description } => description.to_string(),
    }
}

fn is_terminal() -> bool {
    dialoguer::console::Term::stderr().is_term()
}

// Helper: PlayerState doesn't have hero_name, derive from hero enum
trait HeroName {
    fn hero_name(&self) -> &'static str;
}

impl HeroName for PlayerState {
    fn hero_name(&self) -> &'static str {
        match self.hero {
            Hero::Arythea => "Arythea",
            Hero::Tovak => "Tovak",
            Hero::Goldyx => "Goldyx",
            Hero::Norowas => "Norowas",
            Hero::Wolfhawk => "Wolfhawk",
            Hero::Krang => "Krang",
            Hero::Braevalar => "Braevalar",
        }
    }
}

#[cfg(test)]
mod choice_label_tests {
    use super::*;
    use mk_data::units::UNIT_PEASANTS;
    use mk_engine::{client_state::to_client_state, setup::create_solo_game};
    use mk_types::{
        effect::CardEffect,
        enums::RoundPhase,
        ids::UnitInstanceId,
        pending::{
            CardManaPayment, CardManaSource, ChoiceResolution, PendingChoice,
            UnitAbilityChoiceOption,
        },
        state::PlayerFlags,
    };

    const TEST_UNIT: &str = "test_unit";

    fn pending_choice(resolution: ChoiceResolution, options: Vec<CardEffect>) -> ActivePending {
        ActivePending::Choice(PendingChoice {
            card_id: None,
            skill_id: None,
            unit_instance_id: None,
            options,
            continuation: Vec::new(),
            movement_bonus_applied: false,
            resolution,
        })
    }

    fn assert_cli_matches_client(state: &GameState, index: usize, expected: &str) {
        let action = LegalAction::ResolveChoice { choice_index: index };
        let legal = mk_engine::legal_actions::enumerate_legal_actions(state, 0);
        assert!(legal.actions.contains(&action));
        let client = to_client_state(state, &state.players[0].id);
        assert_eq!(client.players[0].pending.as_ref().unwrap().options[index], expected);
        assert_eq!(format_action(&action, state, 0), expected);
    }

    #[test]
    fn volkare_response_labels_match_the_client() {
        use mk_types::legal_action::VolkareAttackDecision::*;
        use mk_types::pending::PendingVolkareAttackChoice;

        let mut state = create_solo_game(42, Hero::Goldyx);
        state.players[0].pending.active = Some(ActivePending::VolkareAttack(
            PendingVolkareAttackChoice { can_flee: true, token_already_flipped: false },
        ));
        let client = to_client_state(&state, &state.players[0].id);
        let options = &client.players[0].pending.as_ref().unwrap().options;
        for (index, (decision, label)) in [
            (FaceVolkareLimited, "Face Volkare (Limited)"),
            (FaceVolkareFullTurn, "Face Volkare (Full Turn)"),
            (Flee, "Flee"),
        ].into_iter().enumerate() {
            let action = LegalAction::ResolveVolkareAttack { decision };
            assert_eq!(format_action(&action, &state, 0), label);
            assert_eq!(options[index], label);
        }
    }

    #[test]
    fn resolve_choice_cli_uses_same_indexed_labels_as_client() {
        let mut state = create_solo_game(42, Hero::Goldyx);
        state.round_phase = RoundPhase::PlayerTurns;
        let die = state.source.dice.first().unwrap();
        let die_label = format!("Reroll {:?} die", die.color);
        let die_id = die.id.clone();
        state.players[0].pending.active = Some(pending_choice(
            ChoiceResolution::SourceOpeningDieSelect { die_ids: vec![die_id] },
            vec![CardEffect::Noop, CardEffect::Noop],
        ));
        assert_cli_matches_client(&state, 0, "Skip");
        assert_cli_matches_client(&state, 1, &die_label);

        let payment = CardManaPayment::Single(CardManaSource::Endless { endless: ManaColor::Red });
        state.players[0].pending.active = Some(pending_choice(
            ChoiceResolution::ManaSourceSelect {
                payments: vec![payment.clone()],
                effect: CardEffect::Noop,
                basic: true,
            },
            vec![CardEffect::Noop],
        ));
        assert_cli_matches_client(&state, 0, &payment.describe());

        state.players[0].pending.active = Some(ActivePending::UnitAbilityChoice {
            unit_instance_id: UnitInstanceId::from(TEST_UNIT),
            options: vec![UnitAbilityChoiceOption::GainMove { value: 3 }],
            wound_self: false,
            remaining_choices: 0,
        });
        assert_cli_matches_client(&state, 0, "Move 3");

        state.players[0].flags.insert(PlayerFlags::IS_INTERACTING);
        state.players[0].pending.active = Some(pending_choice(
            ChoiceResolution::Standard,
            vec![CardEffect::GainMove { amount: 2 }, CardEffect::GainInfluence { amount: 3 }],
        ));
        let legal = mk_engine::legal_actions::enumerate_legal_actions(&state, 0);
        assert!(!legal.actions.contains(&LegalAction::ResolveChoice { choice_index: 0 }));
        assert_cli_matches_client(&state, 1, "Influence 3");
    }

    #[test]
    fn format_unit_row_displays_attached_banners() {
        use mk_data::cards::{CARD_BANNER_OF_COURAGE, CARD_BANNER_OF_GLORY};
        use mk_types::ids::{CardId, UnitId};

        const OTHER_UNIT: &str = "unit_1";

        let unit = PlayerUnit {
            instance_id: UnitInstanceId::from(TEST_UNIT),
            unit_id: UnitId::from(UNIT_PEASANTS),
            level: 1,
            state: UnitState::Ready,
            wounded: false,
            poisoned: false,
            used_resistance_this_combat: false,
            used_ability_indices: Vec::new(),
            mana_token: None,
        };
        assert_eq!(format_unit_row(&unit, &[]), "Peasants [Ready]");

        let attachments = [
            BannerAttachment {
                banner_id: CardId::from(CARD_BANNER_OF_COURAGE),
                unit_instance_id: UnitInstanceId::from(TEST_UNIT),
                is_used_this_round: true,
            },
            BannerAttachment {
                banner_id: CardId::from(CARD_BANNER_OF_GLORY),
                unit_instance_id: UnitInstanceId::from(OTHER_UNIT),
                is_used_this_round: false,
            },
        ];
        assert_eq!(
            format_unit_row(&unit, &attachments),
            "Peasants [Ready] (Banner of Courage (used))"
        );
    }

    #[test]
    fn format_action_labels_bonds_of_loyalty_recruit_distinctly() {
        use mk_types::ids::UnitId;

        let state = create_solo_game(42, Hero::Norowas);
        let normal = LegalAction::RecruitUnit {
            unit_id: UnitId::from(UNIT_PEASANTS),
            offer_index: 0,
            influence_cost: 4,
            use_bonds_of_loyalty: false,
        };
        let bonds = LegalAction::RecruitUnit {
            unit_id: UnitId::from(UNIT_PEASANTS),
            offer_index: 0,
            influence_cost: 0,
            use_bonds_of_loyalty: true,
        };

        assert_eq!(
            format_action(&normal, &state, 0),
            "Recruit Peasants (cost: 4 influence)"
        );
        assert_eq!(
            format_action(&bonds, &state, 0),
            "Recruit Peasants (cost: 0 influence) [Bonds of Loyalty]"
        );
    }
}

#[cfg(test)]
mod replay_outcome_tests {
    use super::*;
    use mk_types::pending::{ChoiceResolution, PendingChoice};

    const HERO_ARYTHEA: &str = "Arythea";
    const TEST_SEED: u32 = 42;
    const OUTCOME_IN_PROGRESS: &str = "in_progress";
    const OUTCOME_STUCK: &str = "stuck";

    #[test]
    fn replay_outcome_classifies_empty_actions_and_stuck_state() {
        // Empty action list does not end the game -> in_progress (non-failure).
        let empty_replay = ReplayFile {
            seed: TEST_SEED,
            hero: HERO_ARYTHEA.to_string(),
            actions: Vec::new(),
            steps: None,
            fame: None,
            episode: None,
        };
        let (empty_artifact, _) = build_replay_artifact(&empty_replay);
        assert_eq!(empty_artifact.run.outcome, ReplayOutcome::InProgress);
        assert!(!empty_artifact.run.outcome.is_failure());
        assert_eq!(empty_artifact.run.steps, 0);
        let empty_json = serde_json::to_value(&empty_artifact).expect("serialize empty");
        assert_eq!(empty_json["run"]["outcome"], OUTCOME_IN_PROGRESS);

        // Stuck state (no legal actions while game is still active) -> stuck (failure).
        let mut stuck_state = create_solo_game(TEST_SEED, Hero::Arythea);
        place_initial_tiles(&mut stuck_state);
        stuck_state.round_phase = RoundPhase::PlayerTurns;
        stuck_state.players[0].pending.active = Some(ActivePending::Choice(PendingChoice {
            card_id: None,
            skill_id: None,
            unit_instance_id: None,
            options: Vec::new(),
            continuation: Vec::new(),
            movement_bonus_applied: false,
            resolution: ChoiceResolution::Standard,
        }));
        // Stuck state at final position even with no further recorded actions -> stuck (failure).
        let (stuck_end_artifact, _) =
            build_replay_artifact_from_state(stuck_state.clone(), TEST_SEED, Hero::Arythea, &[]);
        assert_eq!(stuck_end_artifact.run.outcome, ReplayOutcome::Stuck);
        assert!(stuck_end_artifact.run.outcome.is_failure());
        assert_eq!(stuck_end_artifact.run.steps, 0);

        let (stuck_artifact, _) =
            build_replay_artifact_from_state(stuck_state, TEST_SEED, Hero::Arythea, &[0]);
        assert_eq!(stuck_artifact.run.outcome, ReplayOutcome::Stuck);
        assert!(stuck_artifact.run.outcome.is_failure());
        assert_eq!(stuck_artifact.run.steps, 0);
        let stuck_json = serde_json::to_value(&stuck_artifact).expect("serialize stuck");
        assert_eq!(stuck_json["run"]["outcome"], OUTCOME_STUCK);
    }

    #[test]
    fn replay_artifact_v2_round_trips_struct_and_unit_legal_actions() {
        let mut sim_state = create_solo_game(TEST_SEED, Hero::Arythea);
        place_initial_tiles(&mut sim_state);
        let mut undo = UndoStack::new();
        let mut chosen_indices = Vec::new();

        // Step 0: SelectTactic (struct variant)
        let tactic_set = enumerate_legal_actions(&sim_state, 0);
        let tactic_idx = tactic_set
            .actions
            .iter()
            .position(|a| matches!(a, LegalAction::SelectTactic { .. }))
            .expect("SelectTactic should be legal on initial frame");
        apply_legal_action(
            &mut sim_state,
            &mut undo,
            0,
            &tactic_set.actions[tactic_idx],
            tactic_set.epoch,
        )
        .expect("apply SelectTactic");
        chosen_indices.push(tactic_idx);

        // Step 1: PlayCardBasic (struct variant)
        let card_set = enumerate_legal_actions(&sim_state, 0);
        let card_idx = card_set
            .actions
            .iter()
            .position(|a| matches!(a, LegalAction::PlayCardBasic { .. }))
            .expect("PlayCardBasic should be legal after selecting tactic");
        apply_legal_action(
            &mut sim_state,
            &mut undo,
            0,
            &card_set.actions[card_idx],
            card_set.epoch,
        )
        .expect("apply PlayCardBasic");
        chosen_indices.push(card_idx);

        // Step 2: EndTurn (unit variant)
        let end_turn_set = enumerate_legal_actions(&sim_state, 0);
        let end_turn_idx = end_turn_set
            .actions
            .iter()
            .position(|a| matches!(a, LegalAction::EndTurn))
            .expect("EndTurn should be legal after playing a card");
        chosen_indices.push(end_turn_idx);

        let replay = ReplayFile {
            seed: TEST_SEED,
            hero: HERO_ARYTHEA.to_string(),
            actions: chosen_indices,
            steps: None,
            fame: None,
            episode: None,
        };
        let (artifact, _) = build_replay_artifact(&replay);
        let raw = serde_json::to_string(&artifact).expect("serialize v2 artifact");
        let parsed: serde_json::Value = serde_json::from_str(&raw).expect("parse artifact JSON");

        assert_eq!(parsed["artifact_version"], REPLAY_ARTIFACT_VERSION);
        let log = parsed["messageLog"].as_array().expect("messageLog array");
        assert_eq!(log.len(), 4);

        // Frame 0 omits pre-action fields
        let f0_payload = &log[0]["payload"];
        assert!(f0_payload.get("legal_actions").is_none());
        assert!(f0_payload.get("chosen_action").is_none());
        assert!(f0_payload.get("chosen_action_index").is_none());

        let mut decoded_chosen = Vec::new();
        for frame in &log[1..] {
            let payload = &frame["payload"];
            let legal_actions: Vec<LegalAction> =
                serde_json::from_value(payload["legal_actions"].clone())
                    .expect("deserialize legal_actions as Vec<LegalAction>");
            let chosen_action: Option<LegalAction> =
                serde_json::from_value(payload["chosen_action"].clone())
                    .expect("deserialize chosen_action as Option<LegalAction>");
            let chosen_action = chosen_action.expect("step frame has chosen_action");
            let chosen_idx = payload["chosen_action_index"]
                .as_u64()
                .expect("chosen_action_index is integer") as usize;
            assert_eq!(legal_actions[chosen_idx], chosen_action);
            decoded_chosen.push(chosen_action);
        }

        assert!(matches!(decoded_chosen[0], LegalAction::SelectTactic { .. }));
        assert!(matches!(decoded_chosen[1], LegalAction::PlayCardBasic { .. }));
        assert!(matches!(decoded_chosen[2], LegalAction::EndTurn));
        // Unit variant encodes as a bare PascalCase JSON string
        assert_eq!(log[3]["payload"]["chosen_action"], "EndTurn");
        assert!(log[1]["payload"]["chosen_action"].is_object());
    }
}
