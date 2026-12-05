//! Persistent local (solo & hotseat) game sessions and reconnect recovery.

use std::collections::{BTreeMap, VecDeque};
use std::time::{Duration, Instant};
use tokio::sync::oneshot;

use mk_data::heroes::validate_hero_available;
use mk_engine::action_pipeline::{apply_legal_action, initial_events, ApplyError};
use mk_engine::setup::{
    place_initial_tiles, try_create_multiplayer_game, try_create_solo_game_with_scenario,
};
use mk_engine::undo::UndoStack;
use mk_env::training_scenario::{create_training_game_with_expansions, TrainingScenario};
use mk_types::enums::{Hero, RoundPhase};
use mk_types::events::GameEvent;
use mk_types::ids::PlayerId;
use mk_types::legal_action::LegalAction;
use mk_types::scoring::ExpansionId;
use mk_types::state::GameState;

use crate::lobby::{
    build_multiplayer_initial_events, constant_time_eq, generate_opaque_token,
    make_player_state_update, resolve_seed, validate_multiplayer_scenario,
};
use crate::protocol::{
    LaunchMode, NewGamePlayer, ServerMessage, DEFAULT_PLAYER_ID, ERR_ACTION_NOT_LEGAL,
    ERR_INTERNAL, ERR_INVALID_SESSION, ERR_LOCAL_SESSION_NOT_FOUND, ERR_NOTHING_TO_UNDO,
    ERR_SERVER_AT_CAPACITY, ERR_SESSION_SUPERSEDED, ERR_STALE_EPOCH, MAX_ONLINE_PLAYERS,
    MIN_ONLINE_PLAYERS, PLAYER_ID_PREFIX,
};

pub const DEFAULT_MAX_LOCAL_SESSIONS: usize = 1024;
pub const DEFAULT_MAX_LOCAL_SESSIONS_PER_CALLER: usize = 8;
pub const DEFAULT_DISCONNECTED_TTL: Duration = Duration::from_secs(15 * 60);
const MAX_RETAINED_EVENT_BATCHES: usize = 64;

/// Parse a scenario string: either a named preset or raw JSON.
fn parse_scenario_string(s: &str) -> Result<TrainingScenario, String> {
    match s {
        "exploration" => Ok(TrainingScenario::ExplorationDrill {
            countryside_count: Some(4),
            core_tile_count: None,
            hand_override: None,
            extra_cards: None,
            starting_move_points: None,
        }),
        "exploration_tiny" => Ok(TrainingScenario::ExplorationDrill {
            countryside_count: Some(2),
            core_tile_count: None,
            hand_override: None,
            extra_cards: None,
            starting_move_points: None,
        }),
        // First Recon layout (8 countryside + 2 core + 1 city), no enemies,
        // march deck for unlimited movement, 100 starting move points.
        "recon_explore" => Ok(TrainingScenario::ExplorationDrill {
            countryside_count: Some(8),
            core_tile_count: Some(2),
            hand_override: Some(vec!["march".into(); 5]),
            extra_cards: Some(vec!["march".into(); 20]),
            starting_move_points: Some(1000),
        }),
        _ => serde_json::from_str(s)
            .map_err(|e| format!("Unknown preset '{s}' and invalid JSON: {e}")),
    }
}

fn merge_enabled_expansions(target: &mut Vec<ExpansionId>, extra: &[ExpansionId]) {
    for &exp in extra {
        if !target.contains(&exp) {
            target.push(exp);
        }
    }
}

// =============================================================================
// Solo / Hotseat game session
// =============================================================================

#[derive(Debug)]
pub(crate) struct GameSession {
    pub(crate) state: GameState,
    pub(crate) undo_stack: UndoStack,
    view: SessionView,
    /// Pending events from the last action, consumed by `make_update`.
    pending_events: Vec<GameEvent>,
    /// Bounded history of committed `(epoch, events)` batches for disconnect recovery.
    retained_event_batches: VecDeque<(u64, Vec<GameEvent>)>,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum SessionActionError {
    StaleEpoch { expected: u64, got: u64 },
    ActionNotLegal,
    Internal(String),
}

#[derive(Debug)]
enum SessionView {
    Solo { player_id: PlayerId },
    Hotseat,
}

impl GameSession {
    pub(crate) fn new_solo(
        seed: u32,
        hero: Hero,
        scenario: &TrainingScenario,
        enabled_expansions: &[ExpansionId],
    ) -> Self {
        let result =
            create_training_game_with_expansions(seed, hero, scenario, enabled_expansions);
        let events = initial_events(&result.state, seed, hero);
        Self {
            state: result.state,
            undo_stack: result.undo_stack,
            view: SessionView::Solo {
                player_id: PlayerId::from(DEFAULT_PLAYER_ID),
            },
            pending_events: events,
            retained_event_batches: VecDeque::new(),
        }
    }

    /// Solo game for a named engine scenario (e.g. `solo_conquest`).
    pub(crate) fn new_solo_scenario(
        seed: u32,
        hero: Hero,
        scenario_id: &str,
        enabled_expansions: &[ExpansionId],
    ) -> Result<Self, String> {
        let mut scenario_config = mk_data::scenarios::get_scenario(scenario_id)
            .ok_or_else(|| format!("Unknown scenarioId '{scenario_id}'."))?;
        if scenario_config.min_players > 1 {
            return Err(format!(
                "Scenario '{scenario_id}' requires {}-{} players, got 1.",
                scenario_config.min_players, scenario_config.max_players
            ));
        }

        merge_enabled_expansions(&mut scenario_config.enabled_expansions, enabled_expansions);
        let mut state =
            try_create_solo_game_with_scenario(seed, hero, scenario_config, scenario_id)
                .map_err(|e| e.to_string())?;
        place_initial_tiles(&mut state);
        let events = initial_events(&state, seed, hero);
        Ok(Self {
            state,
            undo_stack: UndoStack::new(),
            view: SessionView::Solo {
                player_id: PlayerId::from(DEFAULT_PLAYER_ID),
            },
            pending_events: events,
            retained_event_batches: VecDeque::new(),
        })
    }

    pub(crate) fn new_hotseat(
        seed: u32,
        scenario_id: &str,
        players: &[NewGamePlayer],
        enabled_expansions: &[ExpansionId],
    ) -> Result<Self, String> {
        let player_count = players.len();
        if !(MIN_ONLINE_PLAYERS..=MAX_ONLINE_PLAYERS).contains(&player_count) {
            return Err(format!(
                "Hotseat requires {MIN_ONLINE_PLAYERS}-{MAX_ONLINE_PLAYERS} players, got {player_count}."
            ));
        }

        for (index, player) in players.iter().enumerate() {
            let expected_player_id = format!("{PLAYER_ID_PREFIX}{index}");
            if player.player_id != expected_player_id {
                return Err(format!(
                    "Hotseat player at seat {} must use playerId '{}'.",
                    index + 1,
                    expected_player_id
                ));
            }
        }

        let mut scenario_config =
            validate_multiplayer_scenario(player_count, scenario_id).map_err(|e| e.message())?;

        merge_enabled_expansions(&mut scenario_config.enabled_expansions, enabled_expansions);
        let heroes: Vec<Hero> = players.iter().map(|player| player.hero).collect();
        let mut state = try_create_multiplayer_game(seed, &heroes, scenario_config, scenario_id)
            .map_err(|e| e.to_string())?;
        place_initial_tiles(&mut state);
        let first_hero = heroes
            .first()
            .copied()
            .ok_or_else(|| "Hotseat requires at least one hero.".to_string())?;
        let events = build_multiplayer_initial_events(&state, seed, first_hero);

        Ok(Self {
            state,
            undo_stack: UndoStack::new(),
            view: SessionView::Hotseat,
            pending_events: events,
            retained_event_batches: VecDeque::new(),
        })
    }

    fn push_retained_events(&mut self, epoch: u64, events: Vec<GameEvent>) {
        if events.is_empty() {
            return;
        }
        self.retained_event_batches.push_back((epoch, events));
        while self.retained_event_batches.len() > MAX_RETAINED_EVENT_BATCHES {
            self.retained_event_batches.pop_front();
        }
    }

    pub(crate) fn make_update(&mut self) -> ServerMessage {
        let player_idx = self.view_player_idx();
        let events = std::mem::take(&mut self.pending_events);
        self.push_retained_events(self.state.action_epoch, events.clone());
        make_player_state_update(&self.state, &self.undo_stack, player_idx, events)
    }

    /// Authoritative snapshot for reconnecting clients, replaying only committed
    /// events newer than `last_observed_epoch` (or empty if already up-to-date).
    pub(crate) fn make_snapshot_update(&self, last_observed_epoch: Option<u64>) -> ServerMessage {
        let player_idx = self.view_player_idx();
        let missed_events: Vec<GameEvent> = match last_observed_epoch {
            Some(seen) if seen >= self.state.action_epoch => Vec::new(),
            Some(seen) => self
                .retained_event_batches
                .iter()
                .filter(|(epoch, _)| *epoch > seen)
                .flat_map(|(_, batch)| batch.iter().cloned())
                .collect(),
            None => self
                .retained_event_batches
                .iter()
                .flat_map(|(_, batch)| batch.iter().cloned())
                .collect(),
        };
        make_player_state_update(&self.state, &self.undo_stack, player_idx, missed_events)
    }

    pub(crate) fn apply_action(
        &mut self,
        action: &LegalAction,
        epoch: u64,
    ) -> Result<(), SessionActionError> {
        if self.state.action_epoch != epoch {
            return Err(SessionActionError::StaleEpoch {
                expected: self.state.action_epoch,
                got: epoch,
            });
        }

        let mut player_idx = self.view_player_idx();
        let active_actions = mk_engine::legal_actions::enumerate_legal_actions_with_undo(
            &self.state,
            player_idx,
            &self.undo_stack,
        );
        if !active_actions.actions.contains(action) {
            if matches!(self.view, SessionView::Hotseat)
                && matches!(action, LegalAction::ReturnInteractiveSkill { .. })
            {
                if let Some(other_idx) = (0..self.state.players.len()).find(|&idx| {
                    idx != player_idx
                        && mk_engine::legal_actions::enumerate_legal_actions_with_undo(
                            &self.state,
                            idx,
                            &self.undo_stack,
                        )
                        .actions
                        .contains(action)
                }) {
                    player_idx = other_idx;
                } else {
                    return Err(SessionActionError::ActionNotLegal);
                }
            } else {
                return Err(SessionActionError::ActionNotLegal);
            }
        }
        let result = apply_legal_action(
            &mut self.state,
            &mut self.undo_stack,
            player_idx,
            action,
            epoch,
        )
        .map_err(|err| match err {
            ApplyError::StaleActionSet { expected, got } => {
                SessionActionError::StaleEpoch { expected, got }
            }
            ApplyError::InternalError(msg) => SessionActionError::Internal(msg),
        })?;
        self.pending_events = result.events;
        Ok(())
    }

    pub(crate) fn undo(&mut self) -> bool {
        if mk_engine::cooperative_assault::cooperative_damage_assignee(&self.state).is_some()
            && !mk_engine::legal_actions::enumerate_legal_actions_with_undo(
                &self.state,
                self.view_player_idx(),
                &self.undo_stack,
            )
            .actions
            .contains(&LegalAction::Undo)
        {
            return false;
        }

        let next_epoch = self.state.action_epoch + 1;
        if let Some(mut restored) = self.undo_stack.undo() {
            restored.action_epoch = next_epoch;
            self.state = restored;
            let player_idx = self.view_player_idx();
            self.pending_events = vec![GameEvent::Undone {
                player_id: self.state.players[player_idx].id.clone(),
            }];
            true
        } else {
            false
        }
    }

    pub(crate) fn view_player_idx(&self) -> usize {
        let player_id = match &self.view {
            SessionView::Solo { player_id } => player_id.clone(),
            SessionView::Hotseat => self.hotseat_active_player_id(),
        };

        self.state
            .players
            .iter()
            .position(|player| player.id == player_id)
            .unwrap_or(0)
    }

    pub(crate) fn hotseat_active_player_id(&self) -> PlayerId {
        match self.state.round_phase {
            RoundPhase::TacticsSelection => self
                .state
                .current_tactic_selector
                .clone()
                .unwrap_or_else(|| self.first_player_id()),
            RoundPhase::PlayerTurns => {
                // Any player with an immediate out-of-turn blocking pending choice (e.g., from
                // returning an interactive skill out-of-turn) must resolve it before play continues.
                // Start-of-turn tactic pendings (ManaSteal, Preparation, Rethink) wait until that
                // player's own turn.
                if let Some(pending_player) = self.state.players.iter().find(|p| {
                    p.pending.active.as_ref().is_some_and(|active| {
                        !matches!(
                            active,
                            mk_types::pending::ActivePending::TacticDecision(_)
                                | mk_types::pending::ActivePending::SubsetSelection(
                                    mk_types::pending::SubsetSelectionState {
                                        kind: mk_types::pending::SubsetSelectionKind::Rethink,
                                        ..
                                    }
                                )
                        )
                    })
                }) {
                    return pending_player.id.clone();
                }
                // Invited players must respond to a pending cooperative assault proposal.
                if let Some(ref proposal) = self.state.pending_cooperative_assault {
                    if let Some(&responder_idx) = proposal
                        .invited_player_idxs
                        .iter()
                        .find(|idx| !proposal.accepted_player_idxs.contains(idx))
                    {
                        if let Some(player) = self.state.players.get(responder_idx) {
                            return player.id.clone();
                        }
                    }
                }
                if let Some(assignee) = mk_engine::cooperative_assault::cooperative_damage_assignee(&self.state) {
                    return self.state.players[assignee].id.clone();
                }
                let idx = self.state.current_player_index as usize;
                self.state
                    .turn_order
                    .get(idx)
                    .cloned()
                    .unwrap_or_else(|| self.first_player_id())
            }
        }
    }

    fn first_player_id(&self) -> PlayerId {
        self.state
            .players
            .first()
            .map(|player| player.id.clone())
            .unwrap_or_else(|| PlayerId::from(DEFAULT_PLAYER_ID))
    }
}

pub(crate) fn create_session_from_new_game(
    hero: Option<Hero>,
    seed: Option<u32>,
    scenario: Option<String>,
    launch_mode: Option<LaunchMode>,
    scenario_id: Option<String>,
    players: Option<Vec<NewGamePlayer>>,
    enabled_expansions: Option<Vec<ExpansionId>>,
) -> Result<GameSession, String> {
    let seed = resolve_seed(seed);
    let enabled_expansions = enabled_expansions.unwrap_or_default();
    match launch_mode.unwrap_or(LaunchMode::Solo) {
        LaunchMode::Solo => {
            let hero = hero.ok_or_else(|| "Solo new_game requires hero.".to_string())?;
            // A training preset (drills) takes precedence; otherwise a named
            // engine scenario; otherwise the default full game.
            match (scenario.as_deref(), scenario_id.as_deref()) {
                (Some(s), _) if !s.is_empty() => {
                    validate_hero_available(hero, &enabled_expansions)
                        .map_err(|e| e.to_string())?;
                    let training_scenario = parse_scenario_string(s)?;
                    Ok(GameSession::new_solo(
                        seed,
                        hero,
                        &training_scenario,
                        &enabled_expansions,
                    ))
                }
                (_, Some(id)) if !id.is_empty() => {
                    GameSession::new_solo_scenario(seed, hero, id, &enabled_expansions)
                }
                _ => GameSession::new_solo_scenario(
                    seed,
                    hero,
                    mk_data::scenarios::SCENARIO_FIRST_RECONNAISSANCE,
                    &enabled_expansions,
                ),
            }
        }
        LaunchMode::Hotseat => {
            let scenario_id =
                scenario_id.ok_or_else(|| "Hotseat new_game requires scenarioId.".to_string())?;
            let players =
                players.ok_or_else(|| "Hotseat new_game requires players.".to_string())?;
            GameSession::new_hotseat(seed, &scenario_id, &players, &enabled_expansions)
        }
        LaunchMode::Online => {
            Err("Online launch mode uses POST /games or create_room / join_game.".into())
        }
    }
}

// =============================================================================
// Local session registry (reconnect persistence for solo & hotseat)
// =============================================================================

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct AttachedLocalSession {
    pub(crate) session_id: String,
    pub(crate) conn_id: u64,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum LocalSessionError {
    NotFound,
    InvalidSession,
    SessionSuperseded,
    StaleEpoch { expected: u64, got: u64 },
    ActionNotLegal,
    NothingToUndo,
    ServerAtCapacity,
    Internal(String),
}

impl LocalSessionError {
    pub(crate) fn code(&self) -> &'static str {
        match self {
            Self::NotFound => ERR_LOCAL_SESSION_NOT_FOUND,
            Self::InvalidSession => ERR_INVALID_SESSION,
            Self::SessionSuperseded => ERR_SESSION_SUPERSEDED,
            Self::StaleEpoch { .. } => ERR_STALE_EPOCH,
            Self::ActionNotLegal => ERR_ACTION_NOT_LEGAL,
            Self::NothingToUndo => ERR_NOTHING_TO_UNDO,
            Self::ServerAtCapacity => ERR_SERVER_AT_CAPACITY,
            Self::Internal(_) => ERR_INTERNAL,
        }
    }

    pub(crate) fn message(&self) -> String {
        match self {
            Self::NotFound => "Local game session was not found or has expired.".to_string(),
            Self::InvalidSession => "Local session credentials are invalid.".to_string(),
            Self::SessionSuperseded => {
                "This local game session was resumed on another connection.".to_string()
            }
            Self::StaleEpoch { expected, got } => {
                format!("Stale epoch: state is at {expected}, you sent {got}. Re-fetch actions.")
            }
            Self::ActionNotLegal => "Action is not legal in the current state.".to_string(),
            Self::NothingToUndo => "Nothing to undo.".to_string(),
            Self::ServerAtCapacity => {
                "The game server is currently at local session capacity. Please try again in a moment."
                    .to_string()
            }
            Self::Internal(msg) => format!("Internal error: {msg}"),
        }
    }

    pub(crate) fn to_server_error(&self) -> ServerMessage {
        ServerMessage::error_with_code(self.message(), self.code())
    }
}

#[derive(Debug)]
struct LocalSessionEntry {
    owner_key: String,
    session_token: String,
    session: GameSession,
    active_conn_id: Option<u64>,
    disconnected_at: Option<Instant>,
    supersede_tx: Option<oneshot::Sender<()>>,
}

#[derive(Debug)]
pub(crate) struct LocalSessionRegistry {
    sessions: BTreeMap<String, LocalSessionEntry>,
    next_conn_id: u64,
    max_sessions: usize,
    max_sessions_per_caller: usize,
    disconnected_ttl: Duration,
}

impl Default for LocalSessionRegistry {
    fn default() -> Self {
        Self::with_config(
            DEFAULT_MAX_LOCAL_SESSIONS,
            DEFAULT_MAX_LOCAL_SESSIONS_PER_CALLER,
            DEFAULT_DISCONNECTED_TTL,
        )
    }
}

#[derive(Clone, Copy)]
pub(crate) struct AbandonTarget<'a> {
    pub(crate) session_id: &'a str,
    pub(crate) session_token: &'a str,
}

impl LocalSessionRegistry {
    pub(crate) fn new() -> Self {
        Self::default()
    }

    pub(crate) fn with_config(
        max_sessions: usize,
        max_sessions_per_caller: usize,
        disconnected_ttl: Duration,
    ) -> Self {
        Self {
            sessions: BTreeMap::new(),
            next_conn_id: 0,
            max_sessions,
            max_sessions_per_caller,
            disconnected_ttl,
        }
    }

    pub(crate) fn prune_expired(&mut self, now: Instant) {
        let ttl = self.disconnected_ttl;
        self.sessions.retain(|_, entry| {
            if entry.active_conn_id.is_some() {
                return true;
            }
            entry
                .disconnected_at
                .is_none_or(|ts| now.saturating_duration_since(ts) < ttl)
        });
    }

    fn resolve_reusable_session_id(
        &self,
        replacing: Option<&AttachedLocalSession>,
        abandon: Option<AbandonTarget<'_>>,
    ) -> Result<Option<String>, LocalSessionError> {
        if let Some(binding) = replacing {
            let still_owned = self
                .sessions
                .get(&binding.session_id)
                .is_some_and(|entry| entry.active_conn_id == Some(binding.conn_id));
            if !still_owned {
                return Err(LocalSessionError::SessionSuperseded);
            }
            return Ok(Some(binding.session_id.clone()));
        }

        if let Some(target) = abandon {
            if let Some(entry) = self.sessions.get(target.session_id) {
                if constant_time_eq(&entry.session_token, target.session_token) {
                    return Ok(Some(target.session_id.to_string()));
                }
            }
        }

        Ok(None)
    }

    pub(crate) fn can_admit(
        &mut self,
        owner_key: &str,
        replacing: Option<&AttachedLocalSession>,
        abandon: Option<AbandonTarget<'_>>,
        now: Instant,
    ) -> Result<(), LocalSessionError> {
        self.prune_expired(now);

        let reusable_id = self.resolve_reusable_session_id(replacing, abandon)?;

        let caller_count = self
            .sessions
            .iter()
            .filter(|(id, entry)| {
                reusable_id.as_deref() != Some(id.as_str()) && entry.owner_key == owner_key
            })
            .count();
        if caller_count >= self.max_sessions_per_caller {
            return Err(LocalSessionError::ServerAtCapacity);
        }

        let active_total = self
            .sessions
            .keys()
            .filter(|id| reusable_id.as_deref() != Some(id.as_str()))
            .count();
        if active_total >= self.max_sessions {
            let reclaimable_ended = self
                .sessions
                .iter()
                .filter(|(id, entry)| {
                    reusable_id.as_deref() != Some(id.as_str())
                        && entry.active_conn_id.is_none()
                        && entry.session.state.game_ended
                })
                .count();
            if active_total.saturating_sub(reclaimable_ended) >= self.max_sessions {
                return Err(LocalSessionError::ServerAtCapacity);
            }
        }

        Ok(())
    }

    fn generate_unique_session_id(&self) -> Result<String, LocalSessionError> {
        for _ in 0..64 {
            let candidate = generate_opaque_token().map_err(LocalSessionError::Internal)?;
            if !self.sessions.contains_key(&candidate) {
                return Ok(candidate);
            }
        }
        Err(LocalSessionError::Internal(
            "Failed to generate a unique local session ID.".to_string(),
        ))
    }

    #[cfg(test)]
    pub(crate) fn create_session(
        &mut self,
        session: GameSession,
        now: Instant,
    ) -> Result<
        (
            AttachedLocalSession,
            String,
            oneshot::Receiver<()>,
            ServerMessage,
        ),
        LocalSessionError,
    > {
        self.create_session_for_owner(session, "test", None, None, now)
    }

    pub(crate) fn create_session_for_owner(
        &mut self,
        mut session: GameSession,
        owner_key: impl Into<String>,
        replacing: Option<&AttachedLocalSession>,
        abandon: Option<AbandonTarget<'_>>,
        now: Instant,
    ) -> Result<
        (
            AttachedLocalSession,
            String,
            oneshot::Receiver<()>,
            ServerMessage,
        ),
        LocalSessionError,
    > {
        let owner_key = owner_key.into();
        self.can_admit(&owner_key, replacing, abandon, now)?;
        let reusable_id = self.resolve_reusable_session_id(replacing, abandon)?;

        let session_id = self.generate_unique_session_id()?;
        let session_token = generate_opaque_token().map_err(LocalSessionError::Internal)?;
        self.next_conn_id += 1;
        let conn_id = self.next_conn_id;
        let update = session.make_update();
        let (supersede_tx, supersede_rx) = oneshot::channel();

        if let Some(old_id) = reusable_id {
            if let Some(mut old_entry) = self.sessions.remove(&old_id) {
                if replacing.is_none_or(|r| r.session_id != old_id) {
                    if let Some(tx) = old_entry.supersede_tx.take() {
                        let _ = tx.send(());
                    }
                }
            }
        }

        if self.sessions.len() >= self.max_sessions {
            self.sessions.retain(|_, entry| {
                !(entry.active_conn_id.is_none() && entry.session.state.game_ended)
            });
        }

        self.sessions.insert(
            session_id.clone(),
            LocalSessionEntry {
                owner_key,
                session_token: session_token.clone(),
                session,
                active_conn_id: Some(conn_id),
                disconnected_at: None,
                supersede_tx: Some(supersede_tx),
            },
        );

        Ok((
            AttachedLocalSession {
                session_id,
                conn_id,
            },
            session_token,
            supersede_rx,
            update,
        ))
    }

    pub(crate) fn resume_session(
        &mut self,
        session_id: &str,
        session_token: &str,
        last_observed_epoch: Option<u64>,
        now: Instant,
    ) -> Result<(AttachedLocalSession, oneshot::Receiver<()>, ServerMessage), LocalSessionError>
    {
        self.prune_expired(now);

        let entry = self
            .sessions
            .get_mut(session_id)
            .ok_or(LocalSessionError::NotFound)?;

        if !constant_time_eq(&entry.session_token, session_token) {
            return Err(LocalSessionError::InvalidSession);
        }

        self.next_conn_id += 1;
        let conn_id = self.next_conn_id;
        let (supersede_tx, supersede_rx) = oneshot::channel();
        entry.active_conn_id = Some(conn_id);
        entry.disconnected_at = None;
        if let Some(previous_tx) = entry.supersede_tx.replace(supersede_tx) {
            let _ = previous_tx.send(());
        }

        let snapshot = entry.session.make_snapshot_update(last_observed_epoch);
        Ok((
            AttachedLocalSession {
                session_id: session_id.to_string(),
                conn_id,
            },
            supersede_rx,
            snapshot,
        ))
    }

    pub(crate) fn apply_action(
        &mut self,
        binding: &AttachedLocalSession,
        action: &LegalAction,
        epoch: u64,
        now: Instant,
    ) -> Result<ServerMessage, LocalSessionError> {
        self.prune_expired(now);

        let entry = self
            .sessions
            .get_mut(&binding.session_id)
            .ok_or(LocalSessionError::NotFound)?;

        if entry.active_conn_id != Some(binding.conn_id) {
            return Err(LocalSessionError::SessionSuperseded);
        }

        match entry.session.apply_action(action, epoch) {
            Ok(()) => Ok(entry.session.make_update()),
            Err(SessionActionError::StaleEpoch { expected, got }) => {
                Err(LocalSessionError::StaleEpoch { expected, got })
            }
            Err(SessionActionError::ActionNotLegal) => Err(LocalSessionError::ActionNotLegal),
            Err(SessionActionError::Internal(msg)) => Err(LocalSessionError::Internal(msg)),
        }
    }

    pub(crate) fn undo(
        &mut self,
        binding: &AttachedLocalSession,
        now: Instant,
    ) -> Result<ServerMessage, LocalSessionError> {
        self.prune_expired(now);

        let entry = self
            .sessions
            .get_mut(&binding.session_id)
            .ok_or(LocalSessionError::NotFound)?;

        if entry.active_conn_id != Some(binding.conn_id) {
            return Err(LocalSessionError::SessionSuperseded);
        }

        if entry.session.undo() {
            Ok(entry.session.make_update())
        } else {
            Err(LocalSessionError::NothingToUndo)
        }
    }

    pub(crate) fn detach_connection(&mut self, binding: &AttachedLocalSession, now: Instant) {
        if let Some(entry) = self.sessions.get_mut(&binding.session_id) {
            if entry.active_conn_id == Some(binding.conn_id) {
                entry.active_conn_id = None;
                entry.disconnected_at = Some(now);
                entry.supersede_tx = None;
            }
        }
    }

    pub(crate) fn abandon_session(&mut self, binding: &AttachedLocalSession) {
        let should_remove = self
            .sessions
            .get(&binding.session_id)
            .is_some_and(|entry| entry.active_conn_id == Some(binding.conn_id));
        if should_remove {
            self.sessions.remove(&binding.session_id);
        }
    }
}
