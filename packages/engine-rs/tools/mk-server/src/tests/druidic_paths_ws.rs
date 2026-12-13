use super::{
    build_router, ws_recv_json, ws_recv_state_update, ws_send_json, LocalSessionRegistry,
    RoomRegistry,
};
use mk_data::cards::CARD_BRAEVALAR_DRUIDIC_PATHS;
use mk_data::tactics::TACTIC_EARLY_BIRD;
use mk_engine::client_state::PENDING_PHASE_HEX_COST_REDUCTION;
use mk_server::protocol::{PROTOCOL_VERSION, PROTOCOL_VERSION_QUERY_PARAM};
use mk_types::enums::{Hero, RoundPhase, Terrain};
use mk_types::hex::HexCoord;
use mk_types::ids::TacticId;
use mk_types::legal_action::LegalAction;
use mk_types::scoring::ExpansionId;
use serde_json::{json, Value};
use std::sync::Arc;
use tokio::net::TcpListener;
use tokio::sync::Mutex;
use tokio_tungstenite::connect_async;

const KIND_TERRAIN_COST_REDUCTION: &str = "terrain_cost_reduction";
/// Verified deterministic seed where Braevalar's starting 5-card hand contains Druidic Paths.
const VERIFIED_DRUIDIC_PATHS_SEED: u32 = 6;
const STARTING_PORTAL: HexCoord = HexCoord::new(0, 0);
/// Starting Tile A NE hex (`(1, -1)`) is Forest (Day move cost 3), adjacent to Portal `(0, 0)`.
const STARTING_NE_FOREST: HexCoord = HexCoord::new(1, -1);

#[tokio::test]
async fn druidic_paths_full_stack_websocket_roundtrip() {
    let registry = Arc::new(Mutex::new(RoomRegistry::new()));
    let local_sessions = Arc::new(Mutex::new(LocalSessionRegistry::new()));
    let app = build_router(registry, local_sessions, None);
    let listener = TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind ephemeral port");
    let addr = listener.local_addr().unwrap();
    let server_task = tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });

    let url = format!("ws://{addr}/ws?{PROTOCOL_VERSION_QUERY_PARAM}={PROTOCOL_VERSION}");
    let (mut ws, _) = connect_async(&url).await.expect("connect /ws");
    assert_eq!(ws_recv_json(&mut ws).await["type"], "hello");

    // 1. Start a real Braevalar (Shades of Tezla) solo game with verified seed.
    ws_send_json(
        &mut ws,
        json!({
            "type": "new_game",
            "hero": Hero::Braevalar,
            "enabledExpansions": [ExpansionId::ShadesOfTezla],
            "seed": VERIFIED_DRUIDIC_PATHS_SEED
        }),
    )
    .await;
    let snap_init = ws_recv_state_update(&mut ws).await;
    let epoch_init = snap_init["epoch"].as_u64().unwrap();
    assert_eq!(
        snap_init["state"]["roundPhase"],
        json!(RoundPhase::TacticsSelection)
    );
    assert_eq!(
        snap_init["state"]["players"][0]["hero"],
        json!(Hero::Braevalar)
    );
    assert_eq!(
        snap_init["state"]["players"][0]["position"],
        json!(STARTING_PORTAL)
    );
    assert_eq!(
        snap_init["state"]["map"]["hexes"][STARTING_NE_FOREST.key()]["terrain"],
        json!(Terrain::Forest)
    );
    assert!(
        snap_init["state"]["players"][0]["hand"]
            .as_array()
            .expect("hand must be an array")
            .iter()
            .any(|card| card.as_str() == Some(CARD_BRAEVALAR_DRUIDIC_PATHS)),
        "verified seed {VERIFIED_DRUIDIC_PATHS_SEED} must deal Druidic Paths into Braevalar's opening hand"
    );

    // 2. Select Early Bird tactic so Braevalar acts first in Round 1 Day.
    let select_tactic = LegalAction::SelectTactic {
        tactic_id: TacticId::from(TACTIC_EARLY_BIRD),
    };
    ws_send_json(
        &mut ws,
        json!({
            "type": "action",
            "epoch": epoch_init,
            "action": select_tactic
        }),
    )
    .await;
    let snap_tactic = ws_recv_state_update(&mut ws).await;
    let epoch_tactic = snap_tactic["epoch"].as_u64().unwrap();
    assert!(epoch_tactic > epoch_init);
    assert_eq!(
        snap_tactic["state"]["roundPhase"],
        json!(RoundPhase::PlayerTurns)
    );
    assert_eq!(snap_tactic["state"]["players"][0]["movePoints"], 0);
    assert!(snap_tactic["state"]["players"][0]["pending"].is_null());

    // 3. Play Druidic Paths basic from Braevalar's real opening hand.
    let play_druidic: Value = snap_tactic["legal_actions"]
        .as_array()
        .expect("legal_actions must be an array")
        .iter()
        .find(|action| {
            action
                .get("PlayCardBasic")
                .and_then(|v| v.get("card_id"))
                .and_then(Value::as_str)
                == Some(CARD_BRAEVALAR_DRUIDIC_PATHS)
        })
        .cloned()
        .expect("Druidic Paths PlayCardBasic must be legal in opening hand");

    ws_send_json(
        &mut ws,
        json!({
            "type": "action",
            "epoch": epoch_tactic,
            "action": play_druidic
        }),
    )
    .await;
    let snap_pending = ws_recv_state_update(&mut ws).await;
    let epoch_pending = snap_pending["epoch"].as_u64().unwrap();
    assert!(epoch_pending > epoch_tactic);
    assert_eq!(snap_pending["state"]["players"][0]["movePoints"], 2);
    assert_eq!(
        snap_pending["state"]["players"][0]["pending"]["kind"],
        KIND_TERRAIN_COST_REDUCTION
    );
    assert_eq!(
        snap_pending["state"]["players"][0]["pending"]["phase"],
        PENDING_PHASE_HEX_COST_REDUCTION
    );

    let resolve_hex = serde_json::to_value(LegalAction::ResolveHexCostReduction {
        coordinate: STARTING_NE_FOREST,
    })
    .unwrap();
    let pending_actions = snap_pending["legal_actions"]
        .as_array()
        .expect("legal_actions must be an array");
    assert!(
        pending_actions.contains(&resolve_hex),
        "ResolveHexCostReduction for NE Forest must be offered while pending"
    );
    assert!(
        !pending_actions
            .iter()
            .any(|action| action.get("Move").is_some()),
        "Move must not be offered while TerrainCostReduction is pending"
    );

    // 4. Resolve Hex cost reduction on adjacent NE Forest (Day cost 3 -> 2).
    ws_send_json(
        &mut ws,
        json!({
            "type": "action",
            "epoch": epoch_pending,
            "action": resolve_hex
        }),
    )
    .await;
    let snap_resolved = ws_recv_state_update(&mut ws).await;
    let epoch_resolved = snap_resolved["epoch"].as_u64().unwrap();
    assert!(epoch_resolved > epoch_pending);
    assert!(snap_resolved["state"]["players"][0]["pending"].is_null());

    let move_to_forest = serde_json::to_value(LegalAction::Move {
        target: STARTING_NE_FOREST,
        cost: 2,
    })
    .unwrap();
    let resolved_actions = snap_resolved["legal_actions"]
        .as_array()
        .expect("legal_actions must be an array");
    assert!(
        resolved_actions.contains(&move_to_forest),
        "Move onto NE Forest at reduced cost 2 must be legal after resolving hex reduction"
    );

    // 5. Move onto the reduced-cost NE Forest hex.
    ws_send_json(
        &mut ws,
        json!({
            "type": "action",
            "epoch": epoch_resolved,
            "action": move_to_forest
        }),
    )
    .await;
    let snap_moved = ws_recv_state_update(&mut ws).await;
    let epoch_moved = snap_moved["epoch"].as_u64().unwrap();
    assert!(epoch_moved > epoch_resolved);
    assert!(snap_moved["state"]["players"][0]["pending"].is_null());
    assert_eq!(
        snap_moved["state"]["players"][0]["position"],
        json!(STARTING_NE_FOREST)
    );
    assert_eq!(snap_moved["state"]["players"][0]["movePoints"], 0);

    let dummy_deck_before_end = snap_moved["state"]["dummyPlayer"]["deckCount"]
        .as_u64()
        .expect("solo game must include dummyPlayer.deckCount");
    let end_turn = serde_json::to_value(LegalAction::EndTurn).unwrap();
    assert!(
        snap_moved["legal_actions"]
            .as_array()
            .expect("legal_actions must be an array")
            .contains(&end_turn),
        "EndTurn must be legal after playing Druidic Paths and moving"
    );

    // 6. End turn and confirm epoch monotonicity, cleared pending, and persisted position.
    ws_send_json(
        &mut ws,
        json!({
            "type": "action",
            "epoch": epoch_moved,
            "action": end_turn
        }),
    )
    .await;
    let snap_ended = ws_recv_state_update(&mut ws).await;
    let epoch_ended = snap_ended["epoch"].as_u64().unwrap();
    assert!(epoch_ended > epoch_moved);
    assert!(snap_ended["state"]["players"][0]["pending"].is_null());
    assert_eq!(
        snap_ended["state"]["players"][0]["position"],
        json!(STARTING_NE_FOREST)
    );
    assert_eq!(snap_ended["state"]["players"][0]["movePoints"], 0);
    assert_eq!(snap_ended["state"]["players"][0]["discardCount"], 1);
    assert_eq!(
        snap_ended["state"]["roundPhase"],
        json!(RoundPhase::PlayerTurns)
    );
    assert!(
        snap_ended["state"]["dummyPlayer"]["deckCount"]
            .as_u64()
            .unwrap()
            < dummy_deck_before_end,
        "dummy player must advance during solo EndTurn"
    );

    server_task.abort();
}
