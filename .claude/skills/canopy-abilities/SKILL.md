---
name: canopy-abilities
description: Authoring or changing Under the Canopy abilities (spells, passives, auras, triggers, summons, transformations) and their visual effects, in the base package or in a map or mod package. Use before editing anything under abilities/ or effects/, or a unit's behaviors.abilities bindings.
---

# Abilities and effects

Read the skill **canopy-packages** first for packages, ids and layering. Every field of an ability or effect, with its type, is in the generated [docs/content-reference.md](../../../docs/content-reference.md); every struct rejects unknown fields. The Rust types behind it, for the engine's side:

- ability shape: `crates/content/src/abilities/definition.rs` (`Ability`, `Presentation`, `AbilityCaster`, `AbilityBinding`), `operations.rs` (operations, statuses), `amount.rs`, and `crates/content/src/conditions.rs` (filters, conditions);
- ability rules: `abilities/rules.rs` (each ability on its own), `abilities/references.rs` (bindings, damage types, summons, icons), `abilities/publication.rs` (bound effects and their asset files exist);
- effects: `crates/content/src/effects/mod.rs` (`VisualEffect`, layers, `EffectBinding`, events) and `effects/rules.rs`;
- runtime: `crates/sim/src/abilities/`.

An ability's name and description are in the package's text library (D96, skill **canopy-packages**): `<ability id>.name`, `<ability id>.description`. Effects keep their own `name` (authoring only).

When this skill and the code disagree, the code wins; fix the skill.

## Where the files are

- **One ability per file**: `abilities/<free folders>/<name>.json`. **One effect per file**: `effects/<free folders>/<name>.json`. Folders are organisation only, by owner: `abilities/heroes/marshal/rally.json`, `effects/heroes/marshal/rally-cast.json`.
- **The id is inside the file**; the loader never reads ids from paths. Abilities are `ability.<scope>.<name>` by convention; effect ids must start with `effect.` (`effect.<scope>.<name>[.<part>]`). File names follow the end of the id.
- To find an ability, search its id (`rg -l '"id": "ability.marshal.rally"' base/abilities`) or the unit that binds it (`rg ability.marshal.rally base/units`).
- A map or mod package adds or overrides abilities and effects the same way, under its own `abilities/` and `effects/`. An override holds only the fields it changes, but **lists replace whole**: to change one operation of `onRelease` or one binding of `presentation.effects`, restate the whole list.
- Every package's effects are cooked into the one effect table the game plays from (D212), so a map's or campaign's own effects take ids of their own (`effect.<map scope>.…`); don't override a base effect from a map.
- There is no `schemaVersion`, no separate presentation document or presentation id, no `published.json` and no folder registry.

## An ability file

The definition and its presentation are one document. `presentation` holds the command icon (an asset id), the caster's animations and the effects bound to simulation events:

```json ability
{
  "id": "ability.example.fireball",
  "activation": "targeted",
  "delivery": {"kind": "projectile", "speed": 22},
  "ranks": [{"damage": 80, "splash": 30}, {"damage": 120, "splash": 50}],
  "targeting": {"kind": "unit", "relations": ["enemy"], "allowSelf": false, "alive": true, "visible": true, "range": 16, "outOfRange": "reject"},
  "cast": {
    "prepareTicks": 12, "recoverTicks": 8,
    "cost": {"resource": "mana", "amount": 60, "commit": "release"},
    "cooldown": {"ticks": 320, "start": "release", "scope": "ability"},
    "cancelBeforeRelease": "refund",
    "revalidateAtRelease": ["caster", "target", "range", "visibility", "relationship"]
  },
  "onRelease": [
    {"op": "damage", "target": "target", "amount": {"rankParameter": "damage"}, "damageType": "spell"},
    {"op": "damage", "target": "target", "query": {"center": "target", "radius": 4, "relations": ["enemy"], "excludePrimary": true}, "amount": {"rankParameter": "splash"}, "damageType": "spell"}
  ],
  "presentation": {
    "icon": "asset.icons.example.fireball",
    "animations": {"prepare": "attack", "release": "attack", "recover": "idle", "fallback": "idle"},
    "effects": [
      {"id": "flight", "effect": "effect.example.fireball-flight", "event": "projectile", "anchor": "target", "durationFrom": "delivery"},
      {"id": "blast", "effect": "effect.example.burst", "event": "impact", "anchor": "target"}
    ]
  }
}
```

- `activation`: `targeted` or `passive`. `ranks`: every rank has the same named integers; any number may instead be `{"rankParameter": "<name>"}`.
- `targeting`, `cast`: aim and lifecycle. `alive: true`, `outOfRange: "reject"`, the cost/cooldown literals, `cancelBeforeRelease` and the `revalidateAtRelease` list are fixed values: copy them.
- `onRelease`: ordered operations (`heal`, `damage`, `status`, `summon`, `teleport`, …, and one-level `branch`). Optional: `delivery`, `persistent`, `aura`, `autocast`, `weaponCast`, `combatModifiers`, `statuses` (templates), `triggers`, `piercesSpellImmunity`.
- Ticks are 1/40 s. Distances are world units, as unit `dimensions` (a Warrior's body radius is 1.5). `*Permille` is thousandths.

Every field and rule: `reference/definition.md`; every operation and status field: `reference/operations.md`.

## Giving a unit an ability

The caster's unit definition binds abilities in `behaviors.abilities` (a fragment):

```json
{"behaviors": {"abilities": {
  "maxMana": 200, "manaRegenPerSecond": 1.5,
  "bindings": [
    {"id": "fireball", "ability": "ability.example.fireball", "initialRank": 1,
     "controls": ["player", "ai", "scenario"],
     "command": {"hotkey": "Q", "column": 1},
     "ai": {"preference": "enemy", "intervalTicks": 20}}
  ]
}}}
```

- `initialRank` 0 means the ability must be learned; `learning: {"requiredLevels": [...]}` (one increasing hero level per rank) needs hero progression.
- `command` (needs `player` control) puts a button in `column` 1–4, unique per unit; `command.icon` overrides the ability's icon. Passives work without a command but need rank ≥ 1.
- A binding with `learning` and `player` control but no `command` is learn-only: it shows in the hero's skills menu (K) after the column entries, taking its cell's grid key, and never on the card (Dota's Attribute Bonus: a 7-rank passive whose only policy is `"combatModifiers": {"evasionPermille": 0}`, a no-op, that the map's script reads with `Unit.GetAbilityRank`).
- `ai` (needs `ai` control): `preference` `wounded-ally` or `enemy`, optional `intent` `escape`, `reinforce` or `scout` (each requires a matching ability shape). Autocast also needs `ai` control.
- A map overriding `behaviors.abilities.bindings` replaces the whole list.
- `upgrades: [{"by": "<upgrade>", "ability": "<id>"}]` casts another ability in the binding's place while the unit has that upgrade (an item's `upgrades`, D212); it keeps the binding's ranks and activation.

## Effects

How an effect should look and how to build it as graph layers (anatomy, timing, colour, motion, recipes) is skill **canopy-effect-design**; read it before designing any effect.

An effect is a reusable stack of render-only layers. Each layer says where and when it plays (`startTick`, `anchor`, `follow`, `offset`, `sustain`, `space`, `travel`) and holds one graph: a chain of nodes from its Spawner to its renderer (Billboard, Ribbon, Light, Mesh or Sound), wired `<id>.out` → `<id>.in`. A flash light, a spark burst and a scorch on the ground:

```json effect
{
  "id": "effect.example.burst",
  "name": "Ember burst",
  "description": "Hot flash, sparks and a scorch where the seed lands.",
  "durationTicks": 32,
  "loop": false,
  "layers": [
    {"id": "flash", "graph": {"nodes": [
      {"id": "spawn", "kind": "spawner", "inputs": {"count": 1, "life": [0.25, 0.25]}},
      {"id": "at", "kind": "shape", "inputs": {"shape": "point", "offset": [0, 1, 0]}},
      {"id": "size", "kind": "sizeOverLife", "inputs": {"size": [5, 5]}},
      {"id": "colour", "kind": "colourOverLife", "inputs": {"gradient": {"keys": [{"t": 0, "v": [1, 0.45, 0.1, 1]}, {"t": 1, "v": [1, 0.45, 0.1, 0]}]}}},
      {"id": "light", "kind": "light", "inputs": {"strength": 2}}
    ], "wires": [
      {"from": "spawn.out", "to": "at.in"}, {"from": "at.out", "to": "size.in"},
      {"from": "size.out", "to": "colour.in"}, {"from": "colour.out", "to": "light.in"}
    ]}},
    {"id": "sparks", "graph": {"nodes": [
      {"id": "spawn", "kind": "spawner", "inputs": {"count": 12, "life": [0.3, 0.5]}},
      {"id": "at", "kind": "shape", "inputs": {"shape": "sphere", "radius": 0.2, "fill": "surface", "offset": [0, 1, 0]}},
      {"id": "out", "kind": "launch", "inputs": {"direction": "outward", "speed": [4, 8]}},
      {"id": "drag", "kind": "physics", "inputs": {"gravity": [0, -6, 0], "drag": 2}},
      {"id": "size", "kind": "sizeOverLife", "inputs": {"size": [0.15, 0.3], "stretch": 0.05, "curve": {"keys": [{"t": 0, "v": [1]}, {"t": 1, "v": [0]}]}}},
      {"id": "colour", "kind": "colourOverLife", "inputs": {"gradient": {"keys": [{"t": 0, "v": [1, 0.8, 0.4, 1]}, {"t": 1, "v": [1, 0.25, 0.02, 0]}]}, "shift": [0, 0.2, 2]}},
      {"id": "draw", "kind": "billboard", "inputs": {"texture": "asset.effects.fx.soft-dot-tight", "facing": "velocity"}}
    ], "wires": [
      {"from": "spawn.out", "to": "at.in"}, {"from": "at.out", "to": "out.in"}, {"from": "out.out", "to": "drag.in"},
      {"from": "drag.out", "to": "size.in"}, {"from": "size.out", "to": "colour.in"}, {"from": "colour.out", "to": "draw.in"}
    ]}},
    {"id": "scorch", "graph": {"nodes": [
      {"id": "spawn", "kind": "spawner", "inputs": {"count": 1, "life": [1.6, 1.6]}},
      {"id": "at", "kind": "shape", "inputs": {"shape": "point", "offset": [0, 0.06, 0]}},
      {"id": "size", "kind": "sizeOverLife", "inputs": {"size": [3, 3]}},
      {"id": "colour", "kind": "colourOverLife", "inputs": {"gradient": {"keys": [{"t": 0, "v": [0.2, 0.1, 0.04, 0]}, {"t": 0.1, "v": [0.2, 0.1, 0.04, 0.9]}, {"t": 1, "v": [0.2, 0.1, 0.04, 0]}]}}},
      {"id": "turn", "kind": "spin", "inputs": {"angle": [0, 360]}},
      {"id": "draw", "kind": "billboard", "inputs": {"texture": "asset.effects.fx.ground-scorch", "blend": "alpha", "facing": "ground"}}
    ], "wires": [
      {"from": "spawn.out", "to": "at.in"}, {"from": "at.out", "to": "size.in"}, {"from": "size.out", "to": "colour.in"},
      {"from": "colour.out", "to": "turn.in"}, {"from": "turn.out", "to": "draw.in"}
    ]}}
  ]
}
```

- Settings left out take the node's default (`crates/fx/src/flow/nodes.rs` is the authority). Times in graphs are seconds, the effect's and a layer's `startTick` ticks; sizes are full widths in metres; colours are linear RGBA, above 1 glowing.
- An ability's `presentation.effects` binds an effect by id to a simulation `event` (`released`, `projectile`, `impact`, `damaged`, `statusApplied`, …) at the `caster` or `target` anchor. `lifetime: "status"` (only with `statusApplied` and `anchor: "target"`) keeps it as long as the status; `durationFrom: "delivery"` takes the event's duration: a `travel` layer flies as long as the delivery, and sustained or looping layers of a finite binding end with it. An effect is authored at the size of the area it shows; no binding scales it.
- **Assets.** `presentation.icon` and `command.icon` are asset ids (folders under `assets/`, e.g. `asset.spells.marshal.rally-icon`) whose folder has an image. A Billboard's or Ribbon's `texture` is an asset id (its `image`), a Mesh's `model` an asset id with `index` (1 is `geometry.<ext>`, 2 `geometry_2.<ext>`), a Sound's `sound` a sound event id (`sounds/`, skill **canopy-sounds**). The loader checks every one exists. New art is a new asset folder (skill **canopy-assets**); the shared FX textures are `asset.effects.fx.*`.
- An ability's `presentation.push` sets how hard a body its damage kills is thrown (D114): world units per second at the top of the body, outward from the centre when the damage strikes an area (a grenade, Flame Strike), else along the damage's flight from origin to point (the default is 5: a step or two back). A fireball throws hard; a curse barely nudges.
- Presentation never changes the simulation: no damage, targeting or timing comes from effects.

Layer fields, the node kinds, every event and its payload: `reference/presentation.md`.

## Deterministic mechanics

The simulation runs at **40 ticks/second** (25 ms per tick). Use integer ticks and fixed or ranked amounts; every referenced rank parameter must exist in every rank. A match freezes its content. Area damage is simultaneous even when shards have cosmetic launch jitter. Abilities own targeting, preparation/recovery, costs/cooldowns, delivery, operations, statuses, persistence and triggers; effects are independent render-only layer stacks; presentation links effect ids to events, anchors and lifetimes; unit bindings attach an ability to a unit. There are no per-ability scripts or hard-coded UI.

Capability map (details in the reference):

| Need | Use |
|---|---|
| Single target, ally/enemy variants | unit targeting + `branch` on relation/traits/resources |
| Area at a point / around target / around self | point `targeting.radius` default area / `query` centred on `target` / `query` centred on `caster` |
| Repeated pulses holding the caster | `cast.channel` |
| Repeated pulses independent of the caster | `persistent` (point, caster or target anchor; `toggle` for on/off) |
| Travel | `delivery`: projectile, chain, line, charge, swarm |
| Buffs, debuffs, controls, shields, immunities, forms, stealth | `status` fields |
| Always-on area effect | passive `aura` (status payload only) or passive `interval` trigger with a query |
| On-hit, on-attack, on-damaged, on-kill, on-death, timers | `triggers` (passive, or `whileStatus` for granted reactions) |
| Weapon crit/evasion/cleave/bonus damage/marks | `combatModifiers` (passive or status), `weaponCast` |
| Units and corpses | `summon` (+`corpses`, `grants`), `resurrect`, `revive`, `split` |
| World/ownership | `teleport`, `vision`, `convert`, `contain`/`releaseContained`, `sacrifice` |
| Values derived from pools or earlier results | `scale` + `record` |
| Hooks, arrows that stop at the first unit; falling-off lines | line `maxTargets`, `retentionPermille` (D215) |
| Drags, knock backs, leaps, dashes, throws over time | `pull` with `durationTicks` (D215) |
| Cones, strips, random picks, whole-map queries | query `arcDegrees`, `width`, `order: random`, radius 4096 (D215) |
| Executes, "if it killed", "if someone stands behind" | ranked condition values, `result` and `count` conditions in branches (D215) |
| Cooldown resets and freezes, time-stop zones | `cooldown` op, `freezeCooldowns` status (D215) |
| Rewinds, echoes of damage, scaling by distance, stacks, attack damage, map stats | scale `damageTaken`, `distance`, `stacks`, `attackDamage`, `mapStat` (D215) |
| Back armour, backstabs, blinds, true strike | `combatModifiers.fromBehind`, `attackBonus.fromBehindDegrees`, `missPermille`, `trueStrike` (D215) |
| Always-on hero passives (resistance, range, size, invisibility) | innate statuses: a passive without an aura, `status` on the caster (D215) |
| Souls kept through death, fear, minimap hiding | `lifetime: permanent` + `lossOnDeathPermille`, `fear`, `minimapHidden` (D215) |
| On own spell, on weapon blows, every N damage, when a status runs out | trigger `released`, `weaponDamaged`, `threshold`, `expired` (D215) |
| Walls, wards kept while channelling, blink behind | `summon.line`, `summon.endsWithChannel`, `teleport.behind` (D215) |

Rules that most often decide validity:

- Point aims need `targeting.radius` (except with a `line` delivery); their `target: "target"` operations hit the default area. Unit and self aims express areas with an operation `query`. Queries do not inherit `targeting.filter`/`condition`; repeat them as the operation `filter`.
- Amount literals are non-negative; negative ranked modifiers (slows, armour loss) come from negative rank parameter values. Fixed `modifiers` accept signed literals.
- Operations run in order and see earlier results; a branch decides once per recipient (for an operation on the caster its condition's `target` is the caster: branch on a recorded `result` to act on the caster because of the target); only the first operation is checked before costs; later failures do not roll back earlier ones.
- Statuses refresh by ability + status id. Aura statuses use amount 1. `lifetime: instance` needs `persistent`; `untilDeath` needs amount 0 and no `heroDuration`.
- Triggers on targeted abilities need `whileStatus`; whoever holds that status (including units the spell creates) runs the trigger. Death and kill operations target `caster`, `point` or a query, never the dead unit.
- Delivery pairs: projectile/chain/charge need unit aims, line a point aim, swarm a self aim; none combine with channels, persistent or passives.
- `resurrect`, `revive` and `vision` parse with a `query` field but the rules reject it. `revive` only runs inside a `death` trigger; `split` must be the only `onRelease` operation of a self spell.
- Referenced units, assets, effects and damage types (`rules/combat.json`) must exist. `split` members must be controllable, zero-supply, non-hero units; summoned units are ordinary unit definitions (skill **canopy-definitions**).
- Out of scope: terrain/destructible changes, economy rewards, modifying other abilities' costs, casting another ability from a program, shared cooldown groups, temporary possession, siege weapon casts, nested branches, freezing projectiles or status timers, scripts. Say so instead of faking them with visuals.

## Validate

```sh
canopy check <package>    # a map or campaign package's own abilities and effects, loaded over base/ as a match loads them
just check-package <path> # the same in a repository checkout
cargo test -q -p canopy-content --test shipped_data   # engine developers: loads base/ and checks every rule
cargo test -q -p canopy-content --test skills         # engine developers: the examples in the skills still parse
```

Errors read `<package>/<path> · <id>: <message>`, e.g. `base/abilities/example/fireball.json · ability.example.fireball: Delivery does not match targeting`. Effect rule errors name the effect's file and the layer: `base/effects/example/burst.json · effect.example.burst/layers/scorch: A layer starts with a Spawner node`. A parse error (unknown field, wrong literal) stops the ability rules from running, so fix those first. Fix the field the error names; do not delete requested mechanics to make validation pass. To see an ability in play, open it on the editor's Stage (its tab's Stage view: cast on test targets with the real simulation, with a timeline), run the editor MCP's `encounter` tool (the same take headless: events, refusals, health at the end), or bind it to a unit and run the game (`docs/play.md`).

## Reference

| File | Contents |
|---|---|
| `reference/definition.md` | Every ability field and enum, ranges, targeting, filters, conditions, cast, delivery, persistent, aura, autocast, weaponCast, combatModifiers, templates, triggers, programs, recipients and cross-field rules. |
| `reference/operations.md` | All 17 operations, every status field and modifier, scale and record. |
| `reference/runtime.md` | Cast lifecycle, what caster/target mean in each context, recipient selection, program order, deliveries, persistent instances, auras, statuses, triggers, combat modifiers, AI and autocast, unit bindings, engine limits. |
| `reference/presentation.md` | The `presentation` object, effect bindings, the event catalogue with payloads, effect files, layers and their graph nodes, Light, Mesh and Sound layers, asset references, budgets. |
| `reference/examples.md` | Complete abilities and effects: single target with branch, areas, channels, projectile, chain, line, aura, persistent zone, toggle, buffs and debuffs, stacking marks, summons and factories, transformations, movement and charge, passive reactions, revival. |
| `reference/examples-advanced.md` | Weapon casts, toggled attack bonuses and marks, until-death curses, charm, containment, sacrifice and result scaling, mana drain, swarm, split, scouting vision, concealment and detection, taunt, protection statuses, dispels, caster branches, interval pulses, an effect with a sound. |

Before designing a mechanic you have not used yet, read `runtime.md` and the matching example; read `presentation.md` before binding effects.
