use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::atomic::{AtomicU64, Ordering};

use mk_engine::action_pipeline::apply_legal_action;
use mk_engine::legal_actions::enumerate_legal_actions_with_undo;
use mk_engine::setup::{create_solo_game, place_initial_tiles};
use mk_engine::undo::UndoStack;
use mk_types::enums::Hero;
use mk_types::legal_action::LegalAction;

const HERO_ARYTHEA: &str = "Arythea";
const TEST_SEED: u32 = 42;
const OUTCOME_ENDED: &str = "ended";
const OUTCOME_ERROR: &str = "error";
const OUTCOME_IN_PROGRESS: &str = "in_progress";

static TEMP_DIR_COUNTER: AtomicU64 = AtomicU64::new(0);

struct TempTestDir {
    path: PathBuf,
}

impl TempTestDir {
    fn new(label: &str) -> Self {
        let id = TEMP_DIR_COUNTER.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "mk-cli-{label}-{}-{id}",
            std::process::id()
        ));
        fs::create_dir_all(&path).expect("create temp test dir");
        Self { path }
    }

    fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for TempTestDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

fn run_to_artifact(
    replay_json: &serde_json::Value,
    dir: &TempTestDir,
    name: &str,
) -> (Output, PathBuf) {
    let replay_path = dir.path().join(format!("{name}.replay.json"));
    let artifact_path = dir.path().join(format!("{name}.artifact.json"));
    fs::write(
        &replay_path,
        serde_json::to_string(replay_json).expect("serialize replay"),
    )
    .expect("write replay");

    let output = Command::new(env!("CARGO_BIN_EXE_mk-cli"))
        .args(["--replay", replay_path.to_str().expect("utf8 replay path")])
        .args([
            "--to-artifact",
            artifact_path.to_str().expect("utf8 artifact path"),
        ])
        .output()
        .expect("spawn mk-cli");

    (output, artifact_path)
}

fn record_complete_solo_actions(seed: u32, hero: Hero) -> Vec<usize> {
    let mut state = create_solo_game(seed, hero);
    place_initial_tiles(&mut state);
    let mut undo = UndoStack::new();
    let mut recorded = Vec::new();

    for _ in 0..2_000 {
        if state.game_ended {
            return recorded;
        }
        let mut action_set = enumerate_legal_actions_with_undo(&state, 0, &undo);
        action_set.actions.retain(|a| !matches!(a, LegalAction::Undo));
        assert!(
            !action_set.actions.is_empty(),
            "solo game unexpectedly stuck at step {}",
            recorded.len()
        );

        let idx = action_set
            .actions
            .iter()
            .position(|a| matches!(a, LegalAction::EndTurn))
            .or_else(|| {
                action_set
                    .actions
                    .iter()
                    .position(|a| matches!(a, LegalAction::AnnounceEndOfRound))
            })
            .or_else(|| {
                action_set
                    .actions
                    .iter()
                    .position(|a| matches!(a, LegalAction::CompleteRest { .. }))
            })
            .or_else(|| {
                action_set
                    .actions
                    .iter()
                    .position(|a| matches!(a, LegalAction::DeclareRest))
            })
            .or_else(|| {
                action_set
                    .actions
                    .iter()
                    .position(|a| matches!(a, LegalAction::PlayCardSideways { .. }))
            })
            .unwrap_or(0);

        let action = action_set.actions[idx].clone();
        apply_legal_action(&mut state, &mut undo, 0, &action, action_set.epoch)
            .expect("legal action must apply cleanly");
        recorded.push(idx);
    }

    panic!("solo game did not end within 2000 actions");
}

#[test]
fn out_of_range_replay_exits_nonzero_with_error_outcome() {
    let dir = TempTestDir::new("out-of-range");
    let bad_replay = serde_json::json!({
        "seed": TEST_SEED,
        "hero": HERO_ARYTHEA,
        "actions": [0, 999_999],
    });

    let (output, artifact_path) = run_to_artifact(&bad_replay, &dir, "out_of_range");
    assert!(
        !output.status.success(),
        "expected non-zero exit for out-of-range action index, got {:?}; stderr={}",
        output.status.code(),
        String::from_utf8_lossy(&output.stderr),
    );
    let artifact: serde_json::Value = serde_json::from_str(
        &fs::read_to_string(&artifact_path).expect("read partial artifact"),
    )
    .expect("parse partial artifact");
    assert_eq!(artifact["run"]["outcome"], OUTCOME_ERROR);
    assert_eq!(artifact["run"]["steps"], 1);
}

#[test]
fn valid_prefix_replay_exits_zero_with_in_progress_outcome() {
    let dir = TempTestDir::new("prefix");
    let prefix_replay = serde_json::json!({
        "seed": TEST_SEED,
        "hero": HERO_ARYTHEA,
        "actions": [0],
    });

    let (output, artifact_path) = run_to_artifact(&prefix_replay, &dir, "prefix");
    assert!(
        output.status.success(),
        "expected exit 0 for valid prefix, got {:?}; stderr={}",
        output.status.code(),
        String::from_utf8_lossy(&output.stderr),
    );
    let artifact: serde_json::Value = serde_json::from_str(
        &fs::read_to_string(&artifact_path).expect("read prefix artifact"),
    )
    .expect("parse prefix artifact");
    assert_eq!(artifact["run"]["outcome"], OUTCOME_IN_PROGRESS);
    assert_eq!(artifact["run"]["steps"], 1);
    let last_frame = artifact["messageLog"]
        .as_array()
        .expect("messageLog array")
        .last()
        .expect("final frame");
    assert_eq!(last_frame["payload"]["state"]["gameEnded"], false);
}

#[test]
fn complete_replay_exits_zero_with_ended_outcome() {
    let dir = TempTestDir::new("complete");
    let actions = record_complete_solo_actions(TEST_SEED, Hero::Arythea);
    let expected_steps = actions.len();
    let complete_replay = serde_json::json!({
        "seed": TEST_SEED,
        "hero": HERO_ARYTHEA,
        "actions": actions,
    });

    let (output, artifact_path) = run_to_artifact(&complete_replay, &dir, "complete");
    assert!(
        output.status.success(),
        "expected exit 0 for complete replay, got {:?}; stderr={}",
        output.status.code(),
        String::from_utf8_lossy(&output.stderr),
    );
    let artifact: serde_json::Value = serde_json::from_str(
        &fs::read_to_string(&artifact_path).expect("read complete artifact"),
    )
    .expect("parse complete artifact");
    assert_eq!(artifact["run"]["outcome"], OUTCOME_ENDED);
    assert_eq!(artifact["run"]["steps"], expected_steps);
    let last_frame = artifact["messageLog"]
        .as_array()
        .expect("messageLog array")
        .last()
        .expect("final frame");
    assert_eq!(last_frame["payload"]["state"]["gameEnded"], true);
}
