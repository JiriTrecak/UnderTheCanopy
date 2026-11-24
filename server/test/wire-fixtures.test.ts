// The protocol's fixture corpus (crates/net/tests/wire), which the game client's tests read
// too (crates/net/tests/wire_fixtures.rs): every message and action in it type-checks against
// protocol.ts and the corpus holds every one; each action case gets the same verdict here as
// in the client; every action a client may send is relayed unchanged; and the protocol's
// numbers are the server's.
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { test } from "node:test";
import * as host from "../src/host";
import { MatchHost } from "../src/host";
import * as protocol from "../src/protocol";
import { validAction, validClientAction, type Action, type ServerMsg } from "../src/protocol";

const server = join(import.meta.dirname, "..");
const corpus = join(server, "../crates/net/tests/wire");
const read = (file: string) => readFileSync(join(corpus, file), "utf8");
const lines = (file: string): unknown[] =>
  read(file)
    .split("\n")
    .filter((line) => line.trim())
    .map((line) => JSON.parse(line));
const client = lines("client.jsonl");
const sent = lines("server.jsonl");
const actions: { client: Action[]; server: Action[]; invalid: unknown[] } = JSON.parse(read("actions.json"));

test("every message and action in the corpus is one of protocol.ts's, and each of those is there", () => {
  // tsc checks literals against the protocol's types, excess fields included; the corpus is
  // written out as typed TypeScript and compiled against src/protocol.ts.
  const folder = mkdtempSync(join(tmpdir(), "canopy-wire-"));
  try {
    const list = (values: unknown[]) => `[\n${values.map((v) => `  ${JSON.stringify(v)},`).join("\n")}\n]`;
    writeFileSync(
      join(folder, "corpus.ts"),
      [
        `import type { Action, ClientMsg, ServerMsg } from ${JSON.stringify(join(server, "src/protocol"))};`,
        `const client = ${list(client)} satisfies ClientMsg[];`,
        `const server = ${list(sent)} satisfies ServerMsg[];`,
        `const actions = ${list([...actions.client, ...actions.server])} satisfies Action[];`,
        `type Missing<All, Seen> = [Exclude<All, Seen>] extends [never] ? true : Exclude<All, Seen>;`,
        // The old client's save loading and restarts, and a hello the server ignores: still
        // handled here, never sent by the game.
        `type Unsent = "hello" | "loadSave" | "restart";`,
        `export const complete: [`,
        `  Missing<Exclude<ClientMsg["type"], Unsent>, (typeof client)[number]["type"]>,`,
        `  Missing<ServerMsg["type"], (typeof server)[number]["type"]>,`,
        `  Missing<Action["type"], (typeof actions)[number]["type"]>,`,
        `] = [true, true, true];`,
      ].join("\n"),
    );
    writeFileSync(
      join(folder, "tsconfig.json"),
      JSON.stringify({
        compilerOptions: {
          target: "ES2022",
          module: "ESNext",
          moduleResolution: "bundler",
          strict: true,
          skipLibCheck: true,
          noEmit: true,
          types: ["node"],
          typeRoots: [join(server, "node_modules/@types")],
        },
        files: ["corpus.ts"],
      }),
    );
    try {
      execFileSync(join(server, "node_modules/.bin/tsc"), ["-p", folder], { encoding: "utf8" });
    } catch (error) {
      assert.fail(`the corpus does not match protocol.ts:\n${(error as { stdout?: string }).stdout ?? error}`);
    }
  } finally {
    rmSync(folder, { recursive: true, force: true });
  }
});

test("each action case gets the client's verdict", () => {
  for (const action of actions.client) assert.ok(validClientAction(action), JSON.stringify(action));
  for (const action of actions.server) {
    assert.ok(validAction(action), JSON.stringify(action));
    assert.ok(!validClientAction(action), `${JSON.stringify(action)} is the server's own`);
  }
  for (const action of actions.invalid) assert.ok(!validAction(action), JSON.stringify(action));
});

test("every action a client may send is relayed unchanged in a commit", () => {
  const rooms = new MatchHost(() => 0, { log: () => {} });
  const created = rooms.create({ name: "room", mapId: "map", mapRevision: "1", slotCount: 2, guestName: "Ann", playerId: "Ann1" });
  const match = rooms.get(created.room.id)!;
  const commits: Extract<ServerMsg, { type: "commit" }>[] = [];
  match.bind(created.token, () => {});
  const bob = match.join("Bob", "player", "Bob1");
  assert.ok("token" in bob, JSON.stringify(bob));
  match.bind(bob.token, (msg) => msg.type === "commit" && commits.push(msg));
  assert.ok("config" in match.start(created.token));
  for (const token of [created.token, bob.token])
    match.ingest(token, { type: "ready", content: { abi: "1", sha256: "a".repeat(64) }, build: "b" });
  // One bundle per beat, at most 64 actions each.
  const bundles = [];
  for (let i = 0; i * 64 < actions.client.length; i++)
    bundles.push({ tick: i + 1, actions: actions.client.slice(i * 64, i * 64 + 64) });
  match.ingest(created.token, { type: "turn", through: bundles.length, bundles });
  match.ingest(bob.token, { type: "turn", through: bundles.length, bundles: [] });
  assert.equal(commits.length, bundles.length);
  const relayed = commits.flatMap((c) => c.slots.find((s) => s.player === 0)!.actions);
  // `noop` is never committed.
  assert.deepEqual(relayed, actions.client.filter((a) => a.type !== "noop"));
});

test("the protocol's numbers in the corpus are the server's", () => {
  const exported: Record<string, unknown> = { ...protocol, ...host };
  for (const [name, value] of Object.entries(JSON.parse(read("constants.json"))))
    assert.deepEqual(exported[name], value, name);
});
