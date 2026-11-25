---
name: canopy-scenes
description: Warcraft III-style in-mission cutscenes in Under the Canopy: the scene functions of a mission's Lua, saved cameras, shot grammar, staging (moves, facing, kneel and sleep poses, lights and effects), the skip, and how to capture and review scene frames headless. Use when writing, staging, reframing or reviewing a mission's scenes.
---

# Mission scenes

Authority:
- **docs/campaign.md "Scenes":** the scene functions and the hold.
- **docs/scripting.md** (the map script API, D202) and the generated **docs/scripting-reference.md** (every function and argument), generated from the spec, `crates/sim/src/mission/spec.rs`.
- **Decisions:** D88 (cinematics) and D89 (staging) in docs/decisions.md.
- **Decisions:** D91 (shot presets, portrait framing).
- **Code:** `crates/sim/src/mission/api/scene.rs` and `cinema.rs`; the picture in `game/src/play/shots.rs`, `presets.rs` and `screens/match_ui.rs`.

## How a scene runs

`Scene.Play("name")` starts `function Scenes.name()` in the mission's Lua.
- **The function is re-run from the top every run**, skipping the statements already done (every call that is not a query is one). So branch only on what was stored (`Store.Get`), never on live queries that change between runs.
- **Escape skips:** walks become placements, waits pass, cameras cut, lines drop. Every scene must therefore end in a playable state: `Scene.SetCinematic(false)`, `Camera.Reset`, the objective set. `Scene.Play(name, {skippable = false})` can't be skipped; `{players = P1}` names who may skip (everyone by default). Online no scene can be skipped (the match protocol is frozen, D10).
- **`Scene.SetCinematic(true)` holds the battle.** Only the cast acts: the units the scene moves, faces or animates. Everyone else freezes, and AI clocks stop.

## A scene, typically

```lua
local QUEEN, OLEANDER, KORRATH = Unit.Get("queen"), Unit.Get("oleander"), Unit.Get("korrath")
local GLADE = Region.Get("glade")

function Scenes.meeting()
  Scene.SetCinematic(true)
  Camera.Shot(Enum.Shot.Wide, {GLADE})                 -- establishing: a region
  QUEEN:IssueMove(178, 238)
  OLEANDER:IssueMove(168, 238)
  Camera.Shot(Enum.Shot.Wide, {QUEEN}, {seconds = 5})  -- follows her walk
  Scene.WaitArrived(QUEEN)                             -- gives up after 2x the walk + 3 s
  QUEEN:IssueFace(168, 238)
  OLEANDER:IssueFace(178, 238)
  Scene.WaitFacing()
  Camera.Shot(Enum.Shot.Over, {QUEEN, OLEANDER})       -- over her shoulder onto the speaker
  Unit.Say(OLEANDER, "line.founding.i-had-your-letter-i", {speaker = "speaker.oleander"})
  Camera.Shot(Enum.Shot.Over, {OLEANDER, QUEEN})
  Unit.Say(QUEEN, "line.founding.then-tell-me-it-can", {speaker = "speaker.aurelith"})
  KORRATH:PlayAnimation("kneel", true)                       -- held until his next order
  Scene.SetCinematic(false)
  Camera.Reset(1.5)
end
```

## Shot presets: the default for lines

`Camera.Shot(kind, subjects[, options])` frames actors where they actually stand, from their drawn position, facing, posed face and height, so a line stays on its speaker when a walk stops short:
- `Camera.Shot(Enum.Shot.Single, {unit})`: head and shoulders to the waist, from the unit's front side. For important lines.
- `Camera.Shot(Enum.Shot.Over, {from, to})`: over `from`'s shoulder onto `to`'s face. For exchanges.
- `Camera.Shot(Enum.Shot.Two, {a, b})`: both from the side of their line.
- `Camera.Shot(Enum.Shot.Wide, {unit})` or `{region}`: establishing. On a moving unit with `seconds`, it follows the walk.
- Options table: `side` (`Enum.Side.Left`/`Enum.Side.Right`, seen from the first actor), `distance`, `height` (eye above the first actor's feet), `fov`, `roll`, `seconds` (blend; 0 cuts).

Leave `side` open unless a shot needs it: the picture takes the side with the clearer view (giant forest pieces, buildings, other units) and keeps a pair on one side of its line for the whole exchange. Over-the-shoulder pairs cut back and forth correctly either way round.

A speaker whose close portrait shows gear instead of a face gets `display.portrait` in its model's `asset.json` (canopy-assets); its `turn` also picks the side its singles favour.

## Saved cameras

`mission.cameras[]` in map.json: `{id, x, y, height, distance, pitch, yaw, fov, roll}`. `Camera.Show(id[, seconds])` cuts or blends to one, `Camera.Pan(x, y[, seconds])` turns it onto another point. Use them for places a scene shows for themselves (a building waking, a road), not for speakers. Generators keep them as SHOTS (eye point, target point, fov, roll) and convert with their own formula; mirror any change both ways.

## Shot grammar

Every line is seen on the person saying it:
- an establishing shot when a place or group first appears;
- over-the-shoulder shots for exchanges, with the listener's shoulder at the frame edge and the speaker's face toward camera;
- clean singles for important lines;
- cut on line changes, and blend (2–5 s) only for travel.

Never:
- a back filling the frame;
- a giant prop, fern or stone across a face;
- a shot into black frame, or one that misses its speaker.

Staging:
- Turn characters to whom they speak (`unit:IssueFace(x, y)`, then `Scene.WaitFacing()`).
- Put marks on reachable ground, and check them with `mission_playtest --reach`.
- Crowds: two angles, or move extras aside.

Poses and effects:
- `unit:PlayAnimation("kneel"|"sleep", true)` holds a pose until an order. Kneel exists for the ant marshal, warrior, archer and settler; sleep for the beetle worker and the winglancer. The pose is only a pose: `unit:SetAsleep(true)` beside it keeps a sleeper out of fights until an order wakes it (hurt, it fights back), so an easter egg stays in place while a battle passes.
- `Effect.Play(key, effect, x, y[, seconds])` and `Effect.PlayLight(key, x, y, colour, intensity, radius[, {seconds, height}])`; `Effect.Remove(key)`. Keys take letters, digits and `_` only.
- `Camera.FadeOut([seconds][, colour])` and `Camera.FadeIn`.
- A cinematic line (`Talk.Show(…, {cinematic = true})`) holds the whole game: only for a mission one person plays.

Dialogue portraits are the speaker's live model. Humanoid rigs frame head and shoulders, by the head's length.

## Seeing it

```bash
just shot --play --map base/campaigns/vanguard.utcc/missions/<id>.utcm --scene <name> --out target/review/scenes/<id>/<name> --sheet
```

This plays `Scenes.<name>` from its start at normal speed and writes:
- `00-establishing.png`: the scene's first shot, once it has faded in (or just before it cuts to its first line);
- `NN-<speaker>.png`: each line 0.75 s after it starts, with the letterbox and the speaker's portrait;
- `lines.txt`: each frame's tick, speaker, line and camera (`id`, `id+pan` after a `Camera.Pan`, `a → b` mid-blend);
- `sheet.png` with `--sheet`: a labelled contact sheet.

Other forms:
- `--scene list` prints the mission's scenes; `--scene all` plays each into its own folder of `--out`, and `--sheet` adds one sheet of them all.
- `--compare <git rev>` also plays the scene from the map as it was at that revision (into `before/`) and writes `pair-NN.png`, before on the left. Show Jiri these pairs for a reframing.
- `--set <key>=<value>` (repeatable) stores a value before the scene, to pick a branch, e.g. `--set tiv_ok=false`.

The opening (the scene the `MatchStart` handler plays) plays as a new mission starts. Any other scene is staged mid-mission, as the script would reach it, and the map shows explored. The opening is skipped, then:
- script-activated units the scene names appear, and so do those the script spawns just before `Scene.Play("<name>")`;
- units the trigger's condition needs gone (`not UNIT:IsAlive()`, without an `or`, or the one unit of the `UnitDied` handler that plays it) fall;
- the store keys set just before `Scene.Play("<name>")` are set. Keys the scene reads that nothing set default to a unit's position (keys the script fills from `UNIT:GetPosition()`), else to `true`;
- objectives the scene ends are active;
- a dry run up to the first line learns the walks. Each walker starts 5 cells short of its mark, or on it when the way is blocked. A unit that is only turned, and stands far from what it turns to, is put 8 cells from it.

The tool reads the script's lines, not its Lua: it finds scenes written as `function Scenes.name()` and handlers as `Event.On(Enum.Event.<Event>, function(…)` at the top level, and units bound there (`local QUEEN = Unit.Get("queen")`) or named inline (`Unit.Get("queen")`). Write scenes that way. The tool prints what it staged. Mid-mission state the trigger reaches through earlier blocks is not staged (e.g. the webs' spiders in the patrol scene stay alive), and neither are helper conditions like `all_dead`. Read frames with that in mind.

`just shot --play --map … --tick <t> --out <png>` still renders one tick of a mission played from its start. `lines.txt` gives an opening's line ticks.

Review each line's frame yourself before showing Jiri.
