# Map scripting (D202)

Every map's rules, campaign missions and maps of their own alike, are a Lua script, `mission.lua` in the map package, running inside the simulation. This is its API, version 1. Its design follows two studies (2026-11-21): World of Warcraft's Lua API (namespaces, a strict naming grammar, struct returns, enums, documentation kept as data, typed event payloads) and StarCraft II's custom map interface (layouts plus script, audiences instead of a local player, interface input coming back as synchronised events, built-ins for the common needs).

- **The reference** a map's maker reads is [scripting-reference.md](scripting-reference.md), generated from the spec, with this page for the rules; the content a map brings (units, abilities, items, races, `map.json`) is in the generated [content-reference.md](content-reference.md), every document's fields and types.
- **The spec** (for the engine's side) is `crates/sim/src/mission/spec.rs`: every function (whether it only reads and how a scene plays it, its typed signature, what it returns, what it does, and the implementation that answers it), the named tables, the `Enum` tables and the events with their payloads. The sandbox builds its namespaces from it, and every call's arguments are checked against its signature before its implementation runs (types, ranges, text lengths, enum values, the fields of option tables, no extra arguments), so the reference, the annotations and what the API accepts cannot disagree.
- **Generated from it:** the reference, the editor's Lua annotations, `tools/lua/canopy.lua` (LuaLS: completion and checking in any editor; `.luarc.json` at the repository's root points at it) and the editor's API browser beside the script. `just script-docs` writes them and the content reference; a test fails while any is stale.
- **Real scripts**: the three Vanguard missions (`base/campaigns/vanguard.utcc/missions/*/mission.lua`) and Defense of the Forest (`base/maps/skirmish/defense-of-the-forest.utcm/mission.lua`), which also uses the map interface.

## Principles

- **Deterministic.** Scripts see the same world on every machine, run in a fixed order, draw randomness only from `Rng` (the match's seeded generator, drawn per run and call) and get the same budget everywhere: 1,000,000 instructions, 4,096 calls and 64 MiB of memory a run (a backstop against runaway scripts, not a budget maps plan around), never time. `math.sin`, `cos`, `tan`, `asin`, `acos`, `atan`, `exp`, `log`, `fmod` and `pow` compute the same bits on every platform. Lua's own `x ^ y` does not (it is the platform's), so a script that uses `^` is refused when it loads: write `math.pow(x, y)`. No memory address shows: `tostring` of a table or function prints `table` or `function`, and `string.format` refuses `%p`.
- **A fresh sandbox every run.** Lua's state does not last between runs (every 4 game ticks, 10 a second). What a script remembers goes in `Store` or in timers; handlers are registered again each run by the script's top level.
- **Transactions.** A run changes a draft of the script's state and queues checked effects; only a run that finishes is committed. A run that fails stops the script for good and tells the players why: `[string "mission.lua"]:12: Unit.IssueMove: statue cannot move`.
- **Errors.** `pcall(f, …)` catches the script's own errors (`error(…)`, indexing nil, a library that is not there) and answers `false` and the error, as Lua does; an error raised inside the API's own machinery reads as its text. What stops a run passes straight through it: an API refusal, the instruction, call and memory limits, and a scene's wait.
- **Namespaces, no globals.** Everything is under a namespace (`Unit`, `Player`, `Timer`, …); `Enum` holds the choices. The script's own top-level names are its own.
- **One naming grammar** (PascalCase): `GetX` reads, `SetX` changes, `IsX`/`HasX` answer booleans, `Create`/`Remove` make and end things (a unit, a timer, an effect), `AddX`/`RemoveX` add to and take from what something has (an item, a status, research, health), `IssueX` orders a unit, `PlayX` presents, `Find` searches. No synonyms: `Unit.Activate` brings in a unit the map holds for the script, `Unit.Create` makes a new one.
- **Typed handles.** Units, players, teams, regions and timers are handles: values with their namespace's functions as methods (`unit:GetHealth()` is `Unit.GetHealth(unit)`), equal when they name the same thing (`==`, table keys), printing as `Unit(west.heart)`, and storable in `Store` and timer data. A unit is named by its placement id, `created.<n>` when the script made it, or `#<n>`. A handle to something gone answers `IsValid()` false, reads nil, and fails when ordered. Content ids (`"unit.lanes.reaver"`, `"item.nectar"`) are plain strings, never handles.
- **Lists are lists**, never varargs: `#Unit.Find{…}`, `player:GetHeroes()[1]`, `Player.GetAll()`. `{}` serves as an empty list.
- **Structs and enums.** More than two values come back as a table with named fields (`unit:GetInfo()`); points are `x, y` in cells. Choices are `Enum.*` values (`Enum.Behaviour.Waves`), each its own name.
- **Optional arguments last**, and an options table once there are more than two (`{facing = 90, camp = "camp.nw-small"}`). Unknown options, extra arguments and arguments of the wrong type or out of range are errors that name the argument: `Unit.Damage: amount must be an integer in 1..100000`.
- **Text is a key.** What a player reads is a key into the text library (`line.<map>.<words>`), with arguments by name where a function takes them (`UI.SetText`).

## The script's shape

```lua
-- Runs top to bottom every run. Only reading is allowed here: handles, lookups.
local QUEEN, NEST = Unit.Get("queen"), Unit.Get("nest.hall")
local P1 = Player.Get(1)

Event.On(Enum.Event.MatchStart, function()
  Objective.Begin("heart")
  Timer.Every(30, "wave")
  Scene.Play("opening")
end)

Event.On(Enum.Event.Timer, function(e) SpawnWave() end, {name = "wave"})

Event.On(Enum.Event.UnitDied, function(e)
  Timer.After(5 + 2 * (e.unit:GetLevel() or 1), "revive." .. e.unit:GetName(), {hero = e.unit})
end, {heroes = true, owners = {P1}})

Event.On(Enum.Event.UnitDied, function() Match.Lose(P1) end, {units = {NEST}})

function Scenes.opening()
  Scene.SetCinematic(true)
  Camera.Show("cam.opening")
  Unit.Say(QUEEN, "line.founding.here-we-start-again-and")
  Scene.SetCinematic(false)
end
```

Each run, in order:

1. The top level runs, registering handlers (`Event.On`, top level only, declared events only, at most 64). Calls that change the match are refused there: "Unit.Kill changes the match: call it from a handler or a scene".
2. `MatchStart` (the first run only), the events noted since the last run in the order they happened, the timers due (in the order they fall due), units entering and leaving watched regions, then `Tick`. Each event reaches its handlers in registration order, filters applied first.
3. The scene in play, if any.

Events raised or noted during a run (`Event.Raise`, objective changes, deaths, units created) are heard in the next run. The world notes only events some handler listens for, at most 256 between runs.

## Libraries

Code shared by maps lives in a package's `scripts/` folder (D205): the base game's, a campaign's or the map's own. `require("<folders>.<name>")` runs `scripts/<folders>/<name>.lua` once per run, in the script's environment, and returns what it returns. The base game ships no library yet; Defense of the Forest's own are `scripts/dotf/` (`require("dotf.bots")`). An example, with a library the map would bring itself:

```lua
-- scripts/lanes/waves.lua
local Waves = {}
function Waves.Send(owner, units, route) ... end
return Waves

-- mission.lua
local Waves = require("lanes.waves")
```

A map's own file of the same name replaces the base game's. A library can register handlers as the script's top level does; its instructions count toward the run's limit.

## Events

The payloads are in the reference. Filters: a plural field matches the payload's singular one against a list (`units = {a, b}` → `e.unit`, `owners`, `definitions`, `heroes = true` → `e.hero`, `players`), a singular field compares one value (`region = r`, `name = "wave"`).

- `UnitEnteredRegion` and `UnitLeftRegion` need a `region` or `regions` filter: those regions are watched. A unit already inside when a region is first watched is only noted; it never "enters". Where a condition may already hold, poll it on `Tick` with `unit:IsInRegion(r)`.
- `Timer` carries the timer, its name and the data given to `Timer.After`/`Timer.Every`. Timers live in game time and in the saved state; a name is unique (a new timer of the same name replaces it); a repeat keeps its own beat.
- `UIAction` is a press of the map's interface (below): the player, the node path, the layout's action name and the list entry (from 1).
- `ChatMessage` is a line a player typed in chat (`-repick`): every line a player types in a match whose map has a script travels as that player's command too (D204), so every machine hears it at the same tick and replays keep it.
- `UnitDamaged` (the amount dealt, who dealt it), `AbilityCast` (when an ability takes effect: the ability, its target unit or point), `ResearchCompleted`, `UnitTrained` (with the building) and `ConstructionFinished`. The world notes them only while a handler listens; filter `UnitDamaged` by `units` or `owners` where you can, since a battle deals many blows.
- `MatchEnded` comes once the match is decided, in one last run (a decided match stands still): `winners` holds the winner and its allies. Count a win in a persistent store there.
- `UnitClicked` is a player's click selecting a unit (`unit`, `player`): Warcraft III's easter eggs count them (`Store`). A player's game reports its clicks only while a handler listens, and never online: the match server's frozen protocol (D10) does not carry them.
- `Custom` is the script's own (`Event.Raise(name, data)`), filtered by `name`.

## Persistent store

`Store` lasts the match. `PersistentStore` is what a map keeps for each player from one match to the next (D203, StarCraft II's banks): `PersistentStore.Set(player, "wins", n)`, `PersistentStore.Get(player, "wins")`, `GetKeys(player)`. It holds numbers, text, booleans and lists and tables of them, never handles (they name things of one match), 256 keys a player.

- **Where it lives.** The person playing on a machine has one file a map in the user folder, `persistent/<map id>.json`, signed with the installation and the map: a file edited by hand or copied from elsewhere reads as empty (moved aside as `<map id>.rejected.json`).
- **When.** The game reads it before the match's first tick (so every run of the match, its saves and its replay start with it) and writes it back when the match is decided or left. A surrender or a quit keeps what the script wrote so far: write as things happen, not only at the end.
- **Whose.** `PersistentStore.IsAvailable(player)` is true for every person playing, on this machine or online: each player's game sends its own store to the match server in the lobby, which hands every player's to every game at the start (protocol 3, D204), and each game writes back its own player's. Computer players, replays and tools get a store that lasts the match only: reads and writes work, nothing is kept. Scripts need not branch on it.

Defense of the Forest counts each player's games (at the start), hero kills and deaths (as they happen) and wins (`MatchEnded`), and shows them under the scores board to that player alone.

## Scenes

A scene is a function of the `Scenes` table, started with `Scene.Play(name)`. Since the sandbox is fresh every run, a scene runs from its top each run: every call that is not a reading one (the reference marks those) is a numbered statement, statements done in earlier runs are passed over, and a wait whose time has not come ends the run there. A scene must therefore reach the same statements in the same order each run: branch on `Store`, not on things that change while it plays. Escape skips a skippable scene: walks end where they lead, turns are made, lines dropped, cameras cut and fades jump, and no sound, ping or text of it is sent. Who may skip is the scene's audience (`Scene.Play(name, {players = P1})`; everyone by default); online no scene can be skipped, since the match server's frozen protocol (D10) does not carry the skip. The mission check (`mission::check`, a test tool) plays every scene skipped from the match's start and reports what breaks; skill `canopy-scenes` covers staging.

## Audiences

There is no "local player" in a script, so no map can show players different worlds by accident (Warcraft III's desync trap): whatever a script presents names its audience, an `Audience`: `Enum.Audience.All` (everyone, observers too; also what a missing optional audience means), a Player, a Team or a list of players. An observer sees what everyone is shown.

- **Cues**: `Sound.Play`, `Sound.SetMusic`, `Minimap.Ping` and `FloatingText.Show` take `players` in their options; `Camera.Focus` and `Selection.Set` take it first. Each plays once where its audience sees it (the game keeps them ten seconds for a view that comes late); a loaded save passes over those more than two seconds old.
- **Objectives and lines**: `Objective.Begin(id, players)` shows an objective to its audience for its life, `Objective.SetText(line, players)` sets the objective line theirs show; `Talk.Show` and `Unit.Say` take `players` in their options (each player sees the newest line that reaches them), and `Talk.IsBusy(players)` asks whether a line still shows to them. A cinematic line (`Talk.Show(…, {cinematic = true})`) holds the whole game, so it is refused while more than one person plays.
- **Scenes**: the scene's `players` may skip it.
- **The map's interface**: every `UI` call names its audience first (below).
- `Vision.Reveal(audience, …)`: `Enum.Audience.All` is every seated player.

## Map interface (UI)

A map may bring its own interface: layout documents in its package, `ui/<name>.json`, in the game's own layout format ([ui](ui.md): nodes with ids, kinds `label`, `image`, `button`, `bar`, classes from the theme, templates, `repeat` lists, `@key` text). The game builds them beside its own screens when the match opens and takes them away when it ends. A map's layout may not take the name of one of the game's.

- **Classes.** A node's `class` names styles of the game's theme (`config/ui/theme.json`, `styles`; several separated by spaces), and its `style` adds its own. A class the theme lacks keeps the map's layouts from building (the game logs why). The classes made for maps are those the built-in layouts use: `mp-screen` (a layer over the whole screen that lets clicks through), `mp-scrim` (a dark layer that catches clicks, centring its child), `mp-banner` with `mp-banner-title` and `mp-banner-text`, `mp-boss` with `mp-boss-name` and `mp-boss-bar`, `mp-countdown` with `mp-countdown-time`, `mp-scoreboard` with `mp-score-rows`, `mp-score-row`, `mp-score-name` and `mp-score-value`, `mp-pick` with `mp-pick-panel`, `mp-pick-grid`, `mp-pick-portrait` and `mp-pick-name`, and `mp-caption` (small capitals); the mission HUD's `mh-title` (a serif heading) and `mh-caption` (gold small capitals); and a bar's `vital` frame filled `health` (with `vital-value` for its number). Defense of the Forest's layouts use these.
- **Layouts declare, script directs.** `UI.Show(audience, layout)` and `UI.Hide`; then nodes by path, which joins node ids from the layout's name (`"boss-bar/panel/health"`): `UI.SetText(audience, path, key, args)`, `UI.SetValue` (a bar's fill, 0–1), `UI.SetImage` (an asset), `UI.SetVisible`, `UI.SetEnabled`, `UI.SetList(audience, path, entries)` (a `repeat` list: each entry a table of its children's text, or `{text, image, value, visible, enabled}`; `enabled` and `visible` set to a boolean are the entry's own, a list of buttons greying one out).
- **Every call names its audience** (above). For a node, field and player the latest setting that reaches them holds.
- **Bindings keep live values live.** `UI.Bind(audience, path, binding)` with `{unit = u, stat = "health"|"mana"}`, `{player = p, stock = "item.nectar"}`, `{timer = "wave"}` (time left; a repeating timer's fill), `{store = "key"}` or `{clock = true}`: each player's view computes the text (`"1240 / 5000"`, `"0:27"`) and a bar's fill every tick from the state, so a bar follows every hit without the script touching it (StarCraft II maps resize bars by hand on every hit).
- **What only changes a player's own screen stays on it.** A button whose layout action is `toggle:<path>`, `show:<path>` or `hide:<path>` opens or closes that node for its player at once: no command, nothing sent to others, nothing in the replay, and it holds over the script's settings of that node. Use it for panels players open to look (a scores board).
- **Input that changes the match comes back as an event.** Any other press of a button in a script's layout travels as the player's command (`Action::Interface`), synchronised and replayed like an order, online too (protocol 3, D204), and arrives as `UIAction`; presses made before the script hears the first are heard once.
- **The stock interface** is addressed the same way: `UI.SetVisible(Enum.Audience.All, "hud/…", false)` hides a part of the game's own HUD.
- **Built-ins**, layouts of the game every map can show and fill: `boss-bar` (`panel/name`, the bar `panel/health` with its label `panel/health/value`), `banner` (`panel/title`, `panel/text`), `countdown` (`panel/label`, `panel/time`), `scoreboard` (`panel/title`, the list `panel/rows` of `name` and `score`) and `hero-pick` (`panel/title`, the list `panel/heroes` of buttons with `portrait` and `name`, action `pick`).

Defense of the Forest opens with its hero pick (`ui/pick.json`: each player chooses one of twelve heroes, once a side, within 30 seconds or at random; the cards are a list of buttons whose presses come back as `UIAction`), then shows the next wave's countdown, a bar at the top like Dota's (`ui/topbar.json`: each side's heroes, dimmed with their seconds to return while fallen, a dot for the ultimate from `Unit.GetAbilities`: hidden until learned, red cooling down, green ready; the hero kills and the clock between), and the River Queen's boss bar while she is fought; its own layout `ui/stats.json` is a scores board each player opens with Tab (a button with that hotkey and the local action `toggle:stats/board`; a map's hotkey takes precedence over the game's, here next subgroup): every hero's portrait, level, kills, deaths, Nectar and items (`Unit.GetItems`, images given as content ids), filled by the script every second.

## Map options

A map may offer choices before the match (D204), declared in `map.json` under `mission.options`: each with an `id`, a `name` text key and its `choices` (each an `id` and a `name` key; the first is the default). The skirmish screen and the multiplayer lobby show them as dropdowns, the lobby's set by its host; the match server carries the choice to every player (protocol 3). The script reads `Match.GetOption("heroes")`; a choice the map does not offer plays the default. Defense of the Forest offers Heroes: Choose or Random.

## Objectives

A map declares its objectives in `map.json` (`mission.objectives`: each an `id`, a `title` and a `description` key, and `optional`); the script drives them with `Objective.Begin`, `Complete` and `Fail`. One primary objective is active for a player at a time: beginning another while one is active is refused (`Complete the current primary objective before starting another`), and stops the script like any refusal, so complete or fail the current one first. Optional objectives (`"optional": true`) run beside it and leave the objective line alone. Completing objectives wins nothing by itself: the script decides the mission with `Match.Win`.

## Creating units

`Unit.Create(definition, owner, x, y, {facing, camp})` makes a unit or a complete building, and `Item.Create` an item on the ground; each stands from the next tick. The handle it answers takes orders at once (`Unit.Create(…)` then `:IssueRoute(…)` in the same run, as Defense of the Forest's waves do): they are carried out once it stands.

- **Buildings stand where the map's own could**, or the call is refused with the nearest place that works: on the building grid (the footprint's edges at -0.5 + 2k cells, so a 4 × 4 building's centre is at 1.5 + 2k; facing in 90-degree steps), its whole footprint on the map, over no building or resource (this run's new ones included). Units walk off each other, so they may stand anywhere on the map.
- **Names.** A created unit is `created.<n>`, n counting every `Unit.Create` and `Item.Create` of the match in order. Keep the handle (in `Store` or a timer's data) or find it with a filter; never write the number into a script, since it moves whenever anything is created earlier.
- **It is the script's to command** (D198): the campaign AI never takes what a script creates as one of its posts and never walks it home.

## Abilities, statuses and stats

- `unit:IssueCast(binding, target)` orders one of the unit's abilities by its binding id, at a unit, a point or itself; the unit walks into range as a player's order would. `GetCooldown`/`ResetCooldown` and `GetAbilityRank`/`SetAbilityRank` take the binding too; statuses are named by ability, since a script may place any ability's.
- `unit:AddStatus(ability, status, {seconds, rank, source})` puts one of an ability's status templates on any unit, friend or foe, past spell immunity (the script's authority); `RemoveStatus`, `HasStatus`. A buff, a stun, a curse: the ability defines it, the script places it.
- **Stats change through research**, StarCraft II's upgrades: a map defines research with the stat effects it wants (armour, health, damage, speeds, ability ranks) and the script grants or takes it, `player:AddResearch(id)`, `RemoveResearch`, `HasResearch`. A single unit's stats change through statuses.

## Vision and alliances

- `Vision.Reveal(audience, x, y, radius, seconds, {detect, terrain})` shows an area to players for a while.
- `player:SetAlliance(other, Enum.Alliance.Ally|Enemy|Team)` makes two players allies or enemies whatever their teams, or returns them to the lobby's; combat, spells, auras and movement follow at once, and saves keep it. Victory still counts the lobby's teams: a map that rearranges sides decides its end with `Match.Win`/`Match.Lose`. `player:GetAlliance(other)`.
- `player:SetSharedVision(other, true)` lets the other player see what the player sees.

## Unit bonuses and the map's own stats

`Unit.SetBonus(unit, {maxHealth, maxMana, damage, armour, healthRegen, manaRegen, attackSpeed, moveSpeed, damagePercent})` gives a unit stat bonuses of the script's own (D206), replacing the ones it set before; they join its items' and statuses' in every stat (speeds and damage in percent), and health and mana keep their share of a changed maximum. A map declares stats of its own in `map.json` (`mission.stats`: `{id, name, icon?, description?}`, names as text keys) and sets each unit's with `Unit.SetStat(unit, id, value, bonus)`: the selection panel shows them after damage and armour, the bonus part as "+n". `Match.SetRewardRates(gold, experience)` scales every kill bounty and every experience reward in percent (a Turbo mode sets 200 each).

Defense of the Forest builds Dota's strength, agility and intelligence on these in Lua: each hero's base and gain a level, items' attributes, recomputed each second; strength gives health and regeneration, agility armour and attack speed, intelligence mana and its regeneration, the primary attribute damage. Its heroes' level rows hold only their base (120 health, 75 mana).

## Computer seats

A map whose `mission.computers` is `script` plays the lobby's computer seats itself: the engine's skirmish AI leaves them alone, and the script orders their units as it orders any (`player:IsComputer()` tells which seats are its). Without it, computer seats get the skirmish AI. Defense of the Forest's hero bots are such a script (`scripts/dotf/bots.lua`, a mode a file under `scripts/dotf/bots/`). Its modes and their weights are tables a map may change before it calls `Bots.Play` (`Bots.Modes`: drop, replace or add a mode; `Bots.Weights.farm = 150`: scale one's desire), as the top of `bots.lua` describes. What a script needs to play a seat as a player would:

- **Seeing as the seat sees.** `UnitFilter.visibleTo = player` keeps what that player sees now (its team's sight). `Unit.FindInfo(filter)` answers every match's `Unit.GetInfo` in one call, a table each: who and what it is, its pools, place, armour, regeneration and body, its order's kind (`Enum.Order`), the unit it fights or chases (`target`; a tower's crew's), and its weapon (`range` between bodies, `damage` before armour, `cooldown`, `windup`, `missileSpeed`). `Unit.GetOrder(unit)` adds an order's target, point and binding; `Unit.GetAttackDamage(unit, target)` is one blow after the target's armour; `Unit.GetBounty(unit)` what its death pays.
- **A player's commands.** `IssueBuy(shop, item)`, `IssueSell(item, shop)`, `IssueUseItem(item, target)`, `IssuePickup(item)`, `IssueLearn(binding)` and `IssueHold()` go as the unit's owner's commands, checked by the same rules after the run (a shop out of reach, a skill point missing: nothing happens). `Unit.GetWares(shop, buyer)` lists a shop's wares and what the buyer pays (an item with a recipe bought whole takes its carried parts, D208), `Item.GetInfo(id)` what an item is (its stats by their authored names, its use, its recipe and the recipes it is part of), `Player.GetStash(player)` what waits for the courier, `Unit.GetItemCooldown(unit, item)` when a use is ready.
- **Learning and casting as the computers do.** `Unit.GetNextLearn(unit)` is the binding the engine's computers would learn next, `Unit.FindCast(unit, {heroPlay, retreating})` the cast they would make now among what the owner sees (`abilities::decide`, the one caster decision): `IssueLearn` and `IssueCast` carry them out (an item's use is the binding `item-<slot>`).
- **Budget.** A run has 4,096 calls and a million instructions: read once a run with `FindInfo`, keep what lasts in `Store`, and spread the thinking over runs. Defense of the Forest's two sides take turns, one a run, each hero deciding four times a second.

## Camera and selection

`Camera.Focus(players, x, y)` moves those players' cameras once, during play (scenes keep `Camera.Show` and the shots). `Selection.Set(players, {units})` selects units for them. Both are cues for their audience: each plays once on that player's screen.

## Sleeping units

`unit:SetAsleep(true)` puts a unit to sleep as Warcraft III's sleeping creeps: with no order and its health whole it picks no fight of its own, so enemies walk past it, until an order (the script's or its player's) wakes it; hurt, it fights back. The pose is presentation and separate: `unit:PlayAnimation("sleep", true)` on a model that has the clip.

## The match's end

`Match.Win(who)` and `Match.Lose(who)` name the player or team whose side wins or loses. A campaign mission decides only so (`mission.victory`: `script`); a map that keeps skirmish victory may decide too.

## Doodads

The map's scenery objects are `Doodad` handles, by their id in `scenery.json`: `Doodad.Get(id)`, `Doodad.Find({near = {x, y, radius}, assets})`, `GetPosition`, `GetAsset`, `IsVisible`. `doodad:SetVisible(false)` hides one and opens the ground it closed (a fallen gate, a cleared rockslide); showing it closes that ground again. Harvestable scenery (trees) are units already: `Unit.Get("<object id>")`. A doodad that should fight, be attacked or animate is better a building owned by nobody, placed as an entity: scripts remove, kill or animate it, and pathing follows.

## Debugging

`Debug.Log(value)` writes one value to the script's log: text as it is, anything else as a literal (`Debug.Log({wave = n, who = grub})` writes `{wave = 3, who = Unit(created.12)}`). `canopy watch` and `canopy autoplay` print each line with its game time, and the game writes them to its log (target `canopy::script`). Players never see the log, and it changes nothing a match plays: it is no part of the state, saves, replays or fingerprints, costs none of the run's calls, and a run that fails keeps the lines it wrote before failing, which are what explain it. A run writes at most 100 lines of 1,000 characters. A scene runs from its top every run, so a line at a scene's top is written every run the scene plays.

The same log carries the API's warnings, each once a match: a text key no text file of the match holds (`Unit.Say: no text has the key line.siege.start`; words with spaces are shown as they are and never looked up), a layout that is neither the map's nor a built-in one (`UI.Show: no layout sige`), and a node its layout does not hold (`UI.SetText: layout siege has no node siege/panel/lifes`; the nodes of the built-in layouts and of the game's HUD, `hud/…`, are the game's to know). A warning never changes the match: the call does what it would have done, and a missing key shows as itself. The mission check (below) finds the same before anything plays, in the script's and its libraries' literal arguments and in the layouts' `@key` texts.

## Checking

- **`canopy check <package>`** (the game's own binary; `just check-package <path>` in a repository checkout) checks a map (`.utcm`) or campaign (`.utcc`) package as the game loads it, without playing: the content's rules, the map's rules, that a match starts and the script compiles, room at the starts, the mission check (units that cannot walk away, regions on closed ground, routes, a dry run of every scene; [campaign.md](campaign.md) "Checking a mission") and the text keys the objectives and the script name. It prints each problem and exits 1 on one; `--routes` adds each mission route's narrowest width. A package is named by its folder, or by the id of a map or campaign the game finds (the user folder's `maps/` and `downloads/` too).
- **Playing headless** (the game's own binary; `just map-watch` and `just autoplay` in a repository checkout; both answer `--help`): `canopy watch --map <id or .utcm path>` plays a map with a computer in every seat and prints each player (numbered as scripts number them: `Player.Get(1)` is player 1), its units, heroes and goods, the script's lines in words, and the outcome after the script heard `MatchEnded`; `canopy autoplay <mission>` plays a mission's autoplay plan, `--campaign <id or .utcc>` a whole campaign with its heroes and variables carried ([campaign.md](campaign.md) "Autoplay"). Both find packages outside the base with `--package <campaign, map or folder of maps>` (the user folder's `maps/`, say), stop at the first script error with exit 1, and print one JSON record with `--json`.
- Engine developers: `cargo test -p canopy-sim --test sim script_api::` (the API as a script uses it, function by function, every function of the spec called with arguments of its signature), `script_doodads`, `cargo test -p canopy-net --test match_server` (options, stores, presses and chat through the real match server), `mission_lifecycle`, `mission_scenes`, `mission_staging`, `map_script`; `map_shipped` and `mission_shipped` run `canopy check`'s checks over every shipped map and campaign (`canopy_sim::package_check`); `just campaign-test` plays the campaigns' autoplay plans.
- **Adding a function**: an entry in `spec::FUNCTIONS` (name, how a scene plays it, signature, returns, what it does) naming its implementation in `mission/api/`, which reads its arguments typed (`a.get(0).unit()?`). A change outside the mission state is a `MissionEffect`, applied after the run (`effect::apply`), or settled with the world's abilities, economy and spatial model (`effect::settle`). A new event is an `Event` (its name and payload, `spec.rs`), a `MapEvent` it is heard as, its payload in `api/events.rs` and a `record_*` hook. Then `just script-docs`.
