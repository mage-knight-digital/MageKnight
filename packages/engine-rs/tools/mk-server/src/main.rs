//! WebSocket and HTTP game server for Mage Knight.
//!
//! Protocol:
//! - Solo / Hotseat: WS connection owns a local `GameSession` via `new_game`.
//! - Online Multiplayer:
//!   - HTTP bootstrap: `POST /games`, `GET /games/{gameId}`, `POST /games/{gameId}/join`
//!   - WebSocket room messages: `create_room`, `join_game`, `select_hero`, `action`, `undo`, `ping`
//!   - Or connect directly via `/ws?gameId=...&sessionToken=...`

mod lobby;
mod local_sessions;
use mk_server::protocol;

use axum::{
    body::Bytes,
    extract::{
        ws::{CloseFrame, Message, WebSocket, WebSocketUpgrade},
        ConnectInfo, Extension, FromRequestParts, Path, Query, State,
    },
    http::{request::Parts, HeaderMap, StatusCode},
    response::{Html, IntoResponse},
    routing::{get, post},
    Json, Router,
};
use metrics_exporter_prometheus::PrometheusHandle;
use serde::Deserialize;
use std::io::Write;
use std::net::{IpAddr, SocketAddr};
use std::sync::Arc;
use std::time::Instant;
use tokio::sync::{mpsc, oneshot, Mutex};
use tower_http::cors::CorsLayer;

use lobby::{
    AttachedConnection, ConnectionCloseReason, CreateRoomOptions, LobbyError, RoomRegistry,
    ROOM_PRUNE_INTERVAL,
};
use local_sessions::{
    create_session_from_new_game, AbandonTarget, AttachedLocalSession, LocalSessionError,
    LocalSessionRegistry, NewGameParams,
};
use mk_env::training_scenario::TrainingScenario;
use protocol::{
    ClientMessage, CreateGameRequest, HttpErrorResponse, JoinGameRequest, RoomBootstrapResponse,
    RoomStateResponse, ServerMessage, ERR_DEBUG_UNAVAILABLE, ERR_INVALID_PAYLOAD, ERR_NOT_IN_ROOM,
    ERR_PROTOCOL_MISMATCH, ERR_SESSION_SUPERSEDED, ERR_SLOW_CLIENT, MSG_PROTOCOL_MISMATCH,
    PROTOCOL_VERSION, PROTOCOL_VERSION_HEADER, WS_CLOSE_POLICY_VIOLATION,
    WS_CLOSE_SESSION_SUPERSEDED, WS_CLOSE_TRY_AGAIN_LATER,
};

type SharedRegistry = Arc<Mutex<RoomRegistry>>;
type SharedLocalSessions = Arc<Mutex<LocalSessionRegistry>>;

#[derive(Clone)]
struct AppState {
    registry: SharedRegistry,
    local_sessions: SharedLocalSessions,
    prometheus_handle: Option<PrometheusHandle>,
    dev_debug_enabled: bool,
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

struct ProtocolVersionCheck;

impl<S> FromRequestParts<S> for ProtocolVersionCheck
where
    S: Send + Sync,
{
    type Rejection = (StatusCode, Json<HttpErrorResponse>);

    async fn from_request_parts(parts: &mut Parts, _state: &S) -> Result<Self, Self::Rejection> {
        let parsed = parts
            .headers
            .get(PROTOCOL_VERSION_HEADER)
            .and_then(|value| value.to_str().ok())
            .and_then(|raw| raw.parse::<u32>().ok());
        if parsed == Some(PROTOCOL_VERSION) {
            Ok(Self)
        } else {
            Err((
                StatusCode::UPGRADE_REQUIRED,
                Json(HttpErrorResponse {
                    error: ERR_PROTOCOL_MISMATCH.to_string(),
                    message: MSG_PROTOCOL_MISMATCH.to_string(),
                }),
            ))
        }
    }
}

async fn create_game_handler(
    _version: ProtocolVersionCheck,
    State(state): State<AppState>,
    Json(req): Json<CreateGameRequest>,
) -> HttpApiResult<RoomBootstrapResponse> {
    let mut registry = state.registry.lock().await;
    let resp = registry
        .create_room_with_options(CreateRoomOptions {
            player_count: req.player_count,
            scenario_id: req.scenario_id,
            seed: req.seed,
            hero_id: req.hero_id,
            day_night_sequence: req.day_night_sequence,
            balanced_development: req.balanced_development.unwrap_or(false),
            city_level: req.city_level,
            starting_level: req.starting_level,
            higher_level_influence_per_level: req.higher_level_influence_per_level,
            volkare_combat_level: req.volkare_combat_level,
            volkare_race_level: req.volkare_race_level,
            variants: req.variants,
            megapolis: req.megapolis,
            random_cities: req.random_cities.unwrap_or(false),
            ambush_variant: req.ambush_variant.unwrap_or(false),
            random_tile_orientation: req.random_tile_orientation.unwrap_or(false),
            pursuit_variant: req.pursuit_variant.unwrap_or(false),
            action_upgrades: req.action_upgrades.unwrap_or(false),
            rampage_variant: req.rampage_variant.unwrap_or_default(),
            draft_at_start: req.draft_at_start.unwrap_or(false),
            interactive_combat_enabled: req.interactive_combat_enabled.unwrap_or(false),
            volkare_camp_tile: req.volkare_camp_tile,
            friendly_variants: req.friendly_variants.unwrap_or_default(),
            randomize_teams: req.randomize_teams.unwrap_or(false),
            auction_heroes: req.auction_heroes.unwrap_or(false),
            custom_map: req.custom_map,
        })
        .map_err(lobby_http_error)?;
    Ok((StatusCode::CREATED, Json(resp)))
}

async fn get_game_handler(
    State(state): State<AppState>,
    Path(game_id): Path<String>,
) -> HttpApiResult<RoomStateResponse> {
    let mut registry = state.registry.lock().await;
    let lobby = registry.get_lobby(&game_id).map_err(lobby_http_error)?;
    Ok((StatusCode::OK, Json(RoomStateResponse { lobby })))
}

const MAX_JOIN_BODY_BYTES: usize = 4096;

async fn join_game_handler(
    _version: ProtocolVersionCheck,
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
    protocol_version: Option<String>,
}

fn extract_ws_caller_key(
    headers: &HeaderMap,
    connect_info: Option<&ConnectInfo<SocketAddr>>,
) -> String {
    if let Some(ConnectInfo(addr)) = connect_info {
        let ip = addr.ip();
        let is_trusted_proxy = match ip {
            IpAddr::V4(v4) => v4.is_loopback() || v4.is_private() || v4.is_link_local(),
            IpAddr::V6(v6) => v6.is_loopback(),
        };
        if is_trusted_proxy {
            if let Some(forwarded) = headers
                .get("x-forwarded-for")
                .and_then(|value| value.to_str().ok())
                .and_then(|raw| raw.rsplit(',').next())
                .map(str::trim)
                .filter(|entry| !entry.is_empty())
            {
                return forwarded.to_string();
            }
        }
        return ip.to_string();
    }
    "direct".to_string()
}

async fn ws_handler(
    ws: WebSocketUpgrade,
    Query(query): Query<WsQueryParams>,
    headers: HeaderMap,
    connect_info: Option<Extension<ConnectInfo<SocketAddr>>>,
    State(state): State<AppState>,
) -> impl IntoResponse {
    let caller_key = extract_ws_caller_key(&headers, connect_info.as_ref().map(|ext| &ext.0));
    ws.on_upgrade(move |socket| {
        handle_socket(
            socket,
            state.registry,
            state.local_sessions,
            query,
            caller_key,
            state.dev_debug_enabled,
        )
    })
}

fn lobby_ws_error(err: LobbyError) -> ServerMessage {
    ServerMessage::error_with_code(err.message(), err.code())
}

async fn detach_room(
    registry: &SharedRegistry,
    room_binding: &mut Option<AttachedConnection>,
    room_rx: &mut Option<mpsc::Receiver<ServerMessage>>,
    room_close_rx: &mut Option<oneshot::Receiver<ConnectionCloseReason>>,
    delivered_session_joined: &mut bool,
) {
    *room_rx = None;
    *room_close_rx = None;
    *delivered_session_joined = false;
    if let Some(binding) = room_binding.take() {
        registry
            .lock()
            .await
            .detach_connection(&binding.game_id, &binding.player_id, binding.conn_id);
    }
}

async fn detach_local_session(
    local_sessions: &SharedLocalSessions,
    local_binding: &mut Option<AttachedLocalSession>,
) {
    if let Some(binding) = local_binding.take() {
        local_sessions
            .lock()
            .await
            .detach_connection(&binding, Instant::now());
    }
}

async fn abandon_local_session(
    local_sessions: &SharedLocalSessions,
    local_binding: &mut Option<AttachedLocalSession>,
) {
    if let Some(binding) = local_binding.take() {
        local_sessions.lock().await.abandon_session(&binding);
    }
}

struct SocketSessionSlot {
    caller_key: String,
    local_binding: Option<AttachedLocalSession>,
    local_superseded_rx: Option<oneshot::Receiver<()>>,
    room_binding: Option<AttachedConnection>,
    room_rx: Option<mpsc::Receiver<ServerMessage>>,
    room_close_rx: Option<oneshot::Receiver<ConnectionCloseReason>>,
    delivered_session_joined: bool,
}

impl SocketSessionSlot {
    fn new(caller_key: String) -> Self {
        Self {
            caller_key,
            local_binding: None,
            local_superseded_rx: None,
            room_binding: None,
            room_rx: None,
            room_close_rx: None,
            delivered_session_joined: false,
        }
    }
}

async fn attach_room_socket<F>(
    registry: &SharedRegistry,
    local_sessions: &SharedLocalSessions,
    slot: &mut SocketSessionSlot,
    bootstrap_fn: F,
) -> Result<(), LobbyError>
where
    F: FnOnce(&mut RoomRegistry) -> Result<RoomBootstrapResponse, LobbyError>,
{
    let (close_rx, rx) = {
        let mut reg = registry.lock().await;
        if let Some(reason) = slot
            .room_close_rx
            .as_mut()
            .and_then(|rx| rx.try_recv().ok())
        {
            return Err(match reason {
                ConnectionCloseReason::Superseded => LobbyError::SessionSuperseded,
                ConnectionCloseReason::SlowClient => LobbyError::SlowClient,
            });
        }
        let (tx, rx) = mpsc::channel(reg.connection_queue_capacity());
        let bootstrap = bootstrap_fn(&mut reg)?;
        let (new_binding, close_rx) =
            reg.attach_connection(&bootstrap.game_id, &bootstrap.session_token, tx)?;
        if let Some(old_binding) = slot.room_binding.replace(new_binding) {
            reg.detach_connection(
                &old_binding.game_id,
                &old_binding.player_id,
                old_binding.conn_id,
            );
        }
        (close_rx, rx)
    };
    slot.local_superseded_rx = None;
    abandon_local_session(local_sessions, &mut slot.local_binding).await;
    slot.room_rx = Some(rx);
    slot.room_close_rx = Some(close_rx);
    slot.delivered_session_joined = false;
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

async fn recv_room_close(
    rx: &mut Option<oneshot::Receiver<ConnectionCloseReason>>,
) -> Option<ConnectionCloseReason> {
    match rx.as_mut() {
        Some(receiver) => receiver.await.ok(),
        None => std::future::pending().await,
    }
}

async fn recv_local_superseded(rx: &mut Option<oneshot::Receiver<()>>) -> Option<()> {
    match rx.as_mut() {
        Some(receiver) => receiver.await.ok(),
        None => std::future::pending().await,
    }
}

fn room_close_spec(reason: ConnectionCloseReason) -> (u16, &'static str, ServerMessage) {
    match reason {
        ConnectionCloseReason::Superseded => (
            WS_CLOSE_SESSION_SUPERSEDED,
            ERR_SESSION_SUPERSEDED,
            lobby_ws_error(LobbyError::SessionSuperseded),
        ),
        ConnectionCloseReason::SlowClient => (
            WS_CLOSE_TRY_AGAIN_LATER,
            ERR_SLOW_CLIENT,
            lobby_ws_error(LobbyError::SlowClient),
        ),
    }
}

async fn send_room_close_error(socket: &mut WebSocket, reason: ConnectionCloseReason) {
    let (code, close_reason, msg) = room_close_spec(reason);
    send_error_and_close(socket, &msg, code, close_reason).await;
}

async fn flush_undelivered_session_joined(
    socket: &mut WebSocket,
    room_rx: &mut Option<mpsc::Receiver<ServerMessage>>,
    delivered_session_joined: &mut bool,
) {
    if *delivered_session_joined {
        return;
    }
    let Some(rx) = room_rx.as_mut() else {
        return;
    };
    while let Ok(msg) = rx.try_recv() {
        if matches!(msg, ServerMessage::SessionJoined { .. }) {
            let _ = send_json_with_timeout(socket, &msg, WS_CLOSE_TIMEOUT).await;
            *delivered_session_joined = true;
            break;
        }
    }
}

async fn close_evicted_room_socket(
    socket: &mut WebSocket,
    slot: &mut SocketSessionSlot,
    reason: ConnectionCloseReason,
) {
    if reason == ConnectionCloseReason::SlowClient {
        flush_undelivered_session_joined(
            socket,
            &mut slot.room_rx,
            &mut slot.delivered_session_joined,
        )
        .await;
    }
    slot.room_close_rx = None;
    slot.room_rx = None;
    slot.room_binding = None;
    slot.delivered_session_joined = false;
    send_room_close_error(socket, reason).await;
}

async fn handle_write_failure_close(socket: &mut WebSocket, slot: &mut SocketSessionSlot) {
    let reason = slot
        .room_close_rx
        .as_mut()
        .and_then(|rx| rx.try_recv().ok());
    slot.room_close_rx = None;
    if let Some(reason) = reason {
        if reason == ConnectionCloseReason::SlowClient {
            flush_undelivered_session_joined(
                socket,
                &mut slot.room_rx,
                &mut slot.delivered_session_joined,
            )
            .await;
        }
        slot.room_rx = None;
        send_room_close_error(socket, reason).await;
    }
}

const WS_SEND_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(10);
const WS_CLOSE_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(2);

async fn send_json_with_timeout(
    socket: &mut WebSocket,
    msg: &ServerMessage,
    timeout: std::time::Duration,
) -> Result<(), ()> {
    match tokio::time::timeout(timeout, send_json(socket, msg)).await {
        Ok(Ok(())) => Ok(()),
        Ok(Err(_)) | Err(_) => Err(()),
    }
}

async fn send_error_and_close(
    socket: &mut WebSocket,
    msg: &ServerMessage,
    code: u16,
    reason: &'static str,
) {
    let _ = send_json_with_timeout(socket, msg, WS_CLOSE_TIMEOUT).await;
    let _ = tokio::time::timeout(
        WS_CLOSE_TIMEOUT,
        socket.send(Message::Close(Some(CloseFrame {
            code,
            reason: reason.into(),
        }))),
    )
    .await;
}

async fn handle_socket(
    mut socket: WebSocket,
    registry: SharedRegistry,
    local_sessions: SharedLocalSessions,
    query: WsQueryParams,
    caller_key: String,
    dev_debug_enabled: bool,
) {
    let parsed_protocol_version = query
        .protocol_version
        .as_deref()
        .and_then(|raw| raw.parse::<u32>().ok());
    if parsed_protocol_version != Some(PROTOCOL_VERSION) {
        send_error_and_close(
            &mut socket,
            &ServerMessage::error_with_code(MSG_PROTOCOL_MISMATCH, ERR_PROTOCOL_MISMATCH),
            WS_CLOSE_POLICY_VIOLATION,
            ERR_PROTOCOL_MISMATCH,
        )
        .await;
        return;
    }

    let mut slot = SocketSessionSlot::new(caller_key);

    match (query.game_id, query.session_token) {
        (Some(game_id), Some(session_token)) => {
            let attach_result = {
                let mut reg = registry.lock().await;
                let (tx, rx) = mpsc::channel(reg.connection_queue_capacity());
                reg.attach_connection(&game_id, &session_token, tx)
                    .map(|(binding, close_rx)| (binding, close_rx, rx))
            };
            match attach_result {
                Ok((binding, close_rx, rx)) => {
                    slot.room_binding = Some(binding);
                    slot.room_rx = Some(rx);
                    slot.room_close_rx = Some(close_rx);
                    slot.delivered_session_joined = false;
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

    if send_json_with_timeout(
        &mut socket,
        &ServerMessage::Hello {
            protocol_version: PROTOCOL_VERSION,
        },
        WS_SEND_TIMEOUT,
    )
    .await
    .is_err()
    {
        handle_write_failure_close(&mut socket, &mut slot).await;
        detach_room(
            &registry,
            &mut slot.room_binding,
            &mut slot.room_rx,
            &mut slot.room_close_rx,
            &mut slot.delivered_session_joined,
        )
        .await;
        return;
    }

    'ws_loop: loop {
        if let Some(rx) = slot.room_close_rx.as_mut() {
            match rx.try_recv() {
                Ok(reason) => {
                    close_evicted_room_socket(&mut socket, &mut slot, reason).await;
                    break;
                }
                Err(oneshot::error::TryRecvError::Closed) => {
                    slot.room_close_rx = None;
                    slot.room_rx = None;
                    slot.room_binding = None;
                    slot.delivered_session_joined = false;
                    break;
                }
                Err(oneshot::error::TryRecvError::Empty) => {}
            }
        }
        if let Some(rx) = slot.local_superseded_rx.as_mut() {
            if matches!(rx.try_recv(), Ok(())) {
                slot.local_superseded_rx = None;
                slot.local_binding = None;
                send_error_and_close(
                    &mut socket,
                    &LocalSessionError::SessionSuperseded.to_server_error(),
                    WS_CLOSE_SESSION_SUPERSEDED,
                    ERR_SESSION_SUPERSEDED,
                )
                .await;
                break;
            }
        }

        tokio::select! {
            biased;
            maybe_room_close = recv_room_close(&mut slot.room_close_rx) => {
                if let Some(reason) = maybe_room_close {
                    close_evicted_room_socket(&mut socket, &mut slot, reason).await;
                } else {
                    slot.room_close_rx = None;
                    slot.room_rx = None;
                    slot.room_binding = None;
                    slot.delivered_session_joined = false;
                }
                break;
            }
            maybe_superseded = recv_local_superseded(&mut slot.local_superseded_rx) => {
                slot.local_superseded_rx = None;
                if maybe_superseded.is_some() {
                    slot.local_binding = None;
                    send_error_and_close(
                        &mut socket,
                        &LocalSessionError::SessionSuperseded.to_server_error(),
                        WS_CLOSE_SESSION_SUPERSEDED,
                        ERR_SESSION_SUPERSEDED,
                    )
                    .await;
                    break;
                }
            }
            maybe_outbound = recv_room_msg(&mut slot.room_rx) => {
                match maybe_outbound {
                    Some(out_msg) => {
                        let is_session_joined = matches!(out_msg, ServerMessage::SessionJoined { .. });
                        if send_json_with_timeout(&mut socket, &out_msg, WS_SEND_TIMEOUT)
                            .await
                            .is_err()
                        {
                            handle_write_failure_close(&mut socket, &mut slot).await;
                            break;
                        }
                        if is_session_joined {
                            slot.delivered_session_joined = true;
                        }
                    }
                    None => {
                        let reason = slot
                            .room_close_rx
                            .as_mut()
                            .and_then(|rx| rx.try_recv().ok());
                        if let Some(reason) = reason {
                            close_evicted_room_socket(&mut socket, &mut slot, reason).await;
                        } else {
                            slot.room_rx = None;
                            slot.room_binding = None;
                            slot.room_close_rx = None;
                            slot.delivered_session_joined = false;
                        }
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
                    &local_sessions,
                    &mut slot,
                    dev_debug_enabled,
                )
                .await;

                for resp in outcome.direct_responses {
                    if let Some(reason) = outcome.close_after_error {
                        if reason == ConnectionCloseReason::SlowClient {
                            flush_undelivered_session_joined(
                                &mut socket,
                                &mut slot.room_rx,
                                &mut slot.delivered_session_joined,
                            )
                            .await;
                        }
                        slot.room_rx = None;
                        slot.room_close_rx = None;
                        slot.room_binding = None;
                        slot.delivered_session_joined = false;
                        slot.local_superseded_rx = None;
                        slot.local_binding = None;
                        let (code, close_reason, _) = room_close_spec(reason);
                        send_error_and_close(&mut socket, &resp, code, close_reason).await;
                        break 'ws_loop;
                    }
                    if send_json_with_timeout(&mut socket, &resp, WS_SEND_TIMEOUT)
                        .await
                        .is_err()
                    {
                        handle_write_failure_close(&mut socket, &mut slot).await;
                        break 'ws_loop;
                    }
                }
            }
        }
    }

    detach_room(
        &registry,
        &mut slot.room_binding,
        &mut slot.room_rx,
        &mut slot.room_close_rx,
        &mut slot.delivered_session_joined,
    )
    .await;
    detach_local_session(&local_sessions, &mut slot.local_binding).await;
}

struct WsFrameOutcome {
    direct_responses: Vec<ServerMessage>,
    close_after_error: Option<ConnectionCloseReason>,
}

fn resolve_room_frame_result(
    res: Result<(), LobbyError>,
    room_close_rx: &mut Option<oneshot::Receiver<ConnectionCloseReason>>,
) -> (Vec<ServerMessage>, Option<ConnectionCloseReason>) {
    match res {
        Ok(()) => (Vec::new(), None),
        Err(err) => {
            if let Some(reason) = room_close_rx.as_mut().and_then(|rx| rx.try_recv().ok()) {
                let (_, _, msg) = room_close_spec(reason);
                return (vec![msg], Some(reason));
            }
            match err {
                LobbyError::SessionSuperseded => {
                    let (_, _, msg) = room_close_spec(ConnectionCloseReason::Superseded);
                    (vec![msg], Some(ConnectionCloseReason::Superseded))
                }
                LobbyError::SlowClient => {
                    let (_, _, msg) = room_close_spec(ConnectionCloseReason::SlowClient);
                    (vec![msg], Some(ConnectionCloseReason::SlowClient))
                }
                other => (vec![lobby_ws_error(other)], None),
            }
        }
    }
}

const MSG_DEV_DEBUG_UNAVAILABLE: &str =
    "Dev fixtures are unavailable for this server or session.";
const MSG_CUSTOM_SCENARIO_UNAVAILABLE: &str =
    "Custom scenarios are unavailable for this server or session.";

fn take_pending_room_close(
    slot: &mut SocketSessionSlot,
) -> Option<(Vec<ServerMessage>, Option<ConnectionCloseReason>)> {
    let reason = slot
        .room_close_rx
        .as_mut()
        .and_then(|rx| rx.try_recv().ok())?;
    let (_, _, msg) = room_close_spec(reason);
    Some((vec![msg], Some(reason)))
}

async fn handle_local_game_launch(
    registry: &SharedRegistry,
    local_sessions: &SharedLocalSessions,
    slot: &mut SocketSessionSlot,
    params: NewGameParams,
    abandon_session_id: Option<&str>,
    abandon_session_token: Option<&str>,
    label: &str,
) -> (Vec<ServerMessage>, Option<ConnectionCloseReason>) {
    if let Some(close_outcome) = take_pending_room_close(slot) {
        return close_outcome;
    }
    if let Some(rx) = slot.local_superseded_rx.as_mut() {
        if matches!(rx.try_recv(), Ok(())) {
            slot.local_superseded_rx = None;
            slot.local_binding = None;
            return (
                vec![LocalSessionError::SessionSuperseded.to_server_error()],
                Some(ConnectionCloseReason::Superseded),
            );
        }
    }

    let abandon = match (
        slot.local_binding.is_none(),
        abandon_session_id,
        abandon_session_token,
    ) {
        (true, Some(session_id), Some(session_token)) => Some(AbandonTarget {
            session_id,
            session_token,
        }),
        _ => None,
    };

    let admission_res = {
        let mut guard = local_sessions.lock().await;
        if let Some(close_outcome) = take_pending_room_close(slot) {
            return close_outcome;
        }
        guard.can_admit(
            &slot.caller_key,
            slot.local_binding.as_ref(),
            abandon,
            Instant::now(),
        )
    };
    if let Err(err) = admission_res {
        let mut close_reason = None;
        if matches!(err, LocalSessionError::SessionSuperseded) {
            slot.local_superseded_rx = None;
            slot.local_binding = None;
            close_reason = Some(ConnectionCloseReason::Superseded);
        }
        return (vec![err.to_server_error()], close_reason);
    }

    match create_session_from_new_game(params) {
        Ok(s) => {
            let create_res = {
                let mut guard = local_sessions.lock().await;
                if let Some(close_outcome) = take_pending_room_close(slot) {
                    return close_outcome;
                }
                guard.create_session_for_owner(
                    s,
                    &slot.caller_key,
                    slot.local_binding.as_ref(),
                    abandon,
                    Instant::now(),
                )
            };
            match create_res {
                Ok((binding, session_token, superseded_rx, update)) => {
                    let session_id = binding.session_id.clone();
                    slot.local_binding = Some(binding);
                    slot.local_superseded_rx = Some(superseded_rx);
                    detach_room(
                        registry,
                        &mut slot.room_binding,
                        &mut slot.room_rx,
                        &mut slot.room_close_rx,
                        &mut slot.delivered_session_joined,
                    )
                    .await;
                    (
                        vec![
                            ServerMessage::LocalSessionCreated {
                                session_id,
                                session_token,
                            },
                            update,
                        ],
                        None,
                    )
                }
                Err(err) => {
                    let mut close_reason = None;
                    if matches!(err, LocalSessionError::SessionSuperseded) {
                        slot.local_superseded_rx = None;
                        slot.local_binding = None;
                        close_reason = Some(ConnectionCloseReason::Superseded);
                    }
                    (vec![err.to_server_error()], close_reason)
                }
            }
        }
        Err(err) => {
            let message = if matches!(err, LobbyError::DebugUnavailable(_)) {
                err.message()
            } else {
                format!("Invalid {label}: {}", err.message())
            };
            (vec![ServerMessage::error_with_code(message, err.code())], None)
        }
    }
}

async fn handle_ws_text_frame(
    text: &str,
    registry: &SharedRegistry,
    local_sessions: &SharedLocalSessions,
    slot: &mut SocketSessionSlot,
    dev_debug_enabled: bool,
) -> WsFrameOutcome {
    let client_msg: ClientMessage = match serde_json::from_str(text) {
        Ok(m) => m,
        Err(e) => {
            return WsFrameOutcome {
                direct_responses: vec![ServerMessage::error_with_code(
                    format!("Invalid JSON: {e}"),
                    ERR_INVALID_PAYLOAD,
                )],
                close_after_error: None,
            };
        }
    };

    let mut close_after_error = None;
    let direct_responses: Vec<ServerMessage> = match client_msg {
        ClientMessage::NewGame {
            hero,
            seed,
            scenario,
            launch_mode,
            scenario_id,
            players,
            enabled_expansions,
            day_night_sequence,
            balanced_development,
            just_fame_variant,
            random_cities,
            ambush_variant,
            random_tile_orientation,
            pursuit_variant,
            action_upgrades,
            rampage_variant,
            draft_at_start,
            interactive_combat_enabled,
            volkare_camp_tile,
            control_over_offers,
            city_level,
            starting_level,
            higher_level_influence_per_level,
            volkare_combat_level,
            volkare_race_level,
            variants,
            auction_heroes,
            player_count,
            friendly_variants,
            megapolis,
            custom_map,
            abandon_session_id,
            abandon_session_token,
        } => {
            let allow_raw_json = dev_debug_enabled && slot.room_binding.is_none();
            if let Some(s) = scenario.as_deref() {
                if !s.is_empty() && TrainingScenario::preset(s).is_none() && !allow_raw_json {
                    if let Some((direct_responses, close_after_error)) =
                        take_pending_room_close(slot)
                    {
                        return WsFrameOutcome {
                            direct_responses,
                            close_after_error,
                        };
                    }
                    return WsFrameOutcome {
                        direct_responses: vec![ServerMessage::error_with_code(
                            MSG_CUSTOM_SCENARIO_UNAVAILABLE,
                            ERR_DEBUG_UNAVAILABLE,
                        )],
                        close_after_error: None,
                    };
                }
            }
            let (msgs, close_reason) = handle_local_game_launch(
                registry,
                local_sessions,
                slot,
                NewGameParams {
                    hero,
                    seed,
                    scenario,
                    launch_mode,
                    scenario_id,
                    players,
                    enabled_expansions,
                    day_night_sequence,
                    balanced_development,
                    dev_debug_enabled: allow_raw_json,
                    just_fame_variant,
                    random_cities,
                    ambush_variant,
                    random_tile_orientation,
                    pursuit_variant,
                    action_upgrades,
                    rampage_variant,
                    draft_at_start,
                    interactive_combat_enabled,
                    volkare_camp_tile,
                    control_over_offers,
                    city_level,
                    starting_level,
                    higher_level_influence_per_level,
                    volkare_combat_level,
                    volkare_race_level,
                    variants,
                    auction_heroes,
                    player_count,
                    friendly_variants,
                    megapolis,
                    custom_map,
                },
                abandon_session_id.as_deref(),
                abandon_session_token.as_deref(),
                "new_game",
            )
            .await;
            close_after_error = close_reason;
            msgs
        }

        ClientMessage::DevLaunchFixture {
            hero,
            seed,
            scenario,
            launch_mode,
            scenario_id,
            players,
            enabled_expansions,
            day_night_sequence,
            balanced_development,
            abandon_session_id,
            abandon_session_token,
        } => {
            if !dev_debug_enabled || slot.local_binding.is_none() || slot.room_binding.is_some() {
                if let Some((direct_responses, close_after_error)) = take_pending_room_close(slot) {
                    return WsFrameOutcome {
                        direct_responses,
                        close_after_error,
                    };
                }
                return WsFrameOutcome {
                    direct_responses: vec![ServerMessage::error_with_code(
                        MSG_DEV_DEBUG_UNAVAILABLE,
                        ERR_DEBUG_UNAVAILABLE,
                    )],
                    close_after_error: None,
                };
            }
            let (msgs, close_reason) = handle_local_game_launch(
                registry,
                local_sessions,
                slot,
                NewGameParams {
                    hero,
                    seed,
                    scenario,
                    launch_mode,
                    scenario_id,
                    players,
                    enabled_expansions,
                    day_night_sequence,
                    balanced_development,
                    dev_debug_enabled: true,
                    just_fame_variant: None,
                    random_cities: None,
                    ambush_variant: None,
                    random_tile_orientation: None,
                    pursuit_variant: None,
                    action_upgrades: None,
                    rampage_variant: None,
                    draft_at_start: None,
                    interactive_combat_enabled: None,
                    volkare_camp_tile: None,
                    control_over_offers: None,
                    city_level: None,
                    starting_level: None,
                    higher_level_influence_per_level: None,
                    volkare_combat_level: None,
                    volkare_race_level: None,
                    variants: None,
                    auction_heroes: None,
                    player_count: None,
                    friendly_variants: None,
                    megapolis: None,
                    custom_map: None,
                },
                abandon_session_id.as_deref(),
                abandon_session_token.as_deref(),
                "dev_launch_fixture",
            )
            .await;
            close_after_error = close_reason;
            msgs
        }

        ClientMessage::ResumeLocalGame {
            session_id,
            session_token,
            last_epoch,
        } => {
            let resume_res = {
                let mut reg = local_sessions.lock().await;
                let res = reg.resume_session(
                    &session_id,
                    &session_token,
                    last_epoch,
                    Instant::now(),
                );
                if let Ok((ref new_binding, _, _)) = res {
                    if let Some(old_binding) = slot.local_binding.take() {
                        if old_binding.session_id != new_binding.session_id {
                            reg.detach_connection(&old_binding, Instant::now());
                        }
                    }
                }
                res
            };
            match resume_res {
                Ok((new_binding, new_superseded_rx, snapshot)) => {
                    detach_room(
                        registry,
                        &mut slot.room_binding,
                        &mut slot.room_rx,
                        &mut slot.room_close_rx,
                        &mut slot.delivered_session_joined,
                    )
                    .await;
                    slot.local_binding = Some(new_binding);
                    slot.local_superseded_rx = Some(new_superseded_rx);
                    vec![snapshot]
                }
                Err(err) => vec![err.to_server_error()],
            }
        }

        ClientMessage::CreateRoom {
            player_count,
            scenario_id,
            seed,
            hero_id,
            day_night_sequence,
            balanced_development,
            random_cities,
            ambush_variant,
            random_tile_orientation,
            pursuit_variant,
            action_upgrades,
            rampage_variant,
            draft_at_start,
            interactive_combat_enabled,
            volkare_camp_tile,
            city_level,
            starting_level,
            higher_level_influence_per_level,
            volkare_combat_level,
            volkare_race_level,
            variants,
            megapolis,
            randomize_teams,
            auction_heroes,
            friendly_variants,
            custom_map,
        } => {
            let res = attach_room_socket(registry, local_sessions, slot, |reg| {
                reg.create_room_with_options(CreateRoomOptions {
                    player_count,
                    scenario_id,
                    seed,
                    hero_id,
                    day_night_sequence,
                    balanced_development: balanced_development.unwrap_or(false),
                    city_level,
                    starting_level,
                    higher_level_influence_per_level,
                    volkare_combat_level,
                    volkare_race_level,
                    variants,
                    megapolis,
                    random_cities: random_cities.unwrap_or(false),
                    ambush_variant: ambush_variant.unwrap_or(false),
                    random_tile_orientation: random_tile_orientation.unwrap_or(false),
                    pursuit_variant: pursuit_variant.unwrap_or(false),
                    action_upgrades: action_upgrades.unwrap_or(false),
                    rampage_variant: rampage_variant.unwrap_or_default(),
                    draft_at_start: draft_at_start.unwrap_or(false),
                    interactive_combat_enabled: interactive_combat_enabled.unwrap_or(false),
                    volkare_camp_tile,
                    friendly_variants: friendly_variants.unwrap_or_default(),
                    randomize_teams: randomize_teams.unwrap_or(false),
                    auction_heroes: auction_heroes.unwrap_or(false),
                    custom_map,
                })
            })
            .await;
            let (msgs, close_reason) = resolve_room_frame_result(res, &mut slot.room_close_rx);
            close_after_error = close_reason;
            msgs
        }

        ClientMessage::JoinGame {
            game_id,
            session_token,
        } => {
            let res = attach_room_socket(registry, local_sessions, slot, |reg| {
                reg.join_or_rejoin_room(&game_id, session_token.as_deref())
                    .map(|(bootstrap, _)| bootstrap)
            })
            .await;
            let (msgs, close_reason) = resolve_room_frame_result(res, &mut slot.room_close_rx);
            close_after_error = close_reason;
            msgs
        }

        ClientMessage::SelectHero { hero_id } => match slot.room_binding.as_ref() {
            None => vec![ServerMessage::error_with_code(
                "Not in an online room. Create or join a room first.",
                ERR_NOT_IN_ROOM,
            )],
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
                let (msgs, close_reason) = resolve_room_frame_result(res, &mut slot.room_close_rx);
                close_after_error = close_reason;
                msgs
            }
        },

        ClientMessage::SelectTeam { team } => match slot.room_binding.as_ref() {
            None => vec![ServerMessage::error_with_code(
                "Not in an online room. Create or join a room first.",
                ERR_NOT_IN_ROOM,
            )],
            Some(binding) => {
                let res = {
                    let mut reg = registry.lock().await;
                    reg.select_team(
                        &binding.game_id,
                        &binding.player_id,
                        binding.conn_id,
                        team,
                    )
                };
                let (msgs, close_reason) = resolve_room_frame_result(res, &mut slot.room_close_rx);
                close_after_error = close_reason;
                msgs
            }
        },

        ClientMessage::Action { action, epoch } => {
            if let Some(binding) = slot.room_binding.as_ref() {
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
                let (msgs, close_reason) = resolve_room_frame_result(res, &mut slot.room_close_rx);
                close_after_error = close_reason;
                msgs
            } else {
                let msg = match slot.local_binding.as_ref() {
                    None => ServerMessage::error("No active game. Send new_game first."),
                    Some(binding) => {
                        let res = local_sessions.lock().await.apply_action(
                            binding,
                            &action,
                            epoch,
                            Instant::now(),
                        );
                        match res {
                            Ok(update) => update,
                            Err(err) => {
                                if matches!(err, LocalSessionError::SessionSuperseded) {
                                    close_after_error = Some(ConnectionCloseReason::Superseded);
                                }
                                err.to_server_error()
                            }
                        }
                    }
                };
                vec![msg]
            }
        }

        ClientMessage::Concede => {
            if let Some(binding) = slot.room_binding.as_ref() {
                let res = {
                    let mut reg = registry.lock().await;
                    reg.concede(&binding.game_id, &binding.player_id, binding.conn_id)
                };
                let (msgs, close_reason) = resolve_room_frame_result(res, &mut slot.room_close_rx);
                close_after_error = close_reason;
                msgs
            } else {
                let msg = match slot.local_binding.as_ref() {
                    None => ServerMessage::error("No active game. Send new_game first."),
                    Some(binding) => {
                        let res = local_sessions.lock().await.concede(binding, Instant::now());
                        match res {
                            Ok(update) => update,
                            Err(err) => {
                                if matches!(err, LocalSessionError::SessionSuperseded) {
                                    close_after_error = Some(ConnectionCloseReason::Superseded);
                                }
                                err.to_server_error()
                            }
                        }
                    }
                };
                vec![msg]
            }
        }

        ClientMessage::Ping => vec![ServerMessage::Pong],
    };

    WsFrameOutcome {
        direct_responses,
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

fn build_router(
    registry: SharedRegistry,
    local_sessions: SharedLocalSessions,
    prometheus_handle: Option<PrometheusHandle>,
    dev_debug_enabled: bool,
) -> Router {
    let app_state = AppState {
        registry,
        local_sessions,
        prometheus_handle,
        dev_debug_enabled,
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
    let host = std::env::var("HOST")
        .ok()
        .map(|h| h.trim().to_string())
        .filter(|h| !h.is_empty())
        .unwrap_or_else(|| "0.0.0.0".to_string());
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
    let local_sessions = Arc::new(Mutex::new(LocalSessionRegistry::new()));
    let prune_rooms = registry.clone();
    let prune_sessions = local_sessions.clone();
    tokio::spawn(async move {
        loop {
            tokio::time::sleep(ROOM_PRUNE_INTERVAL).await;
            prune_rooms.lock().await.prune_expired();
            prune_sessions.lock().await.prune_expired(Instant::now());
        }
    });
    let dev_debug_enabled = cfg!(any(debug_assertions, feature = "dev-debug"))
        && std::env::var("MK_DEV_DEBUG").as_deref() == Ok("1");
    let app = build_router(
        registry,
        local_sessions,
        Some(prometheus_handle),
        dev_debug_enabled,
    );

    let addr = if host.contains(':') && !host.starts_with('[') {
        format!("[{host}]:{port}")
    } else {
        format!("{host}:{port}")
    };

    let listener = tokio::net::TcpListener::bind(&addr)
        .await
        .unwrap_or_else(|e| {
            eprintln!("Failed to bind to {addr}: {e}");
            if port != 0 {
                eprintln!("Hint: kill the old process with `lsof -ti:{port} | xargs kill`");
            }
            std::process::exit(1);
        });
    let local_addr = listener.local_addr().expect("failed to get local address");
    println!("mk-server listening on {local_addr}");
    if let Err(e) = std::io::stdout().flush() {
        eprintln!("Failed to flush stdout: {e}");
    }
    axum::serve(
        listener,
        app.into_make_service_with_connect_info::<SocketAddr>(),
    )
    .await
    .unwrap();
}

#[cfg(test)]
mod tests {
    mod druidic_paths_ws;
    mod ws_contract_fixture;

    use super::*;
    use crate::protocol::PROTOCOL_VERSION_QUERY_PARAM;
    use crate::lobby::{
        make_player_state_update, resolve_seed, ManualClock, RoomLifecycleConfig,
        CONNECTION_QUEUE_CAPACITY,
    };
    use crate::local_sessions::GameSession;
    use crate::protocol::{
        LaunchMode, LobbySlot, LobbyState, LobbyStatus, NewGamePlayer, DEFAULT_PLAYER_ID,
        ERR_ACTION_NOT_LEGAL, ERR_GAME_ALREADY_STARTED, ERR_GAME_FULL, ERR_GAME_NOT_FOUND,
        ERR_INVALID_PLAYER_COUNT, ERR_INVALID_SCENARIO, ERR_INVALID_SESSION,
        ERR_LOCAL_SESSION_NOT_FOUND, ERR_SERVER_AT_CAPACITY, ERR_STALE_EPOCH,
    };
    use mk_data::cards::{
        CARD_BANNER_OF_PROTECTION, CARD_BLOOD_RAGE, CARD_BOOK_OF_WISDOM, CARD_CRYSTALLIZE,
        CARD_FIREBALL, CARD_FIRE_BOLT, CARD_FLAME_WALL, CARD_MARCH, CARD_RAGE, CARD_TRAINING,
        CARD_WOUND,
    };
    use mk_data::enemies::ENEMY_PROWLERS;
    use mk_data::enemy_piles::format_enemy_token_id;
    use mk_data::scenarios::{
        SCENARIO_BLITZ_CONQUEST_2P, SCENARIO_BLITZ_CONQUEST_3P, SCENARIO_FULL_CONQUEST_2P,
        SCENARIO_FULL_CONQUEST_3P,
    };
    use mk_data::skills::SKILL_BRAEVALAR_NATURES_VENGEANCE;
    use mk_data::tactics::{TACTIC_EARLY_BIRD, TACTIC_MANA_SEARCH, TACTIC_RETHINK};
    use mk_engine::action_pipeline::CheckedApplyError;
    use mk_types::enums::{Hero, RoundPhase};
    use mk_types::ids::{PlayerId, TacticId};
    use mk_types::legal_action::LegalAction;
    use mk_types::scoring::ExpansionId;
    use std::time::Duration;

    const TEST_PLAYER_1: &str = "player_1";
    const TEST_PLAYER_2: &str = "player_2";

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
        let session = create_session_from_new_game(NewGameParams {
            hero: Some(Hero::Arythea),
            seed: Some(42),
            launch_mode: Some(LaunchMode::Solo),
            scenario_id: Some(mk_data::scenarios::SCENARIO_SOLO_CONQUEST.to_string()),
            ..Default::default()
        })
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
        let session = create_session_from_new_game(NewGameParams {
            hero: Some(Hero::Arythea),
            seed: Some(42),
            ..Default::default()
        })
        .unwrap();

        assert_eq!(
            session.state.scenario_id.as_str(),
            mk_data::scenarios::SCENARIO_FIRST_RECONNAISSANCE
        );
    }

    #[test]
    fn solo_rejects_multiplayer_scenario() {
        let result = create_session_from_new_game(NewGameParams {
            hero: Some(Hero::Arythea),
            seed: Some(42),
            launch_mode: Some(LaunchMode::Solo),
            scenario_id: Some(SCENARIO_FULL_CONQUEST_2P.to_string()),
            ..Default::default()
        });

        assert!(result.unwrap_err().message().contains("requires 2-2 players"));
    }

    #[test]
    fn solo_rejects_unknown_scenario() {
        let result = create_session_from_new_game(NewGameParams {
            hero: Some(Hero::Arythea),
            seed: Some(42),
            launch_mode: Some(LaunchMode::Solo),
            scenario_id: Some("unknown".to_string()),
            ..Default::default()
        });

        assert!(result.unwrap_err().message().contains("Unknown scenarioId"));
    }

    #[test]
    fn hotseat_rejects_unknown_scenario() {
        let result = create_session_from_new_game(NewGameParams {
            seed: Some(42),
            launch_mode: Some(LaunchMode::Hotseat),
            scenario_id: Some("unknown".to_string()),
            players: Some(vec![
                NewGamePlayer {
                    player_id: DEFAULT_PLAYER_ID.to_string(),
                    hero: Hero::Arythea,
                    team: None,
                },
                NewGamePlayer {
                    player_id: TEST_PLAYER_1.to_string(),
                    hero: Hero::Tovak,
                    team: None,
                },
            ]),
            ..Default::default()
        });

        assert!(result.unwrap_err().message().contains("Unknown scenarioId"));
    }

    #[test]
    fn hotseat_rejects_wrong_player_count_for_scenario() {
        let result = create_session_from_new_game(NewGameParams {
            seed: Some(42),
            launch_mode: Some(LaunchMode::Hotseat),
            scenario_id: Some(SCENARIO_FULL_CONQUEST_3P.to_string()),
            players: Some(vec![
                NewGamePlayer {
                    player_id: DEFAULT_PLAYER_ID.to_string(),
                    hero: Hero::Arythea,
                    team: None,
                },
                NewGamePlayer {
                    player_id: TEST_PLAYER_1.to_string(),
                    hero: Hero::Tovak,
                    team: None,
                },
            ]),
            ..Default::default()
        });

        assert!(result.unwrap_err().message().contains("requires 3-3 players"));
    }

    #[test]
    fn hotseat_creates_full_conquest_2p_session() {
        let session = create_session_from_new_game(NewGameParams {
            seed: Some(42),
            launch_mode: Some(LaunchMode::Hotseat),
            scenario_id: Some(SCENARIO_FULL_CONQUEST_2P.to_string()),
            players: Some(vec![
                NewGamePlayer {
                    player_id: DEFAULT_PLAYER_ID.to_string(),
                    hero: Hero::Arythea,
                    team: None,
                },
                NewGamePlayer {
                    player_id: TEST_PLAYER_1.to_string(),
                    hero: Hero::Tovak,
                    team: None,
                },
            ]),
            ..Default::default()
        })
        .unwrap();

        assert_eq!(session.state.players.len(), 2);
        assert_eq!(session.state.scenario_config.total_rounds, 6);
        assert!(session.state.dummy_player.is_none());
    }

    #[test]
    fn hotseat_creates_blitz_conquest_2p_session() {
        let session = create_session_from_new_game(NewGameParams {
            seed: Some(42),
            launch_mode: Some(LaunchMode::Hotseat),
            scenario_id: Some(SCENARIO_BLITZ_CONQUEST_2P.to_string()),
            players: Some(vec![
                NewGamePlayer {
                    player_id: DEFAULT_PLAYER_ID.to_string(),
                    hero: Hero::Arythea,
                    team: None,
                },
                NewGamePlayer {
                    player_id: TEST_PLAYER_1.to_string(),
                    hero: Hero::Tovak,
                    team: None,
                },
            ]),
            ..Default::default()
        })
        .unwrap();

        assert_eq!(session.state.players.len(), 2);
        assert_eq!(session.state.scenario_config.total_rounds, 4);
        assert!(session.state.dummy_player.is_none());
    }

    #[test]
    fn lost_relic_hotseat_hands_off_starting_rewards_then_tactics() {
        let mut session = create_session_from_new_game(NewGameParams {
            seed: Some(42),
            launch_mode: Some(LaunchMode::Hotseat),
            scenario_id: Some(mk_data::scenarios::SCENARIO_LOST_RELIC_COMPETITIVE_2P.to_owned()),
            players: Some(vec![
                NewGamePlayer {
                    player_id: DEFAULT_PLAYER_ID.to_owned(),
                    hero: Hero::Braevalar,
                    team: None,
                },
                NewGamePlayer {
                    player_id: TEST_PLAYER_1.to_owned(),
                    hero: Hero::Tovak,
                    team: None,
                },
            ]),
            ..Default::default()
        })
        .unwrap();
        for (step, seat) in [0, 0, 1, 1, 1].into_iter().enumerate() {
            assert_eq!(session.view_player_idx(), seat);
            let ServerMessage::StateUpdate {
                legal_actions,
                epoch,
                state,
                ..
            } = session.make_update()
            else {
                panic!("expected hotseat update")
            };
            assert_eq!(state.current_player_id, state.players[seat].id);
            assert!(state.players[1 - seat].hand.is_empty());
            let choice = legal_actions
                .iter()
                .find(|a| match step {
                    0 | 2 => matches!(
                        a,
                        LegalAction::ChooseLevelUpSkill {
                            from_common_pool: false,
                            ..
                        }
                    ),
                    1 | 3 => matches!(a, LegalAction::ChooseLevelUpAdvancedAction { .. }),
                    _ => matches!(a, LegalAction::SelectTactic { .. }),
                })
                .unwrap();
            session.apply_action(choice, epoch).unwrap();
        }
        assert_eq!(session.view_player_idx(), 0);
    }

    #[test]
    fn hotseat_updates_use_current_tactic_selector() {
        let mut session = create_session_from_new_game(NewGameParams {
            seed: Some(42),
            launch_mode: Some(LaunchMode::Hotseat),
            scenario_id: Some(SCENARIO_FULL_CONQUEST_2P.to_string()),
            players: Some(vec![
                NewGamePlayer {
                    player_id: DEFAULT_PLAYER_ID.to_string(),
                    hero: Hero::Arythea,
                    team: None,
                },
                NewGamePlayer {
                    player_id: TEST_PLAYER_1.to_string(),
                    hero: Hero::Tovak,
                    team: None,
                },
            ]),
            ..Default::default()
        })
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
                            if tactic_id.as_str() == TACTIC_EARLY_BIRD
                    )
                }));
                epoch
            }
            _ => panic!("expected state update"),
        };

        session
            .apply_action(
                &LegalAction::SelectTactic {
                    tactic_id: TacticId::from(TACTIC_EARLY_BIRD),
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
        use mk_data::cards::{CARD_ARYTHEA_MANA_PULL, CARD_MANA_DRAW};

        let err = create_session_from_new_game(NewGameParams {
            hero: Some(Hero::Wolfhawk),
            seed: Some(42),
            launch_mode: Some(LaunchMode::Solo),
            ..Default::default()
        })
        .unwrap_err();
        assert!(err.message().contains("LostLegion"));

        let ok = create_session_from_new_game(NewGameParams {
            hero: Some(Hero::Wolfhawk),
            seed: Some(42),
            launch_mode: Some(LaunchMode::Solo),
            enabled_expansions: Some(vec![ExpansionId::LostLegion]),
            ..Default::default()
        })
        .unwrap();
        assert_eq!(ok.state.players[0].hero, Hero::Wolfhawk);

        let base_arythea = create_session_from_new_game(NewGameParams {
            hero: Some(Hero::Arythea),
            seed: Some(42),
            launch_mode: Some(LaunchMode::Solo),
            ..Default::default()
        })
        .unwrap();
        assert!(base_arythea.state.players[0]
            .hand
            .iter()
            .chain(base_arythea.state.players[0].deck.iter())
            .any(|c| c.as_str() == CARD_MANA_DRAW));
        assert!(!base_arythea.state.players[0]
            .hand
            .iter()
            .chain(base_arythea.state.players[0].deck.iter())
            .any(|c| c.as_str() == CARD_ARYTHEA_MANA_PULL));

        let ll_arythea = create_session_from_new_game(NewGameParams {
            hero: Some(Hero::Arythea),
            seed: Some(42),
            launch_mode: Some(LaunchMode::Solo),
            enabled_expansions: Some(vec![ExpansionId::LostLegion]),
            ..Default::default()
        })
        .unwrap();
        assert!(ll_arythea.state.players[0]
            .hand
            .iter()
            .chain(ll_arythea.state.players[0].deck.iter())
            .any(|c| c.as_str() == CARD_ARYTHEA_MANA_PULL));
        assert!(!ll_arythea.state.players[0]
            .hand
            .iter()
            .chain(ll_arythea.state.players[0].deck.iter())
            .any(|c| c.as_str() == CARD_MANA_DRAW));
    }

    #[test]
    fn hotseat_new_game_validates_hero_expansion() {
        let err = create_session_from_new_game(NewGameParams {
            seed: Some(42),
            launch_mode: Some(LaunchMode::Hotseat),
            scenario_id: Some(SCENARIO_FULL_CONQUEST_2P.to_string()),
            players: Some(vec![
                NewGamePlayer {
                    player_id: DEFAULT_PLAYER_ID.to_string(),
                    hero: Hero::Arythea,
                    team: None,
                },
                NewGamePlayer {
                    player_id: TEST_PLAYER_1.to_string(),
                    hero: Hero::Krang,
                    team: None,
                },
            ]),
            ..Default::default()
        })
        .unwrap_err();
        assert!(err.message().contains("Krang"));

        let ok = create_session_from_new_game(NewGameParams {
            seed: Some(42),
            launch_mode: Some(LaunchMode::Hotseat),
            scenario_id: Some(SCENARIO_FULL_CONQUEST_2P.to_string()),
            players: Some(vec![
                NewGamePlayer {
                    player_id: DEFAULT_PLAYER_ID.to_string(),
                    hero: Hero::Arythea,
                    team: None,
                },
                NewGamePlayer {
                    player_id: TEST_PLAYER_1.to_string(),
                    hero: Hero::Krang,
                    team: None,
                },
            ]),
            enabled_expansions: Some(vec![ExpansionId::Krang]),
            ..Default::default()
        })
        .unwrap();
        assert_eq!(ok.state.players[1].hero, Hero::Krang);
    }

    #[test]
    fn solo_drill_propagates_enabled_expansions() {
        let err = create_session_from_new_game(NewGameParams {
            hero: Some(Hero::Wolfhawk),
            seed: Some(42),
            scenario: Some("exploration".to_string()),
            launch_mode: Some(LaunchMode::Solo),
            ..Default::default()
        })
        .unwrap_err();
        assert!(err.message().contains("LostLegion"));

        let ok = create_session_from_new_game(NewGameParams {
            hero: Some(Hero::Wolfhawk),
            seed: Some(42),
            scenario: Some("exploration".to_string()),
            launch_mode: Some(LaunchMode::Solo),
            enabled_expansions: Some(vec![ExpansionId::LostLegion]),
            ..Default::default()
        })
        .unwrap();
        assert_eq!(ok.state.players[0].hero, Hero::Wolfhawk);
        assert_eq!(
            ok.state.scenario_config.enabled_expansions,
            vec![ExpansionId::LostLegion]
        );
    }

    #[test]
    fn new_game_deserializes_and_propagates_just_fame_variant() {
        // 1. Omitted -> None, null -> None, true -> Some(true), false -> Some(false)
        let omitted: ClientMessage =
            serde_json::from_str(r#"{"type":"new_game","hero":"arythea"}"#).unwrap();
        assert!(matches!(
            omitted,
            ClientMessage::NewGame {
                just_fame_variant: None,
                ..
            }
        ));
        let explicit_null: ClientMessage =
            serde_json::from_str(r#"{"type":"new_game","hero":"arythea","justFameVariant":null}"#)
                .unwrap();
        assert!(matches!(
            explicit_null,
            ClientMessage::NewGame {
                just_fame_variant: None,
                ..
            }
        ));
        let enabled: ClientMessage =
            serde_json::from_str(r#"{"type":"new_game","hero":"arythea","justFameVariant":true}"#)
                .unwrap();
        assert!(matches!(
            enabled,
            ClientMessage::NewGame {
                just_fame_variant: Some(true),
                ..
            }
        ));

        // 2. Solo scenario skips faction token piles when SoT + justFameVariant = true
        let solo = create_session_from_new_game(NewGameParams {
            hero: Some(Hero::Arythea),
            seed: Some(42),
            scenario_id: Some(mk_data::scenarios::SCENARIO_SOLO_CONQUEST.to_string()),
            launch_mode: Some(LaunchMode::Solo),
            enabled_expansions: Some(vec![ExpansionId::ShadesOfTezla]),
            just_fame_variant: Some(true),
            ..Default::default()
        })
        .unwrap();
        assert!(solo.state.scenario_config.just_fame_variant);
        assert!(solo.state.faction_tokens.elementalist_draw.is_empty());
        assert!(solo.state.faction_tokens.dark_crusaders_draw.is_empty());

        // 3. Solo drill skips faction token piles before setup
        let drill = create_session_from_new_game(NewGameParams {
            hero: Some(Hero::Arythea),
            seed: Some(42),
            scenario: Some("exploration".to_string()),
            launch_mode: Some(LaunchMode::Solo),
            enabled_expansions: Some(vec![ExpansionId::ShadesOfTezla]),
            just_fame_variant: Some(true),
            ..Default::default()
        })
        .unwrap();
        assert!(drill.state.scenario_config.just_fame_variant);
        assert!(drill.state.faction_tokens.elementalist_draw.is_empty());
        assert!(drill.state.faction_tokens.dark_crusaders_draw.is_empty());

        // 4. Hotseat propagates just_fame_variant and leaves piles empty
        let hotseat = create_session_from_new_game(NewGameParams {
            seed: Some(42),
            launch_mode: Some(LaunchMode::Hotseat),
            scenario_id: Some(SCENARIO_FULL_CONQUEST_2P.to_string()),
            players: Some(vec![
                NewGamePlayer {
                    player_id: DEFAULT_PLAYER_ID.to_string(),
                    hero: Hero::Arythea,
                    team: None,
                },
                NewGamePlayer {
                    player_id: TEST_PLAYER_1.to_string(),
                    hero: Hero::Tovak,
                    team: None,
                },
            ]),
            enabled_expansions: Some(vec![ExpansionId::ShadesOfTezla]),
            just_fame_variant: Some(true),
            ..Default::default()
        })
        .unwrap();
        assert!(hotseat.state.scenario_config.just_fame_variant);
        assert!(hotseat.state.faction_tokens.elementalist_draw.is_empty());
        assert!(hotseat.state.faction_tokens.dark_crusaders_draw.is_empty());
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
                day_night_sequence,
                balanced_development,
                random_cities,
                ambush_variant,
                random_tile_orientation,
                pursuit_variant,
                action_upgrades,
                rampage_variant,
                draft_at_start,
                interactive_combat_enabled,
                volkare_camp_tile,
                city_level,
                starting_level,
                higher_level_influence_per_level,
                volkare_combat_level,
                volkare_race_level,
                variants,
                megapolis,
                randomize_teams,
                auction_heroes,
                friendly_variants,
                custom_map,
            } => {
                assert_eq!(player_count, 3);
                assert_eq!(scenario_id.as_deref(), Some(SCENARIO_BLITZ_CONQUEST_3P));
                assert_eq!(seed, Some(77));
                assert_eq!(hero_id, Some(Hero::Goldyx));
                assert!(day_night_sequence.is_none());
                assert!(balanced_development.is_none());
                assert!(random_cities.is_none());
                assert!(ambush_variant.is_none());
                assert!(random_tile_orientation.is_none());
                assert!(pursuit_variant.is_none());
                assert!(action_upgrades.is_none());
                assert!(rampage_variant.is_none());
                assert!(draft_at_start.is_none());
                assert!(interactive_combat_enabled.is_none());
                assert!(volkare_camp_tile.is_none());
                assert!(city_level.is_none());
                assert!(starting_level.is_none());
                assert!(higher_level_influence_per_level.is_none());
                assert!(volkare_combat_level.is_none());
                assert!(volkare_race_level.is_none());
                assert!(variants.is_none());
                assert!(megapolis.is_none());
                assert!(randomize_teams.is_none());
                assert!(auction_heroes.is_none());
                assert!(friendly_variants.is_none());
                assert!(custom_map.is_none());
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
                    team: None,
                    team_confirmed: None,
                    ready: true,
                },
                LobbySlot {
                    player_id: None,
                    hero_id: None,
                    team: None,
                    team_confirmed: None,
                    ready: false,
                },
            ],
            day_night_sequence: None,
            balanced_development: false,
            random_cities: false,
            ambush_variant: false,
            random_tile_orientation: false,
            pursuit_variant: false,
            action_upgrades: false,
            rampage_variant: mk_types::enums::RampageVariant::None,
            draft_at_start: false,
            interactive_combat_enabled: false,
            volkare_camp_tile: None,
            city_level: None,
            starting_level: None,
            higher_level_influence_per_level: None,
            volkare_combat_level: None,
            volkare_race_level: None,
            variants: None,
            megapolis: None,
            enabled_expansions: Vec::new(),
            auction_heroes: false,
            friendly_variants: None,
            custom_map: None,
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
        let local_sessions = Arc::new(Mutex::new(LocalSessionRegistry::new()));
        let app = build_router(registry.clone(), local_sessions.clone(), None, false);

        // Invalid playerCount -> 400 Bad Request
        let bad_resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri("/games")
                    .header(header::CONTENT_TYPE, "application/json")
                    .header(PROTOCOL_VERSION_HEADER, PROTOCOL_VERSION.to_string())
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
                    .header(PROTOCOL_VERSION_HEADER, PROTOCOL_VERSION.to_string())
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
                    .header(PROTOCOL_VERSION_HEADER, PROTOCOL_VERSION.to_string())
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
                    .header(PROTOCOL_VERSION_HEADER, PROTOCOL_VERSION.to_string())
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
                    .header(PROTOCOL_VERSION_HEADER, PROTOCOL_VERSION.to_string())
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
                    .header(PROTOCOL_VERSION_HEADER, PROTOCOL_VERSION.to_string())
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
                    .header(PROTOCOL_VERSION_HEADER, PROTOCOL_VERSION.to_string())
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
                    .header(PROTOCOL_VERSION_HEADER, PROTOCOL_VERSION.to_string())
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
                    .header(PROTOCOL_VERSION_HEADER, PROTOCOL_VERSION.to_string())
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
            let (c1, _close_rx1) = reg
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
                    .header(PROTOCOL_VERSION_HEADER, PROTOCOL_VERSION.to_string())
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
                    .header(PROTOCOL_VERSION_HEADER, PROTOCOL_VERSION.to_string())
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
                team: None,
            },
            NewGamePlayer {
                player_id: "player_1".to_string(),
                hero: Hero::Tovak,
                team: None,
            },
        ];
        let session = GameSession::new_hotseat(
            42,
            SCENARIO_FULL_CONQUEST_2P,
            &players,
            &[],
            mk_types::enums::DayNightSequence::Standard,
            None,
            false,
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
                team: None,
            },
            NewGamePlayer {
                player_id: "player_1".to_string(),
                hero: Hero::Tovak,
                team: None,
            },
        ];
        let mut session = GameSession::new_hotseat(
            42,
            SCENARIO_FULL_CONQUEST_2P,
            &players,
            &[],
            mk_types::enums::DayNightSequence::Standard,
            None,
            false,
        )
        .unwrap();
        session.state.round_phase = RoundPhase::PlayerTurns;
        session.state.current_player_index = 0;
        session.state.pending_cooperative_assault =
            Some(mk_types::state::CooperativeAssaultProposal {
                target: Default::default(),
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
    ) -> Result<serde_json::Value, CheckedApplyError> {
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
            mk_types::enums::DayNightSequence::Standard,
            false,
        )
        .unwrap();
        session.state.round_phase = RoundPhase::PlayerTurns;
        session.state.players[0].selected_tactic =
            Some(mk_types::ids::TacticId::from(TACTIC_EARLY_BIRD));
        session.state.players[0].hand = vec![
            mk_types::ids::CardId::from(CARD_WOUND),
            mk_types::ids::CardId::from(CARD_MARCH),
        ];
        session.state.players[0].removed_cards =
            vec![mk_types::ids::CardId::from(CARD_BANNER_OF_PROTECTION)];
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
                .any(|c| c.as_str() == CARD_BANNER_OF_PROTECTION),
            "Banner of Protection should be destroyed when remove_all is true"
        );

        // Stale epoch with the old keep action must be rejected without mutating state
        let stale_err = apply_wire_action_json(&mut session, &keep_action, epoch).unwrap_err();
        assert_eq!(
            stale_err,
            CheckedApplyError::StaleActionSet {
                expected: epoch + 1,
                got: epoch,
            }
        );

        // Sending ResolveBannerProtection at current epoch when no pending is active is rejected
        let illegal_err =
            apply_wire_action_json(&mut session, &keep_action, epoch + 1).unwrap_err();
        assert_eq!(illegal_err, CheckedApplyError::ActionNotLegal);

        // Keep path (`remove_all: false`): keeps wounds; Banner of Protection was already destroyed at cast time
        let mut keep_session = GameSession::new_solo_scenario(
            42,
            Hero::Arythea,
            mk_data::scenarios::SCENARIO_FIRST_RECONNAISSANCE,
            &[],
            mk_types::enums::DayNightSequence::Standard,
            false,
        )
        .unwrap();
        keep_session.state.round_phase = RoundPhase::PlayerTurns;
        keep_session.state.players[0].selected_tactic =
            Some(mk_types::ids::TacticId::from(TACTIC_EARLY_BIRD));
        keep_session.state.players[0].hand = vec![
            mk_types::ids::CardId::from(CARD_WOUND),
            mk_types::ids::CardId::from(CARD_MARCH),
        ];
        keep_session.state.players[0].removed_cards =
            vec![mk_types::ids::CardId::from(CARD_BANNER_OF_PROTECTION)];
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
            keep_session.state.players[0]
                .removed_cards
                .iter()
                .any(|c| c.as_str() == CARD_BANNER_OF_PROTECTION),
            "Banner of Protection stays in removed_cards (destroyed at cast time) when remove_all is false"
        );
        let kept_wounds = keep_session.state.players[0]
            .hand
            .iter()
            .chain(keep_session.state.players[0].discard.iter())
            .filter(|c| c.as_str() == CARD_WOUND)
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
            mk_types::enums::DayNightSequence::Standard,
            false,
        )
        .unwrap();
        session.state.round_phase = RoundPhase::PlayerTurns;
        session.state.players[0].selected_tactic =
            Some(mk_types::ids::TacticId::from(TACTIC_EARLY_BIRD));
        session.state.players[0].hand = vec![
            mk_types::ids::CardId::from(CARD_WOUND),
            mk_types::ids::CardId::from(CARD_RAGE),
            mk_types::ids::CardId::from(CARD_MARCH),
        ];
        session.state.offers.advanced_actions = vec![
            mk_types::ids::CardId::from(CARD_BLOOD_RAGE),
            mk_types::ids::CardId::from(CARD_FIRE_BOLT),
        ];
        session.state.players[0].pending.active = Some(mk_types::pending::ActivePending::Training(
            mk_types::pending::PendingTraining {
                source_card_id: mk_types::ids::CardId::from(CARD_TRAINING),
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
            serde_json::json!([CARD_BLOOD_RAGE, CARD_FIRE_BOLT])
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
            .any(|c| c.as_str() == CARD_RAGE));
        assert!(session.state.players[0]
            .discard
            .iter()
            .any(|c| c.as_str() == CARD_BLOOD_RAGE));
    }

    #[test]
    fn issue_1242_book_of_wisdom_two_phase_live_wire() {
        let mut session = GameSession::new_solo_scenario(
            42,
            Hero::Arythea,
            mk_data::scenarios::SCENARIO_FIRST_RECONNAISSANCE,
            &[],
            mk_types::enums::DayNightSequence::Standard,
            false,
        )
        .unwrap();
        session.state.round_phase = RoundPhase::PlayerTurns;
        session.state.players[0].selected_tactic =
            Some(mk_types::ids::TacticId::from(TACTIC_EARLY_BIRD));
        session.state.players[0].hand = vec![
            mk_types::ids::CardId::from(CARD_WOUND),
            mk_types::ids::CardId::from(CARD_BOOK_OF_WISDOM),
            mk_types::ids::CardId::from(CARD_RAGE),
        ];
        session.state.offers.spells = vec![
            mk_types::ids::CardId::from(CARD_FIREBALL),
            mk_types::ids::CardId::from(CARD_FLAME_WALL),
        ];
        session.state.players[0].pending.active =
            Some(mk_types::pending::ActivePending::BookOfWisdom(
                mk_types::pending::PendingBookOfWisdom {
                    source_card_id: mk_types::ids::CardId::from(CARD_BOOK_OF_WISDOM),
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
            serde_json::json!([CARD_FIREBALL, CARD_FLAME_WALL])
        );
        let pick_spell_1 = snap2["legal_actions"]
            .as_array()
            .unwrap()
            .iter()
            .find(|a| a["ResolveBookOfWisdom"]["selection_index"] == 1)
            .expect("must offer spell index 1")
            .clone();

        let deck_top_before = session.state.players[0].deck.first().cloned();
        let snap3 = apply_wire_action_json(&mut session, &pick_spell_1, epoch2).unwrap();
        assert_eq!(snap3["epoch"].as_u64().unwrap(), epoch2 + 1);
        assert!(session.state.players[0].pending.active.is_none());
        assert!(session.state.players[0]
            .hand
            .contains(&mk_types::ids::CardId::from(CARD_FLAME_WALL)));
        assert_eq!(
            session.state.players[0].deck.first().cloned(),
            deck_top_before
        );
        assert!(session.state.players[0].crystals.red >= 1);
    }

    #[test]
    fn issue_1328_tome_and_circlet_owner_visible_wire_and_opponent_redaction() {
        use mk_data::cards::{
            CARD_CHARM, CARD_CIRCLET_OF_PROFICIENCY, CARD_RESTORATION, CARD_SWIFTNESS,
            CARD_TOME_OF_ALL_SPELLS, CARD_WINGS_OF_WIND, CARD_WOUND,
        };
        use mk_data::skills::{
            SKILL_ARYTHEA_DARK_NEGOTIATION, SKILL_ARYTHEA_DARK_PATHS,
            SKILL_GOLDYX_RED_CRYSTAL_CRAFT, SKILL_NOROWAS_BONDS_OF_LOYALTY,
        };

        // 1. Tome of All Spells two-phase live wire
        let mut session = GameSession::new_solo_scenario(
            42,
            Hero::Arythea,
            mk_data::scenarios::SCENARIO_FIRST_RECONNAISSANCE,
            &[],
            mk_types::enums::DayNightSequence::Standard,
            false,
        )
        .unwrap();
        session.state.round_phase = RoundPhase::PlayerTurns;
        session.state.players[0].selected_tactic =
            Some(mk_types::ids::TacticId::from(mk_data::tactics::TACTIC_EARLY_BIRD));
        session.state.players[0].hand = vec![
            mk_types::ids::CardId::from(CARD_TOME_OF_ALL_SPELLS),
            mk_types::ids::CardId::from(CARD_WOUND),
            mk_types::ids::CardId::from(CARD_WINGS_OF_WIND),
            mk_types::ids::CardId::from(CARD_SWIFTNESS),
        ];
        session.state.offers.spells = vec![
            mk_types::ids::CardId::from(CARD_RESTORATION),
            mk_types::ids::CardId::from(CARD_WINGS_OF_WIND),
            mk_types::ids::CardId::from(CARD_CHARM),
        ];

        let snap0 = serde_json::to_value(session.make_update()).unwrap();
        let epoch0 = snap0["epoch"].as_u64().unwrap();
        let play_tome = snap0["legal_actions"]
            .as_array()
            .unwrap()
            .iter()
            .find(|a| a["PlayCardBasic"]["card_id"] == CARD_TOME_OF_ALL_SPELLS)
            .expect("must offer PlayCardBasic for Tome")
            .clone();

        let snap1 = apply_wire_action_json(&mut session, &play_tome, epoch0).unwrap();
        let epoch1 = snap1["epoch"].as_u64().unwrap();
        let pending1 = &snap1["state"]["players"][0]["pending"];
        assert_eq!(pending1["kind"], "tome_of_all_spells");
        assert_eq!(
            pending1["phase"],
            mk_engine::client_state::PENDING_PHASE_SELECT_CARD
        );
        assert_eq!(
            pending1["cardIds"],
            serde_json::json!([CARD_WOUND, CARD_WINGS_OF_WIND, CARD_SWIFTNESS])
        );
        assert_eq!(
            pending1["options"],
            serde_json::json!(["Discard Wound", "Discard Wings of Wind", "Discard Swiftness"])
        );
        assert!(pending1.get("skillIds").is_none());

        let opponent_view1 = serde_json::to_value(mk_engine::client_state::to_client_state(
            &session.state,
            &mk_types::ids::PlayerId::from("other_player"),
        ))
        .unwrap();
        let opp_pending1 = &opponent_view1["players"][0]["pending"];
        assert_eq!(opp_pending1["kind"], "tome_of_all_spells");
        assert_eq!(opp_pending1["label"], "Tome of All Spells");
        assert_eq!(opp_pending1["options"], serde_json::json!([]));
        assert!(opp_pending1.get("cardIds").is_none());
        assert!(opp_pending1.get("phase").is_none());

        let pick_swiftness = snap1["legal_actions"]
            .as_array()
            .unwrap()
            .iter()
            .find(|a| a["ResolveTomeOfAllSpells"]["selection_index"] == 2)
            .expect("must offer Swiftness at sparse hand index 2")
            .clone();
        let snap2 = apply_wire_action_json(&mut session, &pick_swiftness, epoch1).unwrap();
        let epoch2 = snap2["epoch"].as_u64().unwrap();
        let pending2 = &snap2["state"]["players"][0]["pending"];
        assert_eq!(
            pending2["phase"],
            mk_engine::client_state::PENDING_PHASE_SELECT_SPELL
        );
        assert_eq!(
            pending2["cardIds"],
            serde_json::json!([CARD_WINGS_OF_WIND, CARD_CHARM])
        );
        assert_eq!(
            pending2["options"],
            serde_json::json!(["Cast Wings of Wind", "Cast Charm"])
        );

        let pick_charm = snap2["legal_actions"]
            .as_array()
            .unwrap()
            .iter()
            .find(|a| a["ResolveTomeOfAllSpells"]["selection_index"] == 1)
            .expect("must offer Charm at index 1")
            .clone();
        let snap3 = apply_wire_action_json(&mut session, &pick_charm, epoch2).unwrap();
        assert_eq!(session.state.players[0].influence_points, 4);
        // Without IS_INTERACTING (merely standing on Portal hex), Charm must not open a bonus choice.
        assert!(snap3["state"]["players"][0]["pending"].is_null());

        // 2. Circlet of Proficiency live wire
        session.state.players[0].hand = vec![mk_types::ids::CardId::from(CARD_CIRCLET_OF_PROFICIENCY)];
        session.state.offers.common_skills = vec![
            mk_types::ids::SkillId::from(SKILL_NOROWAS_BONDS_OF_LOYALTY),
            mk_types::ids::SkillId::from(SKILL_ARYTHEA_DARK_PATHS),
            mk_types::ids::SkillId::from(SKILL_ARYTHEA_DARK_NEGOTIATION),
            mk_types::ids::SkillId::from(SKILL_GOLDYX_RED_CRYSTAL_CRAFT),
        ];
        let blue_before = session.state.players[0].crystals.blue;
        let snap4 = serde_json::to_value(session.make_update()).unwrap();
        let epoch4 = snap4["epoch"].as_u64().unwrap();
        let play_circlet = snap4["legal_actions"]
            .as_array()
            .unwrap()
            .iter()
            .find(|a| a["PlayCardBasic"]["card_id"] == CARD_CIRCLET_OF_PROFICIENCY)
            .expect("must offer PlayCardBasic for Circlet")
            .clone();
        let snap5 = apply_wire_action_json(&mut session, &play_circlet, epoch4).unwrap();
        let epoch5 = snap5["epoch"].as_u64().unwrap();
        let circlet_pending = &snap5["state"]["players"][0]["pending"];
        assert_eq!(circlet_pending["kind"], "circlet_of_proficiency");
        assert_eq!(
            circlet_pending["skillIds"],
            serde_json::json!([SKILL_ARYTHEA_DARK_PATHS, SKILL_GOLDYX_RED_CRYSTAL_CRAFT])
        );
        assert_eq!(
            circlet_pending["options"],
            serde_json::json!(["Use Arythea Dark Paths", "Use Goldyx Red Crystal Craft"])
        );
        assert!(circlet_pending.get("cardIds").is_none());
        assert!(circlet_pending.get("phase").is_none());

        let opp_circlet_view = serde_json::to_value(mk_engine::client_state::to_client_state(
            &session.state,
            &mk_types::ids::PlayerId::from("other_player"),
        ))
        .unwrap();
        let opp_circlet = &opp_circlet_view["players"][0]["pending"];
        assert_eq!(opp_circlet["label"], "Circlet of Proficiency");
        assert_eq!(opp_circlet["options"], serde_json::json!([]));
        assert!(opp_circlet.get("skillIds").is_none());

        let pick_crystal_craft = snap5["legal_actions"]
            .as_array()
            .unwrap()
            .iter()
            .find(|a| a["ResolveCircletOfProficiency"]["selection_index"] == 1)
            .expect("must offer Red Crystal Craft at index 1")
            .clone();
        let snap6 = apply_wire_action_json(&mut session, &pick_crystal_craft, epoch5).unwrap();
        assert!(snap6["state"]["players"][0]["pending"].is_null());
        assert_eq!(session.state.players[0].crystals.blue, blue_before + 1);
        assert_eq!(session.state.players[0].move_points, 0);
    }

    #[test]
    fn issue_1242_mana_search_initiate_select_confirm_live_wire() {
        let mut session = GameSession::new_solo_scenario(
            42,
            Hero::Arythea,
            mk_data::scenarios::SCENARIO_FIRST_RECONNAISSANCE,
            &[],
            mk_types::enums::DayNightSequence::Standard,
            false,
        )
        .unwrap();
        session.state.round_phase = RoundPhase::PlayerTurns;
        session.state.players[0].selected_tactic =
            Some(mk_types::ids::TacticId::from(TACTIC_MANA_SEARCH));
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
            mk_types::enums::DayNightSequence::Standard,
            false,
        )
        .unwrap();
        solo.state.round_phase = RoundPhase::PlayerTurns;
        solo.state.players[0].selected_tactic = Some(mk_types::ids::TacticId::from(TACTIC_EARLY_BIRD));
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
                team: None,
            },
            NewGamePlayer {
                player_id: "player_1".to_string(),
                hero: Hero::Tovak,
                team: None,
            },
        ];
        let mut mp = GameSession::new_hotseat(42, SCENARIO_FULL_CONQUEST_2P, &players, &[], mk_types::enums::DayNightSequence::Standard, None, false).unwrap();
        mp.state.round_phase = RoundPhase::PlayerTurns;
        mp.state.turn_order = vec![PlayerId::from("player_0"), PlayerId::from("player_1")];
        mp.state.current_player_index = 0;
        mp.state.players[0].selected_tactic = Some(mk_types::ids::TacticId::from(TACTIC_EARLY_BIRD));
        mp.state.players[1].selected_tactic = Some(mk_types::ids::TacticId::from(TACTIC_RETHINK));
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

        // After P0 announces, AnnounceEndOfRound immediately forfeits P0's turn and passes to P1,
        // who has empty hand+deck and end_of_round_announced_by == Some(player_0).
        let p1_snap = apply_wire_action_json(&mut mp, &announce, p0_epoch).unwrap();
        let p1_epoch = p1_snap["epoch"].as_u64().unwrap();
        assert_eq!(p1_snap["state"]["currentPlayerId"], "player_1");
        assert_eq!(p1_snap["state"]["endOfRoundAnnouncedBy"], "player_0");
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
    fn hotseat_undo_respects_cooperative_damage_handoff() {
        use mk_types::enums::CombatPhase;
        use mk_types::ids::EnemyTokenId;
        use mk_types::legal_action::LegalAction;

        let players = [
            NewGamePlayer {
                player_id: "player_0".to_owned(),
                hero: Hero::Arythea,
                team: None,
            },
            NewGamePlayer {
                player_id: "player_1".to_owned(),
                hero: Hero::Tovak,
                team: None,
            },
        ];
        let mut session = GameSession::new_hotseat(42, SCENARIO_FULL_CONQUEST_2P, &players, &[], mk_types::enums::DayNightSequence::Standard, None, false).unwrap();
        session.state.round_phase = RoundPhase::PlayerTurns;
        session.state.turn_order = session
            .state
            .players
            .iter()
            .map(|player| player.id.clone())
            .collect();
        session.state.current_player_index = 0;
        let tokens = [1, 2].map(|n| EnemyTokenId::from(format_enemy_token_id(ENEMY_PROWLERS, n)));
        let city_pos = mk_types::hex::HexCoord::new(2, 0);
        session.state.map.hexes.insert(
            city_pos.key(),
            mk_types::state::HexState {
                coord: city_pos,
                terrain: mk_types::enums::Terrain::Plains,
                tile_id: mk_types::enums::TileId::Core5GreenCity,
                site: Some(mk_types::state::Site {
                    site_type: mk_types::enums::SiteType::City,
                    owner: None,
                    is_conquered: false,
                    is_burned: false,
                    is_secret: false,
                    city_color: Some(mk_types::enums::BasicManaColor::Green),
                    mine_color: None,
                    deep_mine_colors: None,
                }),
                rampaging_enemies: Default::default(),
                enemies: tokens
                    .iter()
                    .map(|token_id| mk_types::state::HexEnemy {
                        token_id: token_id.clone(),
                        color: mk_types::enums::EnemyColor::Green,
                        is_revealed: false,
                    })
                    .collect(),
                ruins_token: None,
                shield_tokens: Vec::new(),
            },
        );
        session.state.players[0].position = Some(mk_types::hex::HexCoord::new(1, 0));
        session.state.players[1].position = Some(mk_types::hex::HexCoord::new(2, -1));
        session.state.players[0].hand = vec![mk_types::ids::CardId::from(mk_data::cards::CARD_MARCH)];
        session.state.players[1].hand = vec![mk_types::ids::CardId::from(mk_data::cards::CARD_MARCH)];
        session.state.players[0].move_points = 2;

        mk_engine::cooperative_assault::apply_propose(
            &mut session.state,
            0,
            city_pos,
            &[1],
            &[(0, 1), (1, 1)],
        )
        .unwrap();
        mk_engine::cooperative_assault::apply_respond(&mut session.state, 1, true).unwrap();

        let move_epoch = session.state.action_epoch;
        session
            .apply_action(
                &LegalAction::Move {
                    target: city_pos,
                    cost: 2,
                },
                move_epoch,
            )
            .unwrap();
        {
            let combat = session.state.combat.as_mut().unwrap();
            combat.phase = CombatPhase::AssignDamage;
        }
        let epoch = session.state.action_epoch;
        session
            .apply_action(
                &LegalAction::AssignDamageToHero {
                    enemy_index: 0,
                    attack_index: 0,
                },
                epoch,
            )
            .unwrap();
        assert!(session.undo_stack.can_undo());
        assert!(session.state.combat.as_ref().unwrap().enemies[0].attacks_damage_assigned[0]);

        // Advance P0 through EndCombatPhase (Attack) -> real sequential handoff to P1 Pre-Move.
        let assign_end_epoch = session.state.action_epoch;
        session
            .apply_action(&LegalAction::EndCombatPhase, assign_end_epoch)
            .unwrap();
        let attack_end_epoch = session.state.action_epoch;
        session
            .apply_action(&LegalAction::EndCombatPhase, attack_end_epoch)
            .unwrap();
        assert!(session.state.combat.is_none());
        assert_eq!(session.view_player_idx(), 1);
        let _ = session.make_update();
        let blocked_epoch = session.state.action_epoch;
        let pre_snapshot = serde_json::to_value(session.make_snapshot_update(None)).unwrap();
        assert_eq!(
            session
                .apply_action(&LegalAction::Undo, blocked_epoch)
                .unwrap_err(),
            CheckedApplyError::ActionNotLegal
        );
        assert_eq!(session.view_player_idx(), 1);
        assert_eq!(session.state.action_epoch, blocked_epoch);
        assert!(!session.undo_stack.can_undo());
        assert_eq!(
            serde_json::to_value(session.make_snapshot_update(None)).unwrap(),
            pre_snapshot
        );
    }

    #[test]
    fn hotseat_step8_handoff_switches_active_player_and_blocks_cross_participant_undo() {
        use mk_data::cards::CARD_MARCH;
        use mk_data::enemies::ENEMY_GUARDSMEN;
        use mk_types::enums::{BasicManaColor, CombatPhase, EnemyColor, SiteType, Terrain, TileId};
        use mk_types::hex::HexCoord;
        use mk_types::ids::{CardId, EnemyTokenId};
        use mk_types::legal_action::LegalAction;
        use mk_types::state::{HexEnemy, HexState, Site};

        const PLAYER_0: &str = "player_0";
        const PLAYER_1: &str = "player_1";

        let players = [
            NewGamePlayer {
                player_id: PLAYER_0.to_owned(),
                hero: Hero::Arythea,
                team: None,
            },
            NewGamePlayer {
                player_id: PLAYER_1.to_owned(),
                hero: Hero::Tovak,
                team: None,
            },
        ];
        let mut session =
            GameSession::new_hotseat(42, SCENARIO_FULL_CONQUEST_2P, &players, &[], mk_types::enums::DayNightSequence::Standard, None, false).unwrap();
        session.state.round_phase = RoundPhase::PlayerTurns;
        session.state.turn_order = session
            .state
            .players
            .iter()
            .map(|player| player.id.clone())
            .collect();
        session.state.current_player_index = 0;

        let city_pos = HexCoord::new(2, 0);
        let mut city_hex = HexState {
            coord: city_pos,
            terrain: Terrain::Plains,
            tile_id: TileId::Core5GreenCity,
            site: Some(Site {
                site_type: SiteType::City,
                owner: None,
                is_conquered: false,
                is_burned: false,
                is_secret: false,
                city_color: Some(BasicManaColor::Green),
                mine_color: None,
                deep_mine_colors: None,
            }),
            rampaging_enemies: Default::default(),
            enemies: Default::default(),
            ruins_token: None,
            shield_tokens: Vec::new(),
        };
        for n in 1..=2 {
            city_hex.enemies.push(HexEnemy {
                token_id: EnemyTokenId::from(format_enemy_token_id(ENEMY_GUARDSMEN, n)),
                color: EnemyColor::Gray,
                is_revealed: true,
            });
        }
        session.state.map.hexes.insert(city_pos.key(), city_hex);
        session.state.players[0].position = Some(HexCoord::new(1, 0));
        session.state.players[1].position = Some(HexCoord::new(2, -1));
        session.state.players[0].hand = vec![CardId::from(CARD_MARCH)];
        session.state.players[1].hand = vec![CardId::from(CARD_MARCH)];

        mk_engine::cooperative_assault::apply_propose(
            &mut session.state,
            0,
            city_pos,
            &[1],
            &[(0, 1), (1, 1)],
        )
        .unwrap();
        mk_engine::cooperative_assault::apply_respond(&mut session.state, 1, true).unwrap();

        for p_idx in [0usize, 1] {
            session.state.players[p_idx].move_points = 2;
            let move_epoch = session.state.action_epoch;
            session
                .apply_action(
                    &LegalAction::Move {
                        target: city_pos,
                        cost: 2,
                    },
                    move_epoch,
                )
                .unwrap();
            {
                let combat = session.state.combat.as_mut().unwrap();
                combat.phase = CombatPhase::Attack;
                for enemy in &mut combat.enemies {
                    enemy.is_defeated = true;
                }
            }
            let end_combat_epoch = session.state.action_epoch;
            session
                .apply_action(&LegalAction::EndCombatPhase, end_combat_epoch)
                .unwrap();
        }
        assert_eq!(session.view_player_idx(), 0);
        assert_eq!(session.hotseat_active_player_id().as_str(), PLAYER_0);

        let p0_end_epoch = session.state.action_epoch;
        session
            .apply_action(&LegalAction::EndTurn, p0_end_epoch)
            .unwrap();
        // Hotseat switches to invitee player_1 for Step 8 while current_player_index stays 0.
        assert_eq!(session.state.current_player_index, 0);
        assert_eq!(session.view_player_idx(), 1);
        assert_eq!(session.hotseat_active_player_id().as_str(), PLAYER_1);
        assert!(!session.undo_stack.can_undo());
        let p1_epoch = session.state.action_epoch;
        assert_eq!(
            session
                .apply_action(&LegalAction::Undo, p1_epoch)
                .unwrap_err(),
            CheckedApplyError::ActionNotLegal
        );

        // Invitee finishes Step 8 -> player_1 skipped, turn returns to player_0.
        session
            .apply_action(&LegalAction::EndTurn, p1_epoch)
            .unwrap();
        assert!(session.state.pending_cooperative_assault_end_turn.is_none());
        assert_eq!(session.view_player_idx(), 0);
        assert_eq!(session.hotseat_active_player_id().as_str(), PLAYER_0);
    }

    #[test]
    fn issue_1242_pending_ownership_and_hotseat_privacy() {
        let players = vec![
            NewGamePlayer {
                player_id: "player_0".to_string(),
                hero: Hero::Arythea,
                team: None,
            },
            NewGamePlayer {
                player_id: "player_1".to_string(),
                hero: Hero::Tovak,
                team: None,
            },
        ];
        let mut session = GameSession::new_hotseat(42, SCENARIO_FULL_CONQUEST_2P, &players, &[], mk_types::enums::DayNightSequence::Standard, None, false).unwrap();
        session.state.round_phase = RoundPhase::PlayerTurns;
        session.state.turn_order = vec![PlayerId::from("player_0"), PlayerId::from("player_1")];
        session.state.current_player_index = 0;
        session.state.players[0].hand = vec![mk_types::ids::CardId::from(CARD_MARCH)];
        session.state.players[1].hand = vec![mk_types::ids::CardId::from(CARD_RAGE)];
        // Player 1 owns an active pending choice while currentPlayerId is still player_0
        session.state.players[1].pending.active = Some(mk_types::pending::ActivePending::Training(
            mk_types::pending::PendingTraining {
                source_card_id: mk_types::ids::CardId::from(CARD_TRAINING),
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
        assert_eq!(update["state"]["players"][1]["hand"], serde_json::json!([CARD_RAGE]));
        assert_eq!(
            update["state"]["players"][1]["pending"]["cardIds"],
            serde_json::json!([CARD_RAGE])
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
                target: Default::default(),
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
                team: None,
            },
            NewGamePlayer {
                player_id: "player_1".to_string(),
                hero: Hero::Tovak,
                team: None,
            },
        ];
        let mut session = GameSession::new_hotseat(42, SCENARIO_FULL_CONQUEST_2P, &players, &[], mk_types::enums::DayNightSequence::Standard, None, false).unwrap();
        session.state.round_phase = RoundPhase::PlayerTurns;
        session.state.turn_order = vec![PlayerId::from("player_0"), PlayerId::from("player_1")];
        session.state.current_player_index = 0;

        // 1. Same-player ResolveChoice remains undoable by the active player
        session.state.players[0].pending.active = Some(mk_types::pending::ActivePending::Choice(
            mk_types::pending::PendingChoice {
                card_id: Some(mk_types::ids::CardId::from(CARD_CRYSTALLIZE)),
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
                skill_id: Some(mk_types::ids::SkillId::from(SKILL_BRAEVALAR_NATURES_VENGEANCE)),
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
        let local_sessions = Arc::new(Mutex::new(LocalSessionRegistry::new()));
        let app = build_router(registry.clone(), local_sessions.clone(), None, false);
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
        let (mut solo_ws, _) = tokio_tungstenite::connect_async(format!(
            "ws://{addr}/ws?{PROTOCOL_VERSION_QUERY_PARAM}={PROTOCOL_VERSION}"
        ))
        .await
        .expect("connect solo /ws");
        assert_eq!(ws_recv_json(&mut solo_ws).await["type"], "hello");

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
                "action": { "SelectTactic": { "tactic_id": TACTIC_EARLY_BIRD } },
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
                "action": { "SelectTactic": { "tactic_id": TACTIC_EARLY_BIRD } },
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
            let mut solo_session = GameSession::new_solo_scenario(
                42,
                Hero::Arythea,
                mk_data::scenarios::SCENARIO_FIRST_RECONNAISSANCE,
                &[],
                mk_types::enums::DayNightSequence::Standard,
                false,
            )
            .unwrap();
            solo_session.state.round_phase = RoundPhase::PlayerTurns;
            solo_session.state.players[0].selected_tactic =
                Some(mk_types::ids::TacticId::from(TACTIC_EARLY_BIRD));
            solo_session.state.players[0].hand.clear();
            solo_session.state.players[0].deck.clear();
            let (solo_binding, _solo_superseded_rx, _, solo_update) = local_sessions
                .lock()
                .await
                .create_session(solo_session, Instant::now())
                .unwrap();
            let mut slot = SocketSessionSlot::new("test".to_string());
            slot.local_binding = Some(solo_binding);
            let solo_init = serde_json::to_value(solo_update).unwrap();
            let solo_epoch = solo_init["epoch"].as_u64().unwrap();
            let forfeit_frame = serde_json::json!({
                "type": "action",
                "action": "ForfeitTurn",
                "epoch": solo_epoch
            })
            .to_string();
            let outcome = handle_ws_text_frame(
                &forfeit_frame,
                &registry,
                &local_sessions,
                &mut slot,
                false,
            )
            .await;
            let next_solo = serde_json::to_value(outcome.direct_responses.into_iter().next().unwrap()).unwrap();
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
                .create_room_with_balanced(2, Some(SCENARIO_FULL_CONQUEST_2P.to_string()), Some(42), None, None, false)
                .unwrap();
            let (p1, _) = reg.join_or_rejoin_room(&p0.game_id, None).unwrap();
            (p0, p1)
        };
        let game_id = p0_boot.game_id.clone();

        let (mut p0_ws, _) = tokio_tungstenite::connect_async(format!(
            "ws://{addr}/ws?gameId={}&sessionToken={}&{PROTOCOL_VERSION_QUERY_PARAM}={PROTOCOL_VERSION}",
            game_id, p0_boot.session_token
        ))
        .await
        .expect("connect p0 /ws");
        assert_eq!(ws_recv_json(&mut p0_ws).await["type"], "hello");
        let (mut p1_ws, _) = tokio_tungstenite::connect_async(format!(
            "ws://{addr}/ws?gameId={}&sessionToken={}&{PROTOCOL_VERSION_QUERY_PARAM}={PROTOCOL_VERSION}",
            game_id, p1_boot.session_token
        ))
        .await
        .expect("connect p1 /ws");
        assert_eq!(ws_recv_json(&mut p1_ws).await["type"], "hello");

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
                    Some(mk_types::ids::TacticId::from(TACTIC_EARLY_BIRD));
                state.players[1].selected_tactic = Some(mk_types::ids::TacticId::from(TACTIC_RETHINK));
                state.players[0].hand = vec![
                    mk_types::ids::CardId::from(CARD_WOUND),
                    mk_types::ids::CardId::from(CARD_MARCH),
                ];
                state.players[0].removed_cards =
                    vec![mk_types::ids::CardId::from(CARD_BANNER_OF_PROTECTION)];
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
                .any(|c| c.as_str() == CARD_BANNER_OF_PROTECTION)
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
                state.players[0].discard.clear();
                state.players[0].hand = vec![
                    mk_types::ids::CardId::from(CARD_WOUND),
                    mk_types::ids::CardId::from(CARD_MARCH),
                ];
                state.players[0].removed_cards =
                    vec![mk_types::ids::CardId::from(CARD_BANNER_OF_PROTECTION)];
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
            s.players[0]
                .removed_cards
                .iter()
                .any(|c| c.as_str() == CARD_BANNER_OF_PROTECTION)
                && s.players[0]
                    .hand
                    .iter()
                    .chain(s.players[0].discard.iter())
                    .any(|c| c.as_str() == CARD_WOUND)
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
                    mk_types::ids::CardId::from(CARD_WOUND),
                    mk_types::ids::CardId::from(CARD_RAGE),
                    mk_types::ids::CardId::from(CARD_MARCH),
                ];
                state.offers.advanced_actions = vec![
                    mk_types::ids::CardId::from(CARD_BLOOD_RAGE),
                    mk_types::ids::CardId::from(CARD_FIRE_BOLT),
                ];
                state.players[0].pending.active = Some(mk_types::pending::ActivePending::Training(
                    mk_types::pending::PendingTraining {
                        source_card_id: mk_types::ids::CardId::from(CARD_TRAINING),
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
            serde_json::json!([CARD_BLOOD_RAGE, CARD_FIRE_BOLT])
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
                    mk_types::ids::CardId::from(CARD_WOUND),
                    mk_types::ids::CardId::from(CARD_BOOK_OF_WISDOM),
                    mk_types::ids::CardId::from(CARD_RAGE),
                ];
                state.offers.spells = vec![
                    mk_types::ids::CardId::from(CARD_FIREBALL),
                    mk_types::ids::CardId::from(CARD_FLAME_WALL),
                ];
                state.players[0].pending.active =
                    Some(mk_types::pending::ActivePending::BookOfWisdom(
                        mk_types::pending::PendingBookOfWisdom {
                            source_card_id: mk_types::ids::CardId::from(CARD_BOOK_OF_WISDOM),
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
            serde_json::json!([CARD_FIREBALL, CARD_FLAME_WALL])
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
                    Some(mk_types::ids::TacticId::from(TACTIC_MANA_SEARCH));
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

        // 3f. Multiplayer AnnounceEndOfRound (1-step forfeit -> P1) -> P1 ForfeitTurn -> Round 2
        registry
            .lock()
            .await
            .mutate_room_game_and_broadcast(&game_id, |state, _| {
                state.current_player_index = 0;
                state.players[0].selected_tactic =
                    Some(mk_types::ids::TacticId::from(TACTIC_EARLY_BIRD));
                state.end_of_round_announced_by = None;
                state.players[0].hand.clear();
                state.players[0].deck.clear();
                state.players[0].play_area.clear();
                state.players[0].cards_played_this_turn = 0;
                state.players[0].used_die_ids.clear();
                state.players[0].mana_used_this_turn.clear();
                state.players[0].tactic_state.mana_search_used_this_turn = false;
                state.players[0].tactic_state.extra_turn_pending = false;
                state.players[0].skill_cooldowns.used_this_turn.clear();
                state.players[0].used_faction_tokens_this_turn.clear();
                state.players[0].flags.remove(
                    mk_types::state::PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN
                        | mk_types::state::PlayerFlags::HAS_TAKEN_ACTION_THIS_TURN
                        | mk_types::state::PlayerFlags::HAS_MOVED_THIS_TURN
                        | mk_types::state::PlayerFlags::HAS_LEFT_TURN_START
                        | mk_types::state::PlayerFlags::USED_MANA_FROM_SOURCE,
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
        let _ = ws_recv_state_update(&mut p0_ws).await;
        let p1_ff = ws_recv_state_update(&mut p1_ws).await;
        let ff_epoch1 = p1_ff["epoch"].as_u64().unwrap();
        assert_eq!(ff_epoch1, ff_epoch0 + 1);
        assert_eq!(p1_ff["state"]["currentPlayerId"], "player_1");
        assert_eq!(p1_ff["state"]["endOfRoundAnnouncedBy"], "player_0");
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
                "epoch": ff_epoch1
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

    #[tokio::test]
    async fn issue_1243_solo_disconnect_and_resume_preserves_state_and_epoch() {
        let registry = Arc::new(Mutex::new(RoomRegistry::new()));
        let local_sessions = Arc::new(Mutex::new(LocalSessionRegistry::new()));
        let mut slot1 = SocketSessionSlot::new("caller_1".to_string());

        let new_game_outcome = handle_ws_text_frame(
            r#"{"type":"new_game","hero":"arythea","seed":42}"#,
            &registry,
            &local_sessions,
            &mut slot1,
            false,
        )
        .await;
        assert!(new_game_outcome.close_after_error.is_none());
        assert_eq!(new_game_outcome.direct_responses.len(), 2);

        let (session_id, session_token) = match &new_game_outcome.direct_responses[0] {
            ServerMessage::LocalSessionCreated {
                session_id,
                session_token,
            } => (session_id.clone(), session_token.clone()),
            other => panic!("expected LocalSessionCreated, got {other:?}"),
        };
        let epoch0 = match &new_game_outcome.direct_responses[1] {
            ServerMessage::StateUpdate { epoch, events, .. } => {
                assert!(!events.is_empty());
                *epoch
            }
            other => panic!("expected StateUpdate, got {other:?}"),
        };

        let action_outcome = handle_ws_text_frame(
            &serde_json::json!({
                "type": "action",
                "action": { "SelectTactic": { "tactic_id": TACTIC_EARLY_BIRD } },
                "epoch": epoch0,
            })
            .to_string(),
            &registry,
            &local_sessions,
            &mut slot1,
            false,
        )
        .await;
        let epoch1 = match &action_outcome.direct_responses[0] {
            ServerMessage::StateUpdate { state, epoch, .. } => {
                assert_eq!(state.round_phase, RoundPhase::PlayerTurns);
                assert_eq!(*epoch, epoch0 + 1);
                *epoch
            }
            other => panic!("expected StateUpdate, got {other:?}"),
        };

        // Simulate socket disconnect — session stays preserved for resume.
        detach_local_session(&local_sessions, &mut slot1.local_binding).await;
        assert!(slot1.local_binding.is_none());

        // Fresh socket resumes with stored credentials and last observed epoch.
        let mut slot2 = SocketSessionSlot::new("caller_1".to_string());
        let resume_outcome = handle_ws_text_frame(
            &serde_json::json!({
                "type": "resume_local_game",
                "sessionId": session_id,
                "sessionToken": session_token,
                "lastEpoch": epoch1,
            })
            .to_string(),
            &registry,
            &local_sessions,
            &mut slot2,
            false,
        )
        .await;
        assert!(resume_outcome.close_after_error.is_none());
        assert_eq!(resume_outcome.direct_responses.len(), 1);
        let resumed_action = match &resume_outcome.direct_responses[0] {
            ServerMessage::StateUpdate {
                state,
                events,
                legal_actions,
                epoch,
            } => {
                assert!(events.is_empty(), "resume snapshot must not duplicate events");
                assert_eq!(*epoch, epoch1);
                assert_eq!(state.round_phase, RoundPhase::PlayerTurns);
                assert_eq!(
                    state.players[0].selected_tactic.as_ref().map(|t| t.as_str()),
                    Some(TACTIC_EARLY_BIRD)
                );
                legal_actions
                    .iter()
                    .find(|a| matches!(a, LegalAction::PlayCardBasic { .. } | LegalAction::PlayCardSideways { .. }))
                    .cloned()
                    .expect("resumed turn should offer a playable card action")
            }
            other => panic!("expected StateUpdate on resume, got {other:?}"),
        };

        // Subsequent action on resumed socket succeeds and advances epoch.
        let post_resume_outcome = handle_ws_text_frame(
            &serde_json::json!({
                "type": "action",
                "action": resumed_action,
                "epoch": epoch1,
            })
            .to_string(),
            &registry,
            &local_sessions,
            &mut slot2,
            false,
        )
        .await;
        match &post_resume_outcome.direct_responses[0] {
            ServerMessage::StateUpdate { epoch, .. } => assert_eq!(*epoch, epoch1 + 1),
            other => panic!("expected StateUpdate after post-resume action, got {other:?}"),
        }
    }

    #[tokio::test]
    async fn issue_1243_hotseat_disconnect_and_resume_preserves_active_viewer_and_state() {
        let registry = Arc::new(Mutex::new(RoomRegistry::new()));
        let local_sessions = Arc::new(Mutex::new(LocalSessionRegistry::new()));
        let mut slot1 = SocketSessionSlot::new("caller_1".to_string());

        let new_game_outcome = handle_ws_text_frame(
            r#"{
                "type": "new_game",
                "launchMode": "hotseat",
                "scenarioId": "full_conquest_2p",
                "seed": 42,
                "players": [
                    { "playerId": "player_0", "hero": "arythea" },
                    { "playerId": "player_1", "hero": "tovak" }
                ]
            }"#,
            &registry,
            &local_sessions,
            &mut slot1,
            false,
        )
        .await;
        let (session_id, session_token) = match &new_game_outcome.direct_responses[0] {
            ServerMessage::LocalSessionCreated {
                session_id,
                session_token,
            } => (session_id.clone(), session_token.clone()),
            other => panic!("expected LocalSessionCreated, got {other:?}"),
        };
        let epoch0 = match &new_game_outcome.direct_responses[1] {
            ServerMessage::StateUpdate { state, epoch, .. } => {
                assert_eq!(
                    state.viewer_player_id.as_ref().map(|id| id.as_str()),
                    Some("player_1")
                );
                *epoch
            }
            other => panic!("expected StateUpdate, got {other:?}"),
        };

        // player_1 selects a tactic -> hotseat viewer switches to player_0.
        let action_outcome = handle_ws_text_frame(
            &serde_json::json!({
                "type": "action",
                "action": { "SelectTactic": { "tactic_id": TACTIC_EARLY_BIRD } },
                "epoch": epoch0,
            })
            .to_string(),
            &registry,
            &local_sessions,
            &mut slot1,
            false,
        )
        .await;
        let epoch1 = match &action_outcome.direct_responses[0] {
            ServerMessage::StateUpdate { state, epoch, .. } => {
                assert_eq!(
                    state.viewer_player_id.as_ref().map(|id| id.as_str()),
                    Some("player_0")
                );
                *epoch
            }
            other => panic!("expected StateUpdate, got {other:?}"),
        };

        detach_local_session(&local_sessions, &mut slot1.local_binding).await;

        let mut slot2 = SocketSessionSlot::new("caller_1".to_string());
        let resume_outcome = handle_ws_text_frame(
            &serde_json::json!({
                "type": "resume_local_game",
                "sessionId": session_id,
                "sessionToken": session_token,
                "lastEpoch": epoch1,
            })
            .to_string(),
            &registry,
            &local_sessions,
            &mut slot2,
            false,
        )
        .await;
        match &resume_outcome.direct_responses[0] {
            ServerMessage::StateUpdate {
                state,
                events,
                epoch,
                ..
            } => {
                assert!(events.is_empty());
                assert_eq!(*epoch, epoch1);
                assert_eq!(
                    state.viewer_player_id.as_ref().map(|id| id.as_str()),
                    Some("player_0")
                );
                // Opponent's private hand must remain redacted for the active hotseat viewer.
                assert!(state.players[1].hand.is_empty());
                assert!(!state.players[0].hand.is_empty());
            }
            other => panic!("expected StateUpdate, got {other:?}"),
        }
    }

    #[test]
    fn issue_1243_resume_rejects_unknown_token_and_expired_session() {
        let mut reg = LocalSessionRegistry::with_config(8, 8, Duration::from_secs(60));
        let t0 = Instant::now();
        let session = GameSession::new_solo_scenario(
            42,
            Hero::Arythea,
            mk_data::scenarios::SCENARIO_FIRST_RECONNAISSANCE,
            &[],
            mk_types::enums::DayNightSequence::Standard,
            false,
        )
        .unwrap();

        let (binding, token, _superseded_rx, _) = reg.create_session(session, t0).unwrap();

        let bad_token = reg
            .resume_session(&binding.session_id, "wrong_token", None, t0)
            .unwrap_err();
        assert_eq!(bad_token, LocalSessionError::InvalidSession);
        assert_eq!(bad_token.code(), ERR_INVALID_SESSION);

        let unknown_id = reg.resume_session("missing_id", &token, None, t0).unwrap_err();
        assert_eq!(unknown_id, LocalSessionError::NotFound);
        assert_eq!(unknown_id.code(), ERR_LOCAL_SESSION_NOT_FOUND);

        // Detach and advance past TTL -> expired session returns NotFound.
        reg.detach_connection(&binding, t0);
        let expired = reg
            .resume_session(&binding.session_id, &token, None, t0 + Duration::from_secs(61))
            .unwrap_err();
        assert_eq!(expired, LocalSessionError::NotFound);
        assert_eq!(expired.code(), ERR_LOCAL_SESSION_NOT_FOUND);
    }

    #[tokio::test]
    async fn issue_1243_superseded_local_socket_closes_and_explicit_new_game_abandons_old() {
        let registry = Arc::new(Mutex::new(RoomRegistry::new()));
        let local_sessions = Arc::new(Mutex::new(LocalSessionRegistry::new()));
        let mut slot1 = SocketSessionSlot::new("caller_1".to_string());

        let created = handle_ws_text_frame(
            r#"{"type":"new_game","hero":"arythea","seed":42}"#,
            &registry,
            &local_sessions,
            &mut slot1,
            false,
        )
        .await;
        let (session_id, session_token) = match &created.direct_responses[0] {
            ServerMessage::LocalSessionCreated {
                session_id,
                session_token,
            } => (session_id.clone(), session_token.clone()),
            other => panic!("expected LocalSessionCreated, got {other:?}"),
        };
        let epoch0 = match &created.direct_responses[1] {
            ServerMessage::StateUpdate { epoch, .. } => *epoch,
            other => panic!("expected StateUpdate, got {other:?}"),
        };

        // Another socket resumes the same session -> notifies socket 1 immediately and supersedes it.
        let mut slot2 = SocketSessionSlot::new("caller_1".to_string());
        let resumed = handle_ws_text_frame(
            &serde_json::json!({
                "type": "resume_local_game",
                "sessionId": session_id,
                "sessionToken": session_token,
            })
            .to_string(),
            &registry,
            &local_sessions,
            &mut slot2,
            false,
        )
        .await;
        assert!(matches!(
            resumed.direct_responses.first(),
            Some(ServerMessage::StateUpdate { .. })
        ));
        assert_eq!(
            slot1
                .local_superseded_rx
                .as_mut()
                .expect("socket 1 should have supersession receiver")
                .try_recv(),
            Ok(())
        );

        // Socket 1 trying to act is also rejected with ERR_SESSION_SUPERSEDED and closed.
        let stale_socket_action = handle_ws_text_frame(
            &serde_json::json!({
                "type": "action",
                "action": { "SelectTactic": { "tactic_id": TACTIC_EARLY_BIRD } },
                "epoch": epoch0,
            })
            .to_string(),
            &registry,
            &local_sessions,
            &mut slot1,
            false,
        )
        .await;
        assert_eq!(
            stale_socket_action.close_after_error,
            Some(ConnectionCloseReason::Superseded)
        );
        match &stale_socket_action.direct_responses[0] {
            ServerMessage::Error { error_code, .. } => {
                assert_eq!(error_code.as_deref(), Some(ERR_SESSION_SUPERSEDED));
            }
            other => panic!("expected Error, got {other:?}"),
        }

        // Socket 2 explicitly starts a new game -> old session is abandoned and cannot resume.
        let restarted = handle_ws_text_frame(
            r#"{"type":"new_game","hero":"tovak","seed":99}"#,
            &registry,
            &local_sessions,
            &mut slot2,
            false,
        )
        .await;
        assert!(matches!(
            restarted.direct_responses.first(),
            Some(ServerMessage::LocalSessionCreated { .. })
        ));

        let mut slot3 = SocketSessionSlot::new("caller_1".to_string());
        let resume_abandoned = handle_ws_text_frame(
            &serde_json::json!({
                "type": "resume_local_game",
                "sessionId": session_id,
                "sessionToken": session_token,
            })
            .to_string(),
            &registry,
            &local_sessions,
            &mut slot3,
            false,
        )
        .await;
        match &resume_abandoned.direct_responses[0] {
            ServerMessage::Error { error_code, .. } => {
                assert_eq!(error_code.as_deref(), Some(ERR_LOCAL_SESSION_NOT_FOUND));
            }
            other => panic!("expected ERR_LOCAL_SESSION_NOT_FOUND, got {other:?}"),
        }
    }

    #[tokio::test]
    async fn issue_1243_per_caller_limit_and_failed_new_game_preserve_attached_bindings() {
        let registry = Arc::new(Mutex::new(RoomRegistry::new()));
        let local_sessions = Arc::new(Mutex::new(LocalSessionRegistry::with_config(
            10,
            2,
            Duration::from_secs(60),
        )));

        // Caller A creates 2 sessions (reaching per-caller limit 2).
        let mut a1 = SocketSessionSlot::new("caller_a".to_string());
        let res_a1 = handle_ws_text_frame(
            r#"{"type":"new_game","hero":"arythea","seed":1}"#,
            &registry,
            &local_sessions,
            &mut a1,
            false,
        )
        .await;
        assert!(matches!(
            res_a1.direct_responses.first(),
            Some(ServerMessage::LocalSessionCreated { .. })
        ));

        let mut a2 = SocketSessionSlot::new("caller_a".to_string());
        let res_a2 = handle_ws_text_frame(
            r#"{"type":"new_game","hero":"tovak","seed":2}"#,
            &registry,
            &local_sessions,
            &mut a2,
            false,
        )
        .await;
        assert!(matches!(
            res_a2.direct_responses.first(),
            Some(ServerMessage::LocalSessionCreated { .. })
        ));

        // Caller A opening a 3rd distinct socket is rejected with server_at_capacity.
        let mut a3 = SocketSessionSlot::new("caller_a".to_string());
        let res_a3 = handle_ws_text_frame(
            r#"{"type":"new_game","hero":"goldyx","seed":3}"#,
            &registry,
            &local_sessions,
            &mut a3,
            false,
        )
        .await;
        match &res_a3.direct_responses[0] {
            ServerMessage::Error { error_code, .. } => {
                assert_eq!(
                    error_code.as_deref(),
                    Some(crate::protocol::ERR_SERVER_AT_CAPACITY)
                );
            }
            other => panic!("expected server_at_capacity, got {other:?}"),
        }

        // Caller A replacing its OWN session on socket a2 succeeds (reuses its slot).
        let old_a2_id = a2.local_binding.as_ref().unwrap().session_id.clone();
        let res_a2_replace = handle_ws_text_frame(
            r#"{"type":"new_game","hero":"norowas","seed":4}"#,
            &registry,
            &local_sessions,
            &mut a2,
            false,
        )
        .await;
        assert!(matches!(
            res_a2_replace.direct_responses.first(),
            Some(ServerMessage::LocalSessionCreated { .. })
        ));
        assert_ne!(
            a2.local_binding.as_ref().unwrap().session_id,
            old_a2_id
        );

        // Caller B is unaffected by Caller A hitting its per-caller cap.
        let mut b1 = SocketSessionSlot::new("caller_b".to_string());
        let res_b1 = handle_ws_text_frame(
            r#"{"type":"new_game","hero":"arythea","seed":5}"#,
            &registry,
            &local_sessions,
            &mut b1,
            false,
        )
        .await;
        assert!(matches!(
            res_b1.direct_responses.first(),
            Some(ServerMessage::LocalSessionCreated { .. })
        ));

        // Caller A currently attached to an online room: failed new_game keeps room attached!
        let mut a_room = SocketSessionSlot::new("caller_a".to_string());
        let created_room = handle_ws_text_frame(
            r#"{"type":"create_room","playerCount":2,"heroId":"arythea"}"#,
            &registry,
            &local_sessions,
            &mut a_room,
            false,
        )
        .await;
        assert!(created_room.direct_responses.is_empty());
        let bound_room_id = a_room.room_binding.as_ref().unwrap().game_id.clone();

        let failed_new_game = handle_ws_text_frame(
            r#"{"type":"new_game","hero":"arythea","seed":6}"#,
            &registry,
            &local_sessions,
            &mut a_room,
            false,
        )
        .await;
        match &failed_new_game.direct_responses[0] {
            ServerMessage::Error { error_code, .. } => {
                assert_eq!(
                    error_code.as_deref(),
                    Some(crate::protocol::ERR_SERVER_AT_CAPACITY)
                );
            }
            other => panic!("expected server_at_capacity, got {other:?}"),
        }
        assert_eq!(
            a_room.room_binding.as_ref().map(|b| b.game_id.as_str()),
            Some(bound_room_id.as_str()),
            "failed new_game must preserve the attached online room binding"
        );
        assert!(a_room.room_rx.is_some());
    }

    #[tokio::test]
    async fn issue_1243_live_websocket_resume_notifies_and_closes_previous_socket() {
        let registry = Arc::new(Mutex::new(RoomRegistry::new()));
        let local_sessions = Arc::new(Mutex::new(LocalSessionRegistry::new()));
        let app = build_router(registry, local_sessions, None, false);
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind ephemeral port");
        let addr = listener.local_addr().unwrap();
        let server_task = tokio::spawn(async move {
            let _ = axum::serve(listener, app).await;
        });

        let (mut ws1, _) = tokio_tungstenite::connect_async(format!(
            "ws://{addr}/ws?{PROTOCOL_VERSION_QUERY_PARAM}={PROTOCOL_VERSION}"
        ))
        .await
        .expect("connect ws1");
        assert_eq!(ws_recv_json(&mut ws1).await["type"], "hello");
        ws_send_json(
            &mut ws1,
            serde_json::json!({ "type": "new_game", "hero": "arythea", "seed": 42 }),
        )
        .await;
        let created = ws_recv_json(&mut ws1).await;
        assert_eq!(created["type"], "local_session_created");
        let session_id = created["sessionId"].as_str().unwrap().to_string();
        let session_token = created["sessionToken"].as_str().unwrap().to_string();
        let initial = ws_recv_state_update(&mut ws1).await;

        // Second socket resumes the same local session.
        let (mut ws2, _) = tokio_tungstenite::connect_async(format!(
            "ws://{addr}/ws?{PROTOCOL_VERSION_QUERY_PARAM}={PROTOCOL_VERSION}"
        ))
        .await
        .expect("connect ws2");
        assert_eq!(ws_recv_json(&mut ws2).await["type"], "hello");
        ws_send_json(
            &mut ws2,
            serde_json::json!({
                "type": "resume_local_game",
                "sessionId": session_id,
                "sessionToken": session_token,
                "lastEpoch": initial["epoch"],
            }),
        )
        .await;
        let resumed = ws_recv_state_update(&mut ws2).await;
        assert_eq!(resumed["events"], serde_json::json!([]));

        // First socket immediately receives session_superseded error + close frame without sending anything.
        let err_msg = ws_recv_json(&mut ws1).await;
        assert_eq!(err_msg["type"], "error");
        assert_eq!(err_msg["errorCode"], ERR_SESSION_SUPERSEDED);

        use futures_util::StreamExt;
        let next_frame = tokio::time::timeout(Duration::from_secs(2), ws1.next())
            .await
            .expect("superseded socket should receive close frame promptly");
        match next_frame {
            Some(Ok(tokio_tungstenite::tungstenite::Message::Close(Some(frame)))) => {
                assert_eq!(u16::from(frame.code), WS_CLOSE_SESSION_SUPERSEDED);
            }
            other => panic!("expected Close(4001), got {other:?}"),
        }

        server_task.abort();
    }

    #[tokio::test]
    async fn issue_1243_resume_replays_only_missed_events_after_last_observed_epoch() {
        let registry = Arc::new(Mutex::new(RoomRegistry::new()));
        let local_sessions = Arc::new(Mutex::new(LocalSessionRegistry::new()));
        let mut slot1 = SocketSessionSlot::new("caller_1".to_string());

        let created = handle_ws_text_frame(
            r#"{"type":"new_game","hero":"arythea","seed":42}"#,
            &registry,
            &local_sessions,
            &mut slot1,
            false,
        )
        .await;
        let (session_id, session_token) = match &created.direct_responses[0] {
            ServerMessage::LocalSessionCreated {
                session_id,
                session_token,
            } => (session_id.clone(), session_token.clone()),
            other => panic!("expected LocalSessionCreated, got {other:?}"),
        };
        let epoch0 = match &created.direct_responses[1] {
            ServerMessage::StateUpdate { epoch, .. } => *epoch,
            other => panic!("expected StateUpdate, got {other:?}"),
        };

        // Server commits action -> epoch1, but simulate client dropping before receiving epoch1!
        let action_outcome = handle_ws_text_frame(
            &serde_json::json!({
                "type": "action",
                "action": { "SelectTactic": { "tactic_id": TACTIC_EARLY_BIRD } },
                "epoch": epoch0,
            })
            .to_string(),
            &registry,
            &local_sessions,
            &mut slot1,
            false,
        )
        .await;
        let (epoch1, committed_events) = match &action_outcome.direct_responses[0] {
            ServerMessage::StateUpdate { epoch, events, .. } => (*epoch, events.clone()),
            other => panic!("expected StateUpdate, got {other:?}"),
        };
        assert!(!committed_events.is_empty());

        detach_local_session(&local_sessions, &mut slot1.local_binding).await;

        // Reconnect reporting lastEpoch = epoch0 -> receives missed epoch1 events (without epoch0 duplicates).
        let mut slot2 = SocketSessionSlot::new("caller_1".to_string());
        let resume_missed = handle_ws_text_frame(
            &serde_json::json!({
                "type": "resume_local_game",
                "sessionId": session_id,
                "sessionToken": session_token,
                "lastEpoch": epoch0,
            })
            .to_string(),
            &registry,
            &local_sessions,
            &mut slot2,
            false,
        )
        .await;
        match &resume_missed.direct_responses[0] {
            ServerMessage::StateUpdate { epoch, events, .. } => {
                assert_eq!(*epoch, epoch1);
                assert_eq!(events, &committed_events);
            }
            other => panic!("expected StateUpdate, got {other:?}"),
        }

        // Resuming again with lastEpoch = epoch1 receives empty events.
        detach_local_session(&local_sessions, &mut slot2.local_binding).await;
        let mut slot3 = SocketSessionSlot::new("caller_1".to_string());
        let resume_current = handle_ws_text_frame(
            &serde_json::json!({
                "type": "resume_local_game",
                "sessionId": session_id,
                "sessionToken": session_token,
                "lastEpoch": epoch1,
            })
            .to_string(),
            &registry,
            &local_sessions,
            &mut slot3,
            false,
        )
        .await;
        match &resume_current.direct_responses[0] {
            ServerMessage::StateUpdate { epoch, events, .. } => {
                assert_eq!(*epoch, epoch1);
                assert!(events.is_empty());
            }
            other => panic!("expected StateUpdate, got {other:?}"),
        }
    }

    #[tokio::test]
    async fn issue_1243_rejected_start_does_not_evict_other_callers_ended_game_and_abandon_reuses_quota() {
        let registry = Arc::new(Mutex::new(RoomRegistry::new()));
        let local_sessions = Arc::new(Mutex::new(LocalSessionRegistry::with_config(
            2,
            1,
            Duration::from_secs(60),
        )));

        // Caller B has a completed, disconnected game in slot 1.
        let mut b_session = GameSession::new_solo_scenario(
            42,
            Hero::Arythea,
            mk_data::scenarios::SCENARIO_FIRST_RECONNAISSANCE,
            &[],
            mk_types::enums::DayNightSequence::Standard,
            false,
        )
        .unwrap();
        b_session.state.game_ended = true;
        let (b_binding, b_token, _b_rx, _) = local_sessions
            .lock()
            .await
            .create_session_for_owner(b_session, "caller_b", None, None, Instant::now())
            .unwrap();
        local_sessions
            .lock()
            .await
            .detach_connection(&b_binding, Instant::now());

        // Caller A takes slot 2 (reaches A's per-caller quota of 1, and global cap of 2).
        let mut a1 = SocketSessionSlot::new("caller_a".to_string());
        let a1_res = handle_ws_text_frame(
            r#"{"type":"new_game","hero":"arythea","seed":1}"#,
            &registry,
            &local_sessions,
            &mut a1,
            false,
        )
        .await;
        let (a1_id, a1_token) = match &a1_res.direct_responses[0] {
            ServerMessage::LocalSessionCreated {
                session_id,
                session_token,
            } => (session_id.clone(), session_token.clone()),
            other => panic!("expected LocalSessionCreated, got {other:?}"),
        };

        // Caller A opens a distinct socket and fails at A's per-caller quota -> MUST NOT evict B's ended game!
        let mut a2 = SocketSessionSlot::new("caller_a".to_string());
        let rejected = handle_ws_text_frame(
            r#"{"type":"new_game","hero":"tovak","seed":2}"#,
            &registry,
            &local_sessions,
            &mut a2,
            false,
        )
        .await;
        match &rejected.direct_responses[0] {
            ServerMessage::Error { error_code, .. } => {
                assert_eq!(
                    error_code.as_deref(),
                    Some(crate::protocol::ERR_SERVER_AT_CAPACITY)
                );
            }
            other => panic!("expected server_at_capacity, got {other:?}"),
        }
        // B's ended game is still intact and resumable!
        assert!(local_sessions
            .lock()
            .await
            .resume_session(&b_binding.session_id, &b_token, None, Instant::now())
            .is_ok());

        // Caller A disconnects a1, then explicitly restarts on a new socket passing abandonSessionId/Token -> succeeds!
        detach_local_session(&local_sessions, &mut a1.local_binding).await;
        let mut a_restart = SocketSessionSlot::new("caller_a".to_string());
        let restart_res = handle_ws_text_frame(
            &serde_json::json!({
                "type": "new_game",
                "hero": "tovak",
                "seed": 3,
                "abandonSessionId": a1_id,
                "abandonSessionToken": a1_token,
            })
            .to_string(),
            &registry,
            &local_sessions,
            &mut a_restart,
            false,
        )
        .await;
        assert!(matches!(
            restart_res.direct_responses.first(),
            Some(ServerMessage::LocalSessionCreated { .. })
        ));
    }

    #[tokio::test]
    async fn issue_1243_stale_socket_new_game_after_supersession_closes_socket() {
        let registry = Arc::new(Mutex::new(RoomRegistry::new()));
        let local_sessions = Arc::new(Mutex::new(LocalSessionRegistry::new()));
        let mut slot1 = SocketSessionSlot::new("caller_1".to_string());

        let created = handle_ws_text_frame(
            r#"{"type":"new_game","hero":"arythea","seed":42}"#,
            &registry,
            &local_sessions,
            &mut slot1,
            false,
        )
        .await;
        let (session_id, session_token) = match &created.direct_responses[0] {
            ServerMessage::LocalSessionCreated {
                session_id,
                session_token,
            } => (session_id.clone(), session_token.clone()),
            other => panic!("expected LocalSessionCreated, got {other:?}"),
        };

        // Socket 2 resumes -> supersedes socket 1.
        let mut slot2 = SocketSessionSlot::new("caller_1".to_string());
        let _ = handle_ws_text_frame(
            &serde_json::json!({
                "type": "resume_local_game",
                "sessionId": session_id,
                "sessionToken": session_token,
            })
            .to_string(),
            &registry,
            &local_sessions,
            &mut slot2,
            false,
        )
        .await;

        // Socket 1 sends new_game before polling superseded receiver -> must get session_superseded and close!
        let stale_new_game = handle_ws_text_frame(
            r#"{"type":"new_game","hero":"tovak","seed":99}"#,
            &registry,
            &local_sessions,
            &mut slot1,
            false,
        )
        .await;
        assert!(stale_new_game.close_after_error == Some(ConnectionCloseReason::Superseded));
        match &stale_new_game.direct_responses[0] {
            ServerMessage::Error { error_code, .. } => {
                assert_eq!(error_code.as_deref(), Some(ERR_SESSION_SUPERSEDED));
            }
            other => panic!("expected ERR_SESSION_SUPERSEDED, got {other:?}"),
        }
    }

    #[tokio::test]
    async fn issue_1243_abandoning_attached_session_signals_superseded_socket() {
        let registry = Arc::new(Mutex::new(RoomRegistry::new()));
        let local_sessions = Arc::new(Mutex::new(LocalSessionRegistry::new()));
        let mut slot1 = SocketSessionSlot::new("caller_1".to_string());

        let created = handle_ws_text_frame(
            r#"{"type":"new_game","hero":"arythea","seed":42}"#,
            &registry,
            &local_sessions,
            &mut slot1,
            false,
        )
        .await;
        let (session_id, session_token) = match &created.direct_responses[0] {
            ServerMessage::LocalSessionCreated {
                session_id,
                session_token,
            } => (session_id.clone(), session_token.clone()),
            other => panic!("expected LocalSessionCreated, got {other:?}"),
        };

        // Socket 2 explicitly abandons the still-attached session on socket 1.
        let mut slot2 = SocketSessionSlot::new("caller_1".to_string());
        let restart_res = handle_ws_text_frame(
            &serde_json::json!({
                "type": "new_game",
                "hero": "tovak",
                "seed": 99,
                "abandonSessionId": session_id,
                "abandonSessionToken": session_token,
            })
            .to_string(),
            &registry,
            &local_sessions,
            &mut slot2,
            false,
        )
        .await;
        assert!(matches!(
            restart_res.direct_responses.first(),
            Some(ServerMessage::LocalSessionCreated { .. })
        ));

        // Attached socket 1 must be signaled on local_superseded_rx.
        assert!(matches!(
            slot1.local_superseded_rx.as_mut().unwrap().try_recv(),
            Ok(())
        ));
    }

    #[tokio::test]
    async fn issue_1243_online_room_reattach_preserves_game_and_state() {
        let mut reg = RoomRegistry::new();
        let p0 = reg
            .create_room_with_balanced(
                2,
                Some(SCENARIO_FULL_CONQUEST_2P.to_string()),
                Some(42),
                Some(Hero::Arythea),
                None,
                false,
            )
            .unwrap();
        let (p1, _) = reg.join_or_rejoin_room(&p0.game_id, None).unwrap();

        let (tx0, mut rx0) = mpsc::channel(CONNECTION_QUEUE_CAPACITY);
        let (b0, _close_rx0) = reg
            .attach_connection(&p0.game_id, &p0.session_token, tx0)
            .unwrap();
        let (tx1, mut rx1) = mpsc::channel(CONNECTION_QUEUE_CAPACITY);
        let (_b1, _close_rx1) = reg
            .attach_connection(&p0.game_id, &p1.session_token, tx1)
            .unwrap();
        reg.select_hero(&p0.game_id, &p1.player_id, _b1.conn_id, Hero::Tovak)
            .unwrap();

        // Drain initial frames on p0.
        while rx0.try_recv().is_ok() {}
        while rx1.try_recv().is_ok() {}

        // Detach p0 and reattach -> receives SessionJoined, GameStarted, and StateUpdate with empty events.
        reg.detach_connection(&b0.game_id, &p0.player_id, b0.conn_id);
        let (tx0_re, mut rx0_re) = mpsc::channel(CONNECTION_QUEUE_CAPACITY);
        let (_b0_re, _close_rx0_re) = reg
            .attach_connection(&p0.game_id, &p0.session_token, tx0_re)
            .unwrap();

        assert!(matches!(
            rx0_re.try_recv(),
            Ok(ServerMessage::SessionJoined { .. })
        ));
        assert!(matches!(
            rx0_re.try_recv(),
            Ok(ServerMessage::GameStarted { .. })
        ));
        match rx0_re.try_recv() {
            Ok(ServerMessage::StateUpdate { events, state, .. }) => {
                assert!(events.is_empty());
                assert_eq!(state.players.len(), 2);
            }
            other => panic!("expected StateUpdate on reattach, got {other:?}"),
        }
    }

    #[tokio::test]
    async fn issue_1251_http_and_ws_reclaim_expired_rooms_and_report_expiry_feedback() {
        use axum::body::Body;
        use axum::http::{header, Method, Request};
        use tower::ServiceExt;

        let clock = ManualClock::new(Instant::now());
        let config = RoomLifecycleConfig {
            max_rooms: 1,
            abandoned_lobby_ttl: Duration::from_secs(30),
            disconnected_game_ttl: Duration::from_secs(60),
            ended_game_ttl: Duration::from_secs(10),
            connection_queue_capacity: CONNECTION_QUEUE_CAPACITY,
        };
        let registry = Arc::new(Mutex::new(RoomRegistry::with_config_and_clock(
            config,
            clock.clone(),
        )));
        let local_sessions = Arc::new(Mutex::new(LocalSessionRegistry::new()));
        let app = build_router(registry, local_sessions, None, false);

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind ephemeral port");
        let addr = listener.local_addr().unwrap();
        let router_for_server = app.clone();
        let server_task = tokio::spawn(async move {
            let _ = axum::serve(listener, router_for_server).await;
        });

        // Create room r1 via HTTP POST /games.
        let create_resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri("/games")
                    .header(header::CONTENT_TYPE, "application/json")
                    .header(PROTOCOL_VERSION_HEADER, PROTOCOL_VERSION.to_string())
                    .body(Body::from(r#"{"playerCount":2,"seed":42,"heroId":"arythea"}"#))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(create_resp.status(), StatusCode::CREATED);
        let r1: RoomBootstrapResponse = read_json_body(create_resp).await;

        // Before grace expires: GET succeeds, cap rejects a 2nd room, and token rejoin refreshes grace.
        clock.advance(Duration::from_secs(20));
        let get_ok = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::GET)
                    .uri(format!("/games/{}", r1.game_id))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(get_ok.status(), StatusCode::OK);

        let cap_resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri("/games")
                    .header(header::CONTENT_TYPE, "application/json")
                    .header(PROTOCOL_VERSION_HEADER, PROTOCOL_VERSION.to_string())
                    .body(Body::from(r#"{"playerCount":2,"seed":43,"heroId":"tovak"}"#))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(cap_resp.status(), StatusCode::SERVICE_UNAVAILABLE);
        let cap_err: HttpErrorResponse = read_json_body(cap_resp).await;
        assert_eq!(cap_err.error, ERR_SERVER_AT_CAPACITY);

        let rejoin_ok = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri(format!("/games/{}/join", r1.game_id))
                    .header(header::CONTENT_TYPE, "application/json")
                    .header(PROTOCOL_VERSION_HEADER, PROTOCOL_VERSION.to_string())
                    .body(Body::from(format!(
                        r#"{{"sessionToken":"{}"}}"#,
                        r1.session_token
                    )))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(rejoin_ok.status(), StatusCode::OK);

        // Advance past lobby TTL without touching r1 -> POST /games itself reclaims r1 at cap = 1.
        clock.advance(Duration::from_secs(30));

        let r2_resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri("/games")
                    .header(header::CONTENT_TYPE, "application/json")
                    .header(PROTOCOL_VERSION_HEADER, PROTOCOL_VERSION.to_string())
                    .body(Body::from(r#"{"playerCount":2,"seed":44,"heroId":"goldyx"}"#))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(r2_resp.status(), StatusCode::CREATED);
        let r2: RoomBootstrapResponse = read_json_body(r2_resp).await;

        let get_r1_gone = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::GET)
                    .uri(format!("/games/{}", r1.game_id))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(get_r1_gone.status(), StatusCode::NOT_FOUND);

        // Expire r2 and verify GET, POST /join, and WS attach expiry feedback.
        clock.advance(Duration::from_secs(30));

        let get_expired = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::GET)
                    .uri(format!("/games/{}", r2.game_id))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(get_expired.status(), StatusCode::NOT_FOUND);
        let get_err: HttpErrorResponse = read_json_body(get_expired).await;
        assert_eq!(get_err.error, ERR_GAME_NOT_FOUND);
        assert!(get_err.message.contains("expired"));

        let join_expired = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri(format!("/games/{}/join", r2.game_id))
                    .header(header::CONTENT_TYPE, "application/json")
                    .header(PROTOCOL_VERSION_HEADER, PROTOCOL_VERSION.to_string())
                    .body(Body::from(format!(
                        r#"{{"sessionToken":"{}"}}"#,
                        r2.session_token
                    )))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(join_expired.status(), StatusCode::NOT_FOUND);
        let join_err: HttpErrorResponse = read_json_body(join_expired).await;
        assert_eq!(join_err.error, ERR_GAME_NOT_FOUND);

        // WS attach attempt after expiry receives game_not_found + Close(1008).
        let (mut ws_expired, _) = tokio_tungstenite::connect_async(format!(
            "ws://{addr}/ws?gameId={}&sessionToken={}&{PROTOCOL_VERSION_QUERY_PARAM}={PROTOCOL_VERSION}",
            r2.game_id, r2.session_token
        ))
        .await
        .expect("connect expired ws");
        let ws_err = ws_recv_json(&mut ws_expired).await;
        assert_eq!(ws_err["type"], "error");
        assert_eq!(ws_err["errorCode"], ERR_GAME_NOT_FOUND);

        use futures_util::StreamExt;
        let close_frame = tokio::time::timeout(Duration::from_secs(2), ws_expired.next())
            .await
            .expect("expired ws should close promptly");
        match close_frame {
            Some(Ok(tokio_tungstenite::tungstenite::Message::Close(Some(frame)))) => {
                assert_eq!(u16::from(frame.code), WS_CLOSE_POLICY_VIOLATION);
            }
            other => panic!("expected Close(1008), got {other:?}"),
        }

        server_task.abort();
    }

    #[tokio::test]
    async fn issue_1251_live_websocket_distinguishes_slow_client_from_session_replacement() {
        let config = RoomLifecycleConfig {
            connection_queue_capacity: 4,
            ..RoomLifecycleConfig::default()
        };
        let registry = Arc::new(Mutex::new(RoomRegistry::with_config(config)));
        let local_sessions = Arc::new(Mutex::new(LocalSessionRegistry::new()));
        let (p0, p1) = {
            let mut reg = registry.lock().await;
            let p0 = reg
                .create_room_with_balanced(2, None, Some(42), Some(Hero::Arythea), None, false)
                .unwrap();
            let (p1, _) = reg.join_or_rejoin_room(&p0.game_id, None).unwrap();
            (p0, p1)
        };

        let app = build_router(registry.clone(), local_sessions, None, false);
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind ephemeral port");
        let addr = listener.local_addr().unwrap();
        let server_task = tokio::spawn(async move {
            let _ = axum::serve(listener, app).await;
        });

        let (mut ws0, _) = tokio_tungstenite::connect_async(format!(
            "ws://{addr}/ws?gameId={}&sessionToken={}&{PROTOCOL_VERSION_QUERY_PARAM}={PROTOCOL_VERSION}",
            p0.game_id, p0.session_token
        ))
        .await
        .expect("connect ws0");
        assert_eq!(ws_recv_json(&mut ws0).await["type"], "hello");
        assert_eq!(ws_recv_json(&mut ws0).await["type"], "session_joined");
        assert_eq!(ws_recv_json(&mut ws0).await["type"], "lobby_update");

        let (mut ws1_old, _) = tokio_tungstenite::connect_async(format!(
            "ws://{addr}/ws?gameId={}&sessionToken={}&{PROTOCOL_VERSION_QUERY_PARAM}={PROTOCOL_VERSION}",
            p1.game_id, p1.session_token
        ))
        .await
        .expect("connect ws1_old");
        assert_eq!(ws_recv_json(&mut ws1_old).await["type"], "hello");
        assert_eq!(ws_recv_json(&mut ws1_old).await["type"], "session_joined");
        assert_eq!(ws_recv_json(&mut ws1_old).await["type"], "lobby_update");

        // Replacing p1 with ws1_new closes ws1_old with session_superseded + Close(4001).
        let (mut ws1_new, _) = tokio_tungstenite::connect_async(format!(
            "ws://{addr}/ws?gameId={}&sessionToken={}&{PROTOCOL_VERSION_QUERY_PARAM}={PROTOCOL_VERSION}",
            p1.game_id, p1.session_token
        ))
        .await
        .expect("connect ws1_new");
        assert_eq!(ws_recv_json(&mut ws1_new).await["type"], "hello");
        assert_eq!(ws_recv_json(&mut ws1_new).await["type"], "session_joined");
        assert_eq!(ws_recv_json(&mut ws1_new).await["type"], "lobby_update");

        let superseded_err = ws_recv_json(&mut ws1_old).await;
        assert_eq!(superseded_err["type"], "error");
        assert_eq!(superseded_err["errorCode"], ERR_SESSION_SUPERSEDED);
        use futures_util::StreamExt;
        match tokio::time::timeout(Duration::from_secs(2), ws1_old.next())
            .await
            .expect("superseded socket should close promptly")
        {
            Some(Ok(tokio_tungstenite::tungstenite::Message::Close(Some(frame)))) => {
                assert_eq!(u16::from(frame.code), WS_CLOSE_SESSION_SUPERSEDED);
            }
            other => panic!("expected Close(4001), got {other:?}"),
        }

        // Start game via ws1_new and drain initial frames on both sockets.
        ws_send_json(
            &mut ws1_new,
            serde_json::json!({ "type": "select_hero", "heroId": "tovak" }),
        )
        .await;
        assert_eq!(ws_recv_json(&mut ws1_new).await["type"], "lobby_update");
        assert_eq!(ws_recv_json(&mut ws1_new).await["type"], "game_started");
        let _ = ws_recv_state_update(&mut ws1_new).await;

        assert_eq!(ws_recv_json(&mut ws0).await["type"], "lobby_update");
        assert_eq!(ws_recv_json(&mut ws0).await["type"], "game_started");
        let _ = ws_recv_state_update(&mut ws0).await;

        // Synchronously push > queue capacity (4) broadcasts without yielding to ws0's reader.
        {
            let mut reg = registry.lock().await;
            for _ in 0..6 {
                reg.mutate_room_game_and_broadcast(&p0.game_id, |_, _| {});
            }
        }

        // ws0 must receive slow_client + Close(1013), NOT session_superseded / Close(4001),
        // even if a queued state_update was already dispatched before the close signal ran.
        let slow_err = tokio::time::timeout(Duration::from_secs(2), async {
            for _ in 0..=config.connection_queue_capacity {
                let msg = ws_recv_json(&mut ws0).await;
                if msg["type"] == "state_update" {
                    continue;
                }
                return msg;
            }
            panic!("expected slow_client error after queued state_update frames");
        })
        .await
        .expect("slow socket should receive slow_client error promptly");
        assert_eq!(slow_err["type"], "error");
        assert_eq!(slow_err["errorCode"], ERR_SLOW_CLIENT);
        match tokio::time::timeout(Duration::from_secs(2), ws0.next())
            .await
            .expect("slow socket should close promptly")
        {
            Some(Ok(tokio_tungstenite::tungstenite::Message::Close(Some(frame)))) => {
                assert_eq!(u16::from(frame.code), WS_CLOSE_TRY_AGAIN_LATER);
                assert_eq!(frame.reason, ERR_SLOW_CLIENT);
            }
            other => panic!("expected Close(1013), got {other:?}"),
        }

        // Reconnecting ws0 with its same session token succeeds and resyncs.
        let (mut ws0_re, _) = tokio_tungstenite::connect_async(format!(
            "ws://{addr}/ws?gameId={}&sessionToken={}&{PROTOCOL_VERSION_QUERY_PARAM}={PROTOCOL_VERSION}",
            p0.game_id, p0.session_token
        ))
        .await
        .expect("reconnect ws0_re");
        assert_eq!(ws_recv_json(&mut ws0_re).await["type"], "hello");
        assert_eq!(ws_recv_json(&mut ws0_re).await["type"], "session_joined");
        assert_eq!(ws_recv_json(&mut ws0_re).await["type"], "game_started");
        let _ = ws_recv_state_update(&mut ws0_re).await;

        server_task.abort();
    }

    #[tokio::test]
    async fn issue_1251_inbound_frame_after_slow_client_eviction_closes_with_slow_client() {
        let config = RoomLifecycleConfig {
            connection_queue_capacity: 4,
            ..RoomLifecycleConfig::default()
        };
        let registry = Arc::new(Mutex::new(RoomRegistry::with_config(config)));
        let local_sessions = Arc::new(Mutex::new(LocalSessionRegistry::new()));

        let mut slot0 = SocketSessionSlot::new("caller_0".to_string());
        let create_outcome = handle_ws_text_frame(
            r#"{"type":"create_room","playerCount":2,"seed":42,"heroId":"arythea"}"#,
            &registry,
            &local_sessions,
            &mut slot0,
            false,
        )
        .await;
        assert!(create_outcome.direct_responses.is_empty());
        let game_id = slot0.room_binding.as_ref().unwrap().game_id.clone();

        let p1 = {
            let mut reg = registry.lock().await;
            reg.join_or_rejoin_room(&game_id, None).unwrap().0
        };
        let mut slot1 = SocketSessionSlot::new("caller_1".to_string());
        let _ = handle_ws_text_frame(
            &serde_json::json!({
                "type": "join_game",
                "gameId": game_id,
                "sessionToken": p1.session_token,
            })
            .to_string(),
            &registry,
            &local_sessions,
            &mut slot1,
            false,
        )
        .await;

        // Drain lobby attach/join frames before starting the game so start broadcasts fit cleanly.
        while slot0.room_rx.as_mut().unwrap().try_recv().is_ok() {}
        while slot1.room_rx.as_mut().unwrap().try_recv().is_ok() {}

        let _ = handle_ws_text_frame(
            r#"{"type":"select_hero","heroId":"tovak"}"#,
            &registry,
            &local_sessions,
            &mut slot1,
            false,
        )
        .await;

        // Drain start frames and confirm slot0 is still open before the overflow loop runs.
        while slot0.room_rx.as_mut().unwrap().try_recv().is_ok() {}
        while slot1.room_rx.as_mut().unwrap().try_recv().is_ok() {}
        assert!(slot0.room_close_rx.as_mut().unwrap().try_recv().is_err());

        // Overflow slot0's outbound channel via broadcasts (while keeping slot1 drained).
        {
            let mut reg = registry.lock().await;
            for _ in 0..6 {
                reg.mutate_room_game_and_broadcast(&game_id, |_, _| {});
                while slot1.room_rx.as_mut().unwrap().try_recv().is_ok() {}
            }
        }

        // An inbound frame sent on slot0 before noticing the close signal gets ERR_SLOW_CLIENT + SlowClient close.
        let stale_action = handle_ws_text_frame(
            r#"{"type":"action","action":"Undo","epoch":0}"#,
            &registry,
            &local_sessions,
            &mut slot0,
            false,
        )
        .await;
        assert_eq!(
            stale_action.close_after_error,
            Some(ConnectionCloseReason::SlowClient)
        );
        match &stale_action.direct_responses[0] {
            ServerMessage::Error { error_code, .. } => {
                assert_eq!(error_code.as_deref(), Some(ERR_SLOW_CLIENT));
            }
            other => panic!("expected slow_client error, got {other:?}"),
        }
    }

    #[tokio::test]
    async fn issue_1251_inbound_frame_preserves_slow_client_after_replacement_reattach() {
        let config = RoomLifecycleConfig {
            connection_queue_capacity: 4,
            ..RoomLifecycleConfig::default()
        };
        let registry = Arc::new(Mutex::new(RoomRegistry::with_config(config)));
        let local_sessions = Arc::new(Mutex::new(LocalSessionRegistry::new()));

        let mut slot0 = SocketSessionSlot::new("caller_0".to_string());
        let _ = handle_ws_text_frame(
            r#"{"type":"create_room","playerCount":2,"seed":42,"heroId":"arythea"}"#,
            &registry,
            &local_sessions,
            &mut slot0,
            false,
        )
        .await;
        let game_id = slot0.room_binding.as_ref().unwrap().game_id.clone();

        let (p0_token, p1_token) = {
            let mut reg = registry.lock().await;
            let p0_boot = reg.join_or_rejoin_room(&game_id, None).unwrap().0;
            // Re-read p0's token from the room? Actually join_or_rejoin_room above joined p1; extract p0 via SessionJoined!
            let p0_token = match slot0.room_rx.as_mut().unwrap().try_recv() {
                Ok(ServerMessage::SessionJoined { session_token, .. }) => session_token,
                other => panic!("expected SessionJoined on slot0, got {other:?}"),
            };
            (p0_token, p0_boot.session_token)
        };

        let mut slot1 = SocketSessionSlot::new("caller_1".to_string());
        let _ = handle_ws_text_frame(
            &serde_json::json!({
                "type": "join_game",
                "gameId": game_id,
                "sessionToken": p1_token,
            })
            .to_string(),
            &registry,
            &local_sessions,
            &mut slot1,
            false,
        )
        .await;
        while slot0.room_rx.as_mut().unwrap().try_recv().is_ok() {}
        while slot1.room_rx.as_mut().unwrap().try_recv().is_ok() {}

        let _ = handle_ws_text_frame(
            r#"{"type":"select_hero","heroId":"tovak"}"#,
            &registry,
            &local_sessions,
            &mut slot1,
            false,
        )
        .await;
        while slot0.room_rx.as_mut().unwrap().try_recv().is_ok() {}
        while slot1.room_rx.as_mut().unwrap().try_recv().is_ok() {}

        // Evict slot0 via SlowClient backpressure.
        {
            let mut reg = registry.lock().await;
            for _ in 0..6 {
                reg.mutate_room_game_and_broadcast(&game_id, |_, _| {});
                while slot1.room_rx.as_mut().unwrap().try_recv().is_ok() {}
            }
        }

        // Player 0 reconnects on slot0_re BEFORE slot0 processes its inbound Action frame.
        let old_binding = slot0.room_binding.as_ref().unwrap().clone();
        let mut slot0_re = SocketSessionSlot::new("caller_0".to_string());
        let rejoin_outcome = handle_ws_text_frame(
            &serde_json::json!({
                "type": "join_game",
                "gameId": game_id,
                "sessionToken": p0_token,
            })
            .to_string(),
            &registry,
            &local_sessions,
            &mut slot0_re,
            false,
        )
        .await;
        assert!(rejoin_outcome.direct_responses.is_empty());
        assert!(rejoin_outcome.close_after_error.is_none());
        let new_binding = slot0_re
            .room_binding
            .as_ref()
            .expect("replacement join_game must bind slot0_re");
        assert_eq!(new_binding.player_id, old_binding.player_id);
        assert_ne!(new_binding.conn_id, old_binding.conn_id);

        // slot0's Action frame still reports SlowClient (its recorded eviction reason), not SessionSuperseded.
        let stale_undo = handle_ws_text_frame(
            r#"{"type":"action","action":"Undo","epoch":0}"#,
            &registry,
            &local_sessions,
            &mut slot0,
            false,
        )
        .await;
        assert_eq!(
            stale_undo.close_after_error,
            Some(ConnectionCloseReason::SlowClient)
        );
        match &stale_undo.direct_responses[0] {
            ServerMessage::Error { error_code, .. } => {
                assert_eq!(error_code.as_deref(), Some(ERR_SLOW_CLIENT));
            }
            other => panic!("expected slow_client error, got {other:?}"),
        }
    }

    #[tokio::test]
    async fn issue_1251_room_switch_preserves_pending_slow_client_close_reason() {
        let config = RoomLifecycleConfig {
            connection_queue_capacity: 4,
            ..RoomLifecycleConfig::default()
        };
        let registry = Arc::new(Mutex::new(RoomRegistry::with_config(config)));
        let local_sessions = Arc::new(Mutex::new(LocalSessionRegistry::new()));

        let mut slot0 = SocketSessionSlot::new("caller_0".to_string());
        let _ = handle_ws_text_frame(
            r#"{"type":"create_room","playerCount":2,"seed":42,"heroId":"arythea"}"#,
            &registry,
            &local_sessions,
            &mut slot0,
            false,
        )
        .await;
        let game_id = slot0.room_binding.as_ref().unwrap().game_id.clone();

        let p1 = {
            let mut reg = registry.lock().await;
            reg.join_or_rejoin_room(&game_id, None).unwrap().0
        };
        let mut slot1 = SocketSessionSlot::new("caller_1".to_string());
        let _ = handle_ws_text_frame(
            &serde_json::json!({
                "type": "join_game",
                "gameId": game_id,
                "sessionToken": p1.session_token,
            })
            .to_string(),
            &registry,
            &local_sessions,
            &mut slot1,
            false,
        )
        .await;
        while slot0.room_rx.as_mut().unwrap().try_recv().is_ok() {}
        while slot1.room_rx.as_mut().unwrap().try_recv().is_ok() {}

        let _ = handle_ws_text_frame(
            r#"{"type":"select_hero","heroId":"tovak"}"#,
            &registry,
            &local_sessions,
            &mut slot1,
            false,
        )
        .await;
        while slot0.room_rx.as_mut().unwrap().try_recv().is_ok() {}
        while slot1.room_rx.as_mut().unwrap().try_recv().is_ok() {}

        // Evict slot0 via SlowClient backpressure.
        {
            let mut reg = registry.lock().await;
            for _ in 0..6 {
                reg.mutate_room_game_and_broadcast(&game_id, |_, _| {});
                while slot1.room_rx.as_mut().unwrap().try_recv().is_ok() {}
            }
        }

        // Attempting to switch rooms via create_room surfaces SlowClient instead of overwriting room_close_rx.
        let switch_outcome = handle_ws_text_frame(
            r#"{"type":"create_room","playerCount":2,"seed":99,"heroId":"goldyx"}"#,
            &registry,
            &local_sessions,
            &mut slot0,
            false,
        )
        .await;
        assert_eq!(
            switch_outcome.close_after_error,
            Some(ConnectionCloseReason::SlowClient)
        );
        match &switch_outcome.direct_responses[0] {
            ServerMessage::Error { error_code, .. } => {
                assert_eq!(error_code.as_deref(), Some(ERR_SLOW_CLIENT));
            }
            other => panic!("expected slow_client error, got {other:?}"),
        }
    }

    #[tokio::test]
    async fn issue_1251_slow_client_close_preserves_undelivered_session_joined() {
        let config = RoomLifecycleConfig {
            connection_queue_capacity: 3,
            ..RoomLifecycleConfig::default()
        };
        let registry = Arc::new(Mutex::new(RoomRegistry::with_config(config)));

        let (p0, p1) = {
            let mut reg = registry.lock().await;
            let p0 = reg
                .create_room_with_balanced(2, None, Some(42), Some(Hero::Arythea), None, false)
                .unwrap();
            let (p1, _) = reg.join_or_rejoin_room(&p0.game_id, None).unwrap();
            (p0, p1)
        };

        let (tx0, _rx0) = mpsc::channel(config.connection_queue_capacity);
        let (c0, _close0) = registry
            .lock()
            .await
            .attach_connection(&p0.game_id, &p0.session_token, tx0)
            .unwrap();

        // Attach p1 (queues SessionJoined + LobbyUpdate = 2/3), then host switches hero twice to evict p1
        // before p1's socket ever delivers SessionJoined.
        let (tx1, rx1) = mpsc::channel(config.connection_queue_capacity);
        let (b1, close1) = {
            let mut reg = registry.lock().await;
            let attached = reg
                .attach_connection(&p0.game_id, &p1.session_token, tx1)
                .unwrap();
            reg.select_hero(&p0.game_id, &p0.player_id, c0.conn_id, Hero::Goldyx)
                .unwrap();
            reg.select_hero(&p0.game_id, &p0.player_id, c0.conn_id, Hero::Tovak)
                .unwrap();
            attached
        };

        let slot_cell = Arc::new(Mutex::new(Some(SocketSessionSlot {
            caller_key: "caller_1".to_string(),
            local_binding: None,
            local_superseded_rx: None,
            room_binding: Some(b1),
            room_rx: Some(rx1),
            room_close_rx: Some(close1),
            delivered_session_joined: false,
        })));

        let slot_for_route = slot_cell.clone();
        let app = Router::new().route(
            "/test-evict",
            get(move |ws: WebSocketUpgrade| {
                let slot_for_route = slot_for_route.clone();
                async move {
                    ws.on_upgrade(move |mut socket| async move {
                        let mut slot = slot_for_route.lock().await.take().unwrap();
                        let reason = slot.room_close_rx.as_mut().unwrap().try_recv().unwrap();
                        close_evicted_room_socket(&mut socket, &mut slot, reason).await;
                    })
                }
            }),
        );

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind ephemeral port");
        let addr = listener.local_addr().unwrap();
        let server_task = tokio::spawn(async move {
            let _ = axum::serve(listener, app).await;
        });

        let (mut ws1, _) = tokio_tungstenite::connect_async(format!("ws://{addr}/test-evict"))
            .await
            .expect("connect test-evict");

        // Must receive SessionJoined with sessionToken BEFORE slow_client + Close(1013),
        // while subsequent LobbyUpdate frames are discarded.
        let joined = ws_recv_json(&mut ws1).await;
        assert_eq!(joined["type"], "session_joined");
        assert_eq!(joined["sessionToken"], p1.session_token);

        let slow_err = ws_recv_json(&mut ws1).await;
        assert_eq!(slow_err["type"], "error");
        assert_eq!(slow_err["errorCode"], ERR_SLOW_CLIENT);

        use futures_util::StreamExt;
        match tokio::time::timeout(Duration::from_secs(2), ws1.next())
            .await
            .expect("evicted socket should close promptly")
        {
            Some(Ok(tokio_tungstenite::tungstenite::Message::Close(Some(frame)))) => {
                assert_eq!(u16::from(frame.code), WS_CLOSE_TRY_AGAIN_LATER);
                assert_eq!(frame.reason, ERR_SLOW_CLIENT);
            }
            other => panic!("expected Close(1013), got {other:?}"),
        }

        server_task.abort();
    }

    #[tokio::test]
    async fn issue_1250_legacy_undo_frame_rejected_without_mutation() {
        let registry = Arc::new(Mutex::new(RoomRegistry::new()));
        let local_sessions = Arc::new(Mutex::new(LocalSessionRegistry::new()));
        let mut slot = SocketSessionSlot::new("caller_legacy_undo".to_string());

        // Start a solo session and advance to a reversible state with a non-empty undo stack.
        let start = handle_ws_text_frame(
            r#"{"type":"new_game","hero":"arythea","seed":42}"#,
            &registry,
            &local_sessions,
            &mut slot,
            false,
        )
        .await;
        let (session_id, session_token) = match &start.direct_responses[0] {
            ServerMessage::LocalSessionCreated {
                session_id,
                session_token,
            } => (session_id.clone(), session_token.clone()),
            other => panic!("expected LocalSessionCreated, got {other:?}"),
        };
        let (epoch0, tactic) = match &start.direct_responses[1] {
            ServerMessage::StateUpdate {
                epoch,
                legal_actions,
                ..
            } => (
                *epoch,
                legal_actions
                    .iter()
                    .find(|a| matches!(a, LegalAction::SelectTactic { tactic_id } if tactic_id.as_str() == mk_data::tactics::TACTIC_EARLY_BIRD))
                    .cloned()
                    .expect("early_bird tactic must be available"),
            ),
            other => panic!("expected initial StateUpdate, got {other:?}"),
        };

        let after_tactic = handle_ws_text_frame(
            &serde_json::json!({ "type": "action", "action": tactic, "epoch": epoch0 }).to_string(),
            &registry,
            &local_sessions,
            &mut slot,
            false,
        )
        .await;
        let (epoch1, sideways) = match &after_tactic.direct_responses[0] {
            ServerMessage::StateUpdate {
                epoch,
                legal_actions,
                ..
            } => (
                *epoch,
                legal_actions
                    .iter()
                    .find(|a| matches!(a, LegalAction::PlayCardSideways { .. }))
                    .cloned()
                    .expect("sideways action must be available"),
            ),
            other => panic!("expected StateUpdate after tactic, got {other:?}"),
        };

        let after_play = handle_ws_text_frame(
            &serde_json::json!({ "type": "action", "action": sideways, "epoch": epoch1 })
                .to_string(),
            &registry,
            &local_sessions,
            &mut slot,
            false,
        )
        .await;
        let (epoch2, legal_before) = match &after_play.direct_responses[0] {
            ServerMessage::StateUpdate {
                epoch,
                legal_actions,
                ..
            } => (*epoch, legal_actions.clone()),
            other => panic!("expected StateUpdate after sideways play, got {other:?}"),
        };
        assert!(legal_before.contains(&LegalAction::Undo));

        // Legacy {"type":"undo"} frame must fail deserialization cleanly without mutating state.
        let legacy_outcome = handle_ws_text_frame(
            r#"{"type":"undo"}"#,
            &registry,
            &local_sessions,
            &mut slot,
            false,
        )
        .await;
        assert!(legacy_outcome.close_after_error.is_none());
        match &legacy_outcome.direct_responses[0] {
            ServerMessage::Error { error_code, .. } => {
                assert_eq!(error_code.as_deref(), Some(ERR_INVALID_PAYLOAD));
            }
            other => panic!("expected ERR_INVALID_PAYLOAD, got {other:?}"),
        }

        // Epochless {"type":"action","action":"Undo"} frame must also fail deserialization
        // cleanly without mutating state.
        let epochless_outcome = handle_ws_text_frame(
            r#"{"type":"action","action":"Undo"}"#,
            &registry,
            &local_sessions,
            &mut slot,
            false,
        )
        .await;
        assert!(epochless_outcome.close_after_error.is_none());
        match &epochless_outcome.direct_responses[0] {
            ServerMessage::Error { error_code, .. } => {
                assert_eq!(error_code.as_deref(), Some(ERR_INVALID_PAYLOAD));
            }
            other => panic!("expected ERR_INVALID_PAYLOAD for epochless undo, got {other:?}"),
        }

        // Resuming confirms state, epoch, and undo availability were completely untouched.
        let mut resume_slot = SocketSessionSlot::new("caller_legacy_undo".to_string());
        let resumed = handle_ws_text_frame(
            &serde_json::json!({
                "type": "resume_local_game",
                "sessionId": session_id,
                "sessionToken": session_token,
                "lastEpoch": epoch2,
            })
            .to_string(),
            &registry,
            &local_sessions,
            &mut resume_slot,
            false,
        )
        .await;
        match &resumed.direct_responses[0] {
            ServerMessage::StateUpdate {
                epoch,
                legal_actions,
                events,
                ..
            } => {
                assert_eq!(*epoch, epoch2);
                assert!(events.is_empty());
                assert!(legal_actions.contains(&LegalAction::Undo));
            }
            other => panic!("expected StateUpdate on resume, got {other:?}"),
        }

        // Online room: raw {"type":"undo"} also fails deserialization cleanly without mutating room state.
        let mut p0_slot = SocketSessionSlot::new("caller_online_0".to_string());
        let _ = handle_ws_text_frame(
            r#"{"type":"create_room","playerCount":2,"seed":42,"heroId":"arythea"}"#,
            &registry,
            &local_sessions,
            &mut p0_slot,
            false,
        )
        .await;
        let game_id = p0_slot.room_binding.as_ref().unwrap().game_id.clone();
        let p1_token = {
            let mut reg = registry.lock().await;
            reg.join_or_rejoin_room(&game_id, None).unwrap().0.session_token
        };
        let mut p1_slot = SocketSessionSlot::new("caller_online_1".to_string());
        let _ = handle_ws_text_frame(
            &serde_json::json!({
                "type": "join_game",
                "gameId": game_id,
                "sessionToken": p1_token,
            })
            .to_string(),
            &registry,
            &local_sessions,
            &mut p1_slot,
            false,
        )
        .await;
        let _ = handle_ws_text_frame(
            r#"{"type":"select_hero","heroId":"tovak"}"#,
            &registry,
            &local_sessions,
            &mut p1_slot,
            false,
        )
        .await;
        while p0_slot.room_rx.as_mut().unwrap().try_recv().is_ok() {}
        let epoch_before = registry
            .lock()
            .await
            .inspect_room_game(&game_id, |s| s.action_epoch);
        let online_legacy = handle_ws_text_frame(
            r#"{"type":"undo"}"#,
            &registry,
            &local_sessions,
            &mut p0_slot,
            false,
        )
        .await;
        assert!(online_legacy.close_after_error.is_none());
        match &online_legacy.direct_responses[0] {
            ServerMessage::Error { error_code, .. } => {
                assert_eq!(error_code.as_deref(), Some(ERR_INVALID_PAYLOAD));
            }
            other => panic!("expected ERR_INVALID_PAYLOAD for online room, got {other:?}"),
        }
        assert_eq!(
            registry
                .lock()
                .await
                .inspect_room_game(&game_id, |s| s.action_epoch),
            epoch_before
        );
        assert!(p0_slot.room_rx.as_mut().unwrap().try_recv().is_err());
    }

    #[tokio::test]
    async fn issue_1250_local_undo_monotonic_epoch_noop_rejections_and_resume_replay() {
        let registry = Arc::new(Mutex::new(RoomRegistry::new()));
        let local_sessions = Arc::new(Mutex::new(LocalSessionRegistry::new()));
        let mut slot = SocketSessionSlot::new("caller_local_undo".to_string());

        let start = handle_ws_text_frame(
            r#"{"type":"new_game","hero":"arythea","seed":42}"#,
            &registry,
            &local_sessions,
            &mut slot,
            false,
        )
        .await;
        let (session_id, session_token) = match &start.direct_responses[0] {
            ServerMessage::LocalSessionCreated {
                session_id,
                session_token,
            } => (session_id.clone(), session_token.clone()),
            other => panic!("expected LocalSessionCreated, got {other:?}"),
        };
        let (epoch0, tactic) = match &start.direct_responses[1] {
            ServerMessage::StateUpdate {
                epoch,
                legal_actions,
                ..
            } => (
                *epoch,
                legal_actions
                    .iter()
                    .find(|a| matches!(a, LegalAction::SelectTactic { tactic_id } if tactic_id.as_str() == mk_data::tactics::TACTIC_EARLY_BIRD))
                    .cloned()
                    .expect("early_bird tactic must be available"),
            ),
            other => panic!("expected initial StateUpdate, got {other:?}"),
        };

        let after_tactic = handle_ws_text_frame(
            &serde_json::json!({ "type": "action", "action": tactic, "epoch": epoch0 }).to_string(),
            &registry,
            &local_sessions,
            &mut slot,
            false,
        )
        .await;
        let (turn_epoch, sideways) = match &after_tactic.direct_responses[0] {
            ServerMessage::StateUpdate {
                epoch,
                legal_actions,
                ..
            } => (
                *epoch,
                legal_actions
                    .iter()
                    .find(|a| matches!(a, LegalAction::PlayCardSideways { .. }))
                    .cloned()
                    .expect("sideways action must be available"),
            ),
            other => panic!("expected StateUpdate after tactic, got {other:?}"),
        };

        // Nothing to undo -> ERR_ACTION_NOT_LEGAL without mutating epoch or retained events.
        let empty_undo = handle_ws_text_frame(
            &serde_json::json!({
                "type": "action",
                "action": LegalAction::Undo,
                "epoch": turn_epoch,
            })
            .to_string(),
            &registry,
            &local_sessions,
            &mut slot,
            false,
        )
        .await;
        match &empty_undo.direct_responses[0] {
            ServerMessage::Error { error_code, .. } => {
                assert_eq!(error_code.as_deref(), Some(ERR_ACTION_NOT_LEGAL));
            }
            other => panic!("expected ERR_ACTION_NOT_LEGAL, got {other:?}"),
        }

        // Play reversible sideways card.
        let after_play = handle_ws_text_frame(
            &serde_json::json!({ "type": "action", "action": sideways, "epoch": turn_epoch })
                .to_string(),
            &registry,
            &local_sessions,
            &mut slot,
            false,
        )
        .await;
        let pre_undo_epoch = match &after_play.direct_responses[0] {
            ServerMessage::StateUpdate {
                epoch,
                legal_actions,
                ..
            } => {
                assert!(legal_actions.contains(&LegalAction::Undo));
                *epoch
            }
            other => panic!("expected StateUpdate after play, got {other:?}"),
        };
        assert_eq!(pre_undo_epoch, turn_epoch + 1);

        // Stale-epoch Undo is rejected with ERR_STALE_EPOCH and does not pop undo_stack.
        let stale_undo = handle_ws_text_frame(
            &serde_json::json!({
                "type": "action",
                "action": LegalAction::Undo,
                "epoch": turn_epoch,
            })
            .to_string(),
            &registry,
            &local_sessions,
            &mut slot,
            false,
        )
        .await;
        match &stale_undo.direct_responses[0] {
            ServerMessage::Error { error_code, .. } => {
                assert_eq!(error_code.as_deref(), Some(ERR_STALE_EPOCH));
            }
            other => panic!("expected ERR_STALE_EPOCH, got {other:?}"),
        }

        // Valid epoch-bound Undo succeeds, emits only [Undone], and advances epoch by 1.
        let undone = handle_ws_text_frame(
            &serde_json::json!({
                "type": "action",
                "action": LegalAction::Undo,
                "epoch": pre_undo_epoch,
            })
            .to_string(),
            &registry,
            &local_sessions,
            &mut slot,
            false,
        )
        .await;
        let post_undo_epoch = match &undone.direct_responses[0] {
            ServerMessage::StateUpdate {
                epoch,
                events,
                legal_actions,
                ..
            } => {
                assert_eq!(*epoch, pre_undo_epoch + 1);
                assert_eq!(
                    events,
                    &vec![mk_types::events::GameEvent::Undone {
                        player_id: PlayerId::from(DEFAULT_PLAYER_ID),
                    }]
                );
                assert!(!legal_actions.contains(&LegalAction::Undo));
                *epoch
            }
            other => panic!("expected StateUpdate after undo, got {other:?}"),
        };

        // Reattach with lastEpoch = pre_undo_epoch -> replays only the post-undo Undone event.
        let mut reattach_missed = SocketSessionSlot::new("caller_local_undo".to_string());
        let replay = handle_ws_text_frame(
            &serde_json::json!({
                "type": "resume_local_game",
                "sessionId": session_id,
                "sessionToken": session_token,
                "lastEpoch": pre_undo_epoch,
            })
            .to_string(),
            &registry,
            &local_sessions,
            &mut reattach_missed,
            false,
        )
        .await;
        match &replay.direct_responses[0] {
            ServerMessage::StateUpdate { epoch, events, .. } => {
                assert_eq!(*epoch, post_undo_epoch);
                assert_eq!(
                    events,
                    &vec![mk_types::events::GameEvent::Undone {
                        player_id: PlayerId::from(DEFAULT_PLAYER_ID),
                    }]
                );
            }
            other => panic!("expected StateUpdate on resume with missed undo, got {other:?}"),
        }

        // Reattach with lastEpoch = post_undo_epoch -> up to date, zero replayed events.
        let mut reattach_caught_up = SocketSessionSlot::new("caller_local_undo".to_string());
        let caught_up = handle_ws_text_frame(
            &serde_json::json!({
                "type": "resume_local_game",
                "sessionId": session_id,
                "sessionToken": session_token,
                "lastEpoch": post_undo_epoch,
            })
            .to_string(),
            &registry,
            &local_sessions,
            &mut reattach_caught_up,
            false,
        )
        .await;
        match &caught_up.direct_responses[0] {
            ServerMessage::StateUpdate { epoch, events, .. } => {
                assert_eq!(*epoch, post_undo_epoch);
                assert!(events.is_empty());
            }
            other => panic!("expected StateUpdate on caught-up resume, got {other:?}"),
        }
    }

    #[test]
    fn issue_1250_hotseat_return_interactive_skill_and_coop_response_attribute_acting_player() {
        use mk_data::skills::SKILL_NOROWAS_PRAYER_OF_WEATHER;
        use mk_types::ids::SkillId;

        let players = vec![
            NewGamePlayer {
                player_id: DEFAULT_PLAYER_ID.to_string(),
                hero: Hero::Norowas,
                team: None,
            },
            NewGamePlayer {
                player_id: TEST_PLAYER_1.to_string(),
                hero: Hero::Tovak,
                team: None,
            },
        ];
        let mut session =
            GameSession::new_hotseat(42, SCENARIO_FULL_CONQUEST_2P, &players, &[], mk_types::enums::DayNightSequence::Standard, None, false).unwrap();
        session.state.round_phase = RoundPhase::PlayerTurns;
        session.state.turn_order = vec![
            PlayerId::from(DEFAULT_PLAYER_ID),
            PlayerId::from(TEST_PLAYER_1),
        ];
        session.state.current_player_index = 0;

        let skill_id = SkillId::from(SKILL_NOROWAS_PRAYER_OF_WEATHER);
        session.state.players[0].skills.push(skill_id.clone());

        // Player 0 activates Prayer of Weather, placing it in the center for other players.
        let epoch0 = session.state.action_epoch;
        session
            .apply_action(
                &LegalAction::UseSkill {
                    skill_id: skill_id.clone(),
                },
                epoch0,
            )
            .unwrap();
        let _ = session.make_update();

        // While hotseat focus stays on player_0 (the skill owner), out-of-turn
        // ReturnInteractiveSkill must be rejected without mutating state (no non-focused scan).
        assert_eq!(session.view_player_idx(), 0);
        let return_action = LegalAction::ReturnInteractiveSkill {
            skill_id: skill_id.clone(),
        };
        assert!(
            mk_engine::legal_actions::enumerate_legal_actions(&session.state, 1)
                .actions
                .contains(&return_action),
            "engine must still enumerate out-of-turn ReturnInteractiveSkill for player_1"
        );
        let epoch1 = session.state.action_epoch;
        let pre_reject_snapshot = serde_json::to_value(session.make_snapshot_update(None)).unwrap();
        assert_eq!(
            session.apply_action(&return_action, epoch0).unwrap_err(),
            CheckedApplyError::StaleActionSet {
                expected: epoch1,
                got: epoch0,
            }
        );
        assert_eq!(
            session.apply_action(&return_action, epoch1).unwrap_err(),
            CheckedApplyError::ActionNotLegal
        );
        assert_eq!(
            session
                .apply_action(
                    &LegalAction::ReturnInteractiveSkill {
                        skill_id: SkillId::from(mk_data::skills::SKILL_GOLDYX_SOURCE_OPENING),
                    },
                    epoch1,
                )
                .unwrap_err(),
            CheckedApplyError::ActionNotLegal
        );
        assert_eq!(
            serde_json::to_value(session.make_snapshot_update(None)).unwrap(),
            pre_reject_snapshot
        );

        // Once turn passes to player_1 (focused in hotseat), ReturnInteractiveSkill succeeds
        // and attributes player_1.
        session.state.current_player_index = 1;
        assert_eq!(session.view_player_idx(), 1);
        session.apply_action(&return_action, epoch1).unwrap();
        let update = session.make_update();
        match update {
            ServerMessage::StateUpdate { epoch, events, .. } => {
                assert_eq!(epoch, epoch1 + 1);
                assert_eq!(
                    events,
                    vec![mk_types::events::GameEvent::InteractiveSkillReturned {
                        player_id: PlayerId::from(TEST_PLAYER_1),
                        skill_id: skill_id.clone(),
                    }],
                    "on-turn ReturnInteractiveSkill must attribute {TEST_PLAYER_1}"
                );
            }
            other => panic!("expected StateUpdate, got {other:?}"),
        }
        assert!(
            session.state.active_modifiers.iter().any(|m| matches!(
                &m.source,
                mk_types::modifier::ModifierSource::Skill { player_id, skill_id: sid }
                    if player_id.as_str() == TEST_PLAYER_1 && sid == &skill_id
            )),
            "returned skill modifier must be owned by {TEST_PLAYER_1}"
        );
        assert!(
            !session.undo_stack.can_undo(),
            "ReturnInteractiveSkill must set an undo checkpoint"
        );

        // Restore turn to player_0 and verify cooperative proposal response while hotseat
        // focuses invited player_1 attributes player_1.
        session.state.current_player_index = 0;
        session.state.pending_cooperative_assault =
            Some(mk_types::state::CooperativeAssaultProposal {
                target: Default::default(),
                proposer_idx: 0,
                hex_coord: mk_types::hex::HexCoord::new(1, 0),
                invited_player_idxs: vec![1],
                accepted_player_idxs: vec![],
                distribution: vec![(0, 1), (1, 1)],
            });
        assert_eq!(session.view_player_idx(), 1);
        let coop_epoch = session.state.action_epoch;
        session
            .apply_action(
                &LegalAction::RespondToCooperativeProposal { accept: false },
                coop_epoch,
            )
            .unwrap();
        assert!(session.state.pending_cooperative_assault.is_none());
        match session.make_update() {
            ServerMessage::StateUpdate { epoch, events, .. } => {
                assert_eq!(epoch, coop_epoch + 1);
                assert!(
                    events.iter().any(|ev| matches!(
                        ev,
                        mk_types::events::GameEvent::ActionTaken { player_id, .. }
                            if player_id.as_str() == TEST_PLAYER_1
                    )),
                    "cooperative proposal response must attribute {TEST_PLAYER_1}, got {events:?}"
                );
            }
            other => panic!("expected StateUpdate, got {other:?}"),
        }
    }

    fn setup_hotseat_coop_city_session(heroes: &[Hero]) -> (GameSession, mk_types::hex::HexCoord) {
        use mk_types::enums::{BasicManaColor, EnemyColor, SiteType, Terrain, TileId};
        use mk_types::hex::HexCoord;
        use mk_types::ids::{CardId, EnemyTokenId};
        use mk_types::state::{HexEnemy, HexState, PlayerFlags, Site};

        let player_ids = [DEFAULT_PLAYER_ID, TEST_PLAYER_1, TEST_PLAYER_2];
        let players: Vec<NewGamePlayer> = heroes
            .iter()
            .enumerate()
            .map(|(idx, &hero)| NewGamePlayer {
                player_id: player_ids[idx].to_string(),
                hero,
                team: None,
            })
            .collect();
        let scenario_id = if heroes.len() == 2 {
            SCENARIO_FULL_CONQUEST_2P
        } else {
            SCENARIO_FULL_CONQUEST_3P
        };
        let mut session = GameSession::new_hotseat(42, scenario_id, &players, &[], mk_types::enums::DayNightSequence::Standard, None, false).unwrap();
        session.state.round_phase = RoundPhase::PlayerTurns;
        session.state.turn_order = players
            .iter()
            .map(|p| PlayerId::from(p.player_id.as_str()))
            .collect();
        session.state.current_player_index = 0;

        let city_coord = HexCoord::new(2, 0);
        let mut city_hex = HexState {
            coord: city_coord,
            terrain: Terrain::Plains,
            tile_id: TileId::StartingA,
            site: Some(Site {
                site_type: SiteType::City,
                owner: None,
                is_conquered: false,
                is_burned: false,
                is_secret: false,
                city_color: Some(BasicManaColor::Blue),
                mine_color: None,
                deep_mine_colors: None,
            }),
            rampaging_enemies: Default::default(),
            enemies: Default::default(),
            ruins_token: None,
            shield_tokens: Vec::new(),
        };
        for copy in 1..=(heroes.len() as u32) {
            city_hex.enemies.push(HexEnemy {
                token_id: EnemyTokenId::from(format_enemy_token_id(ENEMY_PROWLERS, copy)),
                color: EnemyColor::Gray,
                is_revealed: true,
            });
        }
        session.state.map.hexes.insert(city_coord.key(), city_hex);

        let neighbors = city_coord.neighbors();
        for (idx, player) in session.state.players.iter_mut().enumerate() {
            let pos = neighbors[idx];
            session
                .state
                .map
                .hexes
                .entry(pos.key())
                .or_insert_with(|| HexState {
                    coord: pos,
                    terrain: Terrain::Plains,
                    tile_id: TileId::StartingA,
                    site: None,
                    rampaging_enemies: Default::default(),
                    enemies: Default::default(),
                    ruins_token: None,
                    shield_tokens: Vec::new(),
                });
            player.position = Some(pos);
            player.hand = vec![CardId::from(CARD_MARCH)];
            player.flags.insert(PlayerFlags::TACTIC_FLIPPED);
        }

        let _ = session.make_update();
        (session, city_coord)
    }

    #[test]
    fn issue_1365_hotseat_proposer_cancel_2p_and_3p_mid_acceptance() {
        use mk_types::state::PlayerFlags;

        // 1. 2-player: proposer cancels while responder has hotseat focus.
        let (mut session, city_coord) =
            setup_hotseat_coop_city_session(&[Hero::Arythea, Hero::Tovak]);
        let epoch0 = session.state.action_epoch;
        session
            .apply_action(
                &LegalAction::ProposeCooperativeAssault {
                    hex_coord: city_coord,
                    invited_player_idxs: vec![1],
                    distribution: vec![(0, 1), (1, 1)],
                },
                epoch0,
            )
            .unwrap();
        let pending_update = serde_json::to_value(session.make_update()).unwrap();
        assert_eq!(pending_update["state"]["viewerPlayerId"], TEST_PLAYER_1);

        let epoch1 = session.state.action_epoch;
        let pre_stale = serde_json::to_value(session.make_snapshot_update(None)).unwrap();
        assert_eq!(
            session
                .apply_action(&LegalAction::CancelCooperativeProposal, epoch0)
                .unwrap_err(),
            CheckedApplyError::StaleActionSet {
                expected: epoch1,
                got: epoch0,
            }
        );
        assert_eq!(
            serde_json::to_value(session.make_snapshot_update(None)).unwrap(),
            pre_stale
        );

        session
            .apply_action(&LegalAction::CancelCooperativeProposal, epoch1)
            .expect("proposer must be able to cancel cooperative proposal in hotseat");
        assert!(session.state.pending_cooperative_assault.is_none());
        assert_eq!(session.state.action_epoch, epoch1 + 1);
        match session.make_update() {
            ServerMessage::StateUpdate {
                state,
                epoch,
                events,
                ..
            } => {
                assert_eq!(epoch, epoch1 + 1);
                assert_eq!(
                    state.viewer_player_id.as_ref().map(|id| id.as_str()),
                    Some(DEFAULT_PLAYER_ID)
                );
                assert!(
                    events.iter().any(|ev| matches!(
                        ev,
                        mk_types::events::GameEvent::ActionTaken { player_id, .. }
                            if player_id.as_str() == DEFAULT_PLAYER_ID
                    )),
                    "cancel must attribute {DEFAULT_PLAYER_ID}, got {events:?}"
                );
            }
            other => panic!("expected StateUpdate, got {other:?}"),
        }

        // Cancelling with no pending proposal fails with ActionNotLegal without mutation.
        let epoch2 = session.state.action_epoch;
        let pre_no_proposal = serde_json::to_value(session.make_snapshot_update(None)).unwrap();
        assert_eq!(
            session
                .apply_action(&LegalAction::CancelCooperativeProposal, epoch2)
                .unwrap_err(),
            CheckedApplyError::ActionNotLegal
        );
        assert_eq!(
            serde_json::to_value(session.make_snapshot_update(None)).unwrap(),
            pre_no_proposal
        );

        // 2. 3-player mid-acceptance cancel: player_1 accepts -> focus moves to player_2 ->
        // player_0 cancels -> clears proposal, returns focus to player_0, neither token flipped.
        let (mut session_3p, city_coord_3p) =
            setup_hotseat_coop_city_session(&[Hero::Arythea, Hero::Tovak, Hero::Goldyx]);
        let e0 = session_3p.state.action_epoch;
        session_3p
            .apply_action(
                &LegalAction::ProposeCooperativeAssault {
                    hex_coord: city_coord_3p,
                    invited_player_idxs: vec![1, 2],
                    distribution: vec![(0, 1), (1, 1), (2, 1)],
                },
                e0,
            )
            .unwrap();
        assert_eq!(
            serde_json::to_value(session_3p.make_update()).unwrap()["state"]["viewerPlayerId"],
            TEST_PLAYER_1
        );

        let e1 = session_3p.state.action_epoch;
        session_3p
            .apply_action(
                &LegalAction::RespondToCooperativeProposal { accept: true },
                e1,
            )
            .unwrap();
        assert_eq!(
            serde_json::to_value(session_3p.make_update()).unwrap()["state"]["viewerPlayerId"],
            TEST_PLAYER_2
        );

        let e2 = session_3p.state.action_epoch;
        session_3p
            .apply_action(&LegalAction::CancelCooperativeProposal, e2)
            .expect("proposer must be able to cancel mid-acceptance in 3P hotseat");
        assert!(session_3p.state.pending_cooperative_assault.is_none());
        assert_eq!(session_3p.state.action_epoch, e2 + 1);
        assert_eq!(
            serde_json::to_value(session_3p.make_update()).unwrap()["state"]["viewerPlayerId"],
            DEFAULT_PLAYER_ID
        );
        assert!(
            !session_3p.state.players[1]
                .flags
                .contains(PlayerFlags::ROUND_ORDER_TOKEN_FLIPPED),
            "player_1 Round Order token must stay unflipped after cancel"
        );
        assert!(
            !session_3p.state.players[2]
                .flags
                .contains(PlayerFlags::ROUND_ORDER_TOKEN_FLIPPED),
            "player_2 Round Order token must stay unflipped after cancel"
        );
    }

    #[test]
    fn issue_1365_hotseat_no_focus_masking_and_immediate_pending_precedence() {
        use mk_types::effect::CardEffect;
        use mk_types::enums::{Terrain, TileId};
        use mk_types::pending::{ActivePending, ChoiceResolution, PendingChoice};
        use mk_types::state::{HexState, PlayerFlags};

        let (mut session, city_coord) =
            setup_hotseat_coop_city_session(&[Hero::Arythea, Hero::Tovak, Hero::Goldyx]);
        // Keep Player 2 non-adjacent to the city so only Player 1 is an eligible invitee.
        session.state.players[2].position = Some(mk_types::hex::HexCoord::new(0, 0));

        // Give player_0 a legal Move destination and EndTurn eligibility BEFORE proposing so
        // rejection during pending_cooperative_assault proves modal/focus gating rather than
        // missing preconditions.
        let p0_pos = session.state.players[0].position.unwrap();
        let move_target = p0_pos
            .neighbors()
            .into_iter()
            .find(|&coord| {
                coord != city_coord
                    && session
                        .state
                        .players
                        .iter()
                        .all(|p| p.position != Some(coord))
            })
            .expect("free adjacent hex");
        session.state.map.hexes.insert(
            move_target.key(),
            HexState {
                coord: move_target,
                terrain: Terrain::Plains,
                tile_id: TileId::StartingA,
                site: None,
                rampaging_enemies: Default::default(),
                enemies: Default::default(),
                ruins_token: None,
                shield_tokens: Vec::new(),
            },
        );
        session.state.players[0].move_points = 4;
        session.state.players[0]
            .flags
            .insert(PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN);

        let move_action = LegalAction::Move {
            target: move_target,
            cost: 2,
        };
        let pre_propose_actions =
            mk_engine::legal_actions::enumerate_legal_actions(&session.state, 0).actions;
        assert!(pre_propose_actions.contains(&move_action));
        assert!(pre_propose_actions.contains(&LegalAction::EndTurn));

        // Player 0 proposes to Player 1 (Player 2 is non-invited); Propose saves undo state.
        let e0 = session.state.action_epoch;
        session
            .apply_action(
                &LegalAction::ProposeCooperativeAssault {
                    hex_coord: city_coord,
                    invited_player_idxs: vec![1],
                    distribution: vec![(0, 2), (1, 1)],
                },
                e0,
            )
            .unwrap();
        let _ = session.make_update();
        assert_eq!(session.hotseat_active_player_id().as_str(), TEST_PLAYER_1);
        assert!(session.undo_stack.can_undo());

        // While focus is on player_1, player_0's Move, EndTurn, and Undo are all rejected
        // without mutating state, action_epoch, undo_stack, or retained_event_batches.
        let e1 = session.state.action_epoch;
        let pre_undo_depth = session.undo_stack.depth();
        let pre_snapshot = serde_json::to_value(session.make_snapshot_update(None)).unwrap();
        for forbidden in [&move_action, &LegalAction::EndTurn, &LegalAction::Undo] {
            assert_eq!(
                session.apply_action(forbidden, e1).unwrap_err(),
                CheckedApplyError::ActionNotLegal,
                "hotseat must reject {forbidden:?} while responder has focus"
            );
            assert_eq!(session.state.action_epoch, e1);
            assert!(session.undo_stack.can_undo());
            assert_eq!(session.undo_stack.depth(), pre_undo_depth);
            assert_eq!(
                serde_json::to_value(session.make_snapshot_update(None)).unwrap(),
                pre_snapshot
            );
        }

        // Precedence alignment: when non-invited Player 2 owns an immediate blocking pending
        // alongside pending_cooperative_assault, focus switches to Player 2 and
        // CancelCooperativeProposal is rejected until the immediate pending resolves.
        session.state.players[2].pending.active = Some(ActivePending::Choice(PendingChoice {
            card_id: Some(mk_types::ids::CardId::from(CARD_CRYSTALLIZE)),
            skill_id: None,
            unit_instance_id: None,
            options: vec![
                CardEffect::GainMove { amount: 2 },
                CardEffect::GainMove { amount: 1 },
            ],
            continuation: Vec::new(),
            movement_bonus_applied: false,
            resolution: ChoiceResolution::Standard,
        }));
        assert_eq!(session.hotseat_active_player_id().as_str(), TEST_PLAYER_2);
        let pending_update = serde_json::to_value(session.make_update()).unwrap();
        assert_eq!(pending_update["state"]["viewerPlayerId"], TEST_PLAYER_2);
        let pending_actions = pending_update["legal_actions"].as_array().unwrap();
        assert_eq!(
            pending_actions,
            &vec![
                serde_json::json!({ "ResolveChoice": { "choice_index": 0 } }),
                serde_json::json!({ "ResolveChoice": { "choice_index": 1 } }),
            ],
            "immediate pending owner must receive both ResolveChoice options in StateUpdate"
        );
        let advertised_choice: LegalAction =
            serde_json::from_value(pending_actions[0].clone()).unwrap();
        let pre_cancel_reject = serde_json::to_value(session.make_snapshot_update(None)).unwrap();
        let pre_cancel_undo_depth = session.undo_stack.depth();
        assert_eq!(
            session
                .apply_action(&LegalAction::CancelCooperativeProposal, e1)
                .unwrap_err(),
            CheckedApplyError::ActionNotLegal,
            "CancelCooperativeProposal must be blocked while immediate pending is active"
        );
        assert_eq!(
            session
                .apply_action(&LegalAction::EndTurn, e1)
                .unwrap_err(),
            CheckedApplyError::ActionNotLegal,
            "proposer EndTurn must be blocked while immediate pending is active"
        );
        assert_eq!(session.undo_stack.depth(), pre_cancel_undo_depth);
        assert_eq!(
            serde_json::to_value(session.make_snapshot_update(None)).unwrap(),
            pre_cancel_reject
        );

        // Resolving Player 2's advertised pending choice restores focus to responder Player 1,
        // after which proposer Player 0's CancelCooperativeProposal succeeds.
        session.apply_action(&advertised_choice, e1).unwrap();
        let after_choice = serde_json::to_value(session.make_update()).unwrap();
        assert_eq!(after_choice["state"]["viewerPlayerId"], TEST_PLAYER_1);
        let e2 = session.state.action_epoch;
        session
            .apply_action(&LegalAction::CancelCooperativeProposal, e2)
            .expect("CancelCooperativeProposal must succeed once immediate pending resolves");
        assert!(session.state.pending_cooperative_assault.is_none());
        assert_eq!(
            serde_json::to_value(session.make_update()).unwrap()["state"]["viewerPlayerId"],
            DEFAULT_PLAYER_ID
        );

        // Perform a genuinely reversible action on Player 0's turn so undo_stack.can_undo()
        // is verified true independently of CancelCooperativeProposal's undo policy.
        let e_move = session.state.action_epoch;
        session.apply_action(&move_action, e_move).unwrap();
        assert!(
            session.undo_stack.can_undo(),
            "reversible Move must populate undo_stack before testing immediate-pending rejection"
        );

        // Same non-masking proof when Player 1 owns an immediate blocking pending (no proposal):
        // Player 0's EndTurn and Undo are rejected without mutating state, epoch, undo, or events.
        session.state.players[1].pending.active = Some(ActivePending::Choice(PendingChoice {
            card_id: Some(mk_types::ids::CardId::from(CARD_CRYSTALLIZE)),
            skill_id: None,
            unit_instance_id: None,
            options: vec![
                CardEffect::GainMove { amount: 2 },
                CardEffect::GainMove { amount: 1 },
            ],
            continuation: Vec::new(),
            movement_bonus_applied: false,
            resolution: ChoiceResolution::Standard,
        }));
        let _ = session.make_update();
        assert_eq!(session.hotseat_active_player_id().as_str(), TEST_PLAYER_1);
        let e3 = session.state.action_epoch;
        let pre_p1_undo_depth = session.undo_stack.depth();
        let pre_p1_pending = serde_json::to_value(session.make_snapshot_update(None)).unwrap();
        for forbidden in [&LegalAction::EndTurn, &LegalAction::Undo] {
            assert_eq!(
                session.apply_action(forbidden, e3).unwrap_err(),
                CheckedApplyError::ActionNotLegal
            );
            assert_eq!(session.state.action_epoch, e3);
            assert!(session.undo_stack.can_undo());
            assert_eq!(session.undo_stack.depth(), pre_p1_undo_depth);
            assert_eq!(
                serde_json::to_value(session.make_snapshot_update(None)).unwrap(),
                pre_p1_pending
            );
        }
    }

    #[test]
    fn issue_1365_hotseat_return_interactive_skill_turn_owner_only_and_online_preserved() {
        use mk_data::skills::SKILL_NOROWAS_PRAYER_OF_WEATHER;
        use mk_types::ids::{CardId, SkillId};

        let skill_id = SkillId::from(SKILL_NOROWAS_PRAYER_OF_WEATHER);
        let return_action = LegalAction::ReturnInteractiveSkill {
            skill_id: skill_id.clone(),
        };

        // 1. 3-player hotseat: player_0 places interactive skill in center; both player_1 and
        // player_2 are eligible in mk-engine, but hotseat rejects ReturnInteractiveSkill on
        // player_0's turn instead of scanning seats.
        let (mut session, _) =
            setup_hotseat_coop_city_session(&[Hero::Norowas, Hero::Tovak, Hero::Goldyx]);
        session.state.players[0].skills.push(skill_id.clone());
        let e0 = session.state.action_epoch;
        session
            .apply_action(
                &LegalAction::UseSkill {
                    skill_id: skill_id.clone(),
                },
                e0,
            )
            .unwrap();
        let _ = session.make_update();

        assert!(
            mk_engine::legal_actions::enumerate_legal_actions(&session.state, 1)
                .actions
                .contains(&return_action)
        );
        assert!(
            mk_engine::legal_actions::enumerate_legal_actions(&session.state, 2)
                .actions
                .contains(&return_action)
        );

        let e1 = session.state.action_epoch;
        let pre_reject = serde_json::to_value(session.make_snapshot_update(None)).unwrap();
        assert_eq!(
            session.apply_action(&return_action, e1).unwrap_err(),
            CheckedApplyError::ActionNotLegal
        );
        assert_eq!(session.state.action_epoch, e1);
        assert_eq!(
            serde_json::to_value(session.make_snapshot_update(None)).unwrap(),
            pre_reject
        );

        // Play a card and end player_0's turn -> focus advances to player_1 -> player_1 returns.
        session
            .apply_action(
                &LegalAction::PlayCardBasic {
                    card_id: CardId::from(CARD_MARCH),
                    hand_index: 0,
                },
                e1,
            )
            .unwrap();
        let e2 = session.state.action_epoch;
        session.apply_action(&LegalAction::EndTurn, e2).unwrap();
        let turn_p1 = serde_json::to_value(session.make_update()).unwrap();
        assert_eq!(turn_p1["state"]["viewerPlayerId"], TEST_PLAYER_1);

        let e3 = session.state.action_epoch;
        session
            .apply_action(&return_action, e3)
            .expect("focused active player_1 must be able to return center interactive skill");
        match session.make_update() {
            ServerMessage::StateUpdate { events, .. } => {
                assert_eq!(
                    events,
                    vec![mk_types::events::GameEvent::InteractiveSkillReturned {
                        player_id: PlayerId::from(TEST_PLAYER_1),
                        skill_id: skill_id.clone(),
                    }]
                );
            }
            other => panic!("expected StateUpdate, got {other:?}"),
        }

        // 2. Online RoomRegistry::apply_action still allows out-of-turn ReturnInteractiveSkill
        // from player_1's bound socket while player_0 is the active turn owner.
        let mut registry = RoomRegistry::new();
        let created = registry
            .create_room_with_balanced(
                2,
                Some(SCENARIO_FULL_CONQUEST_2P.to_string()),
                Some(42),
                Some(Hero::Norowas),
                None,
                false,
            )
            .unwrap();
        let (joined, _) = registry
            .join_or_rejoin_room(&created.game_id, None)
            .unwrap();
        let (p0_tx, _p0_rx) = tokio::sync::mpsc::channel(32);
        let (p1_tx, mut p1_rx) = tokio::sync::mpsc::channel(32);
        let (p0_conn, _) = registry
            .attach_connection(&created.game_id, &created.session_token, p0_tx)
            .unwrap();
        let (p1_conn, _) = registry
            .attach_connection(&created.game_id, &joined.session_token, p1_tx)
            .unwrap();
        registry
            .select_hero(
                &created.game_id,
                TEST_PLAYER_1,
                p1_conn.conn_id,
                Hero::Tovak,
            )
            .unwrap();
        registry.mutate_room_game_and_broadcast(&created.game_id, |state, _| {
            state.round_phase = RoundPhase::PlayerTurns;
            state.turn_order = vec![
                PlayerId::from(DEFAULT_PLAYER_ID),
                PlayerId::from(TEST_PLAYER_1),
            ];
            state.current_player_index = 0;
            state.players[0].skills.push(skill_id.clone());
        });
        let online_e0 = registry.inspect_room_game(&created.game_id, |s| s.action_epoch);
        registry
            .apply_action(
                &created.game_id,
                DEFAULT_PLAYER_ID,
                p0_conn.conn_id,
                &LegalAction::UseSkill {
                    skill_id: skill_id.clone(),
                },
                online_e0,
            )
            .unwrap();
        while p1_rx.try_recv().is_ok() {}
        let online_e1 = registry.inspect_room_game(&created.game_id, |s| s.action_epoch);
        registry
            .apply_action(
                &created.game_id,
                TEST_PLAYER_1,
                p1_conn.conn_id,
                &return_action,
                online_e1,
            )
            .expect("online RoomRegistry must preserve out-of-turn ReturnInteractiveSkill");
        match p1_rx.try_recv().unwrap() {
            ServerMessage::StateUpdate { events, .. } => {
                assert_eq!(
                    events,
                    vec![mk_types::events::GameEvent::InteractiveSkillReturned {
                        player_id: PlayerId::from(TEST_PLAYER_1),
                        skill_id,
                    }]
                );
            }
            other => panic!("expected StateUpdate, got {other:?}"),
        }
    }

    #[tokio::test]
    async fn issue_1329_http_protocol_version_enforcement() {
        use axum::body::Body;
        use axum::http::{header, Method, Request};
        use tower::ServiceExt;

        let registry = Arc::new(Mutex::new(RoomRegistry::new()));
        let local_sessions = Arc::new(Mutex::new(LocalSessionRegistry::new()));
        let app = build_router(registry, local_sessions, None, false);

        // Missing, non-u32, and mismatched headers on POST /games -> 426 Upgrade Required.
        for bad_header in [None, Some("abc"), Some("999"), Some("-1")] {
            let mut builder = Request::builder()
                .method(Method::POST)
                .uri("/games")
                .header(header::CONTENT_TYPE, "application/json");
            if let Some(value) = bad_header {
                builder = builder.header(PROTOCOL_VERSION_HEADER, value);
            }
            let resp = app
                .clone()
                .oneshot(builder.body(Body::from(r#"{"playerCount":2}"#)).unwrap())
                .await
                .unwrap();
            assert_eq!(
                resp.status(),
                StatusCode::UPGRADE_REQUIRED,
                "expected 426 for header {bad_header:?}"
            );
            let err: HttpErrorResponse = read_json_body(resp).await;
            assert_eq!(err.error, ERR_PROTOCOL_MISMATCH);
            assert_eq!(err.message, MSG_PROTOCOL_MISMATCH);
        }

        // Edge case 3: future/unknown JSON schema with mismatched version -> 426, NOT 422.
        let future_schema_resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri("/games")
                    .header(header::CONTENT_TYPE, "application/json")
                    .header(PROTOCOL_VERSION_HEADER, "999")
                    .body(Body::from(r#"{"unexpectedSchema":true}"#))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(future_schema_resp.status(), StatusCode::UPGRADE_REQUIRED);
        let future_err: HttpErrorResponse = read_json_body(future_schema_resp).await;
        assert_eq!(future_err.error, ERR_PROTOCOL_MISMATCH);

        // Matching version creates room and echoes protocolVersion in RoomBootstrapResponse.
        let create_resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri("/games")
                    .header(header::CONTENT_TYPE, "application/json")
                    .header(PROTOCOL_VERSION_HEADER, PROTOCOL_VERSION.to_string())
                    .body(Body::from(r#"{"playerCount":2,"seed":42}"#))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(create_resp.status(), StatusCode::CREATED);
        let created: RoomBootstrapResponse = read_json_body(create_resp).await;
        assert_eq!(created.protocol_version, PROTOCOL_VERSION);

        // GET /games/{id} and /health remain unversioned for lobby polling and infra probes.
        let get_resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::GET)
                    .uri(format!("/games/{}", created.game_id))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(get_resp.status(), StatusCode::OK);

        let health_resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::GET)
                    .uri("/health")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(health_resp.status(), StatusCode::OK);

        // POST /games/{id}/join rejects missing/mismatched headers before body parsing (426, not 400).
        let join_missing_resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri(format!("/games/{}/join", created.game_id))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(join_missing_resp.status(), StatusCode::UPGRADE_REQUIRED);
        let join_missing_err: HttpErrorResponse = read_json_body(join_missing_resp).await;
        assert_eq!(join_missing_err.error, ERR_PROTOCOL_MISMATCH);

        let join_bad_body_resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri(format!("/games/{}/join", created.game_id))
                    .header(PROTOCOL_VERSION_HEADER, "999")
                    .body(Body::from("{not-json"))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(join_bad_body_resp.status(), StatusCode::UPGRADE_REQUIRED);
        let join_bad_body_err: HttpErrorResponse = read_json_body(join_bad_body_resp).await;
        assert_eq!(join_bad_body_err.error, ERR_PROTOCOL_MISMATCH);

        // Matching version joins and echoes protocolVersion.
        let join_ok_resp = app
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri(format!("/games/{}/join", created.game_id))
                    .header(PROTOCOL_VERSION_HEADER, PROTOCOL_VERSION.to_string())
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(join_ok_resp.status(), StatusCode::OK);
        let joined: RoomBootstrapResponse = read_json_body(join_ok_resp).await;
        assert_eq!(joined.protocol_version, PROTOCOL_VERSION);
    }

    #[tokio::test]
    async fn issue_1329_ws_protocol_version_handshake_and_eviction_guard() {
        use futures_util::StreamExt;

        let registry = Arc::new(Mutex::new(RoomRegistry::new()));
        let local_sessions = Arc::new(Mutex::new(LocalSessionRegistry::new()));
        let p0 = {
            let mut reg = registry.lock().await;
            reg.create_room_with_balanced(2, None, Some(42), Some(Hero::Arythea), None, false)
                .unwrap()
        };

        let app = build_router(registry, local_sessions, None, false);
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind ephemeral port");
        let addr = listener.local_addr().unwrap();
        let server_task = tokio::spawn(async move {
            let _ = axum::serve(listener, app).await;
        });

        // Missing, non-u32, and mismatched query params receive protocol_mismatch + Close(1008).
        for bad_url in [
            format!("ws://{addr}/ws"),
            format!("ws://{addr}/ws?{PROTOCOL_VERSION_QUERY_PARAM}=abc"),
            format!("ws://{addr}/ws?{PROTOCOL_VERSION_QUERY_PARAM}=999"),
        ] {
            let (mut ws_bad, _) = tokio_tungstenite::connect_async(&bad_url)
                .await
                .expect("ws should upgrade before closing with 1008");
            let err_frame = ws_recv_json(&mut ws_bad).await;
            assert_eq!(err_frame["type"], "error");
            assert_eq!(err_frame["errorCode"], ERR_PROTOCOL_MISMATCH);
            assert_eq!(err_frame["message"], MSG_PROTOCOL_MISMATCH);

            match tokio::time::timeout(Duration::from_secs(2), ws_bad.next())
                .await
                .expect("mismatched ws should close promptly")
            {
                Some(Ok(tokio_tungstenite::tungstenite::Message::Close(Some(frame)))) => {
                    assert_eq!(u16::from(frame.code), WS_CLOSE_POLICY_VIOLATION);
                    assert_eq!(frame.reason, ERR_PROTOCOL_MISMATCH);
                }
                other => panic!("expected Close(1008) for {bad_url}, got {other:?}"),
            }
        }

        // Valid local /ws sends hello as frame #1.
        let (mut ws_local, _) = tokio_tungstenite::connect_async(format!(
            "ws://{addr}/ws?{PROTOCOL_VERSION_QUERY_PARAM}={PROTOCOL_VERSION}"
        ))
        .await
        .expect("connect valid local /ws");
        let local_hello = ws_recv_json(&mut ws_local).await;
        assert_eq!(local_hello["type"], "hello");
        assert_eq!(local_hello["protocolVersion"], PROTOCOL_VERSION);

        // Edge case 1: valid player attached to room stays attached when mismatched client attempts
        // to reconnect with the same gameId + sessionToken.
        let (mut ws0, _) = tokio_tungstenite::connect_async(format!(
            "ws://{addr}/ws?gameId={}&sessionToken={}&{PROTOCOL_VERSION_QUERY_PARAM}={PROTOCOL_VERSION}",
            p0.game_id, p0.session_token
        ))
        .await
        .expect("connect valid ws0");
        let ws0_hello = ws_recv_json(&mut ws0).await;
        assert_eq!(ws0_hello["type"], "hello");
        assert_eq!(ws0_hello["protocolVersion"], PROTOCOL_VERSION);
        assert_eq!(ws_recv_json(&mut ws0).await["type"], "session_joined");
        assert_eq!(ws_recv_json(&mut ws0).await["type"], "lobby_update");

        let (mut ws_evict_attempt, _) = tokio_tungstenite::connect_async(format!(
            "ws://{addr}/ws?gameId={}&sessionToken={}&{PROTOCOL_VERSION_QUERY_PARAM}=999",
            p0.game_id, p0.session_token
        ))
        .await
        .expect("connect mismatched ws reconnect");
        let evict_err = ws_recv_json(&mut ws_evict_attempt).await;
        assert_eq!(evict_err["type"], "error");
        assert_eq!(evict_err["errorCode"], ERR_PROTOCOL_MISMATCH);
        match tokio::time::timeout(Duration::from_secs(2), ws_evict_attempt.next())
            .await
            .expect("mismatched reconnect should close promptly")
        {
            Some(Ok(tokio_tungstenite::tungstenite::Message::Close(Some(frame)))) => {
                assert_eq!(u16::from(frame.code), WS_CLOSE_POLICY_VIOLATION);
            }
            other => panic!("expected Close(1008), got {other:?}"),
        }

        // Confirm ws0 received zero eviction frames and still responds to ping normally.
        ws_send_json(&mut ws0, serde_json::json!({ "type": "ping" })).await;
        let pong = ws_recv_json(&mut ws0).await;
        assert_eq!(pong["type"], "pong");

        server_task.abort();
    }

    #[tokio::test]
    async fn day_night_sequence_propagates_and_rejects_invalid_patterns_over_ws_and_http() {
        use axum::body::Body;
        use axum::http::{Request, StatusCode};
        use mk_data::tactics::TACTIC_FROM_THE_DUSK;
        use mk_types::enums::{DayNightSequence, TimeOfDay, MAX_CUSTOM_DAY_NIGHT_PATTERN_LEN};
        use tower::ServiceExt;

        let registry = Arc::new(Mutex::new(RoomRegistry::new()));
        let local_sessions = Arc::new(Mutex::new(LocalSessionRegistry::new()));
        let app = build_router(registry.clone(), local_sessions.clone(), None, false);

        // 1. HTTP POST /games rejects empty custom pattern with 400 + invalid_scenario.
        let empty_req = Request::builder()
            .method("POST")
            .uri("/games")
            .header("content-type", "application/json")
            .header(PROTOCOL_VERSION_HEADER, PROTOCOL_VERSION.to_string())
            .body(Body::from(
                serde_json::json!({
                    "playerCount": 2,
                    "dayNightSequence": { "mode": "custom", "pattern": [] }
                })
                .to_string(),
            ))
            .unwrap();
        let empty_resp = app.clone().oneshot(empty_req).await.unwrap();
        assert_eq!(empty_resp.status(), StatusCode::BAD_REQUEST);
        let empty_body: serde_json::Value = serde_json::from_slice(
            &axum::body::to_bytes(empty_resp.into_body(), usize::MAX)
                .await
                .unwrap(),
        )
        .unwrap();
        assert_eq!(empty_body["error"], protocol::ERR_INVALID_SCENARIO);

        // 2. HTTP POST /games rejects >16 custom pattern with 400 + invalid_scenario.
        let overlong: Vec<&str> = vec!["day"; MAX_CUSTOM_DAY_NIGHT_PATTERN_LEN + 1];
        let overlong_req = Request::builder()
            .method("POST")
            .uri("/games")
            .header("content-type", "application/json")
            .header(PROTOCOL_VERSION_HEADER, PROTOCOL_VERSION.to_string())
            .body(Body::from(
                serde_json::json!({
                    "playerCount": 2,
                    "dayNightSequence": { "mode": "custom", "pattern": overlong }
                })
                .to_string(),
            ))
            .unwrap();
        let overlong_resp = app.clone().oneshot(overlong_req).await.unwrap();
        assert_eq!(overlong_resp.status(), StatusCode::BAD_REQUEST);

        // 3. HTTP POST /games accepts valid custom sequence and exposes it in LobbyState.
        let ok_req = Request::builder()
            .method("POST")
            .uri("/games")
            .header("content-type", "application/json")
            .header(PROTOCOL_VERSION_HEADER, PROTOCOL_VERSION.to_string())
            .body(Body::from(
                serde_json::json!({
                    "playerCount": 2,
                    "heroId": "arythea",
                    "dayNightSequence": { "mode": "custom", "pattern": ["night", "day"] }
                })
                .to_string(),
            ))
            .unwrap();
        let ok_resp = app.clone().oneshot(ok_req).await.unwrap();
        assert_eq!(ok_resp.status(), StatusCode::CREATED);
        let ok_body: serde_json::Value = serde_json::from_slice(
            &axum::body::to_bytes(ok_resp.into_body(), usize::MAX)
                .await
                .unwrap(),
        )
        .unwrap();
        assert_eq!(
            ok_body["lobby"]["dayNightSequence"],
            serde_json::json!({ "mode": "custom", "pattern": ["night", "day"] })
        );

        // 4. WebSocket NewGame & CreateRoom reject invalid patterns and apply valid ones.
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind ephemeral port");
        let addr = listener.local_addr().unwrap();
        let server_task = tokio::spawn(async move {
            let _ = axum::serve(listener, app).await;
        });

        let (mut ws, _) = tokio_tungstenite::connect_async(format!(
            "ws://{addr}/ws?{PROTOCOL_VERSION_QUERY_PARAM}={PROTOCOL_VERSION}"
        ))
        .await
        .expect("connect /ws");
        assert_eq!(ws_recv_json(&mut ws).await["type"], "hello");

        // Invalid empty custom pattern via NewGame -> invalid_payload
        ws_send_json(
            &mut ws,
            serde_json::json!({
                "type": "new_game",
                "hero": "arythea",
                "seed": 42,
                "dayNightSequence": { "mode": "custom", "pattern": [] }
            }),
        )
        .await;
        let err_empty = ws_recv_json(&mut ws).await;
        assert_eq!(err_empty["type"], "error");
        assert_eq!(err_empty["errorCode"], ERR_INVALID_PAYLOAD);

        // Invalid >16 custom pattern via NewGame -> invalid_payload
        ws_send_json(
            &mut ws,
            serde_json::json!({
                "type": "new_game",
                "hero": "arythea",
                "seed": 42,
                "dayNightSequence": { "mode": "custom", "pattern": overlong }
            }),
        )
        .await;
        let err_long = ws_recv_json(&mut ws).await;
        assert_eq!(err_long["type"], "error");
        assert_eq!(err_long["errorCode"], ERR_INVALID_PAYLOAD);

        // Valid AllNight via NewGame -> starts Round 1 at Night with Night tactics & sequence
        ws_send_json(
            &mut ws,
            serde_json::json!({
                "type": "new_game",
                "hero": "arythea",
                "seed": 42,
                "dayNightSequence": { "mode": "all_night" }
            }),
        )
        .await;
        assert_eq!(ws_recv_json(&mut ws).await["type"], "local_session_created");
        let snap = ws_recv_state_update(&mut ws).await;
        assert_eq!(snap["state"]["timeOfDay"], "night");
        assert_eq!(
            snap["state"]["dayNightSequence"],
            serde_json::json!({ "mode": "all_night" })
        );
        assert!(snap["legal_actions"]
            .as_array()
            .unwrap()
            .iter()
            .any(|a| a["SelectTactic"]["tactic_id"] == TACTIC_FROM_THE_DUSK));

        // Invalid empty custom pattern via CreateRoom -> invalid_scenario
        ws_send_json(
            &mut ws,
            serde_json::json!({
                "type": "create_room",
                "playerCount": 2,
                "dayNightSequence": { "mode": "custom", "pattern": [] }
            }),
        )
        .await;
        let err_room = ws_recv_json(&mut ws).await;
        assert_eq!(err_room["type"], "error");
        assert_eq!(err_room["errorCode"], protocol::ERR_INVALID_SCENARIO);

        // Direct check: hotseat NewGame also applies custom DayNightSequence.
        let hotseat = create_session_from_new_game(NewGameParams {
            seed: Some(42),
            launch_mode: Some(LaunchMode::Hotseat),
            scenario_id: Some(SCENARIO_FULL_CONQUEST_2P.to_string()),
            players: Some(vec![
                NewGamePlayer {
                    player_id: DEFAULT_PLAYER_ID.to_string(),
                    hero: Hero::Arythea,
                    team: None,
                },
                NewGamePlayer {
                    player_id: TEST_PLAYER_1.to_string(),
                    hero: Hero::Tovak,
                    team: None,
                },
            ]),
            day_night_sequence: Some(DayNightSequence::Custom {
                pattern: vec![TimeOfDay::Night, TimeOfDay::Day],
            }),
            ..Default::default()
        })
        .unwrap();
        assert_eq!(hotseat.state.time_of_day, TimeOfDay::Night);
        assert_eq!(
            hotseat.state.scenario_config.day_night_sequence,
            DayNightSequence::Custom {
                pattern: vec![TimeOfDay::Night, TimeOfDay::Day],
            }
        );

        server_task.abort();
    }

    #[tokio::test]
    async fn balanced_development_validates_and_propagates_over_http_ws_and_hotseat() {
        use axum::body::Body;
        use axum::http::{Request, StatusCode};
        use mk_data::scenarios::SCENARIO_FULL_COOPERATION_2P;
        use mk_types::scoring::AchievementMode;
        use tower::ServiceExt;

        let registry = Arc::new(Mutex::new(RoomRegistry::new()));
        let local_sessions = Arc::new(Mutex::new(LocalSessionRegistry::new()));
        let app = build_router(registry.clone(), local_sessions.clone(), None, false);

        // 1. HTTP POST /games rejects balancedDevelopment: true on competitive scenario.
        let bad_req = Request::builder()
            .method("POST")
            .uri("/games")
            .header("content-type", "application/json")
            .header(PROTOCOL_VERSION_HEADER, PROTOCOL_VERSION.to_string())
            .body(Body::from(
                serde_json::json!({
                    "playerCount": 2,
                    "scenarioId": SCENARIO_FULL_CONQUEST_2P,
                    "balancedDevelopment": true
                })
                .to_string(),
            ))
            .unwrap();
        let bad_resp = app.clone().oneshot(bad_req).await.unwrap();
        assert_eq!(bad_resp.status(), StatusCode::BAD_REQUEST);
        let bad_body: serde_json::Value = serde_json::from_slice(
            &axum::body::to_bytes(bad_resp.into_body(), usize::MAX)
                .await
                .unwrap(),
        )
        .unwrap();
        assert_eq!(bad_body["error"], protocol::ERR_INVALID_SCENARIO);

        // 2. HTTP POST /games accepts balancedDevelopment: true on full_cooperation_2p.
        let ok_req = Request::builder()
            .method("POST")
            .uri("/games")
            .header("content-type", "application/json")
            .header(PROTOCOL_VERSION_HEADER, PROTOCOL_VERSION.to_string())
            .body(Body::from(
                serde_json::json!({
                    "playerCount": 2,
                    "scenarioId": SCENARIO_FULL_COOPERATION_2P,
                    "balancedDevelopment": true
                })
                .to_string(),
            ))
            .unwrap();
        let ok_resp = app.clone().oneshot(ok_req).await.unwrap();
        assert_eq!(ok_resp.status(), StatusCode::CREATED);
        let ok_body: serde_json::Value = serde_json::from_slice(
            &axum::body::to_bytes(ok_resp.into_body(), usize::MAX)
                .await
                .unwrap(),
        )
        .unwrap();
        assert_eq!(ok_body["lobby"]["balancedDevelopment"], serde_json::json!(true));

        // 3. WS create_room and new_game reject balancedDevelopment: true on competitive/solo.
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind ephemeral port");
        let addr = listener.local_addr().unwrap();
        let server_task = tokio::spawn(async move {
            let _ = axum::serve(listener, app).await;
        });

        let (mut ws, _) = tokio_tungstenite::connect_async(format!(
            "ws://{addr}/ws?{PROTOCOL_VERSION_QUERY_PARAM}={PROTOCOL_VERSION}"
        ))
        .await
        .expect("connect /ws");
        assert_eq!(ws_recv_json(&mut ws).await["type"], "hello");

        ws_send_json(
            &mut ws,
            serde_json::json!({
                "type": "create_room",
                "playerCount": 2,
                "scenarioId": SCENARIO_FULL_CONQUEST_2P,
                "balancedDevelopment": true
            }),
        )
        .await;
        let err_room = ws_recv_json(&mut ws).await;
        assert_eq!(err_room["type"], "error");
        assert_eq!(err_room["errorCode"], protocol::ERR_INVALID_SCENARIO);

        ws_send_json(
            &mut ws,
            serde_json::json!({
                "type": "new_game",
                "launchMode": "hotseat",
                "scenarioId": SCENARIO_FULL_CONQUEST_2P,
                "players": [
                    { "playerId": DEFAULT_PLAYER_ID, "hero": "arythea" },
                    { "playerId": TEST_PLAYER_1, "hero": "tovak" }
                ],
                "balancedDevelopment": true
            }),
        )
        .await;
        let err_new_game = ws_recv_json(&mut ws).await;
        assert_eq!(err_new_game["type"], "error");
        assert_eq!(err_new_game["errorCode"], protocol::ERR_INVALID_SCENARIO);

        // Solo rejects balancedDevelopment: true with invalid_scenario.
        let solo_err = create_session_from_new_game(NewGameParams {
            hero: Some(Hero::Arythea),
            seed: Some(42),
            launch_mode: Some(LaunchMode::Solo),
            balanced_development: Some(true),
            ..Default::default()
        })
        .unwrap_err();
        assert_eq!(solo_err.code(), protocol::ERR_INVALID_SCENARIO);

        // 4. Hotseat Full Cooperation with balanced_development = true applies CoopLowestOnly.
        let hotseat = create_session_from_new_game(NewGameParams {
            seed: Some(42),
            launch_mode: Some(LaunchMode::Hotseat),
            scenario_id: Some(SCENARIO_FULL_COOPERATION_2P.to_string()),
            players: Some(vec![
                NewGamePlayer {
                    player_id: DEFAULT_PLAYER_ID.to_string(),
                    hero: Hero::Arythea,
                    team: None,
                },
                NewGamePlayer {
                    player_id: TEST_PLAYER_1.to_string(),
                    hero: Hero::Tovak,
                    team: None,
                },
            ]),
            balanced_development: Some(true),
            ..Default::default()
        })
        .unwrap();
        assert_eq!(
            hotseat.state.scenario_config.scoring_config.as_ref().unwrap().achievements.mode,
            AchievementMode::CoopLowestOnly
        );

        server_task.abort();
    }

    #[tokio::test]
    async fn city_level_validates_and_overrides_solo_conquest_garrisons_over_http_ws_and_local() {
        use axum::body::Body;
        use axum::http::{Request, StatusCode};
        use mk_data::city_garrison::get_scaled_city_garrison;
        use mk_data::scenarios::{SCENARIO_FULL_CONQUEST_2P, SCENARIO_SOLO_CONQUEST};
        use mk_types::enums::{BasicManaColor, SiteType, TileId};
        use mk_types::hex::HexCoord;
        use tower::ServiceExt;

        let registry = Arc::new(Mutex::new(RoomRegistry::new()));
        let local_sessions = Arc::new(Mutex::new(LocalSessionRegistry::new()));
        let app = build_router(registry.clone(), local_sessions.clone(), None, false);

        // 1. HTTP POST /games rejects 0 and 12 with 400 + invalid_payload.
        for invalid in [0, 12] {
            let bad_req = Request::builder()
                .method("POST")
                .uri("/games")
                .header("content-type", "application/json")
                .header(PROTOCOL_VERSION_HEADER, PROTOCOL_VERSION.to_string())
                .body(Body::from(
                    serde_json::json!({
                        "playerCount": 2,
                        "scenarioId": SCENARIO_FULL_CONQUEST_2P,
                        "cityLevel": invalid
                    })
                    .to_string(),
                ))
                .unwrap();
            let bad_resp = app.clone().oneshot(bad_req).await.unwrap();
            assert_eq!(bad_resp.status(), StatusCode::BAD_REQUEST);
            let bad_body: serde_json::Value = serde_json::from_slice(
                &axum::body::to_bytes(bad_resp.into_body(), usize::MAX)
                    .await
                    .unwrap(),
            )
            .unwrap();
            assert_eq!(bad_body["error"], protocol::ERR_INVALID_PAYLOAD);
        }

        // 2. HTTP POST /games accepts valid cityLevel and exposes it in LobbyState.
        let ok_req = Request::builder()
            .method("POST")
            .uri("/games")
            .header("content-type", "application/json")
            .header(PROTOCOL_VERSION_HEADER, PROTOCOL_VERSION.to_string())
            .body(Body::from(
                serde_json::json!({
                    "playerCount": 2,
                    "scenarioId": SCENARIO_FULL_CONQUEST_2P,
                    "cityLevel": 9
                })
                .to_string(),
            ))
            .unwrap();
        let ok_resp = app.clone().oneshot(ok_req).await.unwrap();
        assert_eq!(ok_resp.status(), StatusCode::CREATED);
        let ok_body: serde_json::Value = serde_json::from_slice(
            &axum::body::to_bytes(ok_resp.into_body(), usize::MAX)
                .await
                .unwrap(),
        )
        .unwrap();
        assert_eq!(ok_body["lobby"]["cityLevel"], serde_json::json!(9));

        // 3. WS create_room and new_game (Solo & Hotseat) reject 0 and 12 with invalid_payload.
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind ephemeral port");
        let addr = listener.local_addr().unwrap();
        let server_task = tokio::spawn(async move {
            let _ = axum::serve(listener, app).await;
        });

        let (mut ws, _) = tokio_tungstenite::connect_async(format!(
            "ws://{addr}/ws?{PROTOCOL_VERSION_QUERY_PARAM}={PROTOCOL_VERSION}"
        ))
        .await
        .expect("connect /ws");
        assert_eq!(ws_recv_json(&mut ws).await["type"], "hello");

        for invalid in [0, 12] {
            ws_send_json(
                &mut ws,
                serde_json::json!({
                    "type": "create_room",
                    "playerCount": 2,
                    "scenarioId": SCENARIO_FULL_CONQUEST_2P,
                    "cityLevel": invalid
                }),
            )
            .await;
            let err_room = ws_recv_json(&mut ws).await;
            assert_eq!(err_room["type"], "error");
            assert_eq!(err_room["errorCode"], protocol::ERR_INVALID_PAYLOAD);

            ws_send_json(
                &mut ws,
                serde_json::json!({
                    "type": "new_game",
                    "hero": "arythea",
                    "scenarioId": SCENARIO_SOLO_CONQUEST,
                    "cityLevel": invalid
                }),
            )
            .await;
            let err_solo = ws_recv_json(&mut ws).await;
            assert_eq!(err_solo["type"], "error");
            assert_eq!(err_solo["errorCode"], protocol::ERR_INVALID_PAYLOAD);

            ws_send_json(
                &mut ws,
                serde_json::json!({
                    "type": "new_game",
                    "launchMode": "hotseat",
                    "scenarioId": SCENARIO_FULL_CONQUEST_2P,
                    "players": [
                        { "playerId": DEFAULT_PLAYER_ID, "hero": "arythea" },
                        { "playerId": TEST_PLAYER_1, "hero": "tovak" }
                    ],
                    "cityLevel": invalid
                }),
            )
            .await;
            let err_hotseat = ws_recv_json(&mut ws).await;
            assert_eq!(err_hotseat["type"], "error");
            assert_eq!(err_hotseat["errorCode"], protocol::ERR_INVALID_PAYLOAD);
        }

        // 4. Default solo_conquest preserves city_levels == [5, 8].
        let default_solo = create_session_from_new_game(NewGameParams {
            hero: Some(Hero::Arythea),
            seed: Some(42),
            launch_mode: Some(LaunchMode::Solo),
            scenario_id: Some(SCENARIO_SOLO_CONQUEST.to_string()),
            ..Default::default()
        })
        .unwrap();
        assert_eq!(default_solo.state.scenario_config.city_levels, vec![5, 8]);
        assert_eq!(default_solo.state.scenario_config.default_city_level, 5);

        // 5. Overriding solo_conquest to cityLevel: 9 clears city_levels and yields level-9
        //    garrisons AND ClientSite.city_level == Some(9) for BOTH revealed cities.
        let mut override_solo = create_session_from_new_game(NewGameParams {
            hero: Some(Hero::Arythea),
            seed: Some(42),
            launch_mode: Some(LaunchMode::Solo),
            scenario_id: Some(SCENARIO_SOLO_CONQUEST.to_string()),
            city_level: Some(9),
            ..Default::default()
        })
        .unwrap();
        assert_eq!(override_solo.state.scenario_config.default_city_level, 9);
        assert!(override_solo.state.scenario_config.city_levels.is_empty());
        assert_eq!(override_solo.state.city_level, 9);

        let state = &mut override_solo.state;
        state.map.tile_deck.countryside.clear();
        state.map.tile_deck.core = vec![TileId::Core5GreenCity, TileId::Core6BlueCity];

        let explore_next_slot = |state: &mut mk_types::state::GameState| -> HexCoord {
            let slot_coord = state
                .map
                .tile_slots
                .values()
                .filter(|slot| !slot.filled)
                .map(|slot| slot.coord)
                .min_by_key(|coord| {
                    state
                        .map
                        .hexes
                        .values()
                        .map(|hex| hex.coord.distance(*coord))
                        .min()
                        .unwrap_or(u32::MAX)
                })
                .expect("unfilled tile slot");
            let anchor = state
                .map
                .hexes
                .values()
                .map(|hex| hex.coord)
                .min_by_key(|coord| coord.distance(slot_coord))
                .expect("existing map hex");
            state.players[0].position = Some(anchor);
            state.players[0].move_points = 100;
            mk_engine::movement::execute_explore(state, 0, slot_coord).unwrap();
            slot_coord
        };

        let first_center = explore_next_slot(state);
        let second_center = explore_next_slot(state);

        assert_eq!(mk_engine::movement::city_level_at(state, first_center), 9);
        assert_eq!(mk_engine::movement::city_level_at(state, second_center), 9);

        let client_state =
            mk_engine::client_state::to_client_state(state, &state.players[0].id.clone());
        let first_client_site = client_state.map.hexes[&first_center.key()]
            .site
            .as_ref()
            .unwrap();
        let second_client_site = client_state.map.hexes[&second_center.key()]
            .site
            .as_ref()
            .unwrap();
        assert_eq!(first_client_site.site_type, SiteType::City);
        assert_eq!(first_client_site.city_level, Some(9));
        assert_eq!(second_client_site.site_type, SiteType::City);
        assert_eq!(second_client_site.city_level, Some(9));

        // Assault both cities and verify both draw level-9 garrisons (not 5 and 8),
        // comparing sorted color multisets because Blue level 8 and 9 share length 4.
        let sorted_colors = |colors: Vec<mk_types::enums::EnemyColor>| {
            let mut sorted = colors;
            sorted.sort_by_key(|c| format!("{c:?}"));
            sorted
        };
        state.players[0].position = Some(HexCoord::new(first_center.q - 1, first_center.r));
        state.players[0].move_points = 100;
        mk_engine::movement::execute_move(state, 0, first_center).unwrap();
        let actual_green = sorted_colors(
            state.map.hexes[&first_center.key()]
                .enemies
                .iter()
                .map(|e| e.color)
                .collect(),
        );
        let expected_green = sorted_colors(get_scaled_city_garrison(BasicManaColor::Green, 9));
        assert_eq!(actual_green, expected_green);

        state.combat = None;
        state.players[0].position = Some(HexCoord::new(second_center.q - 1, second_center.r));
        state.players[0].move_points = 100;
        mk_engine::movement::execute_move(state, 0, second_center).unwrap();
        let actual_blue = sorted_colors(
            state.map.hexes[&second_center.key()]
                .enemies
                .iter()
                .map(|e| e.color)
                .collect(),
        );
        let expected_blue = sorted_colors(get_scaled_city_garrison(BasicManaColor::Blue, 9));
        let blue_level_8 = sorted_colors(get_scaled_city_garrison(BasicManaColor::Blue, 8));
        assert_eq!(actual_blue, expected_blue);
        assert_ne!(actual_blue, blue_level_8);

        // 6. Reject cityLevel on non-assaultable scenarios via HTTP POST /games and Solo NewGame.
        for rejected in [
            mk_data::scenarios::SCENARIO_FIRST_RECONNAISSANCE_2P,
            mk_data::scenarios::SCENARIO_CONQUER_AND_HOLD_2P,
            mk_data::scenarios::SCENARIO_MINE_LIBERATION_2P,
        ] {
            let bad_req = Request::builder()
                .method("POST")
                .uri("/games")
                .header("content-type", "application/json")
                .header(PROTOCOL_VERSION_HEADER, PROTOCOL_VERSION.to_string())
                .body(Body::from(
                    serde_json::json!({
                        "playerCount": 2,
                        "scenarioId": rejected,
                        "cityLevel": 9
                    })
                    .to_string(),
                ))
                .unwrap();
            let bad_resp = build_router(registry.clone(), local_sessions.clone(), None, false)
                .oneshot(bad_req)
                .await
                .unwrap();
            assert_eq!(bad_resp.status(), StatusCode::BAD_REQUEST, "{rejected}");
            let bad_body: serde_json::Value = serde_json::from_slice(
                &axum::body::to_bytes(bad_resp.into_body(), usize::MAX)
                    .await
                    .unwrap(),
            )
            .unwrap();
            assert_eq!(bad_body["error"], protocol::ERR_INVALID_SCENARIO, "{rejected}");
        }

        let solo_err = create_session_from_new_game(NewGameParams {
            hero: Some(Hero::Arythea),
            seed: Some(42),
            launch_mode: Some(LaunchMode::Solo),
            scenario_id: Some(mk_data::scenarios::SCENARIO_FIRST_RECONNAISSANCE.to_string()),
            city_level: Some(9),
            ..Default::default()
        })
        .unwrap_err();
        assert_eq!(solo_err.code(), protocol::ERR_INVALID_SCENARIO);

        server_task.abort();
    }

    #[tokio::test]
    async fn ws_concede_online_room_and_hotseat_end_to_end() {
        let registry: SharedRegistry = Arc::new(Mutex::new(RoomRegistry::new()));
        let local_sessions: SharedLocalSessions = Arc::new(Mutex::new(LocalSessionRegistry::new()));
        let app = build_router(registry.clone(), local_sessions.clone(), None, false);
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind ephemeral port");
        let addr = listener.local_addr().unwrap();
        let server_task = tokio::spawn(async move {
            let _ = axum::serve(listener, app).await;
        });

        let ws_url = format!("ws://{addr}/ws?{PROTOCOL_VERSION_QUERY_PARAM}={PROTOCOL_VERSION}");

        // 1. Online 2p Conquer & Hold room
        let (mut ws0, _) = tokio_tungstenite::connect_async(&ws_url).await.unwrap();
        let (mut ws1, _) = tokio_tungstenite::connect_async(&ws_url).await.unwrap();
        assert_eq!(ws_recv_json(&mut ws0).await["type"], "hello");
        assert_eq!(ws_recv_json(&mut ws1).await["type"], "hello");

        ws_send_json(
            &mut ws0,
            serde_json::json!({
                "type": "create_room",
                "playerCount": 2,
                "scenarioId": mk_data::scenarios::SCENARIO_CONQUER_AND_HOLD_2P,
                "seed": 42,
                "heroId": "arythea"
            }),
        )
        .await;
        let joined0 = ws_recv_json(&mut ws0).await;
        assert_eq!(joined0["type"], "session_joined");
        assert_eq!(ws_recv_json(&mut ws0).await["type"], "lobby_update");
        let game_id = joined0["gameId"].as_str().unwrap().to_string();

        // Concede before game starts -> ERR_GAME_NOT_STARTED
        ws_send_json(&mut ws0, serde_json::json!({ "type": "concede" })).await;
        let not_started_err = ws_recv_json(&mut ws0).await;
        assert_eq!(not_started_err["type"], "error");
        assert_eq!(not_started_err["errorCode"], protocol::ERR_GAME_NOT_STARTED);

        ws_send_json(&mut ws1, serde_json::json!({ "type": "join_game", "gameId": game_id })).await;
        assert_eq!(ws_recv_json(&mut ws1).await["type"], "session_joined");
        assert_eq!(ws_recv_json(&mut ws0).await["type"], "lobby_update");
        assert_eq!(ws_recv_json(&mut ws1).await["type"], "lobby_update");

        ws_send_json(&mut ws1, serde_json::json!({ "type": "select_hero", "heroId": "tovak" }))
            .await;
        // Both receive lobby_update, game_started, state_update
        let mut p0_update = None;
        let mut p1_update = None;
        for _ in 0..3 {
            let m0 = ws_recv_json(&mut ws0).await;
            if m0["type"] == "state_update" {
                p0_update = Some(m0);
            }
            let m1 = ws_recv_json(&mut ws1).await;
            if m1["type"] == "state_update" {
                p1_update = Some(m1);
            }
        }
        let p0_initial = p0_update.expect("p0 initial state_update");
        let p1_initial = p1_update.expect("p1 initial state_update");
        assert_eq!(p0_initial["state"]["concedeAllowed"], true);
        assert_eq!(p1_initial["state"]["concedeAllowed"], true);
        let stale_epoch = p0_initial["epoch"].as_u64().unwrap();
        let stale_action = p0_initial["legal_actions"]
            .as_array()
            .and_then(|arr| arr.first().cloned())
            .unwrap_or_else(|| serde_json::json!("EndTurn"));

        // Inject active combat -> concede must fail with ERR_CONCEDE_NOT_ALLOWED without epoch bump
        registry.lock().await.mutate_room_game_and_broadcast(&game_id, |state, _| {
            let token = mk_types::ids::EnemyTokenId::from(format_enemy_token_id(ENEMY_PROWLERS, 1));
            mk_engine::combat::execute_enter_combat(
                state,
                0,
                &[token],
                false,
                None,
                Default::default(),
            )
            .expect("enter combat");
        });
        let p0_combat = ws_recv_json(&mut ws0).await;
        let p1_combat = ws_recv_json(&mut ws1).await;
        assert!(p0_combat["state"].get("concedeAllowed").is_none());
        assert!(p1_combat["state"].get("concedeAllowed").is_none());
        let combat_epoch = p0_combat["epoch"].as_u64().unwrap();

        ws_send_json(&mut ws1, serde_json::json!({ "type": "concede" })).await;
        let combat_err = ws_recv_json(&mut ws1).await;
        assert_eq!(combat_err["type"], "error");
        assert_eq!(combat_err["errorCode"], protocol::ERR_CONCEDE_NOT_ALLOWED);

        // Clear combat -> non-active player_1 concedes immediately
        registry.lock().await.mutate_room_game_and_broadcast(&game_id, |state, _| {
            assert_eq!(state.action_epoch, combat_epoch);
            state.combat = None;
        });
        let _ = ws_recv_json(&mut ws0).await;
        let _ = ws_recv_json(&mut ws1).await;

        ws_send_json(&mut ws1, serde_json::json!({ "type": "concede" })).await;
        let p0_end = ws_recv_json(&mut ws0).await;
        let p1_end = ws_recv_json(&mut ws1).await;
        for msg in [&p0_end, &p1_end] {
            assert_eq!(msg["type"], "state_update");
            assert_eq!(msg["state"]["gameEnded"], true);
            assert_eq!(msg["state"]["winningPlayerId"], DEFAULT_PLAYER_ID);
            assert_eq!(msg["state"]["finalScoreResult"]["isTied"], false);
            assert_eq!(
                msg["state"]["finalScoreResult"]["concededByPlayerId"],
                TEST_PLAYER_1
            );
            assert!(msg["state"].get("concedeAllowed").is_none());
            assert_eq!(msg["legal_actions"].as_array().unwrap().len(), 0);
            assert!(msg["epoch"].as_u64().unwrap() > combat_epoch);
            assert!(msg["events"].as_array().unwrap().iter().any(|ev| {
                ev["type"] == "gameEnded"
                    && ev["reason"] == mk_types::events::GAME_ENDED_REASON_CONCEDED
            }));
        }

        // Subsequent in-flight action from player_0 is rejected
        ws_send_json(
            &mut ws0,
            serde_json::json!({ "type": "action", "action": stale_action, "epoch": stale_epoch }),
        )
        .await;
        let post_end_action_err = ws_recv_json(&mut ws0).await;
        assert_eq!(post_end_action_err["type"], "error");
        let code = post_end_action_err["errorCode"].as_str().unwrap();
        assert!(
            code == ERR_STALE_EPOCH || code == ERR_ACTION_NOT_LEGAL,
            "expected stale_epoch or action_not_legal, got {code}: {}",
            post_end_action_err["message"]
        );

        // Second concede is rejected with ERR_CONCEDE_NOT_ALLOWED
        ws_send_json(&mut ws0, serde_json::json!({ "type": "concede" })).await;
        let second_concede_err = ws_recv_json(&mut ws0).await;
        assert_eq!(second_concede_err["type"], "error");
        assert_eq!(
            second_concede_err["errorCode"],
            protocol::ERR_CONCEDE_NOT_ALLOWED
        );

        // 2. Hotseat 2p Conquer & Hold + reconnect replay
        let (mut hws, _) = tokio_tungstenite::connect_async(&ws_url).await.unwrap();
        assert_eq!(ws_recv_json(&mut hws).await["type"], "hello");
        ws_send_json(
            &mut hws,
            serde_json::json!({
                "type": "new_game",
                "launchMode": "hotseat",
                "scenarioId": mk_data::scenarios::SCENARIO_CONQUER_AND_HOLD_2P,
                "seed": 99,
                "players": [
                    { "playerId": DEFAULT_PLAYER_ID, "hero": "arythea" },
                    { "playerId": TEST_PLAYER_1, "hero": "tovak" }
                ]
            }),
        )
        .await;
        let created = ws_recv_json(&mut hws).await;
        assert_eq!(created["type"], "local_session_created");
        let session_id = created["sessionId"].as_str().unwrap().to_string();
        let session_token = created["sessionToken"].as_str().unwrap().to_string();
        let initial_hotseat = ws_recv_json(&mut hws).await;
        let pre_concede_epoch = initial_hotseat["epoch"].as_u64().unwrap();
        let active_id = initial_hotseat["state"]["viewerPlayerId"]
            .as_str()
            .expect("viewerPlayerId present")
            .to_string();
        let other_id = if active_id == DEFAULT_PLAYER_ID {
            TEST_PLAYER_1
        } else {
            DEFAULT_PLAYER_ID
        };
        assert_eq!(initial_hotseat["state"]["concedeAllowed"], true);

        ws_send_json(&mut hws, serde_json::json!({ "type": "concede" })).await;
        let hotseat_end = ws_recv_json(&mut hws).await;
        assert_eq!(hotseat_end["type"], "state_update");
        assert_eq!(hotseat_end["state"]["gameEnded"], true);
        assert_eq!(hotseat_end["state"]["winningPlayerId"], other_id);
        assert_eq!(
            hotseat_end["state"]["finalScoreResult"]["concededByPlayerId"],
            active_id
        );

        // Reconnect replays GameEnded event newer than pre_concede_epoch
        let (mut hws2, _) = tokio_tungstenite::connect_async(&ws_url).await.unwrap();
        assert_eq!(ws_recv_json(&mut hws2).await["type"], "hello");
        ws_send_json(
            &mut hws2,
            serde_json::json!({
                "type": "resume_local_game",
                "sessionId": session_id,
                "sessionToken": session_token,
                "lastEpoch": pre_concede_epoch
            }),
        )
        .await;
        let resumed = ws_recv_json(&mut hws2).await;
        assert_eq!(resumed["type"], "state_update");
        assert_eq!(resumed["state"]["gameEnded"], true);
        assert!(resumed["events"].as_array().unwrap().iter().any(|ev| {
            ev["type"] == "gameEnded"
                && ev["reason"] == mk_types::events::GAME_ENDED_REASON_CONCEDED
        }));

        server_task.abort();
    }

    #[tokio::test]
    async fn random_cities_propagates_over_http_ws_solo_and_hotseat() {
        use axum::body::Body;
        use axum::http::{Request, StatusCode};
        use tower::ServiceExt;

        let registry = Arc::new(Mutex::new(RoomRegistry::new()));
        let local_sessions = Arc::new(Mutex::new(LocalSessionRegistry::new()));
        let app = build_router(registry.clone(), local_sessions.clone(), None, false);

        // 1. Solo new_game propagates random_cities and populates tile_deck.city_colors.
        let solo = create_session_from_new_game(NewGameParams {
            hero: Some(Hero::Arythea),
            seed: Some(42),
            launch_mode: Some(LaunchMode::Solo),
            scenario_id: Some(mk_data::scenarios::SCENARIO_FIRST_RECONNAISSANCE.to_string()),
            random_cities: Some(true),
            ..Default::default()
        })
        .unwrap();
        assert!(solo.state.scenario_config.random_cities);
        assert_eq!(solo.state.map.tile_deck.city_colors.len(), 4);

        // 2. Hotseat new_game propagates random_cities and populates tile_deck.city_colors.
        let hotseat = create_session_from_new_game(NewGameParams {
            seed: Some(42),
            launch_mode: Some(LaunchMode::Hotseat),
            scenario_id: Some(SCENARIO_FULL_CONQUEST_2P.to_string()),
            players: Some(vec![
                NewGamePlayer {
                    player_id: DEFAULT_PLAYER_ID.to_string(),
                    hero: Hero::Arythea,
                    team: None,
                },
                NewGamePlayer {
                    player_id: TEST_PLAYER_1.to_string(),
                    hero: Hero::Tovak,
                    team: None,
                },
            ]),
            random_cities: Some(true),
            ..Default::default()
        })
        .unwrap();
        assert!(hotseat.state.scenario_config.random_cities);
        assert_eq!(hotseat.state.map.tile_deck.city_colors.len(), 4);

        // 3. HTTP POST /games accepts randomCities: true and exposes it on LobbyState.
        let http_req = Request::builder()
            .method("POST")
            .uri("/games")
            .header("content-type", "application/json")
            .header(PROTOCOL_VERSION_HEADER, PROTOCOL_VERSION.to_string())
            .body(Body::from(
                serde_json::json!({
                    "playerCount": 2,
                    "scenarioId": SCENARIO_FULL_CONQUEST_2P,
                    "randomCities": true
                })
                .to_string(),
            ))
            .unwrap();
        let http_resp = app.clone().oneshot(http_req).await.unwrap();
        assert_eq!(http_resp.status(), StatusCode::CREATED);
        let http_body: serde_json::Value = serde_json::from_slice(
            &axum::body::to_bytes(http_resp.into_body(), usize::MAX)
                .await
                .unwrap(),
        )
        .unwrap();
        assert_eq!(http_body["lobby"]["randomCities"], serde_json::json!(true));

        // 4. Default HTTP POST /games omits randomCities from LobbyState JSON.
        let default_req = Request::builder()
            .method("POST")
            .uri("/games")
            .header("content-type", "application/json")
            .header(PROTOCOL_VERSION_HEADER, PROTOCOL_VERSION.to_string())
            .body(Body::from(
                serde_json::json!({
                    "playerCount": 2,
                    "scenarioId": SCENARIO_FULL_CONQUEST_2P
                })
                .to_string(),
            ))
            .unwrap();
        let default_resp = app.clone().oneshot(default_req).await.unwrap();
        assert_eq!(default_resp.status(), StatusCode::CREATED);
        let default_body: serde_json::Value = serde_json::from_slice(
            &axum::body::to_bytes(default_resp.into_body(), usize::MAX)
                .await
                .unwrap(),
        )
        .unwrap();
        assert!(default_body["lobby"].get("randomCities").is_none());

        // 5. WS create_room propagates randomCities: true.
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind ephemeral port");
        let addr = listener.local_addr().unwrap();
        let server_task = tokio::spawn(async move {
            let _ = axum::serve(listener, app).await;
        });

        let (mut ws, _) = tokio_tungstenite::connect_async(format!(
            "ws://{addr}/ws?{PROTOCOL_VERSION_QUERY_PARAM}={PROTOCOL_VERSION}"
        ))
        .await
        .expect("connect /ws");
        assert_eq!(ws_recv_json(&mut ws).await["type"], "hello");

        ws_send_json(
            &mut ws,
            serde_json::json!({
                "type": "create_room",
                "playerCount": 2,
                "scenarioId": SCENARIO_FULL_CONQUEST_2P,
                "heroId": "arythea",
                "randomCities": true
            }),
        )
        .await;
        let joined = ws_recv_json(&mut ws).await;
        assert_eq!(joined["type"], "session_joined");
        assert_eq!(joined["lobby"]["randomCities"], serde_json::json!(true));

        server_task.abort();
    }

    #[tokio::test]
    async fn random_tile_orientation_propagates_over_http_ws_solo_and_hotseat() {
        use axum::body::Body;
        use axum::http::{Request, StatusCode};
        use tower::ServiceExt;

        let registry = Arc::new(Mutex::new(RoomRegistry::new()));
        let local_sessions = Arc::new(Mutex::new(LocalSessionRegistry::new()));
        let app = build_router(registry.clone(), local_sessions.clone(), None, false);

        // 1. Solo new_game propagates random_tile_orientation and rotates initial tiles.
        let mut solo_saw_nonzero = false;
        for seed in 1..20u32 {
            let solo = create_session_from_new_game(NewGameParams {
                hero: Some(Hero::Arythea),
                seed: Some(seed),
                launch_mode: Some(LaunchMode::Solo),
                scenario_id: Some(mk_data::scenarios::SCENARIO_FIRST_RECONNAISSANCE.to_string()),
                random_tile_orientation: Some(true),
                ..Default::default()
            })
            .unwrap();
            assert!(solo.state.scenario_config.random_tile_orientation);
            assert_eq!(solo.state.map.tiles[0].rotation, 0);
            if solo.state.map.tiles[1..].iter().any(|t| t.rotation != 0) {
                solo_saw_nonzero = true;
            }
        }
        assert!(solo_saw_nonzero);

        // 2. Hotseat new_game propagates random_tile_orientation.
        let hotseat = create_session_from_new_game(NewGameParams {
            seed: Some(42),
            launch_mode: Some(LaunchMode::Hotseat),
            scenario_id: Some(SCENARIO_FULL_CONQUEST_2P.to_string()),
            players: Some(vec![
                NewGamePlayer {
                    player_id: DEFAULT_PLAYER_ID.to_string(),
                    hero: Hero::Arythea,
                    team: None,
                },
                NewGamePlayer {
                    player_id: TEST_PLAYER_1.to_string(),
                    hero: Hero::Tovak,
                    team: None,
                },
            ]),
            random_tile_orientation: Some(true),
            ..Default::default()
        })
        .unwrap();
        assert!(hotseat.state.scenario_config.random_tile_orientation);

        // 3. HTTP POST /games accepts randomTileOrientation: true and exposes it on LobbyState.
        let http_req = Request::builder()
            .method("POST")
            .uri("/games")
            .header("content-type", "application/json")
            .header(PROTOCOL_VERSION_HEADER, PROTOCOL_VERSION.to_string())
            .body(Body::from(
                serde_json::json!({
                    "playerCount": 2,
                    "scenarioId": SCENARIO_FULL_CONQUEST_2P,
                    "randomTileOrientation": true
                })
                .to_string(),
            ))
            .unwrap();
        let http_resp = app.clone().oneshot(http_req).await.unwrap();
        assert_eq!(http_resp.status(), StatusCode::CREATED);
        let http_body: serde_json::Value = serde_json::from_slice(
            &axum::body::to_bytes(http_resp.into_body(), usize::MAX)
                .await
                .unwrap(),
        )
        .unwrap();
        assert_eq!(
            http_body["lobby"]["randomTileOrientation"],
            serde_json::json!(true)
        );

        // 4. Default and null HTTP POST /games omit randomTileOrientation from LobbyState JSON.
        for payload in [
            serde_json::json!({
                "playerCount": 2,
                "scenarioId": SCENARIO_FULL_CONQUEST_2P
            }),
            serde_json::json!({
                "playerCount": 2,
                "scenarioId": SCENARIO_FULL_CONQUEST_2P,
                "randomTileOrientation": null
            }),
        ] {
            let default_req = Request::builder()
                .method("POST")
                .uri("/games")
                .header("content-type", "application/json")
                .header(PROTOCOL_VERSION_HEADER, PROTOCOL_VERSION.to_string())
                .body(Body::from(payload.to_string()))
                .unwrap();
            let default_resp = app.clone().oneshot(default_req).await.unwrap();
            assert_eq!(default_resp.status(), StatusCode::CREATED);
            let default_body: serde_json::Value = serde_json::from_slice(
                &axum::body::to_bytes(default_resp.into_body(), usize::MAX)
                    .await
                    .unwrap(),
            )
            .unwrap();
            assert!(default_body["lobby"].get("randomTileOrientation").is_none());
        }

        // 5. WS create_room propagates randomTileOrientation: true.
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind ephemeral port");
        let addr = listener.local_addr().unwrap();
        let server_task = tokio::spawn(async move {
            let _ = axum::serve(listener, app).await;
        });

        let (mut ws, _) = tokio_tungstenite::connect_async(format!(
            "ws://{addr}/ws?{PROTOCOL_VERSION_QUERY_PARAM}={PROTOCOL_VERSION}"
        ))
        .await
        .expect("connect /ws");
        assert_eq!(ws_recv_json(&mut ws).await["type"], "hello");

        ws_send_json(
            &mut ws,
            serde_json::json!({
                "type": "create_room",
                "playerCount": 2,
                "scenarioId": SCENARIO_FULL_CONQUEST_2P,
                "heroId": Hero::Arythea,
                "randomTileOrientation": true
            }),
        )
        .await;
        let joined = ws_recv_json(&mut ws).await;
        assert_eq!(joined["type"], "session_joined");
        assert_eq!(
            joined["lobby"]["randomTileOrientation"],
            serde_json::json!(true)
        );

        // 6. WS new_game forwards randomTileOrientation: true to initial tile placement,
        //    while omitted and null keep rotation == 0.
        let mut ws_saw_nonzero = false;
        let mut prev_session: Option<(String, String)> = None;
        for seed in 1..20u32 {
            let (mut local_ws, _) = tokio_tungstenite::connect_async(format!(
                "ws://{addr}/ws?{PROTOCOL_VERSION_QUERY_PARAM}={PROTOCOL_VERSION}"
            ))
            .await
            .expect("connect /ws for new_game");
            assert_eq!(ws_recv_json(&mut local_ws).await["type"], "hello");
            let mut msg = serde_json::json!({
                "type": "new_game",
                "hero": Hero::Arythea,
                "seed": seed,
                "scenarioId": mk_data::scenarios::SCENARIO_FIRST_RECONNAISSANCE,
                "randomTileOrientation": true
            });
            if let Some((ref id, ref token)) = prev_session {
                msg["abandonSessionId"] = serde_json::json!(id);
                msg["abandonSessionToken"] = serde_json::json!(token);
            }
            ws_send_json(&mut local_ws, msg).await;
            let created = ws_recv_json(&mut local_ws).await;
            assert_eq!(created["type"], "local_session_created");
            prev_session = Some((
                created["sessionId"].as_str().unwrap().to_string(),
                created["sessionToken"].as_str().unwrap().to_string(),
            ));
            let update = ws_recv_json(&mut local_ws).await;
            assert_eq!(update["type"], "state_update");
            let tiles = update["state"]["map"]["tiles"]
                .as_array()
                .expect("state_update tiles array");
            assert_eq!(tiles[0]["rotation"], serde_json::json!(0));
            if tiles[1..].iter().any(|t| t["rotation"].as_u64().unwrap_or(0) != 0) {
                ws_saw_nonzero = true;
                break;
            }
        }
        assert!(ws_saw_nonzero, "expected WS new_game to rotate initial tiles");

        for default_field in [None, Some(serde_json::Value::Null)] {
            let (mut local_ws, _) = tokio_tungstenite::connect_async(format!(
                "ws://{addr}/ws?{PROTOCOL_VERSION_QUERY_PARAM}={PROTOCOL_VERSION}"
            ))
            .await
            .expect("connect /ws for default new_game");
            assert_eq!(ws_recv_json(&mut local_ws).await["type"], "hello");
            let mut msg = serde_json::json!({
                "type": "new_game",
                "hero": Hero::Arythea,
                "seed": 42,
                "scenarioId": mk_data::scenarios::SCENARIO_FIRST_RECONNAISSANCE
            });
            if let Some(val) = default_field {
                msg["randomTileOrientation"] = val;
            }
            if let Some((ref id, ref token)) = prev_session {
                msg["abandonSessionId"] = serde_json::json!(id);
                msg["abandonSessionToken"] = serde_json::json!(token);
            }
            ws_send_json(&mut local_ws, msg).await;
            let created = ws_recv_json(&mut local_ws).await;
            assert_eq!(created["type"], "local_session_created");
            prev_session = Some((
                created["sessionId"].as_str().unwrap().to_string(),
                created["sessionToken"].as_str().unwrap().to_string(),
            ));
            let update = ws_recv_json(&mut local_ws).await;
            assert_eq!(update["type"], "state_update");
            let tiles = update["state"]["map"]["tiles"]
                .as_array()
                .expect("state_update tiles array");
            assert!(tiles.iter().all(|t| t["rotation"] == serde_json::json!(0)));
        }

        server_task.abort();
    }

    #[tokio::test]
    async fn ambush_variant_propagates_over_http_ws_solo_drill_and_hotseat() {
        use axum::body::Body;
        use axum::http::{Request, StatusCode};
        use tower::ServiceExt;

        let registry = Arc::new(Mutex::new(RoomRegistry::new()));
        let local_sessions = Arc::new(Mutex::new(LocalSessionRegistry::new()));
        let app = build_router(registry.clone(), local_sessions.clone(), None, false);

        // 1. Solo scenario new_game propagates ambush_variant and projects to ClientGameState.
        let solo = create_session_from_new_game(NewGameParams {
            hero: Some(Hero::Arythea),
            seed: Some(42),
            launch_mode: Some(LaunchMode::Solo),
            scenario_id: Some(mk_data::scenarios::SCENARIO_FIRST_RECONNAISSANCE.to_string()),
            ambush_variant: Some(true),
            ..Default::default()
        })
        .unwrap();
        assert!(solo.state.scenario_config.ambush_variant);
        let client_state = mk_engine::client_state::to_client_state(
            &solo.state,
            &PlayerId::from(DEFAULT_PLAYER_ID),
        );
        assert!(client_state.ambush_variant);
        assert_eq!(
            serde_json::to_value(&client_state).unwrap()["ambushVariant"],
            serde_json::json!(true)
        );

        // 2. Solo default omits ambushVariant from ClientGameState JSON.
        let solo_default = create_session_from_new_game(NewGameParams {
            hero: Some(Hero::Arythea),
            seed: Some(42),
            launch_mode: Some(LaunchMode::Solo),
            scenario_id: Some(mk_data::scenarios::SCENARIO_FIRST_RECONNAISSANCE.to_string()),
            ..Default::default()
        })
        .unwrap();
        assert!(!solo_default.state.scenario_config.ambush_variant);
        let default_client_state = mk_engine::client_state::to_client_state(
            &solo_default.state,
            &PlayerId::from(DEFAULT_PLAYER_ID),
        );
        assert!(
            serde_json::to_value(&default_client_state)
                .unwrap()
                .get("ambushVariant")
                .is_none()
        );

        // 3. Solo training drill new_game propagates ambush_variant.
        let drill = create_session_from_new_game(NewGameParams {
            hero: Some(Hero::Arythea),
            seed: Some(42),
            launch_mode: Some(LaunchMode::Solo),
            scenario: Some(mk_env::training_scenario::PRESET_EXPLORATION.to_string()),
            ambush_variant: Some(true),
            ..Default::default()
        })
        .unwrap();
        assert!(drill.state.scenario_config.ambush_variant);

        // 4. Hotseat new_game propagates ambush_variant.
        let hotseat = create_session_from_new_game(NewGameParams {
            seed: Some(42),
            launch_mode: Some(LaunchMode::Hotseat),
            scenario_id: Some(SCENARIO_FULL_CONQUEST_2P.to_string()),
            players: Some(vec![
                NewGamePlayer {
                    player_id: DEFAULT_PLAYER_ID.to_string(),
                    hero: Hero::Arythea,
                    team: None,
                },
                NewGamePlayer {
                    player_id: TEST_PLAYER_1.to_string(),
                    hero: Hero::Tovak,
                    team: None,
                },
            ]),
            ambush_variant: Some(true),
            ..Default::default()
        })
        .unwrap();
        assert!(hotseat.state.scenario_config.ambush_variant);

        // 5. Inbound null/omitted ambushVariant deserialize cleanly as None -> false.
        let null_new_game: ClientMessage = serde_json::from_str(
            r#"{"type":"new_game","hero":"arythea","ambushVariant":null}"#,
        )
        .unwrap();
        assert!(matches!(
            null_new_game,
            ClientMessage::NewGame { ambush_variant: None, .. }
        ));
        let null_create_room: ClientMessage = serde_json::from_str(
            r#"{"type":"create_room","playerCount":2,"ambushVariant":null}"#,
        )
        .unwrap();
        assert!(matches!(
            null_create_room,
            ClientMessage::CreateRoom { ambush_variant: None, .. }
        ));
        let null_http_req: CreateGameRequest = serde_json::from_str(
            r#"{"playerCount":2,"ambushVariant":null}"#,
        )
        .unwrap();
        assert!(null_http_req.ambush_variant.is_none());

        // 6. HTTP POST /games accepts ambushVariant: true and exposes it on LobbyState.
        let http_req = Request::builder()
            .method("POST")
            .uri("/games")
            .header("content-type", "application/json")
            .header(PROTOCOL_VERSION_HEADER, PROTOCOL_VERSION.to_string())
            .body(Body::from(
                serde_json::json!({
                    "playerCount": 2,
                    "scenarioId": SCENARIO_FULL_CONQUEST_2P,
                    "ambushVariant": true
                })
                .to_string(),
            ))
            .unwrap();
        let http_resp = app.clone().oneshot(http_req).await.unwrap();
        assert_eq!(http_resp.status(), StatusCode::CREATED);
        let http_body: serde_json::Value = serde_json::from_slice(
            &axum::body::to_bytes(http_resp.into_body(), usize::MAX)
                .await
                .unwrap(),
        )
        .unwrap();
        assert_eq!(http_body["lobby"]["ambushVariant"], serde_json::json!(true));

        // 7. Default HTTP POST /games omits ambushVariant from LobbyState JSON.
        let default_req = Request::builder()
            .method("POST")
            .uri("/games")
            .header("content-type", "application/json")
            .header(PROTOCOL_VERSION_HEADER, PROTOCOL_VERSION.to_string())
            .body(Body::from(
                serde_json::json!({
                    "playerCount": 2,
                    "scenarioId": SCENARIO_FULL_CONQUEST_2P
                })
                .to_string(),
            ))
            .unwrap();
        let default_resp = app.clone().oneshot(default_req).await.unwrap();
        assert_eq!(default_resp.status(), StatusCode::CREATED);
        let default_body: serde_json::Value = serde_json::from_slice(
            &axum::body::to_bytes(default_resp.into_body(), usize::MAX)
                .await
                .unwrap(),
        )
        .unwrap();
        assert!(default_body["lobby"].get("ambushVariant").is_none());

        // 8. WS create_room propagates ambushVariant: true into lobby and started game state.
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind ephemeral port");
        let addr = listener.local_addr().unwrap();
        let server_task = tokio::spawn(async move {
            let _ = axum::serve(listener, app).await;
        });

        let (mut ws, _) = tokio_tungstenite::connect_async(format!(
            "ws://{addr}/ws?{PROTOCOL_VERSION_QUERY_PARAM}={PROTOCOL_VERSION}"
        ))
        .await
        .expect("connect /ws");
        assert_eq!(ws_recv_json(&mut ws).await["type"], "hello");

        ws_send_json(
            &mut ws,
            serde_json::json!({
                "type": "create_room",
                "playerCount": 2,
                "scenarioId": SCENARIO_FULL_CONQUEST_2P,
                "heroId": Hero::Arythea,
                "ambushVariant": true
            }),
        )
        .await;
        let joined = ws_recv_json(&mut ws).await;
        assert_eq!(joined["type"], "session_joined");
        assert_eq!(joined["lobby"]["ambushVariant"], serde_json::json!(true));
        let game_id = joined["gameId"].as_str().unwrap().to_string();

        // Second player joins and selects hero -> game starts with ambush_variant = true.
        let (mut ws2, _) = tokio_tungstenite::connect_async(format!(
            "ws://{addr}/ws?{PROTOCOL_VERSION_QUERY_PARAM}={PROTOCOL_VERSION}"
        ))
        .await
        .expect("connect /ws2");
        assert_eq!(ws_recv_json(&mut ws2).await["type"], "hello");
        ws_send_json(
            &mut ws2,
            serde_json::json!({ "type": "join_game", "gameId": game_id }),
        )
        .await;
        let _ = ws_recv_json(&mut ws2).await;
        ws_send_json(
            &mut ws2,
            serde_json::json!({ "type": "select_hero", "heroId": Hero::Tovak }),
        )
        .await;
        let started_msg = loop {
            let msg = ws_recv_json(&mut ws2).await;
            if msg["type"] == "state_update" {
                break msg;
            }
        };
        assert_eq!(started_msg["state"]["ambushVariant"], serde_json::json!(true));

        server_task.abort();
    }

    #[tokio::test]
    async fn pursuit_variant_propagates_over_http_ws_solo_and_hotseat() {
        use axum::body::Body;
        use axum::http::{Request, StatusCode};
        use tower::ServiceExt;

        let registry = Arc::new(Mutex::new(RoomRegistry::new()));
        let local_sessions = Arc::new(Mutex::new(LocalSessionRegistry::new()));
        let app = build_router(registry.clone(), local_sessions.clone(), None, false);

        // 1. Solo new_game accepts omitted, null, and true pursuit_variant.
        for (input, expected) in [(None, false), (Some(false), false), (Some(true), true)] {
            let solo = create_session_from_new_game(NewGameParams {
                hero: Some(Hero::Arythea),
                seed: Some(42),
                launch_mode: Some(LaunchMode::Solo),
                scenario_id: Some(mk_data::scenarios::SCENARIO_FIRST_RECONNAISSANCE.to_string()),
                pursuit_variant: input,
                ..Default::default()
            })
            .unwrap();
            assert_eq!(solo.state.scenario_config.pursuit_variant, expected);
            let client = mk_engine::client_state::to_client_state(
                &solo.state,
                &PlayerId::from(DEFAULT_PLAYER_ID),
            );
            assert_eq!(client.pursuit_variant, expected);
        }

        // 2. Hotseat new_game propagates pursuit_variant.
        let hotseat = create_session_from_new_game(NewGameParams {
            seed: Some(42),
            launch_mode: Some(LaunchMode::Hotseat),
            scenario_id: Some(SCENARIO_FULL_CONQUEST_2P.to_string()),
            players: Some(vec![
                NewGamePlayer {
                    player_id: DEFAULT_PLAYER_ID.to_string(),
                    hero: Hero::Arythea,
                    team: None,
                },
                NewGamePlayer {
                    player_id: TEST_PLAYER_1.to_string(),
                    hero: Hero::Tovak,
                    team: None,
                },
            ]),
            pursuit_variant: Some(true),
            ..Default::default()
        })
        .unwrap();
        assert!(hotseat.state.scenario_config.pursuit_variant);

        // 3. HTTP POST /games accepts omitted, null, and true pursuitVariant.
        let http_req = Request::builder()
            .method("POST")
            .uri("/games")
            .header("content-type", "application/json")
            .header(PROTOCOL_VERSION_HEADER, PROTOCOL_VERSION.to_string())
            .body(Body::from(
                serde_json::json!({
                    "playerCount": 2,
                    "scenarioId": SCENARIO_FULL_CONQUEST_2P,
                    "pursuitVariant": true
                })
                .to_string(),
            ))
            .unwrap();
        let http_resp = app.clone().oneshot(http_req).await.unwrap();
        assert_eq!(http_resp.status(), StatusCode::CREATED);
        let http_body: serde_json::Value = serde_json::from_slice(
            &axum::body::to_bytes(http_resp.into_body(), usize::MAX)
                .await
                .unwrap(),
        )
        .unwrap();
        assert_eq!(http_body["lobby"]["pursuitVariant"], serde_json::json!(true));

        let null_req = Request::builder()
            .method("POST")
            .uri("/games")
            .header("content-type", "application/json")
            .header(PROTOCOL_VERSION_HEADER, PROTOCOL_VERSION.to_string())
            .body(Body::from(
                serde_json::json!({
                    "playerCount": 2,
                    "scenarioId": SCENARIO_FULL_CONQUEST_2P,
                    "pursuitVariant": null
                })
                .to_string(),
            ))
            .unwrap();
        let null_resp = app.clone().oneshot(null_req).await.unwrap();
        assert_eq!(null_resp.status(), StatusCode::CREATED);
        let null_body: serde_json::Value = serde_json::from_slice(
            &axum::body::to_bytes(null_resp.into_body(), usize::MAX)
                .await
                .unwrap(),
        )
        .unwrap();
        assert!(null_body["lobby"].get("pursuitVariant").is_none());

        // 4. WS create_room propagates pursuitVariant: true into LobbyState and started GameState.
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind ephemeral port");
        let addr = listener.local_addr().unwrap();
        let server_task = tokio::spawn(async move {
            let _ = axum::serve(listener, app).await;
        });

        let (mut ws, _) = tokio_tungstenite::connect_async(format!(
            "ws://{addr}/ws?{PROTOCOL_VERSION_QUERY_PARAM}={PROTOCOL_VERSION}"
        ))
        .await
        .expect("connect /ws");
        assert_eq!(ws_recv_json(&mut ws).await["type"], "hello");

        ws_send_json(
            &mut ws,
            serde_json::json!({
                "type": "create_room",
                "playerCount": 2,
                "scenarioId": SCENARIO_FULL_CONQUEST_2P,
                "heroId": "arythea",
                "pursuitVariant": true
            }),
        )
        .await;
        let joined = ws_recv_json(&mut ws).await;
        assert_eq!(joined["type"], "session_joined");
        assert_eq!(joined["lobby"]["pursuitVariant"], serde_json::json!(true));
        let room_id = joined["gameId"].as_str().unwrap().to_string();

        // Second player joins and selects hero -> game starts with pursuitVariant in ClientGameState.
        let (mut ws2, _) = tokio_tungstenite::connect_async(format!(
            "ws://{addr}/ws?{PROTOCOL_VERSION_QUERY_PARAM}={PROTOCOL_VERSION}"
        ))
        .await
        .expect("connect /ws 2");
        assert_eq!(ws_recv_json(&mut ws2).await["type"], "hello");
        ws_send_json(
            &mut ws2,
            serde_json::json!({
                "type": "join_game",
                "gameId": room_id
            }),
        )
        .await;
        let _ = ws_recv_json(&mut ws2).await;
        ws_send_json(
            &mut ws2,
            serde_json::json!({
                "type": "select_hero",
                "heroId": "tovak"
            }),
        )
        .await;
        let mut saw_pursuit_variant = false;
        for _ in 0..5 {
            let msg = ws_recv_json(&mut ws2).await;
            if msg["type"] == "state_update" {
                assert_eq!(msg["state"]["pursuitVariant"], serde_json::json!(true));
                saw_pursuit_variant = true;
                break;
            }
        }
        assert!(saw_pursuit_variant, "expected started state_update with pursuitVariant: true");

        server_task.abort();
    }

    #[test]
    fn control_over_offers_propagates_for_solo_and_rejects_non_solo() {
        let solo = create_session_from_new_game(NewGameParams {
            hero: Some(Hero::Arythea),
            seed: Some(42),
            launch_mode: Some(LaunchMode::Solo),
            scenario_id: Some(mk_data::scenarios::SCENARIO_FIRST_RECONNAISSANCE.to_string()),
            control_over_offers: Some(true),
            ..Default::default()
        })
        .unwrap();
        assert!(solo.state.scenario_config.control_over_offers);

        // Also cover the training preset path (`GameSession::new_solo_with_options`).
        let training_solo = create_session_from_new_game(NewGameParams {
            hero: Some(Hero::Arythea),
            seed: Some(42),
            launch_mode: Some(LaunchMode::Solo),
            scenario: Some(mk_env::training_scenario::PRESET_EXPLORATION_TINY.to_string()),
            control_over_offers: Some(true),
            ..Default::default()
        })
        .unwrap();
        assert!(training_solo.state.scenario_config.control_over_offers);

        let hotseat_err = create_session_from_new_game(NewGameParams {
            seed: Some(42),
            launch_mode: Some(LaunchMode::Hotseat),
            scenario_id: Some(SCENARIO_FULL_CONQUEST_2P.to_string()),
            players: Some(vec![
                NewGamePlayer {
                    player_id: DEFAULT_PLAYER_ID.to_string(),
                    hero: Hero::Arythea,
                    team: None,
                },
                NewGamePlayer {
                    player_id: TEST_PLAYER_1.to_string(),
                    hero: Hero::Tovak,
                    team: None,
                },
            ]),
            control_over_offers: Some(true),
            ..Default::default()
        })
        .unwrap_err();
        assert_eq!(
            hotseat_err.message(),
            "Control Over the Offers is only available in solo games."
        );

        let online_err = create_session_from_new_game(NewGameParams {
            launch_mode: Some(LaunchMode::Online),
            control_over_offers: Some(true),
            ..Default::default()
        })
        .unwrap_err();
        assert_eq!(
            online_err.message(),
            "Control Over the Offers is only available in solo games."
        );
    }

    #[test]
    fn action_upgrades_propagates_for_solo_hotseat_lobby_and_rejects_drills() {
        let solo = create_session_from_new_game(NewGameParams {
            hero: Some(Hero::Arythea),
            seed: Some(42),
            launch_mode: Some(LaunchMode::Solo),
            scenario_id: Some(mk_data::scenarios::SCENARIO_FIRST_RECONNAISSANCE.to_string()),
            action_upgrades: Some(true),
            ..Default::default()
        })
        .unwrap();
        assert!(solo.state.scenario_config.action_upgrades_enabled);

        let drill_err = create_session_from_new_game(NewGameParams {
            hero: Some(Hero::Arythea),
            seed: Some(42),
            launch_mode: Some(LaunchMode::Solo),
            scenario: Some(mk_env::training_scenario::PRESET_EXPLORATION_TINY.to_string()),
            action_upgrades: Some(true),
            ..Default::default()
        })
        .unwrap_err();
        assert!(drill_err.message().contains("training drills"));

        let direct_drill_err = GameSession::new_solo_with_options(
            42,
            Hero::Arythea,
            &mk_env::training_scenario::TrainingScenario::preset(
                mk_env::training_scenario::PRESET_EXPLORATION_TINY,
            )
            .unwrap(),
            &[],
            crate::local_sessions::LocalSessionOptions {
                action_upgrades: true,
                ..Default::default()
            },
        )
        .unwrap_err();
        assert!(direct_drill_err.message().contains("training drills"));

        let hotseat = create_session_from_new_game(NewGameParams {
            seed: Some(42),
            launch_mode: Some(LaunchMode::Hotseat),
            scenario_id: Some(SCENARIO_FULL_CONQUEST_2P.to_string()),
            players: Some(vec![
                NewGamePlayer {
                    player_id: "player_0".to_string(),
                    hero: Hero::Arythea,
                    team: None,
                },
                NewGamePlayer {
                    player_id: "player_1".to_string(),
                    hero: Hero::Tovak,
                    team: None,
                },
            ]),
            action_upgrades: Some(true),
            ..Default::default()
        })
        .unwrap();
        assert!(hotseat.state.scenario_config.action_upgrades_enabled);

        let mut registry = RoomRegistry::new();
        let created = registry
            .create_room_with_options(CreateRoomOptions {
                player_count: 2,
                scenario_id: Some(SCENARIO_FULL_CONQUEST_2P.to_string()),
                seed: Some(42),
                hero_id: Some(Hero::Arythea),
                action_upgrades: true,
                ..Default::default()
            })
            .unwrap();
        assert!(created.lobby.action_upgrades);
        let lobby_json = serde_json::to_value(&created.lobby).unwrap();
        assert_eq!(lobby_json["actionUpgrades"], serde_json::json!(true));
    }

    #[test]
    fn higher_level_variant_validates_drills_bounds_and_missing_starting_level() {
        // 1. Rejected on training drills.
        let drill_err = create_session_from_new_game(NewGameParams {
            hero: Some(Hero::Arythea),
            seed: Some(42),
            launch_mode: Some(LaunchMode::Solo),
            scenario: Some(mk_env::training_scenario::PRESET_EXPLORATION_TINY.to_string()),
            starting_level: Some(3),
            ..Default::default()
        })
        .unwrap_err();
        assert!(drill_err.message().contains("training drills"));

        // 2. Influence per level without startingLevel is rejected.
        let inf_only_err = create_session_from_new_game(NewGameParams {
            hero: Some(Hero::Arythea),
            seed: Some(42),
            launch_mode: Some(LaunchMode::Solo),
            scenario_id: Some(mk_data::scenarios::SCENARIO_SOLO_CONQUEST.to_string()),
            higher_level_influence_per_level: Some(6),
            ..Default::default()
        })
        .unwrap_err();
        assert!(inf_only_err.message().contains("requires startingLevel"));

        // 3. Out-of-bounds startingLevel and influencePerLevel rejected.
        for bad_level in [0, 1, 11] {
            assert!(create_session_from_new_game(NewGameParams {
                hero: Some(Hero::Arythea),
                seed: Some(42),
                launch_mode: Some(LaunchMode::Solo),
                scenario_id: Some(mk_data::scenarios::SCENARIO_SOLO_CONQUEST.to_string()),
                starting_level: Some(bad_level),
                ..Default::default()
            })
            .is_err());
        }
        assert!(create_session_from_new_game(NewGameParams {
            hero: Some(Hero::Arythea),
            seed: Some(42),
            launch_mode: Some(LaunchMode::Solo),
            scenario_id: Some(mk_data::scenarios::SCENARIO_SOLO_CONQUEST.to_string()),
            starting_level: Some(3),
            higher_level_influence_per_level: Some(21),
            ..Default::default()
        })
        .is_err());

        // 4. Valid solo scenario enables higher_level_draft and custom influence.
        let session = create_session_from_new_game(NewGameParams {
            hero: Some(Hero::Arythea),
            seed: Some(42),
            launch_mode: Some(LaunchMode::Solo),
            scenario_id: Some(mk_data::scenarios::SCENARIO_SOLO_CONQUEST.to_string()),
            starting_level: Some(4),
            higher_level_influence_per_level: Some(8),
            ..Default::default()
        })
        .unwrap();
        assert_eq!(session.state.scenario_config.starting_level, 4);
        assert!(session.state.scenario_config.higher_level_draft);
        assert_eq!(session.state.scenario_config.higher_level_influence_per_level, 8);
        assert!(session.state.scenario_config.skills_enabled);

        // 5. Lobby rejects influence without startingLevel and propagates valid config.
        let mut registry = RoomRegistry::default();
        assert!(registry
            .create_room_with_options(CreateRoomOptions {
                player_count: 2,
                scenario_id: Some(SCENARIO_FULL_CONQUEST_2P.to_string()),
                higher_level_influence_per_level: Some(6),
                ..Default::default()
            })
            .is_err());
        let created = registry
            .create_room_with_options(CreateRoomOptions {
                player_count: 2,
                scenario_id: Some(SCENARIO_FULL_CONQUEST_2P.to_string()),
                starting_level: Some(3),
                higher_level_influence_per_level: Some(4),
                ..Default::default()
            })
            .unwrap();
        assert_eq!(created.lobby.starting_level, Some(3));
        assert_eq!(created.lobby.higher_level_influence_per_level, Some(4));
    }

    #[test]
    fn magical_seals_variant_propagates_in_multiplayer_and_rejects_solo() {
        let seals = mk_types::state::CompetitiveVariantsConfig {
            magical_seals: Some(mk_types::enums::MagicalSealsVariant::Heavy),
            ..Default::default()
        };

        // Solo scenario rejects magical_seals.
        let solo_err = create_session_from_new_game(NewGameParams {
            hero: Some(Hero::Arythea),
            seed: Some(11),
            launch_mode: Some(LaunchMode::Solo),
            scenario_id: Some(mk_data::scenarios::SCENARIO_FIRST_RECONNAISSANCE.to_string()),
            variants: Some(seals),
            ..NewGameParams::default()
        });
        assert!(matches!(solo_err, Err(LobbyError::InvalidScenario(_))));

        // Training drill rejects magical_seals.
        let drill_err = create_session_from_new_game(NewGameParams {
            hero: Some(Hero::Arythea),
            seed: Some(11),
            scenario: Some(mk_env::training_scenario::PRESET_EXPLORATION_TINY.to_string()),
            launch_mode: Some(LaunchMode::Solo),
            variants: Some(seals),
            ..NewGameParams::default()
        });
        assert!(matches!(drill_err, Err(LobbyError::InvalidScenario(_))));

        // Hotseat 2p accepts magical_seals and initializes 9 Heavy seals.
        let session = create_session_from_new_game(NewGameParams {
            seed: Some(17),
            launch_mode: Some(LaunchMode::Hotseat),
            scenario_id: Some(mk_data::scenarios::SCENARIO_FIRST_RECONNAISSANCE_2P.to_string()),
            players: Some(vec![
                NewGamePlayer {
                    player_id: "player_0".to_string(),
                    hero: Hero::Arythea,
                    team: None,
                },
                NewGamePlayer {
                    player_id: "player_1".to_string(),
                    hero: Hero::Tovak,
                    team: None,
                },
            ]),
            variants: Some(seals),
            ..NewGameParams::default()
        })
        .expect("hotseat 2p should accept magical_seals");
        assert_eq!(session.state.scenario_config.variants, seals);
        assert_eq!(session.state.magical_seals.len(), 9);
        assert_eq!(session.state.magical_seals[0].row, 2);

        // Online CreateRoom rejects 1p magical_seals and propagates variants on LobbyState for 2p.
        let mut registry = RoomRegistry::default();
        assert!(matches!(
            registry.create_room_with_options(CreateRoomOptions {
                player_count: 1,
                scenario_id: Some(mk_data::scenarios::SCENARIO_FIRST_RECONNAISSANCE.to_string()),
                variants: Some(seals),
                ..Default::default()
            }),
            Err(LobbyError::InvalidPlayerCount(_) | LobbyError::InvalidScenario(_))
        ));
        let created = registry
            .create_room_with_options(CreateRoomOptions {
                player_count: 2,
                scenario_id: Some(SCENARIO_FULL_CONQUEST_2P.to_string()),
                seed: Some(23),
                hero_id: Some(Hero::Arythea),
                variants: Some(seals),
                ..Default::default()
            })
            .expect("online 2p room should accept magical_seals");
        assert_eq!(created.lobby.variants, Some(seals));

        // Co-op 2p scenario rejects magical_seals in both Hotseat and Online CreateRoom.
        let coop_hotseat_err = create_session_from_new_game(NewGameParams {
            seed: Some(29),
            launch_mode: Some(LaunchMode::Hotseat),
            scenario_id: Some(mk_data::scenarios::SCENARIO_FULL_COOPERATION_2P.to_string()),
            players: Some(vec![
                NewGamePlayer {
                    player_id: "player_0".to_string(),
                    hero: Hero::Arythea,
                    team: None,
                },
                NewGamePlayer {
                    player_id: "player_1".to_string(),
                    hero: Hero::Tovak,
                    team: None,
                },
            ]),
            variants: Some(seals),
            ..NewGameParams::default()
        });
        assert!(matches!(coop_hotseat_err, Err(LobbyError::InvalidScenario(_))));
        assert!(matches!(
            registry.create_room_with_options(CreateRoomOptions {
                player_count: 2,
                scenario_id: Some(mk_data::scenarios::SCENARIO_FULL_COOPERATION_2P.to_string()),
                variants: Some(seals),
                ..Default::default()
            }),
            Err(LobbyError::InvalidScenario(_))
        ));

        // Starting at a Higher Level cannot be combined with magical_seals.
        assert!(matches!(
            registry.create_room_with_options(CreateRoomOptions {
                player_count: 2,
                scenario_id: Some(SCENARIO_FULL_CONQUEST_2P.to_string()),
                starting_level: Some(3),
                variants: Some(seals),
                ..Default::default()
            }),
            Err(LobbyError::InvalidScenario(_))
        ));
    }

    #[test]
    fn ghostly_attacks_variant_propagates_and_enforces_exclusivity() {
        let ghostly = mk_types::state::CompetitiveVariantsConfig {
            ghostly_attacks: true,
            ..Default::default()
        };
        let both = mk_types::state::CompetitiveVariantsConfig {
            magical_seals: Some(mk_types::enums::MagicalSealsVariant::Mild),
            ghostly_attacks: true,
            ..Default::default()
        };

        // Solo scenario rejects ghostly_attacks.
        assert!(matches!(
            create_session_from_new_game(NewGameParams {
                hero: Some(Hero::Arythea),
                seed: Some(11),
                launch_mode: Some(LaunchMode::Solo),
                scenario_id: Some(mk_data::scenarios::SCENARIO_FIRST_RECONNAISSANCE.to_string()),
                variants: Some(ghostly),
                ..NewGameParams::default()
            }),
            Err(LobbyError::InvalidScenario(_))
        ));

        // Training drill rejects ghostly_attacks.
        assert!(matches!(
            create_session_from_new_game(NewGameParams {
                hero: Some(Hero::Arythea),
                seed: Some(11),
                scenario: Some(mk_env::training_scenario::PRESET_EXPLORATION_TINY.to_string()),
                launch_mode: Some(LaunchMode::Solo),
                variants: Some(ghostly),
                ..NewGameParams::default()
            }),
            Err(LobbyError::InvalidScenario(_))
        ));

        // Mutual exclusivity: magical_seals + ghostly_attacks rejected.
        let mut registry = RoomRegistry::default();
        assert!(matches!(
            registry.create_room_with_options(CreateRoomOptions {
                player_count: 2,
                scenario_id: Some(SCENARIO_FULL_CONQUEST_2P.to_string()),
                variants: Some(both),
                ..Default::default()
            }),
            Err(LobbyError::InvalidScenario(_))
        ));

        // Co-op 2p scenario rejects ghostly_attacks.
        assert!(matches!(
            registry.create_room_with_options(CreateRoomOptions {
                player_count: 2,
                scenario_id: Some(mk_data::scenarios::SCENARIO_FULL_COOPERATION_2P.to_string()),
                variants: Some(ghostly),
                ..Default::default()
            }),
            Err(LobbyError::InvalidScenario(_))
        ));

        // Hotseat 2p accepts ghostly_attacks and initializes both Fame-track tokens.
        let session = create_session_from_new_game(NewGameParams {
            seed: Some(17),
            launch_mode: Some(LaunchMode::Hotseat),
            scenario_id: Some(SCENARIO_FULL_CONQUEST_2P.to_string()),
            players: Some(vec![
                NewGamePlayer {
                    player_id: "player_0".to_string(),
                    hero: Hero::Arythea,
                    team: None,
                },
                NewGamePlayer {
                    player_id: "player_1".to_string(),
                    hero: Hero::Tovak,
                    team: None,
                },
            ]),
            variants: Some(ghostly),
            ..NewGameParams::default()
        })
        .expect("hotseat 2p should accept ghostly_attacks");
        assert_eq!(session.state.scenario_config.variants, ghostly);
        let ga = session
            .state
            .ghostly_attacks
            .as_ref()
            .expect("ghostly_attacks initialized");
        assert!(ga.brown_token.is_some());
        assert!(ga.red_token.is_some());

        // Online CreateRoom 2p accepts ghostly_attacks and propagates on LobbyState.
        let created = registry
            .create_room_with_options(CreateRoomOptions {
                player_count: 2,
                scenario_id: Some(SCENARIO_FULL_CONQUEST_2P.to_string()),
                seed: Some(23),
                hero_id: Some(Hero::Arythea),
                variants: Some(ghostly),
                ..Default::default()
            })
            .expect("online 2p room should accept ghostly_attacks");
        assert_eq!(created.lobby.variants, Some(ghostly));
    }

    #[test]
    fn envy_and_pity_variant_validates_exclusivity_and_propagates() {
        let envy_normal = mk_types::state::CompetitiveVariantsConfig {
            envy_and_pity: Some(mk_types::enums::EnvyAndPityVariant::Normal),
            ..Default::default()
        };
        let seals_and_envy = mk_types::state::CompetitiveVariantsConfig {
            magical_seals: Some(mk_types::enums::MagicalSealsVariant::Mild),
            envy_and_pity: Some(mk_types::enums::EnvyAndPityVariant::Intense),
            ..Default::default()
        };
        let ghostly_and_envy = mk_types::state::CompetitiveVariantsConfig {
            ghostly_attacks: true,
            envy_and_pity: Some(mk_types::enums::EnvyAndPityVariant::Normal),
            ..Default::default()
        };

        // Solo scenario rejects envy_and_pity.
        let solo_err = create_session_from_new_game(NewGameParams {
            hero: Some(Hero::Arythea),
            seed: Some(11),
            launch_mode: Some(LaunchMode::Solo),
            scenario_id: Some(mk_data::scenarios::SCENARIO_FIRST_RECONNAISSANCE.to_string()),
            variants: Some(envy_normal),
            ..NewGameParams::default()
        });
        assert!(matches!(solo_err, Err(LobbyError::InvalidScenario(_))));

        // Training drill rejects envy_and_pity.
        let drill_err = create_session_from_new_game(NewGameParams {
            hero: Some(Hero::Arythea),
            seed: Some(13),
            launch_mode: Some(LaunchMode::Solo),
            scenario: Some(mk_env::training_scenario::PRESET_EXPLORATION_TINY.to_string()),
            variants: Some(envy_normal),
            ..NewGameParams::default()
        });
        assert!(matches!(drill_err, Err(LobbyError::InvalidScenario(_))));

        // Hotseat 2p accepts envy_and_pity (including with Higher-Level Start).
        let session = create_session_from_new_game(NewGameParams {
            seed: Some(17),
            launch_mode: Some(LaunchMode::Hotseat),
            scenario_id: Some(SCENARIO_FULL_CONQUEST_2P.to_string()),
            starting_level: Some(3),
            players: Some(vec![
                NewGamePlayer {
                    player_id: "player_0".to_string(),
                    hero: Hero::Arythea,
                    team: None,
                },
                NewGamePlayer {
                    player_id: "player_1".to_string(),
                    hero: Hero::Tovak,
                    team: None,
                },
            ]),
            variants: Some(envy_normal),
            ..NewGameParams::default()
        })
        .expect("hotseat 2p should accept envy_and_pity with Higher-Level Start");
        assert_eq!(
            session.state.scenario_config.variants.envy_and_pity,
            Some(mk_types::enums::EnvyAndPityVariant::Normal)
        );

        // Online CreateRoom rejects co-op and rejects combining Magical Seals / Ghostly Attacks + Envy & Pity.
        let mut registry = RoomRegistry::new();
        assert!(matches!(
            registry.create_room_with_options(CreateRoomOptions {
                player_count: 2,
                scenario_id: Some(mk_data::scenarios::SCENARIO_FULL_COOPERATION_2P.to_string()),
                variants: Some(envy_normal),
                ..Default::default()
            }),
            Err(LobbyError::InvalidScenario(_))
        ));
        for conflict in [seals_and_envy, ghostly_and_envy] {
            assert!(matches!(
                registry.create_room_with_options(CreateRoomOptions {
                    player_count: 2,
                    scenario_id: Some(SCENARIO_FULL_CONQUEST_2P.to_string()),
                    variants: Some(conflict),
                    ..Default::default()
                }),
                Err(LobbyError::InvalidScenario(_))
            ));
        }

        let created = registry
            .create_room_with_options(CreateRoomOptions {
                player_count: 2,
                scenario_id: Some(SCENARIO_FULL_CONQUEST_2P.to_string()),
                seed: Some(23),
                hero_id: Some(Hero::Arythea),
                variants: Some(envy_normal),
                ..Default::default()
            })
            .expect("online 2p room should accept envy_and_pity");
        assert_eq!(created.lobby.variants, Some(envy_normal));
        let json = serde_json::to_value(&created.lobby).expect("serialize lobby");
        assert_eq!(json["variants"], serde_json::json!({ "envyAndPity": "normal" }));

        // Online CreateRoom rejects 1p envy_and_pity.
        assert!(matches!(
            registry.create_room_with_options(CreateRoomOptions {
                player_count: 1,
                scenario_id: Some(mk_data::scenarios::SCENARIO_FIRST_RECONNAISSANCE.to_string()),
                variants: Some(envy_normal),
                ..Default::default()
            }),
            Err(LobbyError::InvalidPlayerCount(1))
        ));
    }

    #[test]
    fn auction_heroes_validates_online_and_hotseat_and_starts_in_setup_on_full_lobby() {
        let mut registry = RoomRegistry::new();

        // Solo room creation rejected.
        assert!(matches!(
            registry.create_room_with_options(CreateRoomOptions {
                player_count: 1,
                scenario_id: Some(mk_data::scenarios::SCENARIO_FIRST_RECONNAISSANCE.to_string()),
                auction_heroes: true,
                ..Default::default()
            }),
            Err(LobbyError::InvalidPlayerCount(1))
        ));

        // 5p full_conquest_5p includes Lost Legion (5 heroes available), so auction creation succeeds.
        assert!(registry
            .create_room_with_options(CreateRoomOptions {
                player_count: 5,
                scenario_id: Some(mk_data::scenarios::SCENARIO_FULL_CONQUEST_5P.to_string()),
                auction_heroes: true,
                ..Default::default()
            })
            .is_ok());

        // Solo hotseat/local rejected.
        assert!(matches!(
            create_session_from_new_game(NewGameParams {
                hero: Some(Hero::Arythea),
                seed: Some(1),
                launch_mode: Some(LaunchMode::Solo),
                scenario_id: Some(mk_data::scenarios::SCENARIO_FIRST_RECONNAISSANCE.to_string()),
                auction_heroes: Some(true),
                ..Default::default()
            }),
            Err(LobbyError::InvalidScenario(_))
        ));

        // Hotseat 2p auction starts cleanly in GamePhase::Setup without players array.
        let hotseat = create_session_from_new_game(NewGameParams {
            seed: Some(77),
            launch_mode: Some(LaunchMode::Hotseat),
            scenario_id: Some(SCENARIO_FULL_CONQUEST_2P.to_string()),
            auction_heroes: Some(true),
            player_count: Some(2),
            ..Default::default()
        })
        .expect("hotseat 2p auction should succeed");
        assert_eq!(hotseat.state.phase, mk_types::enums::GamePhase::Setup);
        assert!(hotseat.state.hero_auction.is_some());

        // Online 2p room ignores creator heroId, rejects SelectHero, and auto-starts on join.
        let created = registry
            .create_room_with_options(CreateRoomOptions {
                player_count: 2,
                scenario_id: Some(SCENARIO_FULL_CONQUEST_2P.to_string()),
                seed: Some(19),
                hero_id: Some(Hero::Arythea),
                auction_heroes: true,
                ..Default::default()
            })
            .expect("online 2p auction room should be created");
        assert!(created.lobby.auction_heroes);
        assert_eq!(created.lobby.slots[0].hero_id, None);
        assert_eq!(created.lobby.status, LobbyStatus::Lobby);

        let (tx0, mut rx0) = tokio::sync::mpsc::channel(16);
        let (attached0, _close0) = registry
            .attach_connection(&created.game_id, &created.session_token, tx0)
            .expect("attach player 0");
        assert!(matches!(
            registry.select_hero(&created.game_id, &attached0.player_id, attached0.conn_id, Hero::Tovak),
            Err(LobbyError::ActionNotLegal)
        ));

        let (joined1, is_new) = registry
            .join_or_rejoin_room(&created.game_id, None)
            .expect("player 1 joins");
        assert!(is_new);
        assert_eq!(joined1.lobby.status, LobbyStatus::Started);

        let mut saw_auction_started = false;
        while let Ok(msg) = rx0.try_recv() {
            if let ServerMessage::StateUpdate { state, events, .. } = msg {
                if state.phase == mk_types::enums::GamePhase::Setup
                    && state.hero_auction.is_some()
                    && events
                        .iter()
                        .any(|e| matches!(e, mk_types::events::GameEvent::HeroAuctionStarted { .. }))
                {
                    saw_auction_started = true;
                }
            }
        }
        assert!(
            saw_auction_started,
            "expected player 0 to receive state_update in Setup with HeroAuctionStarted"
        );
    }

    #[test]
    fn auction_heroes_with_draft_at_start_defers_initial_tiles_in_hotseat_and_online_lobby() {
        // 1. Hotseat auction + draft + action upgrades defers initial tiles during Setup.
        let hotseat = create_session_from_new_game(NewGameParams {
            seed: Some(77),
            launch_mode: Some(LaunchMode::Hotseat),
            scenario_id: Some(SCENARIO_FULL_CONQUEST_2P.to_string()),
            auction_heroes: Some(true),
            draft_at_start: Some(true),
            action_upgrades: Some(true),
            player_count: Some(2),
            ..Default::default()
        })
        .expect("hotseat 2p auction + draft + action upgrades should succeed");
        assert_eq!(hotseat.state.phase, mk_types::enums::GamePhase::Setup);
        assert!(hotseat.state.scenario_config.draft_at_start);
        assert!(hotseat.state.scenario_config.action_upgrades_enabled);
        assert!(
            hotseat
                .state
                .hero_auction
                .as_ref()
                .expect("auction active")
                .place_initial_tiles_on_finish
        );
        assert_eq!(hotseat.state.map.tiles.len(), 1);
        assert_eq!(hotseat.state.map.hexes.len(), 7);
        assert!(hotseat.state.source.dice.is_empty());

        // 2. Online lobby auction + draft + action upgrades propagates both options and hides
        // initial tiles + source dice in the initial StateUpdate broadcast.
        let mut registry = RoomRegistry::new();
        let created = registry
            .create_room_with_options(CreateRoomOptions {
                player_count: 2,
                scenario_id: Some(SCENARIO_FULL_CONQUEST_2P.to_string()),
                seed: Some(19),
                auction_heroes: true,
                draft_at_start: true,
                action_upgrades: true,
                ..Default::default()
            })
            .expect("online 2p auction + draft + action upgrades room should be created");
        assert!(created.lobby.auction_heroes);
        assert!(created.lobby.draft_at_start);
        assert!(created.lobby.action_upgrades);

        let (tx0, mut rx0) = tokio::sync::mpsc::channel(16);
        let (_attached0, _close0) = registry
            .attach_connection(&created.game_id, &created.session_token, tx0)
            .expect("attach player 0");
        let (joined1, _) = registry
            .join_or_rejoin_room(&created.game_id, None)
            .expect("player 1 joins");
        assert_eq!(joined1.lobby.status, LobbyStatus::Started);

        let mut verified_deferred_setup = false;
        while let Ok(msg) = rx0.try_recv() {
            if let ServerMessage::StateUpdate { state, .. } = msg {
                if state.phase == mk_types::enums::GamePhase::Setup
                    && state.hero_auction.is_some()
                {
                    assert!(state.draft_at_start);
                    assert_eq!(state.map.tiles.len(), 1);
                    assert_eq!(state.map.hexes.len(), 7);
                    assert!(state.source.dice.is_empty());
                    verified_deferred_setup = true;
                }
            }
        }
        assert!(
            verified_deferred_setup,
            "expected online auction + draft initial StateUpdate to defer initial tiles and source dice"
        );
    }

    #[test]
    fn megapolis_variant_validates_drills_scenarios_and_propagates() {
        use mk_types::state::MegapolisConfig;

        let valid_one = MegapolisConfig {
            count: 1,
            level: 14,
            second_level: None,
        };
        let valid_two = MegapolisConfig {
            count: 2,
            level: 16,
            second_level: Some(12),
        };

        // 1. Rejected on training drills.
        let drill_err = create_session_from_new_game(NewGameParams {
            hero: Some(Hero::Arythea),
            seed: Some(42),
            launch_mode: Some(LaunchMode::Solo),
            scenario: Some(mk_env::training_scenario::PRESET_EXPLORATION_TINY.to_string()),
            megapolis: Some(valid_one),
            ..Default::default()
        })
        .unwrap_err();
        assert!(drill_err.message().contains("training drills"));

        // 2. Rejected on ineligible scenarios and invalid count/bounds.
        assert!(create_session_from_new_game(NewGameParams {
            hero: Some(Hero::Arythea),
            seed: Some(42),
            launch_mode: Some(LaunchMode::Solo),
            scenario_id: Some(mk_data::scenarios::SCENARIO_FIRST_RECONNAISSANCE.to_string()),
            megapolis: Some(valid_one),
            ..Default::default()
        })
        .is_err());

        assert!(create_session_from_new_game(NewGameParams {
            hero: Some(Hero::Arythea),
            seed: Some(42),
            launch_mode: Some(LaunchMode::Solo),
            scenario_id: Some(mk_data::scenarios::SCENARIO_SOLO_CONQUEST.to_string()),
            megapolis: Some(MegapolisConfig {
                count: 1,
                level: 25,
                second_level: None,
            }),
            ..Default::default()
        })
        .is_err());

        // 3. Valid solo scenario propagates megapolis config.
        let session = create_session_from_new_game(NewGameParams {
            hero: Some(Hero::Arythea),
            seed: Some(42),
            launch_mode: Some(LaunchMode::Solo),
            scenario_id: Some(mk_data::scenarios::SCENARIO_SOLO_CONQUEST.to_string()),
            megapolis: Some(valid_two),
            ..Default::default()
        })
        .unwrap();
        assert_eq!(session.state.scenario_config.megapolis, Some(valid_two));

        // 4. Lobby rejects count == 2 on 3-city scenario and propagates valid config.
        let mut registry = RoomRegistry::default();
        assert!(registry
            .create_room_with_options(CreateRoomOptions {
                player_count: 3,
                scenario_id: Some(SCENARIO_FULL_CONQUEST_3P.to_string()),
                megapolis: Some(valid_two),
                ..Default::default()
            })
            .is_err());
        let created = registry
            .create_room_with_options(CreateRoomOptions {
                player_count: 2,
                scenario_id: Some(SCENARIO_FULL_CONQUEST_2P.to_string()),
                megapolis: Some(valid_one),
                ..Default::default()
            })
            .unwrap();
        assert_eq!(created.lobby.megapolis, Some(valid_one));
    }

    #[tokio::test]
    async fn friendly_variants_propagate_over_http_ws_solo_drill_and_hotseat() {
        use axum::body::Body;
        use axum::http::{Request, StatusCode};
        use mk_data::offers::COMPETITIVE_SPELL_IDS;
        use mk_data::skills::is_interactive_skill;
        use mk_types::state::FriendlyGameVariants;
        use tower::ServiceExt;

        let all_friendly = FriendlyGameVariants {
            no_interactive_spells: true,
            no_interactive_skills: true,
            no_pvp_combat: true,
            friendly_mana: true,
        };
        let registry = Arc::new(Mutex::new(RoomRegistry::new()));
        let local_sessions = Arc::new(Mutex::new(LocalSessionRegistry::new()));
        let app = build_router(registry.clone(), local_sessions.clone(), None, false);

        // 1. Solo scenario
        let solo = create_session_from_new_game(NewGameParams {
            hero: Some(Hero::Arythea),
            seed: Some(42),
            launch_mode: Some(LaunchMode::Solo),
            scenario_id: Some(mk_data::scenarios::SCENARIO_FIRST_RECONNAISSANCE.to_string()),
            friendly_variants: Some(FriendlyGameVariants {
                friendly_mana: true,
                ..Default::default()
            }),
            ..Default::default()
        })
        .unwrap();
        assert!(solo.state.scenario_config.friendly_mana);

        // 2. Solo training drill
        let drill = create_session_from_new_game(NewGameParams {
            hero: Some(Hero::Arythea),
            seed: Some(42),
            launch_mode: Some(LaunchMode::Solo),
            scenario: Some(mk_env::training_scenario::PRESET_EXPLORATION_TINY.to_string()),
            friendly_variants: Some(FriendlyGameVariants {
                friendly_mana: true,
                ..Default::default()
            }),
            ..Default::default()
        })
        .unwrap();
        assert!(drill.state.scenario_config.friendly_mana);

        // 3. Hotseat multiplayer
        let hotseat = create_session_from_new_game(NewGameParams {
            seed: Some(42),
            launch_mode: Some(LaunchMode::Hotseat),
            scenario_id: Some(SCENARIO_FULL_CONQUEST_2P.to_string()),
            players: Some(vec![
                NewGamePlayer {
                    player_id: DEFAULT_PLAYER_ID.to_string(),
                    hero: Hero::Arythea,
                    team: None,
                },
                NewGamePlayer {
                    player_id: TEST_PLAYER_1.to_string(),
                    hero: Hero::Tovak,
                    team: None,
                },
            ]),
            friendly_variants: Some(all_friendly),
            ..Default::default()
        })
        .unwrap();
        assert!(!hotseat.state.scenario_config.pvp_enabled);
        assert!(hotseat.state.scenario_config.friendly_mana);
        for id in COMPETITIVE_SPELL_IDS {
            assert!(!hotseat.state.decks.spell_deck.iter().any(|c| c.as_str() == id));
            assert!(!hotseat.state.offers.spells.iter().any(|c| c.as_str() == id));
        }
        for player in &hotseat.state.players {
            assert!(player
                .remaining_hero_skills
                .iter()
                .all(|s| !is_interactive_skill(s.as_str())));
        }

        // 4. HTTP POST /games with friendlyVariants active serializes it on LobbyState
        let http_req = Request::builder()
            .method("POST")
            .uri("/games")
            .header("content-type", "application/json")
            .header(PROTOCOL_VERSION_HEADER, PROTOCOL_VERSION.to_string())
            .body(Body::from(
                serde_json::json!({
                    "playerCount": 2,
                    "scenarioId": SCENARIO_FULL_CONQUEST_2P,
                    "friendlyVariants": {
                        "noInteractiveSpells": true,
                        "noInteractiveSkills": false,
                        "noPvpCombat": true,
                        "friendlyMana": true
                    }
                })
                .to_string(),
            ))
            .unwrap();
        let http_resp = app.clone().oneshot(http_req).await.unwrap();
        assert_eq!(http_resp.status(), StatusCode::CREATED);
        let http_body: serde_json::Value = serde_json::from_slice(
            &axum::body::to_bytes(http_resp.into_body(), usize::MAX)
                .await
                .unwrap(),
        )
        .unwrap();
        assert_eq!(
            http_body["lobby"]["friendlyVariants"],
            serde_json::json!({
                "noInteractiveSpells": true,
                "noInteractiveSkills": false,
                "noPvpCombat": true,
                "friendlyMana": true
            })
        );

        // 5. Default, null, and all-false friendlyVariants omit LobbyState.friendlyVariants
        for payload in [
            serde_json::json!({
                "playerCount": 2,
                "scenarioId": SCENARIO_FULL_CONQUEST_2P
            }),
            serde_json::json!({
                "playerCount": 2,
                "scenarioId": SCENARIO_FULL_CONQUEST_2P,
                "friendlyVariants": null
            }),
            serde_json::json!({
                "playerCount": 2,
                "scenarioId": SCENARIO_FULL_CONQUEST_2P,
                "friendlyVariants": {
                    "noInteractiveSpells": false,
                    "noInteractiveSkills": false,
                    "noPvpCombat": false,
                    "friendlyMana": false
                }
            }),
        ] {
            let default_req = Request::builder()
                .method("POST")
                .uri("/games")
                .header("content-type", "application/json")
                .header(PROTOCOL_VERSION_HEADER, PROTOCOL_VERSION.to_string())
                .body(Body::from(payload.to_string()))
                .unwrap();
            let default_resp = app.clone().oneshot(default_req).await.unwrap();
            assert_eq!(default_resp.status(), StatusCode::CREATED);
            let default_body: serde_json::Value = serde_json::from_slice(
                &axum::body::to_bytes(default_resp.into_body(), usize::MAX)
                    .await
                    .unwrap(),
            )
            .unwrap();
            assert!(default_body["lobby"].get("friendlyVariants").is_none());
        }

        // 6. WS create_room propagates friendlyVariants
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind ephemeral port");
        let addr = listener.local_addr().unwrap();
        let server_task = tokio::spawn(async move {
            axum::serve(listener, app).await.unwrap();
        });
        let ws_url = format!("ws://{addr}/ws?{PROTOCOL_VERSION_QUERY_PARAM}={PROTOCOL_VERSION}");
        let (mut ws, _) = tokio_tungstenite::connect_async(&ws_url).await.unwrap();
        let _hello = ws_recv_json(&mut ws).await;
        ws_send_json(
            &mut ws,
            serde_json::json!({
                "type": "create_room",
                "playerCount": 2,
                "scenarioId": SCENARIO_FULL_CONQUEST_2P,
                "heroId": Hero::Arythea,
                "friendlyVariants": {
                    "noInteractiveSpells": true,
                    "noInteractiveSkills": true,
                    "noPvpCombat": true,
                    "friendlyMana": true
                }
            }),
        )
        .await;
        let joined = ws_recv_json(&mut ws).await;
        assert_eq!(joined["type"], "session_joined");
        assert_eq!(
            joined["lobby"]["friendlyVariants"],
            serde_json::json!({
                "noInteractiveSpells": true,
                "noInteractiveSkills": true,
                "noPvpCombat": true,
                "friendlyMana": true
            })
        );
        server_task.abort();
    }

    #[tokio::test]
    async fn custom_map_propagates_and_rejects_invalid_and_drill_requests() {
        use axum::body::Body;
        use axum::http::Request;
        use mk_data::scenarios::SCENARIO_SOLO_CONQUEST;
        use mk_types::enums::MapShape;
        use mk_types::state::CustomMapConfig;
        use tower::ServiceExt;

        // 1. Solo drill rejects customMap.
        let drill_err = create_session_from_new_game(NewGameParams {
            hero: Some(Hero::Arythea),
            seed: Some(42),
            scenario: Some(mk_env::training_scenario::PRESET_EXPLORATION_TINY.to_string()),
            launch_mode: Some(LaunchMode::Solo),
            custom_map: Some(CustomMapConfig {
                map_shape: Some(MapShape::Open3),
                ..Default::default()
            }),
            ..Default::default()
        })
        .unwrap_err();
        assert_eq!(drill_err.code(), protocol::ERR_INVALID_MAP_CONFIG);

        // 2. Out-of-range counts and tight Wedge capacity are rejected.
        for bad in [
            CustomMapConfig {
                countryside_tile_count: Some(12),
                ..Default::default()
            },
            CustomMapConfig {
                core_tile_count: Some(5),
                ..Default::default()
            },
            CustomMapConfig {
                city_tile_count: Some(5),
                ..Default::default()
            },
            CustomMapConfig {
                map_shape: Some(MapShape::Wedge),
                countryside_tile_count: Some(5),
                core_tile_count: Some(2),
                city_tile_count: Some(2),
            },
            CustomMapConfig {
                city_tile_count: Some(0),
                ..Default::default()
            },
        ] {
            let err = create_session_from_new_game(NewGameParams {
                hero: Some(Hero::Arythea),
                seed: Some(42),
                launch_mode: Some(LaunchMode::Solo),
                scenario_id: Some(SCENARIO_SOLO_CONQUEST.to_string()),
                custom_map: Some(bad),
                ..Default::default()
            })
            .unwrap_err();
            assert_eq!(err.code(), protocol::ERR_INVALID_MAP_CONFIG, "expected rejection for {bad:?}");
        }

        // 3. Valid solo scenario (tight Wedge C=4, Core+City=4) applies cleanly.
        let solo = create_session_from_new_game(NewGameParams {
            hero: Some(Hero::Arythea),
            seed: Some(42),
            launch_mode: Some(LaunchMode::Solo),
            scenario_id: Some(SCENARIO_SOLO_CONQUEST.to_string()),
            custom_map: Some(CustomMapConfig {
                map_shape: Some(MapShape::Wedge),
                countryside_tile_count: Some(4),
                core_tile_count: Some(2),
                city_tile_count: Some(2),
            }),
            ..Default::default()
        })
        .unwrap();
        assert_eq!(solo.state.scenario_config.map_shape, MapShape::Wedge);
        assert_eq!(solo.state.scenario_config.countryside_tile_count, 4);
        assert_eq!(solo.state.scenario_config.core_tile_count, 2);
        assert_eq!(solo.state.scenario_config.city_tile_count, 2);
        assert_eq!(solo.state.map.tile_deck.countryside.len() + solo.state.map.tiles.len() - 1, 4);
        assert_eq!(solo.state.map.tile_deck.core.len(), 4);

        // 4. Valid hotseat applies cleanly.
        let hotseat = create_session_from_new_game(NewGameParams {
            seed: Some(42),
            launch_mode: Some(LaunchMode::Hotseat),
            scenario_id: Some(SCENARIO_FULL_CONQUEST_2P.to_string()),
            players: Some(vec![
                NewGamePlayer {
                    player_id: "player_0".to_string(),
                    hero: Hero::Arythea,
                    team: None,
                },
                NewGamePlayer {
                    player_id: "player_1".to_string(),
                    hero: Hero::Tovak,
                    team: None,
                },
            ]),
            custom_map: Some(CustomMapConfig {
                map_shape: Some(MapShape::Open4),
                countryside_tile_count: Some(6),
                core_tile_count: Some(2),
                city_tile_count: Some(1),
            }),
            ..Default::default()
        })
        .unwrap();
        assert_eq!(hotseat.state.scenario_config.map_shape, MapShape::Open4);
        assert_eq!(hotseat.state.scenario_config.countryside_tile_count, 6);
        assert_eq!(hotseat.state.scenario_config.core_tile_count, 2);
        assert_eq!(hotseat.state.scenario_config.city_tile_count, 1);

        // 5. HTTP POST /games rejects invalid customMap with ERR_INVALID_MAP_CONFIG and echoes valid override.
        let app = build_router(
            Arc::new(Mutex::new(RoomRegistry::default())),
            Arc::new(Mutex::new(LocalSessionRegistry::default())),
            None,
            false,
        );
        let bad_resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/games")
                    .header("content-type", "application/json")
                    .header(PROTOCOL_VERSION_HEADER, PROTOCOL_VERSION.to_string())
                    .body(Body::from(
                        serde_json::json!({
                            "playerCount": 2,
                            "scenarioId": SCENARIO_FULL_CONQUEST_2P,
                            "customMap": { "countrysideTileCount": 12 }
                        })
                        .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(bad_resp.status(), StatusCode::BAD_REQUEST);
        let bad_body: serde_json::Value = serde_json::from_slice(
            &axum::body::to_bytes(bad_resp.into_body(), usize::MAX)
                .await
                .unwrap(),
        )
        .unwrap();
        assert_eq!(bad_body["error"], protocol::ERR_INVALID_MAP_CONFIG);

        let ok_resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/games")
                    .header("content-type", "application/json")
                    .header(PROTOCOL_VERSION_HEADER, PROTOCOL_VERSION.to_string())
                    .body(Body::from(
                        serde_json::json!({
                            "playerCount": 2,
                            "scenarioId": SCENARIO_FULL_CONQUEST_2P,
                            "customMap": {
                                "mapShape": "open3",
                                "countrysideTileCount": 6,
                                "coreTileCount": 2,
                                "cityTileCount": 1
                            }
                        })
                        .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(ok_resp.status(), StatusCode::CREATED);
        let ok_body: serde_json::Value = serde_json::from_slice(
            &axum::body::to_bytes(ok_resp.into_body(), usize::MAX)
                .await
                .unwrap(),
        )
        .unwrap();
        assert_eq!(
            ok_body["lobby"]["customMap"],
            serde_json::json!({
                "mapShape": "open3",
                "countrysideTileCount": 6,
                "coreTileCount": 2,
                "cityTileCount": 1
            })
        );
    }

    #[tokio::test]
    async fn rampage_variant_propagates_over_http_solo_hotseat_and_room_lobby() {
        use axum::body::Body;
        use axum::http::{Request, StatusCode};
        use mk_types::enums::RampageVariant;
        use tower::ServiceExt;

        // 1. Solo new_game propagates rampage_variant and overrides starting reputation.
        for (input, expected_variant, expected_rep) in [
            (None, RampageVariant::None, 0),
            (Some(RampageVariant::Rampage), RampageVariant::Rampage, -2),
            (Some(RampageVariant::MoreRampage), RampageVariant::MoreRampage, -4),
        ] {
            let solo = create_session_from_new_game(NewGameParams {
                hero: Some(Hero::Arythea),
                seed: Some(42),
                launch_mode: Some(LaunchMode::Solo),
                scenario_id: Some(mk_data::scenarios::SCENARIO_FIRST_RECONNAISSANCE.to_string()),
                rampage_variant: input,
                ..Default::default()
            })
            .unwrap();
            assert_eq!(solo.state.scenario_config.rampage_variant, expected_variant);
            assert_eq!(solo.state.players[0].reputation, expected_rep);
            let client = mk_engine::client_state::to_client_state(
                &solo.state,
                &PlayerId::from(DEFAULT_PLAYER_ID),
            );
            assert_eq!(client.rampage_variant, expected_variant);
        }

        // 2. Training drill rejects non-none rampage_variant.
        assert!(create_session_from_new_game(NewGameParams {
            hero: Some(Hero::Arythea),
            seed: Some(42),
            scenario: Some(mk_env::training_scenario::PRESET_EXPLORATION_TINY.to_string()),
            rampage_variant: Some(RampageVariant::Rampage),
            ..Default::default()
        })
        .is_err());

        // 3. Hotseat Blitz Conquest overrides +2 starting rep down to -4 under MoreRampage.
        let hotseat = create_session_from_new_game(NewGameParams {
            seed: Some(42),
            launch_mode: Some(LaunchMode::Hotseat),
            scenario_id: Some(SCENARIO_BLITZ_CONQUEST_2P.to_string()),
            players: Some(vec![
                NewGamePlayer {
                    player_id: DEFAULT_PLAYER_ID.to_string(),
                    hero: Hero::Arythea,
                    team: None,
                },
                NewGamePlayer {
                    player_id: TEST_PLAYER_1.to_string(),
                    hero: Hero::Tovak,
                    team: None,
                },
            ]),
            rampage_variant: Some(RampageVariant::MoreRampage),
            ..Default::default()
        })
        .unwrap();
        assert_eq!(
            hotseat.state.scenario_config.rampage_variant,
            RampageVariant::MoreRampage
        );
        assert!(hotseat.state.players.iter().all(|p| p.reputation == -4));

        // 4. HTTP POST /games propagates rampageVariant into LobbyState and omits when none.
        let registry = Arc::new(Mutex::new(RoomRegistry::new()));
        let local_sessions = Arc::new(Mutex::new(LocalSessionRegistry::new()));
        let app = build_router(registry.clone(), local_sessions.clone(), None, false);

        let resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/games")
                    .header("content-type", "application/json")
                    .header(PROTOCOL_VERSION_HEADER, PROTOCOL_VERSION.to_string())
                    .body(Body::from(
                        serde_json::json!({
                            "playerCount": 2,
                            "scenarioId": SCENARIO_FULL_CONQUEST_2P,
                            "rampageVariant": "more_rampage"
                        })
                        .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::CREATED);
        let bootstrap: RoomBootstrapResponse = read_json_body(resp).await;
        assert_eq!(bootstrap.lobby.rampage_variant, RampageVariant::MoreRampage);
        let lobby_json = serde_json::to_value(&bootstrap.lobby).unwrap();
        assert_eq!(lobby_json["rampageVariant"], "more_rampage");

        let default_resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/games")
                    .header("content-type", "application/json")
                    .header(PROTOCOL_VERSION_HEADER, PROTOCOL_VERSION.to_string())
                    .body(Body::from(
                        serde_json::json!({
                            "playerCount": 2,
                            "scenarioId": SCENARIO_FULL_CONQUEST_2P
                        })
                        .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(default_resp.status(), StatusCode::CREATED);
        let default_bootstrap: RoomBootstrapResponse = read_json_body(default_resp).await;
        assert_eq!(default_bootstrap.lobby.rampage_variant, RampageVariant::None);
        let default_json = serde_json::to_value(&default_bootstrap.lobby).unwrap();
        assert!(default_json.get("rampageVariant").is_none());

        // 5. Explicit null deserializes cleanly as None on HTTP DTO and WS messages.
        let req_null: CreateGameRequest = serde_json::from_value(serde_json::json!({
            "playerCount": 2,
            "scenarioId": SCENARIO_FULL_CONQUEST_2P,
            "rampageVariant": null
        }))
        .unwrap();
        assert!(req_null.rampage_variant.is_none());
        let new_game_null: ClientMessage = serde_json::from_value(serde_json::json!({
            "type": "new_game",
            "hero": "arythea",
            "rampageVariant": null
        }))
        .unwrap();
        assert!(matches!(
            new_game_null,
            ClientMessage::NewGame {
                rampage_variant: None,
                ..
            }
        ));
        let create_room_null: ClientMessage = serde_json::from_value(serde_json::json!({
            "type": "create_room",
            "playerCount": 2,
            "scenarioId": SCENARIO_FULL_CONQUEST_2P,
            "rampageVariant": null
        }))
        .unwrap();
        assert!(matches!(
            create_room_null,
            ClientMessage::CreateRoom {
                rampage_variant: None,
                ..
            }
        ));

        let null_resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/games")
                    .header("content-type", "application/json")
                    .header(PROTOCOL_VERSION_HEADER, PROTOCOL_VERSION.to_string())
                    .body(Body::from(
                        serde_json::json!({
                            "playerCount": 2,
                            "scenarioId": SCENARIO_FULL_CONQUEST_2P,
                            "rampageVariant": null
                        })
                        .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(null_resp.status(), StatusCode::CREATED);
        let null_body: serde_json::Value = read_json_body(null_resp).await;
        assert!(null_body["lobby"].get("rampageVariant").is_none());

        // 6. Live WS new_game and 2-player WS create_room -> join_game -> select_hero (start_game_if_ready).
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind ephemeral port");
        let addr = listener.local_addr().unwrap();
        let server_task = tokio::spawn(async move {
            let _ = axum::serve(listener, app).await;
        });

        // 6a. WS new_game (solo) propagates rampageVariant: "rampage" and -2 reputation.
        let (mut ws_solo, _) = tokio_tungstenite::connect_async(format!(
            "ws://{addr}/ws?{PROTOCOL_VERSION_QUERY_PARAM}={PROTOCOL_VERSION}"
        ))
        .await
        .expect("connect /ws solo");
        assert_eq!(ws_recv_json(&mut ws_solo).await["type"], "hello");
        ws_send_json(
            &mut ws_solo,
            serde_json::json!({
                "type": "new_game",
                "hero": "arythea",
                "seed": 42,
                "launchMode": "solo",
                "scenarioId": mk_data::scenarios::SCENARIO_FIRST_RECONNAISSANCE,
                "rampageVariant": "rampage"
            }),
        )
        .await;
        let mut saw_solo_rampage = false;
        for _ in 0..5 {
            let msg = ws_recv_json(&mut ws_solo).await;
            if msg["type"] == "state_update" {
                assert_eq!(msg["state"]["rampageVariant"], serde_json::json!("rampage"));
                assert_eq!(msg["state"]["players"][0]["reputation"], serde_json::json!(-2));
                saw_solo_rampage = true;
                break;
            }
        }
        assert!(saw_solo_rampage, "expected solo state_update with rampageVariant: rampage");

        // 6b. WS create_room -> join_game -> select_hero starts online room with more_rampage and -4 rep for both players.
        let (mut ws1, _) = tokio_tungstenite::connect_async(format!(
            "ws://{addr}/ws?{PROTOCOL_VERSION_QUERY_PARAM}={PROTOCOL_VERSION}"
        ))
        .await
        .expect("connect /ws 1");
        assert_eq!(ws_recv_json(&mut ws1).await["type"], "hello");
        ws_send_json(
            &mut ws1,
            serde_json::json!({
                "type": "create_room",
                "playerCount": 2,
                "scenarioId": SCENARIO_BLITZ_CONQUEST_2P,
                "heroId": "arythea",
                "rampageVariant": "more_rampage"
            }),
        )
        .await;
        let joined = ws_recv_json(&mut ws1).await;
        assert_eq!(joined["type"], "session_joined");
        assert_eq!(
            joined["lobby"]["rampageVariant"],
            serde_json::json!("more_rampage")
        );
        let room_id = joined["gameId"].as_str().unwrap().to_string();

        let (mut ws2, _) = tokio_tungstenite::connect_async(format!(
            "ws://{addr}/ws?{PROTOCOL_VERSION_QUERY_PARAM}={PROTOCOL_VERSION}"
        ))
        .await
        .expect("connect /ws 2");
        assert_eq!(ws_recv_json(&mut ws2).await["type"], "hello");
        ws_send_json(
            &mut ws2,
            serde_json::json!({
                "type": "join_game",
                "gameId": room_id
            }),
        )
        .await;
        let _ = ws_recv_json(&mut ws2).await;
        ws_send_json(
            &mut ws2,
            serde_json::json!({
                "type": "select_hero",
                "heroId": "tovak"
            }),
        )
        .await;
        let mut saw_room_rampage = false;
        for _ in 0..5 {
            let msg = ws_recv_json(&mut ws2).await;
            if msg["type"] == "state_update" {
                assert_eq!(
                    msg["state"]["rampageVariant"],
                    serde_json::json!("more_rampage")
                );
                let players = msg["state"]["players"].as_array().unwrap();
                assert_eq!(players.len(), 2);
                assert!(players.iter().all(|p| p["reputation"] == serde_json::json!(-4)));
                saw_room_rampage = true;
                break;
            }
        }
        assert!(
            saw_room_rampage,
            "expected started room state_update with rampageVariant: more_rampage and -4 rep"
        );

        server_task.abort();
    }

    #[tokio::test]
    async fn draft_at_start_propagates_over_http_solo_hotseat_and_room_lobby() {
        use axum::body::Body;
        use axum::http::{Request, StatusCode};
        use tower::ServiceExt;

        // 1. Solo new_game enables initial_aa_draft and defers offers/dice.
        let solo = create_session_from_new_game(NewGameParams {
            hero: Some(Hero::Arythea),
            seed: Some(42),
            launch_mode: Some(LaunchMode::Solo),
            scenario_id: Some(mk_data::scenarios::SCENARIO_FIRST_RECONNAISSANCE.to_string()),
            draft_at_start: Some(true),
            ..Default::default()
        })
        .unwrap();
        assert!(solo.state.scenario_config.draft_at_start);
        assert!(solo.state.initial_aa_draft.is_some());
        assert!(solo.state.offers.advanced_actions.is_empty());
        assert!(solo.state.source.dice.is_empty());

        // 2. Training drill rejects draft_at_start.
        assert!(create_session_from_new_game(NewGameParams {
            hero: Some(Hero::Arythea),
            seed: Some(42),
            scenario: Some(mk_env::training_scenario::PRESET_EXPLORATION_TINY.to_string()),
            draft_at_start: Some(true),
            ..Default::default()
        })
        .is_err());

        // 3. Hotseat enables initial_aa_draft.
        let hotseat = create_session_from_new_game(NewGameParams {
            seed: Some(42),
            launch_mode: Some(LaunchMode::Hotseat),
            scenario_id: Some(SCENARIO_BLITZ_CONQUEST_2P.to_string()),
            players: Some(vec![
                NewGamePlayer {
                    player_id: DEFAULT_PLAYER_ID.to_string(),
                    hero: Hero::Arythea,
                    team: None,
                },
                NewGamePlayer {
                    player_id: TEST_PLAYER_1.to_string(),
                    hero: Hero::Tovak,
                    team: None,
                },
            ]),
            draft_at_start: Some(true),
            ..Default::default()
        })
        .unwrap();
        assert!(hotseat.state.scenario_config.draft_at_start);
        assert!(hotseat.state.initial_aa_draft.is_some());

        // 4. HTTP POST /games propagates draftAtStart into LobbyState and omits when false.
        let registry = Arc::new(Mutex::new(RoomRegistry::new()));
        let local_sessions = Arc::new(Mutex::new(LocalSessionRegistry::new()));
        let app = build_router(registry.clone(), local_sessions.clone(), None, false);

        let resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/games")
                    .header("content-type", "application/json")
                    .header(PROTOCOL_VERSION_HEADER, PROTOCOL_VERSION.to_string())
                    .body(Body::from(
                        serde_json::json!({
                            "playerCount": 2,
                            "scenarioId": SCENARIO_FULL_CONQUEST_2P,
                            "draftAtStart": true
                        })
                        .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::CREATED);
        let body = axum::body::to_bytes(resp.into_body(), usize::MAX)
            .await
            .unwrap();
        let json: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(json["lobby"]["draftAtStart"], serde_json::json!(true));

        let resp_default = app
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/games")
                    .header("content-type", "application/json")
                    .header(PROTOCOL_VERSION_HEADER, PROTOCOL_VERSION.to_string())
                    .body(Body::from(
                        serde_json::json!({
                            "playerCount": 2,
                            "scenarioId": SCENARIO_FULL_CONQUEST_2P
                        })
                        .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp_default.status(), StatusCode::CREATED);
        let default_body = axum::body::to_bytes(resp_default.into_body(), usize::MAX)
            .await
            .unwrap();
        let default_json: serde_json::Value = serde_json::from_slice(&default_body).unwrap();
        assert!(default_json["lobby"].get("draftAtStart").is_none());
    }

    #[test]
    fn solo_drill_session_preserves_interactive_undo() {
        let drill = mk_env::TrainingScenario::ExplorationDrill {
            countryside_count: Some(2),
            core_tile_count: None,
            starting_move_points: None,
            hand_override: None,
            extra_cards: None,
        };
        let mut session = GameSession::new_solo_with_options(
            42,
            Hero::Arythea,
            &drill,
            &[],
            local_sessions::LocalSessionOptions::default(),
        )
        .expect("exploration drill session should initialize");

        let hand_before = session.state.players[0].hand.clone();
        let play_action =
            mk_engine::legal_actions::enumerate_legal_actions_with_undo(
                &session.state,
                0,
                &session.undo_stack,
            )
            .actions
            .into_iter()
            .find(|a| matches!(a, LegalAction::PlayCardSideways { .. }))
            .expect("exploration drill should allow a reversible sideways card play");
        let epoch_before = session.state.action_epoch;
        session.apply_action(&play_action, epoch_before).unwrap();

        assert!(
            session.undo_stack.can_undo(),
            "interactive drill session must keep a snapshot-backed undo stack"
        );
        let actions_after_play = mk_engine::legal_actions::enumerate_legal_actions_with_undo(
            &session.state,
            0,
            &session.undo_stack,
        );
        assert!(
            actions_after_play.actions.contains(&LegalAction::Undo),
            "LegalAction::Undo must be offered after a reversible card play"
        );
        assert!(!session.state.players[0].play_area.is_empty());

        let undo_epoch = session.state.action_epoch;
        session.apply_action(&LegalAction::Undo, undo_epoch).unwrap();
        assert_eq!(session.state.players[0].hand, hand_before);
        assert!(session.state.players[0].play_area.is_empty());
        assert!(!session.undo_stack.can_undo());
    }
}
