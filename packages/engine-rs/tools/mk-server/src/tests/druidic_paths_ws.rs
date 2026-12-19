use super::{
    build_router, ws_recv_json, ws_recv_state_update, ws_send_json, LocalSessionRegistry,
    RoomRegistry,
};
use mk_data::cards::CARD_BRAEVALAR_DRUIDIC_PATHS;
use mk_data::tactics::TACTIC_EARLY_BIRD;
use mk_engine::client_state::PENDING_PHASE_HEX_COST_REDUCTION;
use mk_server::protocol::{PROTOCOL_VERSION, PROTOCOL_VERSION_QUERY_PARAM};
use mk_types::client_state::ClientGameState;
use mk_types::enums::{Hero, RoundPhase, Terrain};
use mk_types::hex::HexCoord;
use mk_types::ids::TacticId;
use mk_types::legal_action::LegalAction;
use mk_types::scoring::ExpansionId;
use serde_json::{Map, Value};
use std::sync::Arc;
use tokio::net::TcpListener;
use tokio::sync::Mutex;
use tokio_tungstenite::connect_async;

const MSG_HELLO: &str = "hello";
const MSG_NEW_GAME: &str = "new_game";
const MSG_ACTION: &str = "action";

const FIELD_TYPE: &str = "type";
const FIELD_EPOCH: &str = "epoch";
const FIELD_STATE: &str = "state";
const FIELD_LEGAL_ACTIONS: &str = "legal_actions";
const FIELD_HERO: &str = "hero";
const FIELD_ENABLED_EXPANSIONS: &str = "enabledExpansions";
const FIELD_SEED: &str = "seed";
const FIELD_ACTION: &str = "action";
const FIELD_PLAYERS: &str = "players";
const FIELD_PENDING: &str = "pending";
const FIELD_KIND: &str = "kind";
const FIELD_PHASE: &str = "phase";

const KIND_TERRAIN_COST_REDUCTION: &str = "terrain_cost_reduction";
/// Verified deterministic seed where Braevalar's starting 5-card hand contains Druidic Paths.
const VERIFIED_DRUIDIC_PATHS_SEED: u32 = 6;
const STARTING_PORTAL: HexCoord = HexCoord::new(0, 0);
/// Starting Tile A NE hex (`(1, -1)`) is Forest (Day move cost 3), adjacent to Portal `(0, 0)`.
const STARTING_NE_FOREST: HexCoord = HexCoord::new(1, -1);

fn parse_state_update(frame: &Value) -> (u64, ClientGameState, Vec<LegalAction>) {
    let epoch = frame[FIELD_EPOCH]
        .as_u64()
        .expect("state_update frame must contain numeric epoch");
    let state: ClientGameState = serde_json::from_value(frame[FIELD_STATE].clone())
        .expect("state_update.state must deserialize as ClientGameState");
    let legal_actions: Vec<LegalAction> =
        serde_json::from_value(frame[FIELD_LEGAL_ACTIONS].clone())
            .expect("state_update.legal_actions must deserialize as Vec<LegalAction>");
    (epoch, state, legal_actions)
}

fn new_game_payload(hero: Hero, expansions: &[ExpansionId], seed: u32) -> Value {
    let mut map = Map::new();
    map.insert(FIELD_TYPE.to_string(), Value::String(MSG_NEW_GAME.to_string()));
    map.insert(
        FIELD_HERO.to_string(),
        serde_json::to_value(hero).expect("Hero must serialize"),
    );
    map.insert(
        FIELD_ENABLED_EXPANSIONS.to_string(),
        serde_json::to_value(expansions).expect("expansions must serialize"),
    );
    map.insert(FIELD_SEED.to_string(), Value::from(seed));
    Value::Object(map)
}

fn action_payload(epoch: u64, action: &LegalAction) -> Value {
    let mut map = Map::new();
    map.insert(FIELD_TYPE.to_string(), Value::String(MSG_ACTION.to_string()));
    map.insert(FIELD_EPOCH.to_string(), Value::from(epoch));
    map.insert(
        FIELD_ACTION.to_string(),
        serde_json::to_value(action).expect("LegalAction must serialize"),
    );
    Value::Object(map)
}

#[tokio::test]
async fn druidic_paths_full_stack_websocket_roundtrip() {
    let registry = Arc::new(Mutex::new(RoomRegistry::new()));
    let local_sessions = Arc::new(Mutex::new(LocalSessionRegistry::new()));
    let app = build_router(registry, local_sessions, None, false);
    let listener = TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind ephemeral port");
    let addr = listener.local_addr().unwrap();
    let server_task = tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });

    let url = format!("ws://{addr}/ws?{PROTOCOL_VERSION_QUERY_PARAM}={PROTOCOL_VERSION}");
    let (mut ws, _) = connect_async(&url).await.expect("connect /ws");
    assert_eq!(ws_recv_json(&mut ws).await[FIELD_TYPE], MSG_HELLO);

    // 1. Start a real Braevalar (Shades of Tezla) solo game with verified seed.
    ws_send_json(
        &mut ws,
        new_game_payload(
            Hero::Braevalar,
            &[ExpansionId::ShadesOfTezla],
            VERIFIED_DRUIDIC_PATHS_SEED,
        ),
    )
    .await;
    let snap_init = ws_recv_state_update(&mut ws).await;
    let (epoch_init, state_init, _) = parse_state_update(&snap_init);
    assert_eq!(state_init.round_phase, RoundPhase::TacticsSelection);
    assert_eq!(state_init.players[0].hero, Hero::Braevalar);
    assert_eq!(state_init.players[0].position, Some(STARTING_PORTAL));
    assert_eq!(
        state_init
            .map
            .hexes
            .get(&STARTING_NE_FOREST.key())
            .expect("NE Forest hex must exist on starting tile")
            .terrain,
        Terrain::Forest
    );
    assert!(
        state_init.players[0]
            .hand
            .iter()
            .any(|card| card.as_str() == CARD_BRAEVALAR_DRUIDIC_PATHS),
        "verified seed {VERIFIED_DRUIDIC_PATHS_SEED} must deal Druidic Paths into Braevalar's opening hand"
    );

    // 2. Select Early Bird tactic so Braevalar acts first in Round 1 Day.
    let select_tactic = LegalAction::SelectTactic {
        tactic_id: TacticId::from(TACTIC_EARLY_BIRD),
    };
    ws_send_json(&mut ws, action_payload(epoch_init, &select_tactic)).await;
    let snap_tactic = ws_recv_state_update(&mut ws).await;
    let (epoch_tactic, state_tactic, actions_tactic) = parse_state_update(&snap_tactic);
    assert!(epoch_tactic > epoch_init);
    assert_eq!(state_tactic.round_phase, RoundPhase::PlayerTurns);
    assert_eq!(state_tactic.players[0].move_points, 0);
    assert!(state_tactic.players[0].pending.is_none());
    assert!(snap_tactic[FIELD_STATE][FIELD_PLAYERS][0][FIELD_PENDING].is_null());

    // 3. Play Druidic Paths basic from Braevalar's real opening hand.
    let play_druidic = actions_tactic
        .into_iter()
        .find(|action| {
            matches!(
                action,
                LegalAction::PlayCardBasic { card_id, .. }
                    if card_id.as_str() == CARD_BRAEVALAR_DRUIDIC_PATHS
            )
        })
        .expect("Druidic Paths PlayCardBasic must be legal in opening hand");

    ws_send_json(&mut ws, action_payload(epoch_tactic, &play_druidic)).await;
    let snap_pending = ws_recv_state_update(&mut ws).await;
    let (epoch_pending, state_pending, pending_actions) = parse_state_update(&snap_pending);
    assert!(epoch_pending > epoch_tactic);
    assert_eq!(state_pending.players[0].move_points, 2);

    let pending_info = state_pending.players[0]
        .pending
        .as_ref()
        .expect("playing Druidic Paths basic must set TerrainCostReduction pending");
    assert_eq!(pending_info.kind, KIND_TERRAIN_COST_REDUCTION);
    assert_eq!(
        pending_info.phase.as_deref(),
        Some(PENDING_PHASE_HEX_COST_REDUCTION)
    );
    // Also pin wire JSON shape of `pending.kind` and `pending.phase`.
    assert_eq!(
        snap_pending[FIELD_STATE][FIELD_PLAYERS][0][FIELD_PENDING][FIELD_KIND],
        KIND_TERRAIN_COST_REDUCTION
    );
    assert_eq!(
        snap_pending[FIELD_STATE][FIELD_PLAYERS][0][FIELD_PENDING][FIELD_PHASE],
        PENDING_PHASE_HEX_COST_REDUCTION
    );

    let resolve_hex = LegalAction::ResolveHexCostReduction {
        coordinate: STARTING_NE_FOREST,
    };
    assert!(
        pending_actions.contains(&resolve_hex),
        "ResolveHexCostReduction for NE Forest must be offered while pending"
    );
    assert!(
        !pending_actions
            .iter()
            .any(|action| matches!(action, LegalAction::Move { .. })),
        "Move must not be offered while TerrainCostReduction is pending"
    );

    // 4. Resolve Hex cost reduction on adjacent NE Forest (Day cost 3 -> 2).
    ws_send_json(&mut ws, action_payload(epoch_pending, &resolve_hex)).await;
    let snap_resolved = ws_recv_state_update(&mut ws).await;
    let (epoch_resolved, state_resolved, resolved_actions) = parse_state_update(&snap_resolved);
    assert!(epoch_resolved > epoch_pending);
    assert!(state_resolved.players[0].pending.is_none());
    assert!(snap_resolved[FIELD_STATE][FIELD_PLAYERS][0][FIELD_PENDING].is_null());

    let move_to_forest = LegalAction::Move {
        target: STARTING_NE_FOREST,
        cost: 2,
    };
    assert!(
        resolved_actions.contains(&move_to_forest),
        "Move onto NE Forest at reduced cost 2 must be legal after resolving hex reduction"
    );

    // 5. Move onto the reduced-cost NE Forest hex.
    ws_send_json(&mut ws, action_payload(epoch_resolved, &move_to_forest)).await;
    let snap_moved = ws_recv_state_update(&mut ws).await;
    let (epoch_moved, state_moved, moved_actions) = parse_state_update(&snap_moved);
    assert!(epoch_moved > epoch_resolved);
    assert!(state_moved.players[0].pending.is_none());
    assert!(snap_moved[FIELD_STATE][FIELD_PLAYERS][0][FIELD_PENDING].is_null());
    assert_eq!(state_moved.players[0].position, Some(STARTING_NE_FOREST));
    assert_eq!(state_moved.players[0].move_points, 0);

    let dummy_deck_before_end = state_moved
        .dummy_player
        .as_ref()
        .expect("solo game must include dummy_player")
        .deck_count;
    assert!(
        moved_actions.contains(&LegalAction::EndTurn),
        "EndTurn must be legal after playing Druidic Paths and moving"
    );

    // 6. End turn and confirm epoch monotonicity, cleared pending, and persisted position.
    ws_send_json(&mut ws, action_payload(epoch_moved, &LegalAction::EndTurn)).await;
    let snap_ended = ws_recv_state_update(&mut ws).await;
    let (epoch_ended, state_ended, _) = parse_state_update(&snap_ended);
    assert!(epoch_ended > epoch_moved);
    assert!(state_ended.players[0].pending.is_none());
    assert!(snap_ended[FIELD_STATE][FIELD_PLAYERS][0][FIELD_PENDING].is_null());
    assert_eq!(state_ended.players[0].position, Some(STARTING_NE_FOREST));
    assert_eq!(state_ended.players[0].move_points, 0);
    assert_eq!(state_ended.players[0].discard_count, 1);
    assert_eq!(state_ended.round_phase, RoundPhase::PlayerTurns);
    assert!(
        state_ended
            .dummy_player
            .as_ref()
            .expect("solo game must include dummy_player")
            .deck_count
            < dummy_deck_before_end,
        "dummy player must advance during solo EndTurn"
    );

    server_task.abort();
}
