//! WebSocket and HTTP game server for Mage Knight.
//!
//! Protocol:
//! - Solo / Hotseat: WS connection owns a local `GameSession` via `new_game`.
//! - Online Multiplayer:
//!   - HTTP bootstrap: `POST /games`, `GET /games/{gameId}`, `POST /games/{gameId}/join`
//!   - WebSocket room messages: `create_room`, `join_game`, `select_hero`, `action`, `undo`, `ping`
//!   - Or connect directly via `/ws?gameId=...&sessionToken=...`

mod lobby;
mod protocol;

use axum::{
    body::Bytes,
    extract::{
        ws::{CloseFrame, Message, WebSocket, WebSocketUpgrade},
        Path, Query, State,
    },
    http::StatusCode,
    response::{Html, IntoResponse},
    routing::{get, post},
    Json, Router,
};
use metrics_exporter_prometheus::PrometheusHandle;
use serde::Deserialize;
use std::sync::Arc;
use tokio::sync::{mpsc, Mutex};
use tower_http::cors::CorsLayer;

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

use lobby::{
    build_multiplayer_initial_events, make_player_state_update, resolve_seed,
    validate_multiplayer_scenario, AttachedConnection, LobbyError, RoomRegistry,
    CONNECTION_QUEUE_CAPACITY,
};
use protocol::{
    ClientMessage, CreateGameRequest, HttpErrorResponse, JoinGameRequest, LaunchMode,
    NewGamePlayer, RoomBootstrapResponse, RoomStateResponse, ServerMessage, DEFAULT_PLAYER_ID,
    ERR_ACTION_NOT_LEGAL, ERR_INVALID_PAYLOAD, ERR_NOT_IN_ROOM, ERR_SESSION_SUPERSEDED,
    ERR_STALE_EPOCH, MAX_ONLINE_PLAYERS, MIN_ONLINE_PLAYERS, PLAYER_ID_PREFIX,
    WS_CLOSE_POLICY_VIOLATION, WS_CLOSE_SESSION_SUPERSEDED,
};

type SharedRegistry = Arc<Mutex<RoomRegistry>>;

#[derive(Clone)]
struct AppState {
    registry: SharedRegistry,
    prometheus_handle: Option<PrometheusHandle>,
}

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

// =============================================================================
// Solo / Hotseat game session
// =============================================================================

#[derive(Debug)]
struct GameSession {
    state: GameState,
    undo_stack: UndoStack,
    view: SessionView,
    /// Pending events from the last action, consumed by `make_update`.
    pending_events: Vec<GameEvent>,
}

#[derive(Debug, PartialEq, Eq)]
enum SessionActionError {
    StaleEpoch { expected: u64, got: u64 },
    ActionNotLegal,
    Internal(String),
}

#[derive(Debug)]
enum SessionView {
    Solo { player_id: PlayerId },
    Hotseat,
}

fn merge_enabled_expansions(target: &mut Vec<ExpansionId>, extra: &[ExpansionId]) {
    for &exp in extra {
        if !target.contains(&exp) {
            target.push(exp);
        }
    }
}

impl GameSession {
    fn new_solo(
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
        }
    }

    /// Solo game for a named engine scenario (e.g. `solo_conquest`).
    fn new_solo_scenario(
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
        })
    }

    fn new_hotseat(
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
        })
    }

    fn make_update(&mut self) -> ServerMessage {
        let player_idx = self.view_player_idx();
        let events = std::mem::take(&mut self.pending_events);
        make_player_state_update(&self.state, &self.undo_stack, player_idx, events)
    }

    fn apply_action(&mut self, action: &LegalAction, epoch: u64) -> Result<(), SessionActionError> {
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

    fn undo(&mut self) -> bool {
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

    fn view_player_idx(&self) -> usize {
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

    fn hotseat_active_player_id(&self) -> PlayerId {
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

fn create_session_from_new_game(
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
// HTTP Room Bootstrap Handlers
// =============================================================================

type HttpApiResult<T> = Result<(StatusCode, Json<T>), (StatusCode, Json<HttpErrorResponse>)>;

fn lobby_http_error(err: LobbyError) -> (StatusCode, Json<HttpErrorResponse>) {
    (
        err.http_status(),
        Json(HttpErrorResponse {
            error: err.code().to_string(),
            message: err.message(),
        }),
    )
}

async fn create_game_handler(
    State(state): State<AppState>,
    Json(req): Json<CreateGameRequest>,
) -> HttpApiResult<RoomBootstrapResponse> {
    let mut registry = state.registry.lock().await;
    let resp = registry
        .create_room(req.player_count, req.scenario_id, req.seed, req.hero_id)
        .map_err(lobby_http_error)?;
    Ok((StatusCode::CREATED, Json(resp)))
}

async fn get_game_handler(
    State(state): State<AppState>,
    Path(game_id): Path<String>,
) -> HttpApiResult<RoomStateResponse> {
    let registry = state.registry.lock().await;
    let lobby = registry.get_lobby(&game_id).map_err(lobby_http_error)?;
    Ok((StatusCode::OK, Json(RoomStateResponse { lobby })))
}

const MAX_JOIN_BODY_BYTES: usize = 4096;

async fn join_game_handler(
    State(state): State<AppState>,
    Path(game_id): Path<String>,
    body: Bytes,
) -> HttpApiResult<RoomBootstrapResponse> {
    let Json(req) = if body.is_empty() {
        Json(JoinGameRequest::default())
    } else if body.len() > MAX_JOIN_BODY_BYTES {
        return Err((
            StatusCode::PAYLOAD_TOO_LARGE,
            Json(HttpErrorResponse {
                error: ERR_INVALID_PAYLOAD.to_string(),
                message: format!("Request body exceeds {MAX_JOIN_BODY_BYTES} bytes."),
            }),
        ));
    } else {
        Json::<JoinGameRequest>::from_bytes(&body).map_err(|e| {
            (
                StatusCode::BAD_REQUEST,
                Json(HttpErrorResponse {
                    error: ERR_INVALID_PAYLOAD.to_string(),
                    message: format!("Invalid JSON: {}", e.body_text()),
                }),
            )
        })?
    };
    let mut registry = state.registry.lock().await;
    let (resp, _) = registry
        .join_or_rejoin_room(&game_id, req.session_token.as_deref())
        .map_err(lobby_http_error)?;
    Ok((StatusCode::OK, Json(resp)))
}

// =============================================================================
// WebSocket handler
// =============================================================================

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct WsQueryParams {
    game_id: Option<String>,
    session_token: Option<String>,
}

async fn ws_handler(
    ws: WebSocketUpgrade,
    Query(query): Query<WsQueryParams>,
    State(state): State<AppState>,
) -> impl IntoResponse {
    ws.on_upgrade(move |socket| handle_socket(socket, state.registry, query))
}

fn lobby_ws_error(err: LobbyError) -> ServerMessage {
    ServerMessage::error_with_code(err.message(), err.code())
}

async fn detach_room(
    registry: &SharedRegistry,
    room_binding: &mut Option<AttachedConnection>,
    room_rx: &mut Option<mpsc::Receiver<ServerMessage>>,
) {
    *room_rx = None;
    if let Some(binding) = room_binding.take() {
        registry
            .lock()
            .await
            .detach_connection(&binding.game_id, &binding.player_id, binding.conn_id);
    }
}

async fn attach_room_socket<F>(
    registry: &SharedRegistry,
    session: &mut Option<GameSession>,
    room_binding: &mut Option<AttachedConnection>,
    room_rx: &mut Option<mpsc::Receiver<ServerMessage>>,
    bootstrap_fn: F,
) -> Result<(), LobbyError>
where
    F: FnOnce(&mut RoomRegistry) -> Result<RoomBootstrapResponse, LobbyError>,
{
    let (tx, rx) = mpsc::channel(CONNECTION_QUEUE_CAPACITY);
    {
        let mut reg = registry.lock().await;
        let bootstrap = bootstrap_fn(&mut reg)?;
        let new_binding =
            reg.attach_connection(&bootstrap.game_id, &bootstrap.session_token, tx)?;
        if let Some(old_binding) = room_binding.replace(new_binding) {
            reg.detach_connection(
                &old_binding.game_id,
                &old_binding.player_id,
                old_binding.conn_id,
            );
        }
    }
    *session = None;
    *room_rx = Some(rx);
    Ok(())
}

async fn recv_room_msg(
    rx: &mut Option<mpsc::Receiver<ServerMessage>>,
) -> Option<ServerMessage> {
    match rx.as_mut() {
        Some(receiver) => receiver.recv().await,
        None => std::future::pending().await,
    }
}

async fn send_error_and_close(
    socket: &mut WebSocket,
    msg: &ServerMessage,
    code: u16,
    reason: &'static str,
) {
    let _ = send_json(socket, msg).await;
    let _ = socket
        .send(Message::Close(Some(CloseFrame {
            code,
            reason: reason.into(),
        })))
        .await;
}

async fn handle_socket(mut socket: WebSocket, registry: SharedRegistry, query: WsQueryParams) {
    let mut session: Option<GameSession> = None;
    let mut room_binding: Option<AttachedConnection> = None;
    let mut room_rx: Option<mpsc::Receiver<ServerMessage>> = None;

    match (query.game_id, query.session_token) {
        (Some(game_id), Some(session_token)) => {
            let (tx, rx) = mpsc::channel(CONNECTION_QUEUE_CAPACITY);
            let attach_result = {
                let mut reg = registry.lock().await;
                reg.attach_connection(&game_id, &session_token, tx)
            };
            match attach_result {
                Ok(binding) => {
                    room_binding = Some(binding);
                    room_rx = Some(rx);
                }
                Err(err) => {
                    send_error_and_close(
                        &mut socket,
                        &lobby_ws_error(err),
                        WS_CLOSE_POLICY_VIOLATION,
                        "room_attach_failed",
                    )
                    .await;
                    return;
                }
            }
        }
        (Some(_), None) | (None, Some(_)) => {
            send_error_and_close(
                &mut socket,
                &ServerMessage::error_with_code(
                    "Both gameId and sessionToken query parameters are required together.",
                    ERR_INVALID_PAYLOAD,
                ),
                WS_CLOSE_POLICY_VIOLATION,
                "invalid_query_params",
            )
            .await;
            return;
        }
        (None, None) => {}
    }

    loop {
        tokio::select! {
            maybe_outbound = recv_room_msg(&mut room_rx) => {
                match maybe_outbound {
                    Some(out_msg) => {
                        if send_json(&mut socket, &out_msg).await.is_err() {
                            break;
                        }
                    }
                    None => {
                        // Channel closed (superseded by a reconnecting socket or dropped).
                        room_rx = None;
                        room_binding = None;
                        send_error_and_close(
                            &mut socket,
                            &ServerMessage::error_with_code(
                                LobbyError::SessionSuperseded.message(),
                                ERR_SESSION_SUPERSEDED,
                            ),
                            WS_CLOSE_SESSION_SUPERSEDED,
                            ERR_SESSION_SUPERSEDED,
                        )
                        .await;
                        break;
                    }
                }
            }
            maybe_inbound = socket.recv() => {
                let msg = match maybe_inbound {
                    Some(Ok(msg)) => msg,
                    Some(Err(_)) | None => break,
                };

                let text = match msg {
                    Message::Text(t) => t,
                    Message::Close(_) => break,
                    _ => continue, // ignore binary/ping/pong
                };

                let outcome = handle_ws_text_frame(
                    &text,
                    &registry,
                    &mut session,
                    &mut room_binding,
                    &mut room_rx,
                )
                .await;

                if let Some(resp) = outcome.direct_response {
                    if outcome.close_after_error {
                        room_rx = None;
                        room_binding = None;
                        send_error_and_close(
                            &mut socket,
                            &resp,
                            WS_CLOSE_SESSION_SUPERSEDED,
                            ERR_SESSION_SUPERSEDED,
                        )
                        .await;
                        break;
                    }
                    if send_json(&mut socket, &resp).await.is_err() {
                        break;
                    }
                }
            }
        }
    }

    detach_room(&registry, &mut room_binding, &mut room_rx).await;
}

struct WsFrameOutcome {
    direct_response: Option<ServerMessage>,
    close_after_error: bool,
}

async fn handle_ws_text_frame(
    text: &str,
    registry: &SharedRegistry,
    session: &mut Option<GameSession>,
    room_binding: &mut Option<AttachedConnection>,
    room_rx: &mut Option<mpsc::Receiver<ServerMessage>>,
) -> WsFrameOutcome {
    let client_msg: ClientMessage = match serde_json::from_str(text) {
        Ok(m) => m,
        Err(e) => {
            return WsFrameOutcome {
                direct_response: Some(ServerMessage::error_with_code(
                    format!("Invalid JSON: {e}"),
                    ERR_INVALID_PAYLOAD,
                )),
                close_after_error: false,
            };
        }
    };

    let mut close_after_error = false;
    let direct_response: Option<ServerMessage> = match client_msg {
        ClientMessage::NewGame {
            hero,
            seed,
            scenario,
            launch_mode,
            scenario_id,
            players,
            enabled_expansions,
        } => {
            match create_session_from_new_game(
                hero,
                seed,
                scenario,
                launch_mode,
                scenario_id,
                players,
                enabled_expansions,
            ) {
                Ok(mut s) => {
                    detach_room(registry, room_binding, room_rx).await;
                    let update = s.make_update();
                    *session = Some(s);
                    Some(update)
                }
                Err(e) => Some(ServerMessage::error_with_code(
                    format!("Invalid new_game: {e}"),
                    ERR_INVALID_PAYLOAD,
                )),
            }
        }

        ClientMessage::CreateRoom {
            player_count,
            scenario_id,
            seed,
            hero_id,
        } => {
            let res = attach_room_socket(registry, session, room_binding, room_rx, |reg| {
                reg.create_room(player_count, scenario_id, seed, hero_id)
            })
            .await;
            res.err().map(lobby_ws_error)
        }

        ClientMessage::JoinGame {
            game_id,
            session_token,
        } => {
            let res = attach_room_socket(registry, session, room_binding, room_rx, |reg| {
                reg.join_or_rejoin_room(&game_id, session_token.as_deref())
                    .map(|(bootstrap, _)| bootstrap)
            })
            .await;
            res.err().map(lobby_ws_error)
        }

        ClientMessage::SelectHero { hero_id } => match room_binding.as_ref() {
            None => Some(ServerMessage::error_with_code(
                "Not in an online room. Create or join a room first.",
                ERR_NOT_IN_ROOM,
            )),
            Some(binding) => {
                let res = {
                    let mut reg = registry.lock().await;
                    reg.select_hero(
                        &binding.game_id,
                        &binding.player_id,
                        binding.conn_id,
                        hero_id,
                    )
                };
                if matches!(res, Err(LobbyError::SessionSuperseded)) {
                    close_after_error = true;
                }
                res.err().map(lobby_ws_error)
            }
        },

        ClientMessage::Action { action, epoch } => {
            if let Some(binding) = room_binding.as_ref() {
                let res = {
                    let mut reg = registry.lock().await;
                    reg.apply_action(
                        &binding.game_id,
                        &binding.player_id,
                        binding.conn_id,
                        &action,
                        epoch,
                    )
                };
                if matches!(res, Err(LobbyError::SessionSuperseded)) {
                    close_after_error = true;
                }
                res.err().map(lobby_ws_error)
            } else {
                let msg = match session.as_mut() {
                    None => ServerMessage::error("No active game. Send new_game first."),
                    Some(s) => match s.apply_action(&action, epoch) {
                        Ok(()) => s.make_update(),
                        Err(SessionActionError::StaleEpoch { expected, got }) => {
                            ServerMessage::error_with_code(
                                format!(
                                    "Stale epoch: state is at {expected}, you sent {got}. Re-fetch actions."
                                ),
                                ERR_STALE_EPOCH,
                            )
                        }
                        Err(SessionActionError::ActionNotLegal) => {
                            ServerMessage::error_with_code(
                                "Action is not legal in the current state.",
                                ERR_ACTION_NOT_LEGAL,
                            )
                        }
                        Err(SessionActionError::Internal(msg)) => {
                            ServerMessage::error(format!("Internal error: {msg}"))
                        }
                    },
                };
                Some(msg)
            }
        }

        ClientMessage::Ping => Some(ServerMessage::Pong),

        ClientMessage::Undo => {
            if let Some(binding) = room_binding.as_ref() {
                let res = {
                    let mut reg = registry.lock().await;
                    reg.undo(&binding.game_id, &binding.player_id, binding.conn_id)
                };
                if matches!(res, Err(LobbyError::SessionSuperseded)) {
                    close_after_error = true;
                }
                res.err().map(lobby_ws_error)
            } else {
                let msg = match session.as_mut() {
                    None => ServerMessage::error("No active game. Send new_game first."),
                    Some(s) => {
                        if s.undo() {
                            s.make_update()
                        } else {
                            ServerMessage::error("Nothing to undo.")
                        }
                    }
                };
                Some(msg)
            }
        }
    };

    WsFrameOutcome {
        direct_response,
        close_after_error,
    }
}

async fn send_json(socket: &mut WebSocket, msg: &ServerMessage) -> Result<(), axum::Error> {
    let json = serde_json::to_string(msg).expect("ServerMessage should serialize");
    socket.send(Message::Text(json.into())).await
}

// =============================================================================
// Routes & main
// =============================================================================

async fn health() -> &'static str {
    "mk-server ok"
}

async fn metrics_handler(State(state): State<AppState>) -> impl IntoResponse {
    match &state.prometheus_handle {
        Some(handle) => (StatusCode::OK, handle.render()),
        None => (StatusCode::SERVICE_UNAVAILABLE, String::new()),
    }
}

async fn index() -> Html<&'static str> {
    Html(
        r#"<!DOCTYPE html>
<html><head><title>MK Server</title></head>
<body>
<h1>Mage Knight WebSocket Server</h1>
<p>Connect via WebSocket at <code>/ws</code> or bootstrap rooms at <code>POST /games</code>.</p>
<pre>
// Example:
const ws = new WebSocket("ws://localhost:3030/ws");
ws.onmessage = (e) => console.log(JSON.parse(e.data));
ws.onopen = () => ws.send(JSON.stringify({ type: "new_game", hero: "arythea", seed: 42 }));
</pre>
</body></html>"#,
    )
}

fn build_router(registry: SharedRegistry, prometheus_handle: Option<PrometheusHandle>) -> Router {
    let app_state = AppState {
        registry,
        prometheus_handle,
    };

    Router::new()
        .route("/", get(index))
        .route("/health", get(health))
        .route("/metrics", get(metrics_handler))
        .route("/games", post(create_game_handler))
        .route("/games/{game_id}", get(get_game_handler))
        .route("/games/{game_id}/join", post(join_game_handler))
        .route("/ws", get(ws_handler))
        .layer(CorsLayer::permissive())
        .with_state(app_state)
}

#[tokio::main]
async fn main() {
    let port = std::env::var("PORT")
        .ok()
        .and_then(|p| p.parse::<u16>().ok())
        .unwrap_or(3030);

    let prometheus_handle = metrics_exporter_prometheus::PrometheusBuilder::new()
        .install_recorder()
        .expect("failed to install Prometheus metrics recorder");

    let upkeep_handle = prometheus_handle.clone();
    tokio::spawn(async move {
        loop {
            tokio::time::sleep(std::time::Duration::from_secs(5)).await;
            upkeep_handle.run_upkeep();
        }
    });

    let registry = Arc::new(Mutex::new(RoomRegistry::new()));
    let app = build_router(registry, Some(prometheus_handle));

    let addr = format!("0.0.0.0:{port}");

    let listener = tokio::net::TcpListener::bind(&addr)
        .await
        .unwrap_or_else(|e| {
            eprintln!("Failed to bind to {addr}: {e}");
            eprintln!("Hint: kill the old process with `lsof -ti:{port} | xargs kill`");
            std::process::exit(1);
        });
    println!("mk-server listening on {addr}");
    axum::serve(listener, app).await.unwrap();
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::{
        LobbySlot, LobbyState, LobbyStatus, ERR_GAME_ALREADY_STARTED, ERR_GAME_FULL,
        ERR_INVALID_PLAYER_COUNT, ERR_INVALID_SCENARIO, ERR_INVALID_SESSION,
        SCENARIO_FULL_CONQUEST_2P, SCENARIO_FULL_CONQUEST_3P,
    };
    use mk_types::ids::TacticId;

    const TEST_PLAYER_1: &str = "player_1";

    #[test]
    fn new_game_without_seed_deserializes_as_unseeded() {
        let msg: ClientMessage =
            serde_json::from_str(r#"{"type":"new_game","hero":"arythea"}"#).unwrap();

        match msg {
            ClientMessage::NewGame { seed, .. } => assert_eq!(seed, None),
            _ => panic!("expected new_game"),
        }
    }

    #[test]
    fn new_game_with_seed_preserves_explicit_seed() {
        let msg: ClientMessage =
            serde_json::from_str(r#"{"type":"new_game","hero":"arythea","seed":12345}"#).unwrap();

        match msg {
            ClientMessage::NewGame { seed, .. } => assert_eq!(seed, Some(12345)),
            _ => panic!("expected new_game"),
        }
    }

    #[test]
    fn ping_message_deserializes() {
        let msg: ClientMessage = serde_json::from_str(r#"{"type":"ping"}"#).unwrap();

        match msg {
            ClientMessage::Ping => {}
            _ => panic!("expected ping"),
        }
    }

    #[test]
    fn generated_seed_is_not_fixed() {
        let first = resolve_seed(None);
        let second = resolve_seed(None);

        assert_ne!(first, second);
    }

    #[test]
    fn hotseat_new_game_deserializes() {
        let msg: ClientMessage = serde_json::from_str(
            r#"{
                "type":"new_game",
                "launchMode":"hotseat",
                "scenarioId":"full_conquest_2p",
                "players":[
                    {"playerId":"player_0","hero":"arythea"},
                    {"playerId":"player_1","hero":"tovak"}
                ]
            }"#,
        )
        .unwrap();

        match msg {
            ClientMessage::NewGame {
                launch_mode,
                scenario_id,
                players,
                ..
            } => {
                assert_eq!(launch_mode, Some(LaunchMode::Hotseat));
                assert_eq!(scenario_id.as_deref(), Some(SCENARIO_FULL_CONQUEST_2P));
                assert_eq!(players.unwrap().len(), 2);
            }
            _ => panic!("expected new_game"),
        }
    }

    #[test]
    fn solo_creates_solo_conquest_session() {
        let session = create_session_from_new_game(
            Some(Hero::Arythea),
            Some(42),
            None,
            Some(LaunchMode::Solo),
            Some(mk_data::scenarios::SCENARIO_SOLO_CONQUEST.to_string()),
            None,
            None,
        )
        .unwrap();

        assert_eq!(session.state.players.len(), 1);
        assert_eq!(
            session.state.scenario_id.as_str(),
            mk_data::scenarios::SCENARIO_SOLO_CONQUEST
        );
        assert_eq!(session.state.scenario_config.total_rounds, 6);
        assert!(session.state.dummy_player.is_some());
        // Starting tile + 2 initial countryside tiles placed.
        assert_eq!(session.state.map.tiles.len(), 3);
    }

    #[test]
    fn solo_without_scenario_id_defaults_to_first_reconnaissance() {
        let session = create_session_from_new_game(
            Some(Hero::Arythea),
            Some(42),
            None,
            None,
            None,
            None,
            None,
        )
        .unwrap();

        assert_eq!(
            session.state.scenario_id.as_str(),
            mk_data::scenarios::SCENARIO_FIRST_RECONNAISSANCE
        );
    }

    #[test]
    fn solo_rejects_multiplayer_scenario() {
        let result = create_session_from_new_game(
            Some(Hero::Arythea),
            Some(42),
            None,
            Some(LaunchMode::Solo),
            Some(SCENARIO_FULL_CONQUEST_2P.to_string()),
            None,
            None,
        );

        assert!(result.unwrap_err().contains("requires 2-2 players"));
    }

    #[test]
    fn solo_rejects_unknown_scenario() {
        let result = create_session_from_new_game(
            Some(Hero::Arythea),
            Some(42),
            None,
            Some(LaunchMode::Solo),
            Some("unknown".to_string()),
            None,
            None,
        );

        assert!(result.unwrap_err().contains("Unknown scenarioId"));
    }

    #[test]
    fn hotseat_rejects_unknown_scenario() {
        let result = create_session_from_new_game(
            None,
            Some(42),
            None,
            Some(LaunchMode::Hotseat),
            Some("unknown".to_string()),
            Some(vec![
                NewGamePlayer {
                    player_id: DEFAULT_PLAYER_ID.to_string(),
                    hero: Hero::Arythea,
                },
                NewGamePlayer {
                    player_id: TEST_PLAYER_1.to_string(),
                    hero: Hero::Tovak,
                },
            ]),
            None,
        );

        assert!(result.unwrap_err().contains("Unknown scenarioId"));
    }

    #[test]
    fn hotseat_rejects_wrong_player_count_for_scenario() {
        let result = create_session_from_new_game(
            None,
            Some(42),
            None,
            Some(LaunchMode::Hotseat),
            Some(SCENARIO_FULL_CONQUEST_3P.to_string()),
            Some(vec![
                NewGamePlayer {
                    player_id: DEFAULT_PLAYER_ID.to_string(),
                    hero: Hero::Arythea,
                },
                NewGamePlayer {
                    player_id: TEST_PLAYER_1.to_string(),
                    hero: Hero::Tovak,
                },
            ]),
            None,
        );

        assert!(result.unwrap_err().contains("requires 3-3 players"));
    }

    #[test]
    fn hotseat_creates_full_conquest_2p_session() {
        let session = create_session_from_new_game(
            None,
            Some(42),
            None,
            Some(LaunchMode::Hotseat),
            Some(SCENARIO_FULL_CONQUEST_2P.to_string()),
            Some(vec![
                NewGamePlayer {
                    player_id: DEFAULT_PLAYER_ID.to_string(),
                    hero: Hero::Arythea,
                },
                NewGamePlayer {
                    player_id: TEST_PLAYER_1.to_string(),
                    hero: Hero::Tovak,
                },
            ]),
            None,
        )
        .unwrap();

        assert_eq!(session.state.players.len(), 2);
        assert_eq!(session.state.scenario_config.total_rounds, 6);
        assert!(session.state.dummy_player.is_none());
    }

    #[test]
    fn hotseat_creates_blitz_conquest_2p_session() {
        let session = create_session_from_new_game(
            None,
            Some(42),
            None,
            Some(LaunchMode::Hotseat),
            Some("blitz_conquest_2p".to_string()),
            Some(vec![
                NewGamePlayer {
                    player_id: DEFAULT_PLAYER_ID.to_string(),
                    hero: Hero::Arythea,
                },
                NewGamePlayer {
                    player_id: TEST_PLAYER_1.to_string(),
                    hero: Hero::Tovak,
                },
            ]),
            None,
        )
        .unwrap();

        assert_eq!(session.state.players.len(), 2);
        assert_eq!(session.state.scenario_config.total_rounds, 4);
        assert!(session.state.dummy_player.is_none());
    }

    #[test]
    fn hotseat_updates_use_current_tactic_selector() {
        let mut session = create_session_from_new_game(
            None,
            Some(42),
            None,
            Some(LaunchMode::Hotseat),
            Some(SCENARIO_FULL_CONQUEST_2P.to_string()),
            Some(vec![
                NewGamePlayer {
                    player_id: DEFAULT_PLAYER_ID.to_string(),
                    hero: Hero::Arythea,
                },
                NewGamePlayer {
                    player_id: TEST_PLAYER_1.to_string(),
                    hero: Hero::Tovak,
                },
            ]),
            None,
        )
        .unwrap();

        assert_eq!(session.view_player_idx(), 1);
        let update = session.make_update();
        let epoch = match update {
            ServerMessage::StateUpdate {
                legal_actions,
                epoch,
                ..
            } => {
                assert!(legal_actions.iter().any(|action| {
                    matches!(
                        action,
                        LegalAction::SelectTactic { tactic_id }
                            if tactic_id.as_str() == "early_bird"
                    )
                }));
                epoch
            }
            _ => panic!("expected state update"),
        };

        session
            .apply_action(
                &LegalAction::SelectTactic {
                    tactic_id: TacticId::from("early_bird"),
                },
                epoch,
            )
            .unwrap();

        assert_eq!(session.view_player_idx(), 0);
    }

    #[test]
    fn new_game_deserializes_enabled_expansions() {
        let msg: ClientMessage = serde_json::from_str(
            r#"{"type":"new_game","hero":"wolfhawk","enabledExpansions":["lost_legion"]}"#,
        )
        .unwrap();

        match msg {
            ClientMessage::NewGame {
                hero,
                enabled_expansions,
                ..
            } => {
                assert_eq!(hero, Some(Hero::Wolfhawk));
                assert_eq!(enabled_expansions, Some(vec![ExpansionId::LostLegion]));
            }
            _ => panic!("expected new_game"),
        }
    }

    #[test]
    fn solo_new_game_validates_hero_expansion_and_wires_deck() {
        const MANA_DRAW: &str = "mana_draw";
        const MANA_PULL: &str = "arythea_mana_pull";

        let err = create_session_from_new_game(
            Some(Hero::Wolfhawk),
            Some(42),
            None,
            Some(LaunchMode::Solo),
            None,
            None,
            None,
        )
        .unwrap_err();
        assert!(err.contains("LostLegion"));

        let ok = create_session_from_new_game(
            Some(Hero::Wolfhawk),
            Some(42),
            None,
            Some(LaunchMode::Solo),
            None,
            None,
            Some(vec![ExpansionId::LostLegion]),
        )
        .unwrap();
        assert_eq!(ok.state.players[0].hero, Hero::Wolfhawk);

        let base_arythea = create_session_from_new_game(
            Some(Hero::Arythea),
            Some(42),
            None,
            Some(LaunchMode::Solo),
            None,
            None,
            None,
        )
        .unwrap();
        assert!(base_arythea.state.players[0]
            .hand
            .iter()
            .chain(base_arythea.state.players[0].deck.iter())
            .any(|c| c.as_str() == MANA_DRAW));
        assert!(!base_arythea.state.players[0]
            .hand
            .iter()
            .chain(base_arythea.state.players[0].deck.iter())
            .any(|c| c.as_str() == MANA_PULL));

        let ll_arythea = create_session_from_new_game(
            Some(Hero::Arythea),
            Some(42),
            None,
            Some(LaunchMode::Solo),
            None,
            None,
            Some(vec![ExpansionId::LostLegion]),
        )
        .unwrap();
        assert!(ll_arythea.state.players[0]
            .hand
            .iter()
            .chain(ll_arythea.state.players[0].deck.iter())
            .any(|c| c.as_str() == MANA_PULL));
        assert!(!ll_arythea.state.players[0]
            .hand
            .iter()
            .chain(ll_arythea.state.players[0].deck.iter())
            .any(|c| c.as_str() == MANA_DRAW));
    }

    #[test]
    fn hotseat_new_game_validates_hero_expansion() {
        let err = create_session_from_new_game(
            None,
            Some(42),
            None,
            Some(LaunchMode::Hotseat),
            Some(SCENARIO_FULL_CONQUEST_2P.to_string()),
            Some(vec![
                NewGamePlayer {
                    player_id: DEFAULT_PLAYER_ID.to_string(),
                    hero: Hero::Arythea,
                },
                NewGamePlayer {
                    player_id: TEST_PLAYER_1.to_string(),
                    hero: Hero::Krang,
                },
            ]),
            None,
        )
        .unwrap_err();
        assert!(err.contains("Krang"));

        let ok = create_session_from_new_game(
            None,
            Some(42),
            None,
            Some(LaunchMode::Hotseat),
            Some(SCENARIO_FULL_CONQUEST_2P.to_string()),
            Some(vec![
                NewGamePlayer {
                    player_id: DEFAULT_PLAYER_ID.to_string(),
                    hero: Hero::Arythea,
                },
                NewGamePlayer {
                    player_id: TEST_PLAYER_1.to_string(),
                    hero: Hero::Krang,
                },
            ]),
            Some(vec![ExpansionId::Krang]),
        )
        .unwrap();
        assert_eq!(ok.state.players[1].hero, Hero::Krang);
    }

    #[test]
    fn solo_drill_propagates_enabled_expansions() {
        let err = create_session_from_new_game(
            Some(Hero::Wolfhawk),
            Some(42),
            Some("exploration".to_string()),
            Some(LaunchMode::Solo),
            None,
            None,
            None,
        )
        .unwrap_err();
        assert!(err.contains("LostLegion"));

        let ok = create_session_from_new_game(
            Some(Hero::Wolfhawk),
            Some(42),
            Some("exploration".to_string()),
            Some(LaunchMode::Solo),
            None,
            None,
            Some(vec![ExpansionId::LostLegion]),
        )
        .unwrap();
        assert_eq!(ok.state.players[0].hero, Hero::Wolfhawk);
        assert_eq!(
            ok.state.scenario_config.enabled_expansions,
            vec![ExpansionId::LostLegion]
        );
    }

    #[test]
    fn lobby_client_messages_deserialize_with_camel_case_fields() {
        let create_msg: ClientMessage = serde_json::from_str(
            r#"{"type":"create_room","playerCount":3,"scenarioId":"blitz_conquest_3p","seed":77,"heroId":"goldyx"}"#,
        )
        .unwrap();
        match create_msg {
            ClientMessage::CreateRoom {
                player_count,
                scenario_id,
                seed,
                hero_id,
            } => {
                assert_eq!(player_count, 3);
                assert_eq!(scenario_id.as_deref(), Some("blitz_conquest_3p"));
                assert_eq!(seed, Some(77));
                assert_eq!(hero_id, Some(Hero::Goldyx));
            }
            _ => panic!("expected create_room"),
        }

        let join_msg: ClientMessage = serde_json::from_str(
            r#"{"type":"join_game","gameId":"ABC234","sessionToken":"tok123"}"#,
        )
        .unwrap();
        match join_msg {
            ClientMessage::JoinGame {
                game_id,
                session_token,
            } => {
                assert_eq!(game_id, "ABC234");
                assert_eq!(session_token.as_deref(), Some("tok123"));
            }
            _ => panic!("expected join_game"),
        }

        let select_msg: ClientMessage =
            serde_json::from_str(r#"{"type":"select_hero","heroId":"norowas"}"#).unwrap();
        match select_msg {
            ClientMessage::SelectHero { hero_id } => assert_eq!(hero_id, Hero::Norowas),
            _ => panic!("expected select_hero"),
        }
    }

    #[test]
    fn lobby_server_messages_serialize_with_expected_camel_case_fields() {
        let lobby = LobbyState {
            game_id: "ROOM99".to_string(),
            scenario_id: SCENARIO_FULL_CONQUEST_2P.to_string(),
            player_count: 2,
            status: LobbyStatus::Lobby,
            slots: vec![
                LobbySlot {
                    player_id: Some(DEFAULT_PLAYER_ID.to_string()),
                    hero_id: Some(Hero::Arythea),
                    ready: true,
                },
                LobbySlot {
                    player_id: None,
                    hero_id: None,
                    ready: false,
                },
            ],
        };

        let joined_json = serde_json::to_value(ServerMessage::SessionJoined {
            game_id: "ROOM99".to_string(),
            player_id: DEFAULT_PLAYER_ID.to_string(),
            session_token: "sec123".to_string(),
            lobby: lobby.clone(),
        })
        .unwrap();
        assert_eq!(joined_json["type"], "session_joined");
        assert_eq!(joined_json["gameId"], "ROOM99");
        assert_eq!(joined_json["playerId"], DEFAULT_PLAYER_ID);
        assert_eq!(joined_json["sessionToken"], "sec123");
        assert_eq!(joined_json["lobby"]["playerCount"], 2);
        assert_eq!(
            joined_json["lobby"]["scenarioId"],
            SCENARIO_FULL_CONQUEST_2P
        );
        assert_eq!(joined_json["lobby"]["slots"][0]["heroId"], "arythea");

        let lobby_json = serde_json::to_value(ServerMessage::LobbyUpdate { lobby }).unwrap();
        assert_eq!(lobby_json["type"], "lobby_update");
        assert_eq!(lobby_json["lobby"]["gameId"], "ROOM99");

        let started_json = serde_json::to_value(ServerMessage::GameStarted {
            game_id: "ROOM99".to_string(),
        })
        .unwrap();
        assert_eq!(started_json["type"], "game_started");
        assert_eq!(started_json["gameId"], "ROOM99");

        let plain_err = serde_json::to_value(ServerMessage::error("oops")).unwrap();
        assert!(plain_err.get("errorCode").is_none());

        let coded_err =
            serde_json::to_value(ServerMessage::error_with_code("full", ERR_GAME_FULL)).unwrap();
        assert_eq!(coded_err["errorCode"], ERR_GAME_FULL);
    }

    async fn read_json_body<T: serde::de::DeserializeOwned>(
        resp: axum::response::Response,
    ) -> T {
        use http_body_util::BodyExt;
        let bytes = resp.into_body().collect().await.unwrap().to_bytes();
        serde_json::from_slice(&bytes).unwrap()
    }

    #[tokio::test]
    async fn http_room_bootstrap_and_join_lifecycle() {
        use axum::body::Body;
        use axum::http::{header, Method, Request};
        use tower::ServiceExt;

        let registry = Arc::new(Mutex::new(RoomRegistry::new()));
        let app = build_router(registry.clone(), None);

        // Invalid playerCount -> 400 Bad Request
        let bad_resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri("/games")
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(r#"{"playerCount":1}"#))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(bad_resp.status(), StatusCode::BAD_REQUEST);
        let bad_err: HttpErrorResponse = read_json_body(bad_resp).await;
        assert_eq!(bad_err.error, ERR_INVALID_PLAYER_COUNT);

        // Invalid / mismatched scenarioId -> 400 Bad Request
        let bad_scen_resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri("/games")
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        r#"{"playerCount":2,"scenarioId":"full_conquest_3p"}"#,
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(bad_scen_resp.status(), StatusCode::BAD_REQUEST);
        let bad_scen_err: HttpErrorResponse = read_json_body(bad_scen_resp).await;
        assert_eq!(bad_scen_err.error, ERR_INVALID_SCENARIO);

        // Create room -> 201 Created
        let create_resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri("/games")
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        r#"{"playerCount":2,"seed":42,"heroId":"arythea"}"#,
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(create_resp.status(), StatusCode::CREATED);
        let p0: RoomBootstrapResponse = read_json_body(create_resp).await;
        assert_eq!(p0.player_id, DEFAULT_PLAYER_ID);
        assert_eq!(p0.lobby.player_count, 2);
        assert_eq!(p0.lobby.slots[0].hero_id, Some(Hero::Arythea));

        // GET /games/{game_id} (case-insensitive) -> 200 OK
        let get_resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::GET)
                    .uri(format!("/games/{}", p0.game_id.to_lowercase()))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(get_resp.status(), StatusCode::OK);
        let room_state: RoomStateResponse = read_json_body(get_resp).await;
        assert_eq!(room_state.lobby.game_id, p0.game_id);

        // GET unknown game -> 404 Not Found
        let missing_resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::GET)
                    .uri("/games/NOPE99")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(missing_resp.status(), StatusCode::NOT_FOUND);

        // POST /games/{game_id}/join with malformed JSON -> 400 structured JSON
        let bad_json_resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri(format!("/games/{}/join", p0.game_id))
                    .body(Body::from("{not-json"))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(bad_json_resp.status(), StatusCode::BAD_REQUEST);
        let bad_json_err: HttpErrorResponse = read_json_body(bad_json_resp).await;
        assert_eq!(bad_json_err.error, ERR_INVALID_PAYLOAD);

        // POST /games/{game_id}/join with oversized body -> 413 Payload Too Large
        let oversized = "x".repeat(MAX_JOIN_BODY_BYTES + 1);
        let oversized_resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri(format!("/games/{}/join", p0.game_id))
                    .body(Body::from(oversized))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(oversized_resp.status(), StatusCode::PAYLOAD_TOO_LARGE);
        let oversized_err: HttpErrorResponse = read_json_body(oversized_resp).await;
        assert_eq!(oversized_err.error, ERR_INVALID_PAYLOAD);

        // POST /games/{game_id}/join with empty body -> 200 OK as player_1
        let join_p1_resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri(format!("/games/{}/join", p0.game_id))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(join_p1_resp.status(), StatusCode::OK);
        let p1: RoomBootstrapResponse = read_json_body(join_p1_resp).await;
        assert_eq!(p1.player_id, TEST_PLAYER_1);

        // Idempotent rejoin WITHOUT Content-Type header still parses sessionToken
        let rejoin_p0_resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri(format!("/games/{}/join", p0.game_id))
                    .body(Body::from(format!(
                        r#"{{"sessionToken":"{}"}}"#,
                        p0.session_token
                    )))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(rejoin_p0_resp.status(), StatusCode::OK);
        let p0_rejoined: RoomBootstrapResponse = read_json_body(rejoin_p0_resp).await;
        assert_eq!(p0_rejoined.player_id, DEFAULT_PLAYER_ID);
        assert_eq!(p0_rejoined.session_token, p0.session_token);

        // Third player without token -> 409 Conflict (game_full)
        let full_resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri(format!("/games/{}/join", p0.game_id))
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from("{}"))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(full_resp.status(), StatusCode::CONFLICT);
        let full_err: HttpErrorResponse = read_json_body(full_resp).await;
        assert_eq!(full_err.error, ERR_GAME_FULL);

        // Invalid session token -> 401 Unauthorized (invalid_session)
        let unauth_resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri(format!("/games/{}/join", p0.game_id))
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(r#"{"sessionToken":"bad-token"}"#))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(unauth_resp.status(), StatusCode::UNAUTHORIZED);
        let unauth_err: HttpErrorResponse = read_json_body(unauth_resp).await;
        assert_eq!(unauth_err.error, ERR_INVALID_SESSION);

        // Transition room to Started, then verify HTTP join/rejoin behavior
        {
            let mut reg = registry.lock().await;
            let (tx1, _rx1) = mpsc::channel(CONNECTION_QUEUE_CAPACITY);
            let c1 = reg
                .attach_connection(&p0.game_id, &p1.session_token, tx1)
                .unwrap();
            reg.select_hero(&p0.game_id, &p1.player_id, c1.conn_id, Hero::Tovak)
                .unwrap();
        }

        let late_resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri(format!("/games/{}/join", p0.game_id))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(late_resp.status(), StatusCode::CONFLICT);
        let late_err: HttpErrorResponse = read_json_body(late_resp).await;
        assert_eq!(late_err.error, ERR_GAME_ALREADY_STARTED);

        let mid_rejoin_resp = app
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri(format!("/games/{}/join", p0.game_id))
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(format!(
                        r#"{{"sessionToken":"{}"}}"#,
                        p1.session_token
                    )))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(mid_rejoin_resp.status(), StatusCode::OK);
        let p1_rejoined: RoomBootstrapResponse = read_json_body(mid_rejoin_resp).await;
        assert_eq!(p1_rejoined.player_id, TEST_PLAYER_1);
        assert_eq!(p1_rejoined.lobby.status, LobbyStatus::Started);
    }

    #[test]
    fn issue_1210_hotseat_places_initial_tiles() {
        let players = vec![
            NewGamePlayer {
                player_id: "player_0".to_string(),
                hero: Hero::Arythea,
            },
            NewGamePlayer {
                player_id: "player_1".to_string(),
                hero: Hero::Tovak,
            },
        ];
        let session = GameSession::new_hotseat(
            42,
            "full_conquest_2p",
            &players,
            &[],
        )
        .expect("hotseat session should initialize");
        assert!(
            session.state.map.hexes.len() > 7,
            "new_hotseat must call place_initial_tiles (got {} hexes)",
            session.state.map.hexes.len()
        );
    }

    #[test]
    fn issue_1210_hotseat_active_player_switches_for_coop_response() {
        let players = vec![
            NewGamePlayer {
                player_id: "player_0".to_string(),
                hero: Hero::Arythea,
            },
            NewGamePlayer {
                player_id: "player_1".to_string(),
                hero: Hero::Tovak,
            },
        ];
        let mut session = GameSession::new_hotseat(
            42,
            "full_conquest_2p",
            &players,
            &[],
        )
        .unwrap();
        session.state.round_phase = RoundPhase::PlayerTurns;
        session.state.current_player_index = 0;
        session.state.pending_cooperative_assault =
            Some(mk_types::state::CooperativeAssaultProposal {
                proposer_idx: 0,
                hex_coord: mk_types::hex::HexCoord::new(1, 0),
                invited_player_idxs: vec![1],
                accepted_player_idxs: vec![],
                distribution: vec![(0, 1), (1, 1)],
            });

        assert_eq!(
            session.hotseat_active_player_id(),
            PlayerId::from("player_1"),
            "hotseat_active_player_id must switch to invited responder for pending_cooperative_assault"
        );
    }

    fn apply_wire_action_json(
        session: &mut GameSession,
        action_json: &serde_json::Value,
        epoch: u64,
    ) -> Result<serde_json::Value, SessionActionError> {
        let client_json = serde_json::json!({
            "type": "action",
            "action": action_json,
            "epoch": epoch,
        });
        let parsed: ClientMessage = serde_json::from_value(client_json)
            .expect("wire action JSON should deserialize into ClientMessage");
        match parsed {
            ClientMessage::Action { action, epoch } => {
                session.apply_action(&action, epoch)?;
                let next_msg = session.make_update();
                Ok(serde_json::to_value(&next_msg).expect("StateUpdate should serialize"))
            }
            _ => panic!("expected ClientMessage::Action"),
        }
    }

    #[test]
    fn issue_1242_banner_protection_live_wire_and_stale_choice() {
        let mut session = GameSession::new_solo_scenario(
            42,
            Hero::Arythea,
            mk_data::scenarios::SCENARIO_FIRST_RECONNAISSANCE,
            &[],
        )
        .unwrap();
        session.state.round_phase = RoundPhase::PlayerTurns;
        session.state.players[0].selected_tactic =
            Some(mk_types::ids::TacticId::from("early_bird"));
        session.state.players[0].hand = vec![
            mk_types::ids::CardId::from("wound"),
            mk_types::ids::CardId::from("march"),
        ];
        session.state.players[0].play_area =
            vec![mk_types::ids::CardId::from("banner_of_protection")];
        session.state.players[0]
            .flags
            .insert(mk_types::state::PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN);
        session.state.players[0].wounds_received_this_turn.hand = 1;
        session.state.players[0].pending.active =
            Some(mk_types::pending::ActivePending::BannerProtectionChoice);

        let update = serde_json::to_value(session.make_update()).unwrap();
        assert_eq!(update["type"], "state_update");
        let epoch = update["epoch"].as_u64().unwrap();
        assert_eq!(update["state"]["players"][0]["pending"]["kind"], "banner_protection");
        assert_eq!(
            update["state"]["players"][0]["pending"]["options"]
                .as_array()
                .unwrap()
                .len(),
            2
        );

        let legal_actions = update["legal_actions"].as_array().unwrap();
        let remove_all_action = legal_actions
            .iter()
            .find(|a| a["ResolveBannerProtection"]["remove_all"] == true)
            .expect("must offer ResolveBannerProtection { remove_all: true }")
            .clone();
        let keep_action = legal_actions
            .iter()
            .find(|a| a["ResolveBannerProtection"]["remove_all"] == false)
            .expect("must offer ResolveBannerProtection { remove_all: false }")
            .clone();

        // Advance authoritative state via exact live-wire JSON
        let next = apply_wire_action_json(&mut session, &remove_all_action, epoch).unwrap();
        assert_eq!(next["epoch"].as_u64().unwrap(), epoch + 1);
        assert!(session.state.players[0].pending.active.is_none());
        assert!(
            session.state.players[0]
                .removed_cards
                .iter()
                .any(|c| c.as_str() == "banner_of_protection"),
            "Banner of Protection should be destroyed when remove_all is true"
        );

        // Stale epoch with the old keep action must be rejected without mutating state
        let stale_err = apply_wire_action_json(&mut session, &keep_action, epoch).unwrap_err();
        assert_eq!(
            stale_err,
            SessionActionError::StaleEpoch {
                expected: epoch + 1,
                got: epoch,
            }
        );

        // Sending ResolveBannerProtection at current epoch when no pending is active is rejected
        let illegal_err =
            apply_wire_action_json(&mut session, &keep_action, epoch + 1).unwrap_err();
        assert_eq!(illegal_err, SessionActionError::ActionNotLegal);

        // Keep path (`remove_all: false`): keeps wounds and Banner of Protection, advances turn
        let mut keep_session = GameSession::new_solo_scenario(
            42,
            Hero::Arythea,
            mk_data::scenarios::SCENARIO_FIRST_RECONNAISSANCE,
            &[],
        )
        .unwrap();
        keep_session.state.round_phase = RoundPhase::PlayerTurns;
        keep_session.state.players[0].selected_tactic =
            Some(mk_types::ids::TacticId::from("early_bird"));
        keep_session.state.players[0].hand = vec![
            mk_types::ids::CardId::from("wound"),
            mk_types::ids::CardId::from("march"),
        ];
        keep_session.state.players[0].play_area =
            vec![mk_types::ids::CardId::from("banner_of_protection")];
        keep_session.state.players[0]
            .flags
            .insert(mk_types::state::PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN);
        keep_session.state.players[0].wounds_received_this_turn.hand = 1;
        keep_session.state.players[0].pending.active =
            Some(mk_types::pending::ActivePending::BannerProtectionChoice);

        let keep_update = serde_json::to_value(keep_session.make_update()).unwrap();
        let keep_epoch = keep_update["epoch"].as_u64().unwrap();
        let wire_keep = keep_update["legal_actions"]
            .as_array()
            .unwrap()
            .iter()
            .find(|a| a["ResolveBannerProtection"]["remove_all"] == false)
            .expect("must offer ResolveBannerProtection { remove_all: false }")
            .clone();
        let after_keep = apply_wire_action_json(&mut keep_session, &wire_keep, keep_epoch).unwrap();
        assert_eq!(after_keep["epoch"].as_u64().unwrap(), keep_epoch + 1);
        assert!(keep_session.state.players[0].pending.active.is_none());
        assert!(
            !keep_session.state.players[0]
                .removed_cards
                .iter()
                .any(|c| c.as_str() == "banner_of_protection"),
            "Banner of Protection must NOT be destroyed when remove_all is false"
        );
        let kept_wounds = keep_session.state.players[0]
            .hand
            .iter()
            .chain(keep_session.state.players[0].discard.iter())
            .filter(|c| c.as_str() == "wound")
            .count();
        assert_eq!(kept_wounds, 1, "Wound must remain when remove_all is false");
    }

    #[test]
    fn issue_1242_training_two_phase_live_wire() {
        let mut session = GameSession::new_solo_scenario(
            42,
            Hero::Arythea,
            mk_data::scenarios::SCENARIO_FIRST_RECONNAISSANCE,
            &[],
        )
        .unwrap();
        session.state.round_phase = RoundPhase::PlayerTurns;
        session.state.players[0].selected_tactic =
            Some(mk_types::ids::TacticId::from("early_bird"));
        session.state.players[0].hand = vec![
            mk_types::ids::CardId::from("wound"),
            mk_types::ids::CardId::from("rage"),
            mk_types::ids::CardId::from("march"),
        ];
        session.state.offers.advanced_actions = vec![
            mk_types::ids::CardId::from("blood_rage"),
            mk_types::ids::CardId::from("fire_bolt"),
        ];
        session.state.players[0].pending.active = Some(mk_types::pending::ActivePending::Training(
            mk_types::pending::PendingTraining {
                source_card_id: mk_types::ids::CardId::from("training"),
                mode: mk_types::pending::EffectMode::Basic,
                phase: mk_types::pending::BookOfWisdomPhase::SelectCard,
                thrown_card_color: None,
                available_offer_cards: Default::default(),
            },
        ));

        let snap1 = serde_json::to_value(session.make_update()).unwrap();
        let epoch1 = snap1["epoch"].as_u64().unwrap();
        assert_eq!(snap1["state"]["players"][0]["pending"]["kind"], "training");
        assert_eq!(
            snap1["state"]["players"][0]["pending"]["cardIds"]
                .as_array()
                .unwrap()
                .len(),
            3
        );
        let legal1 = snap1["legal_actions"].as_array().unwrap();
        // Index 0 is wound — must NOT be offered
        assert!(!legal1
            .iter()
            .any(|a| a["ResolveTraining"]["selection_index"] == 0));
        let pick_rage = legal1
            .iter()
            .find(|a| a["ResolveTraining"]["selection_index"] == 1)
            .expect("must offer index 1 (rage)")
            .clone();

        // Phase 1 -> Phase 2 (SelectFromOffer with 2 matching red AAs)
        let snap2 = apply_wire_action_json(&mut session, &pick_rage, epoch1).unwrap();
        let epoch2 = snap2["epoch"].as_u64().unwrap();
        assert_eq!(epoch2, epoch1 + 1);
        assert_eq!(snap2["state"]["players"][0]["pending"]["kind"], "training");
        assert_eq!(
            snap2["state"]["players"][0]["pending"]["cardIds"],
            serde_json::json!(["blood_rage", "fire_bolt"])
        );
        let pick_offer_0 = snap2["legal_actions"]
            .as_array()
            .unwrap()
            .iter()
            .find(|a| a["ResolveTraining"]["selection_index"] == 0)
            .expect("must offer selection_index 0 from matching AA offer")
            .clone();

        // Phase 2 -> Complete
        let snap3 = apply_wire_action_json(&mut session, &pick_offer_0, epoch2).unwrap();
        assert_eq!(snap3["epoch"].as_u64().unwrap(), epoch2 + 1);
        assert!(session.state.players[0].pending.active.is_none());
        assert!(session.state.players[0]
            .removed_cards
            .iter()
            .any(|c| c.as_str() == "rage"));
        assert!(session.state.players[0]
            .discard
            .iter()
            .any(|c| c.as_str() == "blood_rage"));
    }

    #[test]
    fn issue_1242_book_of_wisdom_two_phase_live_wire() {
        let mut session = GameSession::new_solo_scenario(
            42,
            Hero::Arythea,
            mk_data::scenarios::SCENARIO_FIRST_RECONNAISSANCE,
            &[],
        )
        .unwrap();
        session.state.round_phase = RoundPhase::PlayerTurns;
        session.state.players[0].selected_tactic =
            Some(mk_types::ids::TacticId::from("early_bird"));
        session.state.players[0].hand = vec![
            mk_types::ids::CardId::from("wound"),
            mk_types::ids::CardId::from("book_of_wisdom"),
            mk_types::ids::CardId::from("rage"),
        ];
        session.state.offers.spells = vec![
            mk_types::ids::CardId::from("fireball"),
            mk_types::ids::CardId::from("flame_wall"),
        ];
        session.state.players[0].pending.active =
            Some(mk_types::pending::ActivePending::BookOfWisdom(
                mk_types::pending::PendingBookOfWisdom {
                    source_card_id: mk_types::ids::CardId::from("book_of_wisdom"),
                    mode: mk_types::pending::EffectMode::Powered,
                    phase: mk_types::pending::BookOfWisdomPhase::SelectCard,
                    thrown_card_color: None,
                    available_offer_cards: Default::default(),
                },
            ));

        let snap1 = serde_json::to_value(session.make_update()).unwrap();
        let epoch1 = snap1["epoch"].as_u64().unwrap();
        let legal1 = snap1["legal_actions"].as_array().unwrap();
        assert!(!legal1
            .iter()
            .any(|a| a["ResolveBookOfWisdom"]["selection_index"] == 0));
        assert!(!legal1
            .iter()
            .any(|a| a["ResolveBookOfWisdom"]["selection_index"] == 1));
        let pick_rage = legal1
            .iter()
            .find(|a| a["ResolveBookOfWisdom"]["selection_index"] == 2)
            .expect("must offer index 2 (rage)")
            .clone();

        let snap2 = apply_wire_action_json(&mut session, &pick_rage, epoch1).unwrap();
        let epoch2 = snap2["epoch"].as_u64().unwrap();
        assert_eq!(
            snap2["state"]["players"][0]["pending"]["cardIds"],
            serde_json::json!(["fireball", "flame_wall"])
        );
        let pick_spell_1 = snap2["legal_actions"]
            .as_array()
            .unwrap()
            .iter()
            .find(|a| a["ResolveBookOfWisdom"]["selection_index"] == 1)
            .expect("must offer spell index 1")
            .clone();

        let snap3 = apply_wire_action_json(&mut session, &pick_spell_1, epoch2).unwrap();
        assert_eq!(snap3["epoch"].as_u64().unwrap(), epoch2 + 1);
        assert!(session.state.players[0].pending.active.is_none());
        assert_eq!(
            session.state.players[0].deck.first().map(|c| c.as_str()),
            Some("flame_wall")
        );
        assert!(session.state.players[0].crystals.red >= 1);
    }

    #[test]
    fn issue_1242_mana_search_initiate_select_confirm_live_wire() {
        let mut session = GameSession::new_solo_scenario(
            42,
            Hero::Arythea,
            mk_data::scenarios::SCENARIO_FIRST_RECONNAISSANCE,
            &[],
        )
        .unwrap();
        session.state.round_phase = RoundPhase::PlayerTurns;
        session.state.players[0].selected_tactic =
            Some(mk_types::ids::TacticId::from("mana_search"));
        // Mark die 0 as taken so rerollable pool skips it
        session.state.source.dice[0].taken_by_player_id = Some(PlayerId::from("player_0"));

        let snap0 = serde_json::to_value(session.make_update()).unwrap();
        let epoch0 = snap0["epoch"].as_u64().unwrap();
        let initiate_action = snap0["legal_actions"]
            .as_array()
            .unwrap()
            .iter()
            .find(|a| *a == &serde_json::json!("InitiateManaSearch"))
            .expect("must offer unit-variant string InitiateManaSearch")
            .clone();

        // Step 1: InitiateManaSearch -> enters mana_search SubsetSelection
        let snap1 = apply_wire_action_json(&mut session, &initiate_action, epoch0).unwrap();
        let epoch1 = snap1["epoch"].as_u64().unwrap();
        assert_eq!(snap1["state"]["players"][0]["pending"]["kind"], "mana_search");
        assert_eq!(
            snap1["state"]["players"][0]["pending"]["options"]
                .as_array()
                .unwrap()
                .len(),
            2
        );
        let legal1 = snap1["legal_actions"].as_array().unwrap();
        assert!(
            !legal1.iter().any(|a| *a == serde_json::json!("SubsetConfirm")),
            "SubsetConfirm must not be offered before selecting at least 1 die"
        );
        let select_0 = legal1
            .iter()
            .find(|a| a["SubsetSelect"]["index"] == 0)
            .expect("must offer SubsetSelect { index: 0 }")
            .clone();

        // Step 2: Select die 0 -> SubsetConfirm becomes legal
        let snap2 = apply_wire_action_json(&mut session, &select_0, epoch1).unwrap();
        let epoch2 = snap2["epoch"].as_u64().unwrap();
        assert_eq!(
            snap2["state"]["players"][0]["pending"]["selected"],
            serde_json::json!([0])
        );
        let confirm_action = snap2["legal_actions"]
            .as_array()
            .unwrap()
            .iter()
            .find(|a| *a == &serde_json::json!("SubsetConfirm"))
            .expect("SubsetConfirm must be offered after selecting 1 die")
            .clone();

        // Step 3: Confirm -> rerolls selected die and clears pending
        let snap3 = apply_wire_action_json(&mut session, &confirm_action, epoch2).unwrap();
        assert_eq!(snap3["epoch"].as_u64().unwrap(), epoch2 + 1);
        assert!(session.state.players[0].pending.active.is_none());
        assert!(session.state.players[0].tactic_state.mana_search_used_this_turn);
    }

    #[test]
    fn issue_1242_forfeit_turn_solo_and_multiplayer_live_wire() {
        // 1. Forced solo ForfeitTurn
        let mut solo = GameSession::new_solo_scenario(
            42,
            Hero::Arythea,
            mk_data::scenarios::SCENARIO_FIRST_RECONNAISSANCE,
            &[],
        )
        .unwrap();
        solo.state.round_phase = RoundPhase::PlayerTurns;
        solo.state.players[0].selected_tactic = Some(mk_types::ids::TacticId::from("early_bird"));
        solo.state.players[0].hand.clear();
        solo.state.players[0].deck.clear();

        let solo_snap = serde_json::to_value(solo.make_update()).unwrap();
        let solo_epoch = solo_snap["epoch"].as_u64().unwrap();
        let solo_legal = solo_snap["legal_actions"].as_array().unwrap();
        assert!(!solo_legal.iter().any(|a| *a == serde_json::json!("EndTurn")));
        let solo_forfeit = solo_legal
            .iter()
            .find(|a| *a == &serde_json::json!("ForfeitTurn"))
            .expect("solo empty hand+deck must offer ForfeitTurn")
            .clone();

        let solo_next = apply_wire_action_json(&mut solo, &solo_forfeit, solo_epoch).unwrap();
        assert_eq!(solo_next["state"]["round"], 2);
        assert_eq!(solo_next["state"]["roundPhase"], "tactics_selection");

        // 2. Forced multiplayer ForfeitTurn (2-player hotseat: P0 announces, then P1 must forfeit)
        let players = vec![
            NewGamePlayer {
                player_id: "player_0".to_string(),
                hero: Hero::Arythea,
            },
            NewGamePlayer {
                player_id: "player_1".to_string(),
                hero: Hero::Tovak,
            },
        ];
        let mut mp = GameSession::new_hotseat(42, "full_conquest_2p", &players, &[]).unwrap();
        mp.state.round_phase = RoundPhase::PlayerTurns;
        mp.state.turn_order = vec![PlayerId::from("player_0"), PlayerId::from("player_1")];
        mp.state.current_player_index = 0;
        mp.state.players[0].selected_tactic = Some(mk_types::ids::TacticId::from("early_bird"));
        mp.state.players[1].selected_tactic = Some(mk_types::ids::TacticId::from("rethink"));
        mp.state.players[0].hand.clear();
        mp.state.players[0].deck.clear();
        mp.state.players[1].hand.clear();
        mp.state.players[1].deck.clear();

        // P0 must AnnounceEndOfRound (not ForfeitTurn)
        let p0_snap = serde_json::to_value(mp.make_update()).unwrap();
        let p0_epoch = p0_snap["epoch"].as_u64().unwrap();
        let p0_legal = p0_snap["legal_actions"].as_array().unwrap();
        assert!(!p0_legal.iter().any(|a| *a == serde_json::json!("ForfeitTurn")));
        let announce = p0_legal
            .iter()
            .find(|a| *a == &serde_json::json!("AnnounceEndOfRound"))
            .expect("first player with empty hand+deck must AnnounceEndOfRound")
            .clone();

        // After P0 announces, P0 still has empty hand+deck and must ForfeitTurn to pass to P1
        let p0_after_announce = apply_wire_action_json(&mut mp, &announce, p0_epoch).unwrap();
        let p0_forfeit_epoch = p0_after_announce["epoch"].as_u64().unwrap();
        assert_eq!(p0_after_announce["state"]["currentPlayerId"], "player_0");
        assert_eq!(p0_after_announce["state"]["endOfRoundAnnouncedBy"], "player_0");
        let p0_forfeit = p0_after_announce["legal_actions"]
            .as_array()
            .unwrap()
            .iter()
            .find(|a| *a == &serde_json::json!("ForfeitTurn"))
            .expect("announcer with empty hand+deck must ForfeitTurn to end their turn")
            .clone();

        // After P0 forfeits, P1 has empty hand+deck and end_of_round_announced_by == Some(player_0)
        let p1_snap = apply_wire_action_json(&mut mp, &p0_forfeit, p0_forfeit_epoch).unwrap();
        let p1_epoch = p1_snap["epoch"].as_u64().unwrap();
        assert_eq!(p1_snap["state"]["currentPlayerId"], "player_1");
        let p1_legal = p1_snap["legal_actions"].as_array().unwrap();
        assert!(!p1_legal.iter().any(|a| *a == serde_json::json!("EndTurn")));
        let p1_forfeit = p1_legal
            .iter()
            .find(|a| *a == &serde_json::json!("ForfeitTurn"))
            .expect("second player with empty hand+deck after announcement must ForfeitTurn")
            .clone();

        let next_round = apply_wire_action_json(&mut mp, &p1_forfeit, p1_epoch).unwrap();
        assert_eq!(next_round["state"]["round"], 2);
        assert_eq!(next_round["state"]["roundPhase"], "tactics_selection");
    }

    #[test]
    fn issue_1242_pending_ownership_and_hotseat_privacy() {
        let players = vec![
            NewGamePlayer {
                player_id: "player_0".to_string(),
                hero: Hero::Arythea,
            },
            NewGamePlayer {
                player_id: "player_1".to_string(),
                hero: Hero::Tovak,
            },
        ];
        let mut session = GameSession::new_hotseat(42, "full_conquest_2p", &players, &[]).unwrap();
        session.state.round_phase = RoundPhase::PlayerTurns;
        session.state.turn_order = vec![PlayerId::from("player_0"), PlayerId::from("player_1")];
        session.state.current_player_index = 0;
        session.state.players[0].hand = vec![mk_types::ids::CardId::from("march")];
        session.state.players[1].hand = vec![mk_types::ids::CardId::from("rage")];
        // Player 1 owns an active pending choice while currentPlayerId is still player_0
        session.state.players[1].pending.active = Some(mk_types::pending::ActivePending::Training(
            mk_types::pending::PendingTraining {
                source_card_id: mk_types::ids::CardId::from("training"),
                mode: mk_types::pending::EffectMode::Basic,
                phase: mk_types::pending::BookOfWisdomPhase::SelectCard,
                thrown_card_color: None,
                available_offer_cards: Default::default(),
            },
        ));

        // Hotseat view switches to pending owner (player_1) and redacts player_0's private hand
        let update = serde_json::to_value(session.make_update()).unwrap();
        assert_eq!(update["state"]["currentPlayerId"], "player_0");
        assert_eq!(update["state"]["viewerPlayerId"], "player_1");
        assert_eq!(update["state"]["players"][0]["hand"], serde_json::json!([]));
        assert_eq!(update["state"]["players"][1]["hand"], serde_json::json!(["rage"]));
        assert_eq!(
            update["state"]["players"][1]["pending"]["cardIds"],
            serde_json::json!(["rage"])
        );
        assert!(update["legal_actions"]
            .as_array()
            .unwrap()
            .iter()
            .any(|a| a["ResolveTraining"]["selection_index"] == 0));

        // Meanwhile, an explicit player_0 view (online multiplayer) gets redacted pending info
        let p0_view = serde_json::to_value(make_player_state_update(
            &session.state,
            &session.undo_stack,
            0,
            Vec::new(),
        ))
        .unwrap();
        assert_eq!(p0_view["state"]["viewerPlayerId"], "player_0");
        assert_eq!(
            p0_view["state"]["players"][1]["pending"]["options"],
            serde_json::json!([])
        );
        assert!(p0_view["state"]["players"][1]["pending"]["cardIds"].is_null());
        assert!(!p0_view["legal_actions"]
            .as_array()
            .unwrap()
            .iter()
            .any(|a| a.get("ResolveTraining").is_some()));

        // Empty-hand cooperative assault responder also carries explicit viewerPlayerId
        session.state.players[1].pending.active = None;
        session.state.players[1].hand.clear();
        session.state.pending_cooperative_assault =
            Some(mk_types::state::CooperativeAssaultProposal {
                proposer_idx: 0,
                hex_coord: mk_types::hex::HexCoord::new(1, 0),
                invited_player_idxs: vec![1],
                accepted_player_idxs: vec![],
                distribution: vec![(0, 1), (1, 1)],
            });
        let coop_update = serde_json::to_value(session.make_update()).unwrap();
        assert_eq!(coop_update["state"]["currentPlayerId"], "player_0");
        assert_eq!(coop_update["state"]["viewerPlayerId"], "player_1");
        assert_eq!(coop_update["state"]["players"][1]["hand"], serde_json::json!([]));
    }

    #[test]
    fn issue_1242_cross_player_resolve_choice_cannot_be_undone_by_active_player() {
        let players = vec![
            NewGamePlayer {
                player_id: "player_0".to_string(),
                hero: Hero::Arythea,
            },
            NewGamePlayer {
                player_id: "player_1".to_string(),
                hero: Hero::Tovak,
            },
        ];
        let mut session = GameSession::new_hotseat(42, "full_conquest_2p", &players, &[]).unwrap();
        session.state.round_phase = RoundPhase::PlayerTurns;
        session.state.turn_order = vec![PlayerId::from("player_0"), PlayerId::from("player_1")];
        session.state.current_player_index = 0;

        // 1. Same-player ResolveChoice remains undoable by the active player
        session.state.players[0].pending.active = Some(mk_types::pending::ActivePending::Choice(
            mk_types::pending::PendingChoice {
                card_id: Some(mk_types::ids::CardId::from("crystallize")),
                skill_id: None,
                unit_instance_id: None,
                options: vec![
                    mk_types::effect::CardEffect::GainMove { amount: 2 },
                    mk_types::effect::CardEffect::GainMove { amount: 1 },
                ],
                continuation: Vec::new(),
                movement_bonus_applied: false,
                resolution: mk_types::pending::ChoiceResolution::Standard,
            },
        ));
        let same_snap = serde_json::to_value(session.make_update()).unwrap();
        let same_epoch = same_snap["epoch"].as_u64().unwrap();
        let same_choice = same_snap["legal_actions"]
            .as_array()
            .unwrap()
            .iter()
            .find(|a| a["ResolveChoice"]["choice_index"] == 0)
            .cloned()
            .unwrap();
        let after_same = apply_wire_action_json(&mut session, &same_choice, same_epoch).unwrap();
        assert!(
            after_same["legal_actions"]
                .as_array()
                .unwrap()
                .iter()
                .any(|a| *a == serde_json::json!("Undo")),
            "Same-player ResolveChoice must remain undoable"
        );

        // 2. Non-active player (player_1) resolving an out-of-turn Choice must NOT be
        // undoable by either player_1 during the choice or player_0 afterward
        session.state.players[1].pending.active = Some(mk_types::pending::ActivePending::Choice(
            mk_types::pending::PendingChoice {
                card_id: None,
                skill_id: Some(mk_types::ids::SkillId::from("braevalar_natures_vengeance")),
                unit_instance_id: None,
                options: vec![
                    mk_types::effect::CardEffect::GainMove { amount: 1 },
                    mk_types::effect::CardEffect::GainMove { amount: 2 },
                ],
                continuation: Vec::new(),
                movement_bonus_applied: false,
                resolution: mk_types::pending::ChoiceResolution::Standard,
            },
        ));
        let cross_snap = serde_json::to_value(session.make_update()).unwrap();
        let cross_epoch = cross_snap["epoch"].as_u64().unwrap();
        assert_eq!(cross_snap["state"]["viewerPlayerId"], "player_1");
        assert!(
            !cross_snap["legal_actions"]
                .as_array()
                .unwrap()
                .iter()
                .any(|a| *a == serde_json::json!("Undo")),
            "Non-active pending owner must not receive the active player's Undo"
        );
        let cross_choice = cross_snap["legal_actions"]
            .as_array()
            .unwrap()
            .iter()
            .find(|a| a["ResolveChoice"]["choice_index"] == 0)
            .cloned()
            .unwrap();
        let after_cross = apply_wire_action_json(&mut session, &cross_choice, cross_epoch).unwrap();
        assert_eq!(after_cross["state"]["viewerPlayerId"], "player_0");
        assert!(
            !after_cross["legal_actions"]
                .as_array()
                .unwrap()
                .iter()
                .any(|a| *a == serde_json::json!("Undo")),
            "Active player must NOT be able to Undo another player's resolved choice"
        );
        assert!(!session.undo_stack.can_undo());
    }

    async fn ws_send_json(
        ws: &mut tokio_tungstenite::WebSocketStream<
            tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>,
        >,
        payload: serde_json::Value,
    ) {
        use futures_util::SinkExt;
        use tokio_tungstenite::tungstenite::Message as WsMessage;
        let text = serde_json::to_string(&payload).expect("client payload must serialize");
        ws.send(WsMessage::Text(text.into()))
            .await
            .expect("websocket send must succeed");
    }

    async fn ws_recv_json(
        ws: &mut tokio_tungstenite::WebSocketStream<
            tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>,
        >,
    ) -> serde_json::Value {
        use futures_util::StreamExt;
        use tokio_tungstenite::tungstenite::Message as WsMessage;
        let msg = tokio::time::timeout(std::time::Duration::from_secs(5), ws.next())
            .await
            .expect("timed out waiting for websocket frame")
            .expect("websocket stream ended unexpectedly")
            .expect("websocket recv error");
        match msg {
            WsMessage::Text(text) => {
                serde_json::from_str(&text).expect("server frame must be valid JSON")
            }
            other => panic!("expected text frame from mk-server, got {other:?}"),
        }
    }

    async fn ws_recv_state_update(
        ws: &mut tokio_tungstenite::WebSocketStream<
            tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>,
        >,
    ) -> serde_json::Value {
        loop {
            let frame = ws_recv_json(ws).await;
            if frame["type"] == "error" {
                panic!("received unexpected error frame while waiting for state_update: {frame}");
            }
            if frame["type"] == "state_update" {
                return frame;
            }
        }
    }

    #[tokio::test]
    async fn issue_1242_live_websocket_round_trips_all_mandatory_choices_and_forfeit() {
        let registry = Arc::new(Mutex::new(RoomRegistry::new()));
        let app = build_router(registry.clone(), None);
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind ephemeral port");
        let addr = listener.local_addr().unwrap();
        let server_task = tokio::spawn(async move {
            let _ = axum::serve(listener, app).await;
        });

        // ---------------------------------------------------------------------
        // 1. Solo live /ws: unmodified new_game -> SelectTactic(early_bird)
        //    -> stale_epoch rejection over real TCP WebSocket
        // ---------------------------------------------------------------------
        let (mut solo_ws, _) = tokio_tungstenite::connect_async(format!("ws://{addr}/ws"))
            .await
            .expect("connect solo /ws");

        ws_send_json(
            &mut solo_ws,
            serde_json::json!({
                "type": "new_game",
                "hero": "arythea",
                "seed": 42
            }),
        )
        .await;
        let snap0 = ws_recv_state_update(&mut solo_ws).await;
        let epoch0 = snap0["epoch"].as_u64().unwrap();
        assert_eq!(snap0["state"]["roundPhase"], "tactics_selection");

        ws_send_json(
            &mut solo_ws,
            serde_json::json!({
                "type": "action",
                "action": { "SelectTactic": { "tactic_id": "early_bird" } },
                "epoch": epoch0
            }),
        )
        .await;
        let snap1 = ws_recv_state_update(&mut solo_ws).await;
        let epoch1 = snap1["epoch"].as_u64().unwrap();
        assert_eq!(epoch1, epoch0 + 1);
        assert_eq!(snap1["state"]["roundPhase"], "player_turns");

        // Stale epoch over live /ws returns structured stale_epoch error
        ws_send_json(
            &mut solo_ws,
            serde_json::json!({
                "type": "action",
                "action": { "SelectTactic": { "tactic_id": "early_bird" } },
                "epoch": epoch0
            }),
        )
        .await;
        let stale_err = ws_recv_json(&mut solo_ws).await;
        assert_eq!(stale_err["type"], "error");
        assert_eq!(stale_err["errorCode"], ERR_STALE_EPOCH);

        // ---------------------------------------------------------------------
        // 2. Solo ForfeitTurn through the exact handle_ws_text_frame dispatcher
        // ---------------------------------------------------------------------
        {
            let mut solo_session = Some(
                GameSession::new_solo_scenario(
                    42,
                    Hero::Arythea,
                    mk_data::scenarios::SCENARIO_FIRST_RECONNAISSANCE,
                    &[],
                )
                .unwrap(),
            );
            {
                let s = solo_session.as_mut().unwrap();
                s.state.round_phase = RoundPhase::PlayerTurns;
                s.state.players[0].selected_tactic =
                    Some(mk_types::ids::TacticId::from("early_bird"));
                s.state.players[0].hand.clear();
                s.state.players[0].deck.clear();
            }
            let solo_init = serde_json::to_value(solo_session.as_mut().unwrap().make_update()).unwrap();
            let solo_epoch = solo_init["epoch"].as_u64().unwrap();
            let mut room_binding = None;
            let mut room_rx = None;
            let forfeit_frame = serde_json::json!({
                "type": "action",
                "action": "ForfeitTurn",
                "epoch": solo_epoch
            })
            .to_string();
            let outcome = handle_ws_text_frame(
                &forfeit_frame,
                &registry,
                &mut solo_session,
                &mut room_binding,
                &mut room_rx,
            )
            .await;
            let next_solo = serde_json::to_value(outcome.direct_response.unwrap()).unwrap();
            assert_eq!(next_solo["type"], "state_update");
            assert_eq!(next_solo["epoch"].as_u64().unwrap(), solo_epoch + 1);
            assert_eq!(next_solo["state"]["round"], 2);
            assert_eq!(next_solo["state"]["roundPhase"], "tactics_selection");
        }

        // ---------------------------------------------------------------------
        // 3. Online 2-player Room over real live /ws connections:
        //    Banner (remove_all + keep + stale), Training (2 phases),
        //    Book of Wisdom (2 phases), and multiplayer Announce + ForfeitTurn
        // ---------------------------------------------------------------------
        let (p0_boot, p1_boot) = {
            let mut reg = registry.lock().await;
            let p0 = reg
                .create_room(2, Some(SCENARIO_FULL_CONQUEST_2P.to_string()), Some(42), None)
                .unwrap();
            let (p1, _) = reg.join_or_rejoin_room(&p0.game_id, None).unwrap();
            (p0, p1)
        };
        let game_id = p0_boot.game_id.clone();

        let (mut p0_ws, _) = tokio_tungstenite::connect_async(format!(
            "ws://{addr}/ws?gameId={}&sessionToken={}",
            game_id, p0_boot.session_token
        ))
        .await
        .expect("connect p0 /ws");
        let (mut p1_ws, _) = tokio_tungstenite::connect_async(format!(
            "ws://{addr}/ws?gameId={}&sessionToken={}",
            game_id, p1_boot.session_token
        ))
        .await
        .expect("connect p1 /ws");

        ws_send_json(
            &mut p0_ws,
            serde_json::json!({ "type": "select_hero", "heroId": "arythea" }),
        )
        .await;
        ws_send_json(
            &mut p1_ws,
            serde_json::json!({ "type": "select_hero", "heroId": "tovak" }),
        )
        .await;
        let _ = ws_recv_state_update(&mut p0_ws).await;
        let _ = ws_recv_state_update(&mut p1_ws).await;

        // 3a. Banner of Protection remove_all: true + stale keep rejection
        registry
            .lock()
            .await
            .mutate_room_game_and_broadcast(&game_id, |state, _| {
                state.round_phase = RoundPhase::PlayerTurns;
                state.turn_order = vec![PlayerId::from("player_0"), PlayerId::from("player_1")];
                state.current_player_index = 0;
                state.players[0].selected_tactic =
                    Some(mk_types::ids::TacticId::from("early_bird"));
                state.players[1].selected_tactic = Some(mk_types::ids::TacticId::from("rethink"));
                state.players[0].hand = vec![
                    mk_types::ids::CardId::from("wound"),
                    mk_types::ids::CardId::from("march"),
                ];
                state.players[0].play_area =
                    vec![mk_types::ids::CardId::from("banner_of_protection")];
                state.players[0]
                    .flags
                    .insert(mk_types::state::PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN);
                state.players[0].wounds_received_this_turn.hand = 1;
                state.players[0].pending.active =
                    Some(mk_types::pending::ActivePending::BannerProtectionChoice);
            });
        let p0_bp = ws_recv_state_update(&mut p0_ws).await;
        let p1_bp = ws_recv_state_update(&mut p1_ws).await;
        let bp_epoch = p0_bp["epoch"].as_u64().unwrap();
        assert_eq!(p0_bp["state"]["players"][0]["pending"]["kind"], "banner_protection");
        assert_eq!(p1_bp["state"]["players"][0]["pending"]["options"], serde_json::json!([]));

        ws_send_json(
            &mut p0_ws,
            serde_json::json!({
                "type": "action",
                "action": { "ResolveBannerProtection": { "remove_all": true } },
                "epoch": bp_epoch
            }),
        )
        .await;
        let p0_after_bp = ws_recv_state_update(&mut p0_ws).await;
        let _ = ws_recv_state_update(&mut p1_ws).await;
        assert_eq!(p0_after_bp["epoch"].as_u64().unwrap(), bp_epoch + 1);
        assert!(p0_after_bp["state"]["players"][0]["pending"].is_null());
        assert!(registry.lock().await.inspect_room_game(&game_id, |s| {
            s.players[0]
                .removed_cards
                .iter()
                .any(|c| c.as_str() == "banner_of_protection")
        }));

        // Stale epoch on room /ws returns stale_epoch
        ws_send_json(
            &mut p0_ws,
            serde_json::json!({
                "type": "action",
                "action": { "ResolveBannerProtection": { "remove_all": false } },
                "epoch": bp_epoch
            }),
        )
        .await;
        let bp_stale = ws_recv_json(&mut p0_ws).await;
        assert_eq!(bp_stale["type"], "error");
        assert_eq!(bp_stale["errorCode"], ERR_STALE_EPOCH);

        // 3b. Banner of Protection keep (remove_all: false)
        registry
            .lock()
            .await
            .mutate_room_game_and_broadcast(&game_id, |state, _| {
                state.current_player_index = 0;
                state.players[0].removed_cards.clear();
                state.players[0].discard.clear();
                state.players[0].hand = vec![
                    mk_types::ids::CardId::from("wound"),
                    mk_types::ids::CardId::from("march"),
                ];
                state.players[0].play_area =
                    vec![mk_types::ids::CardId::from("banner_of_protection")];
                state.players[0]
                    .flags
                    .insert(mk_types::state::PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN);
                state.players[0].wounds_received_this_turn.hand = 1;
                state.players[0].pending.active =
                    Some(mk_types::pending::ActivePending::BannerProtectionChoice);
            });
        let p0_keep = ws_recv_state_update(&mut p0_ws).await;
        let _ = ws_recv_state_update(&mut p1_ws).await;
        let keep_epoch = p0_keep["epoch"].as_u64().unwrap();

        ws_send_json(
            &mut p0_ws,
            serde_json::json!({
                "type": "action",
                "action": { "ResolveBannerProtection": { "remove_all": false } },
                "epoch": keep_epoch
            }),
        )
        .await;
        let p0_after_keep = ws_recv_state_update(&mut p0_ws).await;
        let _ = ws_recv_state_update(&mut p1_ws).await;
        assert_eq!(p0_after_keep["epoch"].as_u64().unwrap(), keep_epoch + 1);
        assert!(p0_after_keep["state"]["players"][0]["pending"].is_null());
        assert!(registry.lock().await.inspect_room_game(&game_id, |s| {
            !s.players[0]
                .removed_cards
                .iter()
                .any(|c| c.as_str() == "banner_of_protection")
                && s.players[0]
                    .hand
                    .iter()
                    .chain(s.players[0].discard.iter())
                    .any(|c| c.as_str() == "wound")
        }));

        // 3c. Training 2-phase over live /ws
        registry
            .lock()
            .await
            .mutate_room_game_and_broadcast(&game_id, |state, _| {
                state.current_player_index = 0;
                state.players[0].removed_cards.clear();
                state.players[0].discard.clear();
                state.players[0].hand = vec![
                    mk_types::ids::CardId::from("wound"),
                    mk_types::ids::CardId::from("rage"),
                    mk_types::ids::CardId::from("march"),
                ];
                state.offers.advanced_actions = vec![
                    mk_types::ids::CardId::from("blood_rage"),
                    mk_types::ids::CardId::from("fire_bolt"),
                ];
                state.players[0].pending.active = Some(mk_types::pending::ActivePending::Training(
                    mk_types::pending::PendingTraining {
                        source_card_id: mk_types::ids::CardId::from("training"),
                        mode: mk_types::pending::EffectMode::Basic,
                        phase: mk_types::pending::BookOfWisdomPhase::SelectCard,
                        thrown_card_color: None,
                        available_offer_cards: Default::default(),
                    },
                ));
            });
        let p0_tr1 = ws_recv_state_update(&mut p0_ws).await;
        let _ = ws_recv_state_update(&mut p1_ws).await;
        let tr_epoch1 = p0_tr1["epoch"].as_u64().unwrap();
        assert_eq!(p0_tr1["state"]["players"][0]["pending"]["kind"], "training");

        ws_send_json(
            &mut p0_ws,
            serde_json::json!({
                "type": "action",
                "action": { "ResolveTraining": { "selection_index": 1 } },
                "epoch": tr_epoch1
            }),
        )
        .await;
        let p0_tr2 = ws_recv_state_update(&mut p0_ws).await;
        let _ = ws_recv_state_update(&mut p1_ws).await;
        let tr_epoch2 = p0_tr2["epoch"].as_u64().unwrap();
        assert_eq!(tr_epoch2, tr_epoch1 + 1);
        assert_eq!(
            p0_tr2["state"]["players"][0]["pending"]["cardIds"],
            serde_json::json!(["blood_rage", "fire_bolt"])
        );

        ws_send_json(
            &mut p0_ws,
            serde_json::json!({
                "type": "action",
                "action": { "ResolveTraining": { "selection_index": 0 } },
                "epoch": tr_epoch2
            }),
        )
        .await;
        let p0_tr3 = ws_recv_state_update(&mut p0_ws).await;
        let _ = ws_recv_state_update(&mut p1_ws).await;
        assert_eq!(p0_tr3["epoch"].as_u64().unwrap(), tr_epoch2 + 1);
        assert!(p0_tr3["state"]["players"][0]["pending"].is_null());

        // 3d. Book of Wisdom 2-phase over live /ws
        registry
            .lock()
            .await
            .mutate_room_game_and_broadcast(&game_id, |state, _| {
                state.current_player_index = 0;
                state.players[0].hand = vec![
                    mk_types::ids::CardId::from("wound"),
                    mk_types::ids::CardId::from("book_of_wisdom"),
                    mk_types::ids::CardId::from("rage"),
                ];
                state.offers.spells = vec![
                    mk_types::ids::CardId::from("fireball"),
                    mk_types::ids::CardId::from("flame_wall"),
                ];
                state.players[0].pending.active =
                    Some(mk_types::pending::ActivePending::BookOfWisdom(
                        mk_types::pending::PendingBookOfWisdom {
                            source_card_id: mk_types::ids::CardId::from("book_of_wisdom"),
                            mode: mk_types::pending::EffectMode::Powered,
                            phase: mk_types::pending::BookOfWisdomPhase::SelectCard,
                            thrown_card_color: None,
                            available_offer_cards: Default::default(),
                        },
                    ));
            });
        let p0_bow1 = ws_recv_state_update(&mut p0_ws).await;
        let _ = ws_recv_state_update(&mut p1_ws).await;
        let bow_epoch1 = p0_bow1["epoch"].as_u64().unwrap();

        ws_send_json(
            &mut p0_ws,
            serde_json::json!({
                "type": "action",
                "action": { "ResolveBookOfWisdom": { "selection_index": 2 } },
                "epoch": bow_epoch1
            }),
        )
        .await;
        let p0_bow2 = ws_recv_state_update(&mut p0_ws).await;
        let _ = ws_recv_state_update(&mut p1_ws).await;
        let bow_epoch2 = p0_bow2["epoch"].as_u64().unwrap();
        assert_eq!(bow_epoch2, bow_epoch1 + 1);
        assert_eq!(
            p0_bow2["state"]["players"][0]["pending"]["cardIds"],
            serde_json::json!(["fireball", "flame_wall"])
        );

        ws_send_json(
            &mut p0_ws,
            serde_json::json!({
                "type": "action",
                "action": { "ResolveBookOfWisdom": { "selection_index": 1 } },
                "epoch": bow_epoch2
            }),
        )
        .await;
        let p0_bow3 = ws_recv_state_update(&mut p0_ws).await;
        let _ = ws_recv_state_update(&mut p1_ws).await;
        assert_eq!(p0_bow3["epoch"].as_u64().unwrap(), bow_epoch2 + 1);
        assert!(p0_bow3["state"]["players"][0]["pending"].is_null());

        // 3e. Mana Search (InitiateManaSearch -> SubsetSelect -> SubsetConfirm) over live /ws
        registry
            .lock()
            .await
            .mutate_room_game_and_broadcast(&game_id, |state, _| {
                state.current_player_index = 0;
                state.players[0].selected_tactic =
                    Some(mk_types::ids::TacticId::from("mana_search"));
                state.players[0].tactic_state.mana_search_used_this_turn = false;
                state.source.dice[0].taken_by_player_id = Some(PlayerId::from("player_0"));
            });
        let p0_ms0 = ws_recv_state_update(&mut p0_ws).await;
        let _ = ws_recv_state_update(&mut p1_ws).await;
        let ms_epoch0 = p0_ms0["epoch"].as_u64().unwrap();
        assert!(p0_ms0["legal_actions"]
            .as_array()
            .unwrap()
            .iter()
            .any(|a| *a == serde_json::json!("InitiateManaSearch")));

        ws_send_json(
            &mut p0_ws,
            serde_json::json!({
                "type": "action",
                "action": "InitiateManaSearch",
                "epoch": ms_epoch0
            }),
        )
        .await;
        let p0_ms1 = ws_recv_state_update(&mut p0_ws).await;
        let p1_ms1 = ws_recv_state_update(&mut p1_ws).await;
        let ms_epoch1 = p0_ms1["epoch"].as_u64().unwrap();
        assert_eq!(ms_epoch1, ms_epoch0 + 1);
        assert_eq!(p0_ms1["state"]["players"][0]["pending"]["kind"], "mana_search");
        assert_eq!(p1_ms1["state"]["players"][0]["pending"]["options"], serde_json::json!([]));
        assert!(
            !p0_ms1["legal_actions"]
                .as_array()
                .unwrap()
                .iter()
                .any(|a| *a == serde_json::json!("SubsetConfirm"))
        );

        ws_send_json(
            &mut p0_ws,
            serde_json::json!({
                "type": "action",
                "action": { "SubsetSelect": { "index": 0 } },
                "epoch": ms_epoch1
            }),
        )
        .await;
        let p0_ms2 = ws_recv_state_update(&mut p0_ws).await;
        let _ = ws_recv_state_update(&mut p1_ws).await;
        let ms_epoch2 = p0_ms2["epoch"].as_u64().unwrap();
        assert_eq!(ms_epoch2, ms_epoch1 + 1);
        assert_eq!(
            p0_ms2["state"]["players"][0]["pending"]["selected"],
            serde_json::json!([0])
        );
        assert!(p0_ms2["legal_actions"]
            .as_array()
            .unwrap()
            .iter()
            .any(|a| *a == serde_json::json!("SubsetConfirm")));

        ws_send_json(
            &mut p0_ws,
            serde_json::json!({
                "type": "action",
                "action": "SubsetConfirm",
                "epoch": ms_epoch2
            }),
        )
        .await;
        let p0_ms3 = ws_recv_state_update(&mut p0_ws).await;
        let _ = ws_recv_state_update(&mut p1_ws).await;
        assert_eq!(p0_ms3["epoch"].as_u64().unwrap(), ms_epoch2 + 1);
        assert!(p0_ms3["state"]["players"][0]["pending"].is_null());

        // 3f. Multiplayer AnnounceEndOfRound -> P0 ForfeitTurn -> P1 ForfeitTurn -> Round 2
        registry
            .lock()
            .await
            .mutate_room_game_and_broadcast(&game_id, |state, _| {
                state.current_player_index = 0;
                state.players[0].selected_tactic =
                    Some(mk_types::ids::TacticId::from("early_bird"));
                state.end_of_round_announced_by = None;
                state.players[0].hand.clear();
                state.players[0].deck.clear();
                state.players[0].flags.remove(
                    mk_types::state::PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN
                        | mk_types::state::PlayerFlags::HAS_TAKEN_ACTION_THIS_TURN
                        | mk_types::state::PlayerFlags::HAS_MOVED_THIS_TURN,
                );
                state.players[1].hand.clear();
                state.players[1].deck.clear();
            });
        let p0_ff0 = ws_recv_state_update(&mut p0_ws).await;
        let _ = ws_recv_state_update(&mut p1_ws).await;
        let ff_epoch0 = p0_ff0["epoch"].as_u64().unwrap();

        ws_send_json(
            &mut p0_ws,
            serde_json::json!({
                "type": "action",
                "action": "AnnounceEndOfRound",
                "epoch": ff_epoch0
            }),
        )
        .await;
        let p0_ff1 = ws_recv_state_update(&mut p0_ws).await;
        let _ = ws_recv_state_update(&mut p1_ws).await;
        let ff_epoch1 = p0_ff1["epoch"].as_u64().unwrap();
        assert_eq!(ff_epoch1, ff_epoch0 + 1);
        assert!(p0_ff1["legal_actions"]
            .as_array()
            .unwrap()
            .iter()
            .any(|a| *a == serde_json::json!("ForfeitTurn")));

        ws_send_json(
            &mut p0_ws,
            serde_json::json!({
                "type": "action",
                "action": "ForfeitTurn",
                "epoch": ff_epoch1
            }),
        )
        .await;
        let _ = ws_recv_state_update(&mut p0_ws).await;
        let p1_ff = ws_recv_state_update(&mut p1_ws).await;
        let ff_epoch2 = p1_ff["epoch"].as_u64().unwrap();
        assert_eq!(ff_epoch2, ff_epoch1 + 1);
        assert_eq!(p1_ff["state"]["currentPlayerId"], "player_1");
        assert!(p1_ff["legal_actions"]
            .as_array()
            .unwrap()
            .iter()
            .any(|a| *a == serde_json::json!("ForfeitTurn")));

        ws_send_json(
            &mut p1_ws,
            serde_json::json!({
                "type": "action",
                "action": "ForfeitTurn",
                "epoch": ff_epoch2
            }),
        )
        .await;
        let p0_round2 = ws_recv_state_update(&mut p0_ws).await;
        let p1_round2 = ws_recv_state_update(&mut p1_ws).await;
        assert_eq!(p0_round2["state"]["round"], 2);
        assert_eq!(p0_round2["state"]["roundPhase"], "tactics_selection");
        assert_eq!(p1_round2["state"]["round"], 2);
        assert_eq!(p1_round2["state"]["roundPhase"], "tactics_selection");

        server_task.abort();
    }
}
