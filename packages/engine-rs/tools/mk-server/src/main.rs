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
    ERR_INVALID_PAYLOAD, ERR_NOT_IN_ROOM, ERR_SESSION_SUPERSEDED, MAX_ONLINE_PLAYERS,
    MIN_ONLINE_PLAYERS, PLAYER_ID_PREFIX, WS_CLOSE_POLICY_VIOLATION,
    WS_CLOSE_SESSION_SUPERSEDED,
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

    fn apply_action(&mut self, action: &LegalAction, epoch: u64) -> Result<(), ApplyError> {
        let mut player_idx = self.view_player_idx();
        if matches!(self.view, SessionView::Hotseat)
            && matches!(action, LegalAction::ReturnInteractiveSkill { .. })
        {
            let active_actions = mk_engine::legal_actions::enumerate_legal_actions_with_undo(
                &self.state,
                player_idx,
                &self.undo_stack,
            );
            if !active_actions.actions.contains(action) {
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
                }
            }
        }
        let result = apply_legal_action(
            &mut self.state,
            &mut self.undo_stack,
            player_idx,
            action,
            epoch,
        )?;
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
                // Any player with an active blocking pending choice (e.g., from returning an
                // interactive skill out-of-turn) must resolve it before play continues.
                if let Some(pending_player) =
                    self.state.players.iter().find(|p| p.pending.has_active())
                {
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

                let client_msg: ClientMessage = match serde_json::from_str(&text) {
                    Ok(m) => m,
                    Err(e) => {
                        if send_json(
                            &mut socket,
                            &ServerMessage::error_with_code(
                                format!("Invalid JSON: {e}"),
                                ERR_INVALID_PAYLOAD,
                            ),
                        )
                        .await
                        .is_err()
                        {
                            break;
                        }
                        continue;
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
                                detach_room(&registry, &mut room_binding, &mut room_rx).await;
                                let update = s.make_update();
                                session = Some(s);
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
                        let res = attach_room_socket(
                            &registry,
                            &mut session,
                            &mut room_binding,
                            &mut room_rx,
                            |reg| reg.create_room(player_count, scenario_id, seed, hero_id),
                        )
                        .await;
                        res.err().map(lobby_ws_error)
                    }

                    ClientMessage::JoinGame {
                        game_id,
                        session_token,
                    } => {
                        let res = attach_room_socket(
                            &registry,
                            &mut session,
                            &mut room_binding,
                            &mut room_rx,
                            |reg| {
                                reg.join_or_rejoin_room(&game_id, session_token.as_deref())
                                    .map(|(bootstrap, _)| bootstrap)
                            },
                        )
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
                                None => ServerMessage::error(
                                    "No active game. Send new_game first.",
                                ),
                                Some(s) => match s.apply_action(&action, epoch) {
                                    Ok(()) => s.make_update(),
                                    Err(ApplyError::StaleActionSet { expected, got }) => {
                                        ServerMessage::error(format!(
                                            "Stale epoch: state is at {expected}, you sent {got}. Re-fetch actions."
                                        ))
                                    }
                                    Err(ApplyError::InternalError(msg)) => {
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
                                None => ServerMessage::error(
                                    "No active game. Send new_game first.",
                                ),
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

                if let Some(resp) = direct_response {
                    if close_after_error {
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
}
