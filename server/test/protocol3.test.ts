// Protocol 3 (docs/server.md#protocol-3): protocol 2 and 3 admitted, the map interface and
// say actions, a map's lobby options and each player's persistent store.
import assert from "node:assert/strict";
import { test } from "node:test";
import { MatchHost, type QueuedMatch } from "../src/host";
import { MAX_STORE_BYTES, PROTOCOL, admit, validClientAction, type Action, type ClientMsg, type ServerMsg } from "../src/protocol";

const draft = { name: "room", mapId: "map", mapRevision: "1", slotCount: 4, guestName: "Ann", playerId: "Ann1" };
const content = { type: "ready", content: { abi: "1", sha256: "a".repeat(64) }, build: "b" } as const;

/** A room whose members' messages are collected per token. */
function room() {
  const host = new MatchHost(() => 0, { log: () => {} });
  const created = host.create(draft);
  const match = host.get(created.room.id)!;
  const inbox = new Map<string, ServerMsg[]>();
  const connect = (token: string) => {
    inbox.set(token, []);
    match.bind(token, (msg) => inbox.get(token)!.push(msg));
  };
  connect(created.token);
  const say = (token: string, msg: ClientMsg) => match.ingest(token, msg);
  const got = <T extends ServerMsg["type"]>(token: string, type: T) =>
    (inbox.get(token) ?? []).filter((m): m is Extract<ServerMsg, { type: T }> => m.type === type);
  const errors = (token: string) => got(token, "error").map((m) => m.code);
  const join = (name: string, role: "player" | "spectator" = "player") => {
    const out = match.join(name, role, `${name}1`);
    assert.ok("token" in out, JSON.stringify(out));
    connect(out.token);
    return out.token;
  };
  const start = () => {
    const started = match.start(created.token);
    assert.ok("config" in started, JSON.stringify(started));
    return started.config;
  };
  return { host, match, hostToken: created.token, inbox, connect, say, got, errors, join, start };
}

test("create and join take protocol 2 and 3; anything else is told to update", () => {
  assert.equal(PROTOCOL, 3);
  for (const protocol of [2, 3]) assert.equal(admit({ protocol, playerId: "Ann1" }), null);
  for (const protocol of [undefined, 1, 4, "3", 2.5]) assert.equal(admit({ protocol, playerId: "Ann1" })?.status, 426);
  assert.deepEqual(admit({ protocol: 3, playerId: "" }), { status: 400, body: { error: "bad_player_id" } });
});

test("interface presses and say lines are relayed unchanged in a commit; malformed ones are refused", () => {
  const r = room();
  const bob = r.join("Bob");
  r.start();
  for (const t of [r.hostToken, bob]) r.say(t, content);
  const press: Action = { type: "interface", node: "panel.picks/hero-3", action: "press", index: 2 };
  const plain: Action = { type: "interface", node: "n", action: "a" };
  const line: Action = { type: "say", text: "-repick  ✓" };
  r.say(r.hostToken, { type: "turn", through: 1, bundles: [{ tick: 1, actions: [press, plain] }] });
  r.say(bob, { type: "turn", through: 1, bundles: [{ tick: 1, actions: [line] }] });
  const commit = r.got(bob, "commit")[0]!;
  assert.deepEqual(commit.slots, [{ player: 0, actions: [press, plain] }, { player: 1, actions: [line] }]);
  for (const bad of [
    { type: "interface", node: "", action: "a" },
    { type: "interface", node: "n".repeat(161), action: "a" },
    { type: "interface", node: "n", action: "" },
    { type: "interface", node: "n", action: "a".repeat(65) },
    { type: "interface", node: "n", action: "a", index: 1001 },
    { type: "interface", node: "n", action: "a", index: -1 },
    { type: "interface", node: "n", action: "a", index: 1.5 },
    { type: "interface", node: "n", action: "a", extra: 1 },
    { type: "say", text: "" },
    { type: "say", text: "x".repeat(201) },
    { type: "say", text: "hi", to: 1 },
  ])
    assert.equal(validClientAction(bad), false, JSON.stringify(bad));
  assert.ok(validClientAction({ type: "interface", node: "n".repeat(160), action: "a".repeat(64), index: 1000 }));
  assert.ok(validClientAction({ type: "say", text: "x".repeat(200) }));
  // A turn holding a malformed one is refused whole.
  r.say(r.hostToken, { type: "turn", through: 2, bundles: [{ tick: 2, actions: [{ type: "say", text: "" } as Action] }] });
  r.say(bob, { type: "turn", through: 2, bundles: [] });
  assert.equal(r.got(bob, "commit").length, 1);
});

test("the host sets a map's options in the lobby; everyone sees them; the config freezes them", () => {
  const r = room();
  const bob = r.join("Bob");
  assert.ok(!("options" in r.match.view()));
  r.say(r.hostToken, { type: "setOption", key: "mode", value: "all-random" });
  r.say(r.hostToken, { type: "setOption", key: "Lives_2.x", value: "3" });
  assert.deepEqual(r.got(bob, "room").at(-1)!.room.options, { "Lives_2.x": "3", mode: "all-random" });
  // Only the host, only valid keys and values.
  r.say(bob, { type: "setOption", key: "mode", value: "draft" });
  assert.deepEqual(r.errors(bob), ["INVALID_OPTION"]);
  for (const [key, value] of [["", "x"], ["k".repeat(65), "x"], ["a b", "x"], ["k", "v".repeat(65)], ["k", "ü"]])
    r.say(r.hostToken, { type: "setOption", key: key!, value: value! });
  r.say(r.hostToken, { type: "setOption", key: 3, value: "x" } as unknown as ClientMsg);
  assert.equal(r.errors(r.hostToken).length, 6);
  assert.ok(r.errors(r.hostToken).every((c) => c === "INVALID_OPTION"));
  // An empty value removes the option.
  r.say(r.hostToken, { type: "setOption", key: "Lives_2.x", value: "" });
  r.say(r.hostToken, { type: "setOption", key: "absent", value: "" });
  assert.deepEqual(r.match.view().options, { mode: "all-random" });
  const config = r.start();
  assert.deepEqual(config.options, { mode: "all-random" });
  assert.deepEqual(r.match.view().options, { mode: "all-random" });
  // Not once the match plays.
  r.say(r.hostToken, { type: "setOption", key: "mode", value: "draft" });
  assert.equal(r.errors(r.hostToken).at(-1), "INVALID_OPTION");
  assert.deepEqual(r.match.view().options, { mode: "all-random" });
});

test("at most 32 options; a config without any has none", () => {
  const r = room();
  for (let i = 0; i < 32; i++) r.say(r.hostToken, { type: "setOption", key: `k${i}`, value: "1" });
  r.say(r.hostToken, { type: "setOption", key: "k32", value: "1" });
  assert.deepEqual(r.errors(r.hostToken), ["INVALID_OPTION"]);
  // An existing key still changes, and a removal makes room.
  r.say(r.hostToken, { type: "setOption", key: "k0", value: "2" });
  r.say(r.hostToken, { type: "setOption", key: "k1", value: "" });
  r.say(r.hostToken, { type: "setOption", key: "k32", value: "1" });
  assert.equal(r.errors(r.hostToken).length, 1);
  const options = r.match.view().options!;
  assert.equal(Object.keys(options).length, 32);
  assert.equal(options.k0, "2");
  const plain = room();
  assert.ok(!("options" in plain.start()));
});

test("stores: at most 32768 bytes of an object, kept per member, in the config per slot", () => {
  const r = room();
  const bob = r.join("Bob");
  const cid = r.join("Cid");
  r.say(r.hostToken, { type: "setSeat", player: 3, seat: "ai" });
  const big = { s: "x".repeat(MAX_STORE_BYTES - 8) };
  assert.equal(JSON.stringify(big).length, MAX_STORE_BYTES);
  r.say(r.hostToken, { type: "setStore", store: big });
  r.say(bob, { type: "setStore", store: { s: "x".repeat(MAX_STORE_BYTES - 7) } });
  for (const bad of [[1], "x", 3, undefined]) r.say(bob, { type: "setStore", store: bad } as unknown as ClientMsg);
  assert.deepEqual(r.errors(bob), Array(5).fill("INVALID_STORE"));
  assert.deepEqual(r.errors(r.hostToken), []);
  r.say(bob, { type: "setStore", store: { wins: 3, heroes: ["a", "b"] } });
  // A store is never shown in the room view.
  assert.ok(!JSON.stringify(r.match.view()).includes("wins"));
  r.say(cid, { type: "setStore", store: { wins: 1 } });
  r.say(cid, { type: "setStore", store: null });
  const config = r.start();
  assert.deepEqual(config.stores, [big, { wins: 3, heroes: ["a", "b"] }, null, null]);
  // Not once the match plays.
  r.say(bob, { type: "setStore", store: {} });
  assert.equal(r.errors(bob).at(-1), "INVALID_STORE");
  // A spectator joining, or a player rejoining, gets the same frozen config.
  const eve = r.join("Eve", "spectator");
  assert.deepEqual(r.got(eve, "start")[0]!.config.stores, config.stores);
  r.connect(bob);
  assert.deepEqual(r.got(bob, "start")[0]!.config, config);
});

test("a store follows its member to another seat and is dropped on spectating", () => {
  const r = room();
  const bob = r.join("Bob");
  const cid = r.join("Cid");
  r.say(bob, { type: "setStore", store: { bob: 1 } });
  r.say(cid, { type: "setStore", store: { cid: 1 } });
  r.say(bob, { type: "takeSeat", player: 3 });
  r.say(cid, { type: "spectate" });
  r.say(cid, { type: "takeSeat", player: 2 });
  const config = r.start();
  assert.deepEqual(config.slots.map((s) => s.player), [0, 2, 3]);
  assert.deepEqual(config.stores, [null, null, { bob: 1 }]);
  // Stores travel outside the slots, which old games read strictly.
  assert.ok(config.slots.every((s) => !("store" in s)));
});

test("no stores, no field; restart keeps options and stores", () => {
  const plain = room();
  plain.say(plain.hostToken, { type: "setSeat", player: 1, seat: "ai" });
  assert.ok(!("stores" in plain.start()));
  const r = room();
  const bob = r.join("Bob");
  r.say(r.hostToken, { type: "setOption", key: "mode", value: "draft" });
  r.say(bob, { type: "setStore", store: { wins: 2 } });
  const config = r.start();
  const restarted = r.match.restart(r.hostToken);
  assert.ok("config" in restarted);
  assert.deepEqual(restarted.config.options, config.options);
  assert.deepEqual(restarted.config.stores, [null, { wins: 2 }]);
  assert.deepEqual(r.got(bob, "restart")[0]!.config.stores, [null, { wins: 2 }]);
});

test("a loaded save's config keeps the options and stores it had", () => {
  const r = room();
  r.join("Bob");
  r.say(r.hostToken, { type: "setOption", key: "mode", value: "lobby" });
  const match = {
    v: 2, roomId: "old", mapId: "map", mapRevision: "1", seed: 1, delay: 8, checksumEvery: 8, tickMs: 25,
    slots: [{ player: 0, kind: "human", name: "A" }, { player: 1, kind: "human", name: "B" }],
    observerDelay: 0, options: { mode: "saved" }, stores: [{ wins: 1 }, null],
  };
  const pipeline = { committed: 0, sentThrough: 0, through: [], held: [], commits: [] };
  const loaded = r.match.load(r.hostToken, { v: 3, remote: true, match, pipeline });
  assert.ok("config" in loaded, JSON.stringify(loaded));
  assert.deepEqual(loaded.config.options, { mode: "saved" });
  assert.deepEqual(loaded.config.stores, [{ wins: 1 }, null]);
  assert.deepEqual(r.match.view().options, { mode: "saved" });
});

test("a queue's room has no options or stores", () => {
  const host = new MatchHost(() => 0, { log: () => {} });
  const setup: QueuedMatch = {
    mode: "unranked",
    mapId: "map",
    seats: [{ name: "Ann", playerId: "Ann1", race: "ants" }, { name: "Bob", playerId: "Bob1", race: "bees" }],
  };
  const { room, seats } = host.createQueued(setup);
  const inbox: ServerMsg[] = [];
  room.bind(seats[0].token, (msg) => inbox.push(msg));
  room.ingest(seats[0].token, { type: "setOption", key: "mode", value: "x" });
  room.ingest(seats[0].token, { type: "setStore", store: { wins: 1 } });
  assert.deepEqual(inbox.filter((m) => m.type === "error").map((m) => m.code), ["LOBBY_REFUSED", "LOBBY_REFUSED"]);
});
