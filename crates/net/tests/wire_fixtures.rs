//! The protocol's fixture corpus (`tests/wire/`), which the match server's tests read too
//! (`server/test/wire-fixtures.test.ts`, which checks each message against
//! `server/src/protocol.ts`):
//!
//! - `client.jsonl`: every client message, exactly as this client writes it;
//! - `server.jsonl`: every server message, as the server writes it;
//! - `actions.json`: the action cases both sides must judge alike: what a client may send,
//!   what only the server writes, and what both refuse (every schema limit, at its edge);
//! - `constants.json`: the protocol's numbers, under the server's names.
//!
//! A message or limit added on one side only fails one of the two suites.

use canopy_net::wire::{self, ClientMsg, ServerMsg};
use canopy_sim::Action;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use std::collections::BTreeSet;

fn corpus(file: &str) -> String {
    let path = format!("{}/tests/wire/{file}", env!("CARGO_MANIFEST_DIR"));
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{path}: {e}"))
}

fn lines(file: &str) -> Vec<String> {
    corpus(file)
        .lines()
        .filter(|line| !line.trim().is_empty())
        .map(str::to_string)
        .collect()
}

fn wire_type(text: &str) -> String {
    let value: Value = serde_json::from_str(text).unwrap();
    value["type"].as_str().expect("a type").to_string()
}

/// The wire names of a `type`-tagged enum's variants, as serde lists them when it meets
/// one it does not know: the corpus must hold every message this client knows.
fn variants<T: DeserializeOwned>() -> BTreeSet<String> {
    let error = serde_json::from_str::<T>(r#"{"type":"?"}"#)
        .err()
        .expect("no variant is named ?")
        .to_string();
    let (_, expected) = error.split_once("expected one of ").expect(&error);
    expected
        .split('`')
        .skip(1)
        .step_by(2)
        .map(str::to_string)
        .collect()
}

#[test]
fn client_messages_are_written_exactly_as_the_corpus_shows() {
    let lines = lines("client.jsonl");
    for line in &lines {
        let message: ClientMsg =
            serde_json::from_str(line).unwrap_or_else(|e| panic!("{line}: {e}"));
        assert_eq!(&message.to_json(), line);
    }
    let covered: BTreeSet<String> = lines.iter().map(|l| wire_type(l)).collect();
    assert_eq!(covered, variants::<ClientMsg>(), "every client message");
}

#[test]
fn server_messages_in_the_corpus_are_read_whole() {
    let lines = lines("server.jsonl");
    for line in &lines {
        let message: ServerMsg =
            serde_json::from_str(line).unwrap_or_else(|e| panic!("{line}: {e}"));
        let written: Value = serde_json::from_str(line).unwrap();
        assert_eq!(serde_json::to_value(&message).unwrap(), written, "{line}");
    }
    let covered: BTreeSet<String> = lines.iter().map(|l| wire_type(l)).collect();
    assert_eq!(covered, variants::<ServerMsg>(), "every server message");
}

#[test]
fn action_cases_get_the_server_schemas_verdict() {
    let cases: Value = serde_json::from_str(&corpus("actions.json")).unwrap();
    let list = |key: &str| cases[key].as_array().expect(key).clone();
    for case in list("client").into_iter().chain(list("server")) {
        let action: Action =
            serde_json::from_value(case.clone()).unwrap_or_else(|e| panic!("{case}: {e}"));
        assert_eq!(action.problem(), None, "{case}");
        assert_eq!(
            serde_json::to_value(&action).unwrap(),
            case,
            "written alike"
        );
    }
    for case in list("invalid") {
        let verdict = serde_json::from_value::<Action>(case.clone()).map(|a| a.problem());
        assert!(
            !matches!(verdict, Ok(None)),
            "{case} is refused by the server"
        );
    }
}

#[test]
fn the_protocols_numbers_are_the_servers() {
    let written: Value = serde_json::from_str(&corpus("constants.json")).unwrap();
    let ours = json!({
        "PROTOCOL": wire::PROTOCOL,
        "TICK_MS": wire::TICK_MS,
        "COMMAND_DELAY": wire::COMMAND_DELAY,
        "CHECKSUM_EVERY": wire::CHECKSUM_EVERY,
        "MAX_SPECTATOR_PLACES": wire::SPECTATOR_PLACES,
        "OBSERVER_DELAYS": wire::OBSERVER_DELAYS,
        "PAUSES_PER_MATCH": wire::PAUSES,
        "DROP_AFTER_MS": wire::DROP_AFTER.as_millis() as u64,
        "RESUME_BY_OTHERS_AFTER_MS": wire::RESUME_BY_OTHERS_AFTER.as_millis() as u64,
    });
    assert_eq!(ours, written);
}
