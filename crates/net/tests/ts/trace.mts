// Replays operations through a TypeScript lockstep half and prints every message it sends,
// one per line, exactly as `JSON.stringify` writes it. Actions arrive as JSON text, so they
// keep the key order the Rust client writes. `tests/lockstep_traces.rs` compares them with
// the Rust halves:
//   node --import tsx <this file> mailbox <server folder> <operations.json>
//     the match server's mailbox (`server/src/room.ts`)
//   node --import tsx <this file> outbox <old repository> <operations.json>
//     the old client's outbox (`src/net/lockstep.ts`)
import {readFileSync} from 'node:fs';
import {join} from 'node:path';

const [half, folder, file] = process.argv.slice(2);
if (!folder || !file || (half !== 'mailbox' && half !== 'outbox'))
  throw Error('usage: trace.mts mailbox|outbox <folder> <operations.json>');
const trace = JSON.parse(readFileSync(file, 'utf8'));
const print = (msg: unknown) => console.log(JSON.stringify(msg));

if (half === 'outbox') {
  const {Lockstep} = await import(join(folder, 'src/net/lockstep.ts'));
  const lockstep = new Lockstep({send: print, onMessage() {}}, 0, 1);
  for (const op of trace.ops) {
    if (op.op === 'send') lockstep.send(JSON.parse(op.action));
    else lockstep.confirm(op.through, op.bundleTick);
  }
} else {
  const {Room} = await import(join(folder, 'src/room.ts'));
  const slots = trace.players.map((player: number) => ({player, kind: 'human'}));
  const room = new Room({slots, delay: trace.delay});
  room.subscribe(print);
  for (const op of trace.ops) {
    const bundles = op.bundles.map((b: {tick: number; actions: string[]}) => ({tick: b.tick, actions: b.actions.map((a) => JSON.parse(a))}));
    room.confirm(op.player, op.through, bundles);
  }
}
