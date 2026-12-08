use schemars::{generate::SchemaSettings, JsonSchema};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use ts_rs::TS;

const EXAMPLE_CARD_ID: &str = "example";
const EXAMPLE_PLAYER_ID: &str = "player_0";
const BASIC_MODE: &str = "basic";
const CARD_PLAYED_EVENT: &str = "cardPlayed";

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, TS)]
enum Action {
    SelectTactic {
        tactic_id: String,
    },
    SubsetConfirm,
    PlayCardPowered {
        hand_index: usize,
        card_id: String,
        mana_color: Option<String>,
    },
}
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, TS)]
#[serde(tag = "type", rename_all = "snake_case")]
enum ClientMessage {
    Action { action: Action, epoch: u64 },
}
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, TS)]
#[serde(tag = "type", rename_all = "camelCase")]
enum Event {
    GameStarted {
        seed: u32,
        hero: String,
    },
    CardPlayed {
        player_id: String,
        card_id: String,
        mode: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        effect_description: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        mana_color: Option<String>,
    },
}
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, TS)]
#[serde(tag = "type", rename_all = "snake_case")]
enum ErrorMessage {
    Error {
        message: String,
        #[serde(skip_serializing_if = "Option::is_none", rename = "errorCode")]
        #[ts(optional)]
        error_code: Option<String>,
    },
}

fn main() {
    let fixture_path = std::env::var("MK_WS_CONTRACT_FIXTURE").expect("set MK_WS_CONTRACT_FIXTURE");
    let output_dir = std::env::var("MK_SPIKE_DIR").expect("set MK_SPIKE_DIR");
    std::fs::create_dir_all(&output_dir).unwrap();
    let fixture: Value = serde_json::from_slice(&std::fs::read(fixture_path).unwrap()).unwrap();
    for key in ["action", "confirm"] {
        let value = &fixture[key];
        let parsed: ClientMessage = serde_json::from_value(value.clone()).unwrap();
        assert_eq!(&serde_json::to_value(parsed).unwrap(), value);
    }
    let event = &fixture["initial"]["events"][0];
    let parsed: Event = serde_json::from_value(event.clone()).unwrap();
    assert_eq!(&serde_json::to_value(parsed).unwrap(), event);
    for key in ["staleError", "plainError"] {
        let value = &fixture[key];
        let parsed: ErrorMessage = serde_json::from_value(value.clone()).unwrap();
        assert_eq!(&serde_json::to_value(parsed).unwrap(), value);
    }
    let powered =
        json!({"PlayCardPowered":{"hand_index":0,"card_id":EXAMPLE_CARD_ID,"mana_color":null}});
    let real: mk_types::legal_action::LegalAction =
        serde_json::from_value(powered.clone()).unwrap();
    assert_eq!(serde_json::to_value(real).unwrap(), powered);
    let mirrored: Action = serde_json::from_value(powered.clone()).unwrap();
    assert_eq!(serde_json::to_value(mirrored).unwrap(), powered);
    let played = json!({"type":CARD_PLAYED_EVENT,"player_id":EXAMPLE_PLAYER_ID,"card_id":EXAMPLE_CARD_ID,"mode":BASIC_MODE});
    let real: mk_types::events::GameEvent = serde_json::from_value(played.clone()).unwrap();
    assert_eq!(serde_json::to_value(real).unwrap(), played);
    let mirrored: Event = serde_json::from_value(played.clone()).unwrap();
    assert_eq!(serde_json::to_value(mirrored).unwrap(), played);
    for (name, schema) in [
        (
            "action",
            serde_json::to_value(
                SchemaSettings::draft07()
                    .for_serialize()
                    .into_generator()
                    .into_root_schema_for::<ClientMessage>(),
            )
            .unwrap(),
        ),
        (
            "event",
            serde_json::to_value(
                SchemaSettings::draft07()
                    .for_serialize()
                    .into_generator()
                    .into_root_schema_for::<Event>(),
            )
            .unwrap(),
        ),
        (
            "error",
            serde_json::to_value(
                SchemaSettings::draft07()
                    .for_serialize()
                    .into_generator()
                    .into_root_schema_for::<ErrorMessage>(),
            )
            .unwrap(),
        ),
    ] {
        std::fs::write(
            format!("{output_dir}/{name}.schema.json"),
            serde_json::to_string_pretty(&schema).unwrap(),
        )
        .unwrap();
    }
    std::fs::write(
        format!("{output_dir}/types.ts"),
        format!(
            "{}\n{}\n{}\n{}\n",
            Action::decl(&ts_rs::Config::default().with_large_int("number")),
            ClientMessage::decl(&ts_rs::Config::default().with_large_int("number")),
            Event::decl(&ts_rs::Config::default().with_large_int("number")),
            ErrorMessage::decl(&ts_rs::Config::default().with_large_int("number"))
        ),
    )
    .unwrap();
    std::fs::write(format!("{output_dir}/cases.json"), serde_json::to_string_pretty(&json!({"action":fixture["action"],"confirm":fixture["confirm"],"event":event,"staleError":fixture["staleError"],"plainError":fixture["plainError"],"powered":powered,"played":played})).unwrap()).unwrap();
}
