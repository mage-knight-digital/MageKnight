use super::{
    build_router, ws_recv_json, ws_send_json, LocalSessionRegistry, RoomRegistry, ERR_STALE_EPOCH,
};
use serde_json::{json, Value};
use std::sync::Arc;
use tokio::{net::TcpListener, sync::Mutex};
use tokio_tungstenite::connect_async;

const FIXTURE_PATH_ENV: &str = "MK_WS_CONTRACT_FIXTURE";
const FIXTURE_ROOM_ID: &str = "FIXTURE";
const FIXTURE_SESSION_ID: &str = "fixture-session";
const FIXTURE_SESSION_TOKEN: &str = "fixture-token";
const MSG_STATE_UPDATE: &str = "state_update";
const TACTIC_RETHINK: &str = "rethink";
const SUBSET_CONFIRM: &str = "SubsetConfirm";

fn replace_generated_id(value: &mut Value, replacement: &str) {
    assert!(value.as_str().is_some_and(|id| !id.is_empty()));
    *value = json!(replacement);
}

#[tokio::test]
async fn websocket_contract_fixture() {
    let app = build_router(
        Arc::new(Mutex::new(RoomRegistry::new())),
        Arc::new(Mutex::new(LocalSessionRegistry::new())),
        None,
    );
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("ws://{}/ws", listener.local_addr().unwrap());
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });

    let (mut solo, _) = connect_async(&url).await.unwrap();
    ws_send_json(
        &mut solo,
        json!({ "type": "new_game", "hero": "arythea", "seed": 42 }),
    )
    .await;
    let mut local_session = ws_recv_json(&mut solo).await;
    assert_eq!(local_session["type"], "local_session_created");
    replace_generated_id(&mut local_session["sessionId"], FIXTURE_SESSION_ID);
    replace_generated_id(&mut local_session["sessionToken"], FIXTURE_SESSION_TOKEN);

    let initial = ws_recv_json(&mut solo).await;
    assert_eq!(initial["type"], MSG_STATE_UPDATE);
    let select_rethink = json!({ "SelectTactic": { "tactic_id": TACTIC_RETHINK } });
    let select_tactic = initial["legal_actions"]
        .as_array()
        .unwrap()
        .iter()
        .find(|action| **action == select_rethink)
        .expect("initial snapshot must offer Rethink");
    let action_frame =
        json!({ "type": "action", "epoch": initial["epoch"], "action": select_tactic });
    ws_send_json(&mut solo, action_frame.clone()).await;
    let pending = ws_recv_json(&mut solo).await;
    assert_eq!(pending["type"], MSG_STATE_UPDATE);
    assert_eq!(
        pending["epoch"].as_u64().unwrap(),
        initial["epoch"].as_u64().unwrap() + 1
    );
    assert_eq!(
        pending["state"]["players"][0]["pending"]["kind"],
        TACTIC_RETHINK
    );

    ws_send_json(&mut solo, action_frame.clone()).await;
    let stale_error = ws_recv_json(&mut solo).await;
    assert_eq!(stale_error["errorCode"], ERR_STALE_EPOCH);

    let confirm = pending["legal_actions"]
        .as_array()
        .unwrap()
        .iter()
        .find(|action| action.as_str() == Some(SUBSET_CONFIRM))
        .expect("Rethink must offer a confirm action");
    let confirm_frame = json!({ "type": "action", "epoch": pending["epoch"], "action": confirm });
    ws_send_json(&mut solo, confirm_frame.clone()).await;
    let resolved = ws_recv_json(&mut solo).await;
    assert_eq!(resolved["type"], MSG_STATE_UPDATE);
    assert!(resolved["state"]["players"][0]["pending"].is_null());

    ws_send_json(&mut solo, json!({ "type": "ping" })).await;
    let pong = ws_recv_json(&mut solo).await;
    assert_eq!(pong["type"], "pong");

    let (mut online, _) = connect_async(&url).await.unwrap();
    ws_send_json(
        &mut online,
        json!({ "type": "create_room", "playerCount": 2, "seed": 42 }),
    )
    .await;
    let mut joined = ws_recv_json(&mut online).await;
    let mut lobby_update = ws_recv_json(&mut online).await;
    assert_eq!(joined["type"], "session_joined");
    assert_eq!(lobby_update["type"], "lobby_update");
    assert_eq!(joined["gameId"], joined["lobby"]["gameId"]);
    assert_eq!(joined["lobby"], lobby_update["lobby"]);
    replace_generated_id(&mut joined["gameId"], FIXTURE_ROOM_ID);
    replace_generated_id(&mut joined["sessionToken"], FIXTURE_SESSION_TOKEN);
    replace_generated_id(&mut joined["lobby"]["gameId"], FIXTURE_ROOM_ID);
    replace_generated_id(&mut lobby_update["lobby"]["gameId"], FIXTURE_ROOM_ID);

    let (mut idle, _) = connect_async(&url).await.unwrap();
    ws_send_json(&mut idle, action_frame.clone()).await;
    let plain_error = ws_recv_json(&mut idle).await;
    assert_eq!(plain_error["type"], "error");
    assert!(plain_error.get("errorCode").is_none());
    server.abort();

    if let Some(path) = std::env::var_os(FIXTURE_PATH_ENV) {
        let fixture = json!({
            "localSession": local_session,
            "initial": initial,
            "action": action_frame,
            "staleError": stale_error,
            "pending": pending,
            "confirm": confirm_frame,
            "resolved": resolved,
            "pong": pong,
            "joined": joined,
            "lobbyUpdate": lobby_update,
            "plainError": plain_error
        });
        std::fs::write(path, fixture.to_string()).expect("write Rust WebSocket fixture");
    }
}
