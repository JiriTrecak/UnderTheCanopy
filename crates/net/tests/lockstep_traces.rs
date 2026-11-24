//! The Rust lockstep halves against their TypeScript counterparts on the same long random
//! operation sequences: every message must be byte-identical.
//!
//! - The mailbox (single-player's in-process server) against the match server's own `Room`
//!   (`server/src/room.ts`). Skipped without node or the server's `node_modules`.
//! - The outbox against the old client's `Lockstep`. Skipped without the old repository
//!   beside this one.

mod fixture;

use canopy_net::lockstep::Outbox;
use canopy_net::mailbox::Mailbox;
use canopy_net::wire::{Bundle, ServerMsg};
use canopy_sim::Action;
use serde_json::{Value, json};
use std::path::Path;
use std::process::Command;

/// A small deterministic generator (xorshift32).
struct Dice(u32);

impl Dice {
    fn next(&mut self) -> u32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        self.0
    }

    fn below(&mut self, n: u32) -> u32 {
        self.next() % n
    }

    /// `base + [-down, up]`, never negative.
    fn around(&mut self, base: u32, down: u32, up: u32) -> u32 {
        (base + self.below(down + up + 1)).saturating_sub(down)
    }
}

/// An action as the JSON text this client writes (JSON key order is the sender's own; the
/// old client's call sites each have theirs, and nothing downstream depends on it).
fn text(action: Value) -> Value {
    let action: Action = serde_json::from_value(action).unwrap();
    Value::String(serde_json::to_string(&action).unwrap())
}

fn action(dice: &mut Dice) -> Value {
    text(match dice.below(10) {
        0 => json!({"type": "noop"}),
        1 => json!({"type": "stop", "actors": []}),
        2 => {
            json!({"type": "move", "actors": [1 + dice.below(30), 40], "destination": {"x": dice.below(2048), "y": 5}, "attackMove": true})
        }
        _ => json!({"type": "stop", "actors": [1 + dice.below(50)]}),
    })
}

fn outbox_ops(dice: &mut Dice) -> Vec<Value> {
    let mut ops = Vec::new();
    let mut through = 0;
    for step in 0..600 {
        if step == 300 {
            // More than one turn's worth at once.
            for _ in 0..70 {
                ops.push(
                    json!({"op": "send", "action": text(json!({"type": "stop", "actors": [7]}))}),
                );
            }
        }
        if dice.below(10) < 4 {
            let mut a = action(dice);
            if a == text(json!({"type": "stop", "actors": []})) {
                a = text(json!({"type": "stop", "actors": [3]}));
            }
            ops.push(json!({"op": "send", "action": a}));
        } else {
            through = dice.around(through, 3, 5);
            let bundle_tick = if dice.below(2) == 0 {
                through + 1
            } else {
                dice.around(through, 2, 2)
            };
            ops.push(json!({"op": "confirm", "through": through, "bundleTick": bundle_tick}));
        }
    }
    ops
}

fn mailbox_ops(dice: &mut Dice, players: &[u8], delay: u32) -> Vec<Value> {
    let mut ops = Vec::new();
    let mut through = vec![0u32; players.len()];
    for _ in 0..900 {
        let i = dice.below(players.len() as u32) as usize;
        let t = if dice.below(40) == 0 {
            5000
        } else {
            dice.around(through[i], 2, 4)
        };
        through[i] = through[i].max(t.min(4000));
        let bundles: Vec<Value> = (0..dice.below(3))
            .map(|_| {
                let actions: Vec<Value> = (0..dice.below(3))
                    .map(|_| action(dice))
                    .filter(|a| *a != text(json!({"type": "noop"})))
                    .collect();
                json!({"tick": dice.around(t, 3, delay + 2), "actions": actions})
            })
            .collect();
        ops.push(json!({"player": players[i], "through": t, "bundles": bundles}));
    }
    ops
}

fn rust_outbox(ops: &[Value]) -> Vec<String> {
    let mut outbox = Outbox::default();
    let mut out = Vec::new();
    for op in ops {
        if op["op"] == "send" {
            outbox.send(serde_json::from_str(op["action"].as_str().unwrap()).unwrap());
        } else {
            let through = op["through"].as_u64().unwrap() as u32;
            let tick = op["bundleTick"].as_u64().unwrap() as u32;
            out.extend(outbox.confirm(through, tick).map(|m| m.to_json()));
        }
    }
    out
}

fn rust_mailbox(players: &[u8], delay: u32, ops: &[Value]) -> Vec<String> {
    let mut mailbox = Mailbox::new(players.iter().copied(), delay);
    let mut out = Vec::new();
    for op in ops {
        let player = op["player"].as_u64().unwrap() as u8;
        let bundles: Vec<Bundle> = op["bundles"]
            .as_array()
            .unwrap()
            .iter()
            .map(|b| Bundle {
                tick: b["tick"].as_u64().unwrap() as u32,
                actions: b["actions"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|a| serde_json::from_str::<Action>(a.as_str().unwrap()).unwrap())
                    .collect(),
            })
            .collect();
        let commits = mailbox.confirm(player, op["through"].as_u64().unwrap() as u32, &bundles);
        out.extend(commits.into_iter().map(|c| {
            serde_json::to_string(&ServerMsg::Commit {
                tick: c.tick,
                slots: c.slots,
            })
            .unwrap()
        }));
    }
    out
}

/// The messages the TypeScript `half` of `trace.mts` sends for `trace`, run from `folder`
/// (where its dependencies are); `None` without node.
fn typescript(half: &str, folder: &Path, trace: Value) -> Option<Vec<String>> {
    let file = std::env::temp_dir().join(format!(
        "canopy-net-{half}-trace-{}.json",
        std::process::id()
    ));
    std::fs::write(&file, trace.to_string()).unwrap();
    let script = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/ts/trace.mts");
    let output = Command::new("node")
        .args(["--import", "tsx", script, half])
        .arg(folder)
        .arg(&file)
        .current_dir(folder)
        .output();
    let _ = std::fs::remove_file(&file);
    let Ok(output) = output else {
        eprintln!("skipped: node is not available");
        return None;
    };
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let text = String::from_utf8(output.stdout).unwrap();
    Some(text.lines().map(str::to_string).collect())
}

fn assert_same(rust: &[String], typescript: &[String], what: &str) {
    assert!(rust.len() > 100, "a long trace");
    assert_eq!(rust.len(), typescript.len(), "{what} count");
    for (i, (r, t)) in rust.iter().zip(typescript).enumerate() {
        assert_eq!(r, t, "{what} {i}");
    }
}

#[test]
fn the_mailbox_commits_what_the_match_server_commits() {
    let folder = fixture::server_folder();
    if !fixture::tsx(&folder).is_file() {
        eprintln!("skipped: run `npm ci` in server/ to compare with the match server");
        return;
    }
    let players = [2u8, 0, 1];
    let delay = 3;
    let ops = mailbox_ops(&mut Dice(0x5eed_1234), &players, delay);
    let trace = json!({"players": players, "delay": delay, "ops": ops});
    let Some(server) = typescript("mailbox", &folder, trace) else {
        return;
    };
    let rust = rust_mailbox(&players, delay, &ops);
    assert!(rust.iter().any(|c| c.contains("\"move\"")));
    assert_same(&rust, &server, "commit");
}

#[test]
fn the_outbox_sends_what_the_old_client_sends() {
    let Some(repository) = fixture::old_repository() else {
        eprintln!("skipped: the old repository is not available");
        return;
    };
    let ops = outbox_ops(&mut Dice(0x5eed_1234));
    let Some(old) = typescript("outbox", &repository, json!({"ops": ops})) else {
        return;
    };
    assert_same(&rust_outbox(&ops), &old, "outbox message");
}
