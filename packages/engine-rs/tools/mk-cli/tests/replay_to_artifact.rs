use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};

use mk_engine::action_pipeline::apply_legal_action;
use mk_engine::legal_actions::enumerate_legal_actions;
use mk_engine::setup::{create_solo_game, place_initial_tiles};
use mk_engine::undo::UndoStack;
use mk_types::enums::Hero;
use mk_types::legal_action::LegalAction;

const HERO_ARYTHEA: &str = "Arythea";
const HERO_TOVAK: &str = "Tovak";
const HERO_TOVAK_WIRE: &str = "tovak";
const HERO_UNKNOWN: &str = "NotAHero";
const EVENT_GAME_STARTED: &str = "gameStarted";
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

fn write_replay(replay_json: &serde_json::Value, dir: &TempTestDir, name: &str) -> PathBuf {
    let replay_path = dir.path().join(format!("{name}.replay.json"));
    fs::write(
        &replay_path,
        serde_json::to_string(replay_json).expect("serialize replay"),
    )
    .expect("write replay");
    replay_path
}

fn run_replay_cli(replay_json: &serde_json::Value, dir: &TempTestDir, name: &str) -> Output {
    let replay_path = write_replay(replay_json, dir, name);
    Command::new(env!("CARGO_BIN_EXE_mk-cli"))
        .args(["--replay", replay_path.to_str().expect("utf8 replay path")])
        .stdin(Stdio::null())
        .output()
        .expect("spawn mk-cli")
}

fn run_to_artifact(
    replay_json: &serde_json::Value,
    dir: &TempTestDir,
    name: &str,
) -> (Output, PathBuf) {
    let replay_path = write_replay(replay_json, dir, name);
    let artifact_path = dir.path().join(format!("{name}.artifact.json"));

    let output = Command::new(env!("CARGO_BIN_EXE_mk-cli"))
        .args(["--replay", replay_path.to_str().expect("utf8 replay path")])
        .args([
            "--to-artifact",
            artifact_path.to_str().expect("utf8 artifact path"),
        ])
        .stdin(Stdio::null())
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
        let action_set = enumerate_legal_actions(&state, 0);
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

#[test]
fn unknown_hero_rejected_in_replay_and_to_artifact_without_writing_artifact() {
    let dir = TempTestDir::new("unknown-hero");
    let bad_replay = serde_json::json!({
        "seed": TEST_SEED,
        "hero": HERO_UNKNOWN,
        "actions": [0],
    });

    // --replay must exit non-zero with a clear error on stderr.
    let replay_out = run_replay_cli(&bad_replay, &dir, "unknown_replay");
    assert!(
        !replay_out.status.success(),
        "expected non-zero exit for unknown hero in --replay, got {:?}",
        replay_out.status.code()
    );
    let replay_stderr = String::from_utf8_lossy(&replay_out.stderr);
    assert!(
        replay_stderr.contains(HERO_UNKNOWN),
        "expected stderr to mention unknown hero, got: {replay_stderr}"
    );

    // --to-artifact must exit non-zero and write no artifact.
    let (artifact_out, artifact_path) = run_to_artifact(&bad_replay, &dir, "unknown_artifact");
    assert!(
        !artifact_out.status.success(),
        "expected non-zero exit for unknown hero in --to-artifact, got {:?}",
        artifact_out.status.code()
    );
    assert!(
        !artifact_path.exists(),
        "unknown hero must not create an artifact file"
    );

    // Pre-existing artifact at destination must be preserved untouched.
    let existing_sentinel = r#"{"preserved":true}"#;
    fs::write(&artifact_path, existing_sentinel).expect("seed existing artifact");
    let replay_path = write_replay(&bad_replay, &dir, "unknown_preserve");
    let preserve_out = Command::new(env!("CARGO_BIN_EXE_mk-cli"))
        .args(["--replay", replay_path.to_str().expect("utf8 replay path")])
        .args([
            "--to-artifact",
            artifact_path.to_str().expect("utf8 artifact path"),
        ])
        .stdin(Stdio::null())
        .output()
        .expect("spawn mk-cli");
    assert!(!preserve_out.status.success());
    assert_eq!(
        fs::read_to_string(&artifact_path).expect("read preserved artifact"),
        existing_sentinel
    );
}

#[test]
fn help_flags_exit_zero_and_print_usage() {
    for flag in ["--help", "-h"] {
        let output = Command::new(env!("CARGO_BIN_EXE_mk-cli"))
            .arg(flag)
            .stdin(Stdio::null())
            .output()
            .expect("spawn mk-cli");
        let stdout = String::from_utf8_lossy(&output.stdout);
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(
            output.status.success(),
            "expected exit 0 for {flag}, got {:?}; stderr={stderr}",
            output.status.code()
        );
        assert!(
            stdout.contains("Usage:") && stdout.contains("--replay"),
            "expected usage output for {flag}, got stdout={stdout}"
        );
        assert!(
            !stderr.contains("panicked at"),
            "unexpected panic for {flag}: {stderr}"
        );
    }
}

#[test]
fn non_tty_interactive_exits_nonzero_without_panicking() {
    let output = Command::new(env!("CARGO_BIN_EXE_mk-cli"))
        .stdin(Stdio::null())
        .output()
        .expect("spawn mk-cli");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        !output.status.success(),
        "expected non-zero exit when interactive mode has no TTY"
    );
    assert_ne!(
        output.status.code(),
        Some(101),
        "non-TTY interactive invocation must not panic (exit 101); stderr={stderr}"
    );
    assert!(
        !stderr.contains("panicked at"),
        "non-TTY interactive invocation must not panic; stderr={stderr}"
    );
    assert!(
        stderr.contains("TTY") && stderr.contains("--replay"),
        "expected helpful TTY guidance on stderr, got: {stderr}"
    );
}

#[test]
fn out_of_range_replay_exits_nonzero_in_replay_mode() {
    let dir = TempTestDir::new("replay-out-of-range");
    let bad_replay = serde_json::json!({
        "seed": TEST_SEED,
        "hero": HERO_ARYTHEA,
        "actions": [0, 999_999],
    });

    let output = run_replay_cli(&bad_replay, &dir, "bad_replay_only");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        !output.status.success(),
        "expected non-zero exit for out-of-range action index in --replay, got {:?}",
        output.status.code()
    );
    assert!(
        stderr.contains("out of range"),
        "expected out-of-range message on stderr, got: {stderr}"
    );
}

#[test]
fn valid_prefix_and_step_cancellation_exit_zero_in_replay_mode() {
    let dir = TempTestDir::new("replay-prefix");
    let prefix_replay = serde_json::json!({
        "seed": TEST_SEED,
        "hero": HERO_ARYTHEA,
        "actions": [0],
    });

    let replay_out = run_replay_cli(&prefix_replay, &dir, "valid_prefix");
    assert!(
        replay_out.status.success(),
        "expected exit 0 for valid prefix in --replay, got {:?}; stderr={}",
        replay_out.status.code(),
        String::from_utf8_lossy(&replay_out.stderr),
    );
    let replay_stdout = String::from_utf8_lossy(&replay_out.stdout);
    assert!(
        replay_stdout.contains("REPLAY COMPLETE"),
        "expected valid prefix replay to complete, got stdout={replay_stdout}"
    );

    // Step 1 is invalid so failing to stop at step 0 would exit non-zero with out-of-range.
    let cancel_replay = serde_json::json!({
        "seed": TEST_SEED,
        "hero": HERO_ARYTHEA,
        "actions": [0, 999_999],
    });
    let replay_path = write_replay(&cancel_replay, &dir, "step_cancel");

    // --step with closed stdin (EOF) stops at step 0 and exits 0 cleanly without panicking.
    let step_eof = Command::new(env!("CARGO_BIN_EXE_mk-cli"))
        .args([
            "--replay",
            replay_path.to_str().expect("utf8 replay path"),
            "--step",
        ])
        .stdin(Stdio::null())
        .output()
        .expect("spawn mk-cli --step");
    let step_stdout = String::from_utf8_lossy(&step_eof.stdout);
    let step_stderr = String::from_utf8_lossy(&step_eof.stderr);
    assert!(
        step_eof.status.success(),
        "expected exit 0 on --step EOF, got {:?}; stderr={step_stderr}",
        step_eof.status.code()
    );
    assert!(
        step_stdout.contains("Stopped at step 0."),
        "expected EOF cancellation at step 0, got stdout={step_stdout}"
    );
    assert!(
        !step_stdout.contains("REPLAY COMPLETE"),
        "EOF cancellation must stop before replay completion, got stdout={step_stdout}"
    );
    assert!(
        !step_stderr.contains("panicked at"),
        "unexpected panic on --step EOF: {step_stderr}"
    );

    // --step with 'q' on stdin stops at step 0 and exits 0 cleanly.
    let mut child = Command::new(env!("CARGO_BIN_EXE_mk-cli"))
        .args([
            "--replay",
            replay_path.to_str().expect("utf8 replay path"),
            "--step",
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn mk-cli --step for q");
    {
        use std::io::Write;
        let mut stdin = child.stdin.take().expect("piped stdin");
        stdin.write_all(b"q\n").expect("write q");
    }
    let step_quit = child.wait_with_output().expect("wait mk-cli --step");
    let quit_stdout = String::from_utf8_lossy(&step_quit.stdout);
    let quit_stderr = String::from_utf8_lossy(&step_quit.stderr);
    assert!(
        step_quit.status.success(),
        "expected exit 0 on --step 'q', got {:?}; stderr={quit_stderr}",
        step_quit.status.code()
    );
    assert!(
        quit_stdout.contains("Stopped at step 0."),
        "expected 'q' cancellation at step 0, got stdout={quit_stdout}"
    );
    assert!(
        !quit_stdout.contains("REPLAY COMPLETE"),
        "'q' cancellation must stop before replay completion, got stdout={quit_stdout}"
    );
}

#[test]
fn non_arythea_replay_emits_requested_hero_in_game_started_event() {
    let dir = TempTestDir::new("non-arythea-hero");
    let tovak_replay = serde_json::json!({
        "seed": TEST_SEED,
        "hero": HERO_TOVAK,
        "actions": [0],
    });

    let (output, artifact_path) = run_to_artifact(&tovak_replay, &dir, "tovak");
    assert!(
        output.status.success(),
        "expected exit 0 for valid non-Arythea replay, got {:?}; stderr={}",
        output.status.code(),
        String::from_utf8_lossy(&output.stderr),
    );
    let artifact: serde_json::Value = serde_json::from_str(
        &fs::read_to_string(&artifact_path).expect("read tovak artifact"),
    )
    .expect("parse tovak artifact");
    let first_event = &artifact["messageLog"][0]["payload"]["events"][0];
    assert_eq!(first_event["type"], EVENT_GAME_STARTED);
    assert_eq!(first_event["hero"], HERO_TOVAK_WIRE);
}

#[test]
fn invalid_cli_hero_and_unknown_flags_exit_nonzero_with_usage() {
    for args in [
        vec!["--hero", HERO_UNKNOWN],
        vec!["--unknown-flag"],
        vec!["--seed", "not-a-number"],
        vec!["--to-artifact", "out.json"],
    ] {
        let output = Command::new(env!("CARGO_BIN_EXE_mk-cli"))
            .args(&args)
            .stdin(Stdio::null())
            .output()
            .expect("spawn mk-cli");
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(
            !output.status.success(),
            "expected non-zero exit for {args:?}, got {:?}",
            output.status.code()
        );
        assert!(
            stderr.contains("Usage:"),
            "expected usage on stderr for {args:?}, got: {stderr}"
        );
        assert!(
            !stderr.contains("panicked at"),
            "unexpected panic for {args:?}: {stderr}"
        );
    }
}
