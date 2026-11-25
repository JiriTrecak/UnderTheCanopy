# Map script reference

Generated from `crates/sim/src/mission/spec.rs` by `just script-docs`; do not edit. The design and the rules are in [scripting.md](scripting.md).

A function marked *reads* only reads: it may run at the script's top level, and inside a scene it is no statement. Every other function changes the match: from handlers and scenes only. A handle's namespace functions are its methods (`unit:GetHealth()` is `Unit.GetHealth(unit)`).

Every call's arguments are checked against its signature: `name?` is optional; `integer(1..32)` and `number(0..1)` hold their range; `cell` is a coordinate on the map; text (`string`, an `id` of content, a `key` of the text library) is nonempty and at most 120 characters, a key 2,000, unless a length is given (`string(64)`); a `name` uses letters, digits and underscores; `{Type}` is a list, `{field: Type}` a table of named fields (unknown ones are refused); `Audience` is `Enum.Audience.All` (everyone, observers too, as an optional audience left out is), a Player, a Team or a list of players.

## Match

The match itself: its clock, its end, how it is played.

| Function | Returns | |
|---|---|---|
| `Match.GetTime()` | number | Seconds of game time since the match began. *(reads)* |
| `Match.GetTick()` | integer | The game tick (40 a second). *(reads)* |
| `Match.Win(who: Player\|Team)` | — | The player's (or team's) side wins. |
| `Match.Lose(who: Player\|Team)` | — | The player's (or team's) side loses. |
| `Match.SetRewardRates(gold: number(0..1000), experience: number(0..1000))` | — | Percent of the authored kill bounties and experience paid from now on (100 each by default). |
| `Match.GetOption(id: string(64))` | string? | The choice the lobby made for one of the map's options (its default when none); nil for an option the map does not declare. *(reads)* |
| `Match.IsCampaign()` | boolean | Whether this is a campaign mission. *(reads)* |
| `Match.GetDifficulty()` | string | The campaign's difficulty (easy, normal, hard). *(reads)* |

## Player

The seats: their stock, heroes, units and sides.

| Function | Returns | |
|---|---|---|
| `Player.Get(number: integer(1..32))` | Player | Player 1 to 32. *(reads)* |
| `Player.None()` | Player | Nobody: the neutral owner. *(reads)* |
| `Player.GetAll()` | {Player} | The players seated in this match. *(reads)* |
| `Player.GetNumber(player: Player)` | integer | 1 to 32 (0 for nobody). *(reads)* |
| `Player.GetTeam(player: Player)` | Team | The player's team. *(reads)* |
| `Player.IsAlly(player: Player, other: Player)` | boolean | Whether the two share a side. *(reads)* |
| `Player.IsEnemy(player: Player, other: Player)` | boolean | Whether the two are foes. *(reads)* |
| `Player.GetStock(player: Player, item: id)` | integer | How much of a currency the player holds. *(reads)* |
| `Player.AddStock(player: Player, item: id, amount: integer(-1e6..1e6))` | — | Adds a currency (takes it with a negative amount, never below nothing). |
| `Player.SetStock(player: Player, item: id, amount: integer(0..1e6))` | — | Sets how much of a currency the player holds. |
| `Player.IsComputer(player: Player)` | boolean | Whether a computer plays the seat. *(reads)* |
| `Player.GetHeroes(player: Player)` | {Unit} | The player's heroes, fallen ones too (never images). *(reads)* |
| `Player.GetUnitCount(player: Player, definition: id)` | integer | Living, finished units or buildings of a definition. *(reads)* |
| `Player.FindUnits(player: Player, filter?: UnitFilter)` | {Unit} | The player's units matching a filter (as Unit.Find). *(reads)* |
| `Player.GetStash(player: Player)` | {id} | The items waiting in the player's stash for its courier (D214), in order. *(reads)* |
| `Player.AddResearch(player: Player, research: id)` | — | The player knows a research as if finished: its stat bonuses and ranks apply to their units. Maps change stats this way. |
| `Player.RemoveResearch(player: Player, research: id)` | — | The player loses a research and its bonuses. |
| `Player.HasResearch(player: Player, research: id)` | boolean | Whether the player knows the research. *(reads)* |
| `Player.SetAlliance(player: Player, other: Player, alliance: Enum.Alliance)` | — | Makes two players allies or enemies whatever their teams, or (Team) as the lobby set them. Victory still counts the lobby's teams. |
| `Player.GetAlliance(player: Player, other: Player)` | Enum.Alliance | How two players stand: Ally (or the same player), Enemy or Neutral. *(reads)* |
| `Player.SetSharedVision(player: Player, other: Player, on: boolean)` | — | The other player sees what the player sees, or stops. |

## Team

The sides players play on.

| Function | Returns | |
|---|---|---|
| `Team.Get(number: integer(1..32))` | Team | A team of the match, 1 to 32. *(reads)* |
| `Team.GetNumber(team: Team)` | integer | The team's number. *(reads)* |
| `Team.GetPlayers(team: Team)` | {Player} | The seated players of the team. *(reads)* |

## Unit

Units, buildings and items lying on the ground: reading, changing and ordering them.

| Function | Returns | |
|---|---|---|
| `Unit.Get(name: string)` | Unit | A map placement or a unit the script made, by name; nil when there is none. *(reads)* |
| `Unit.Create(definition: id, owner: Player, x: cell, y: cell, options?: {facing?: number(-360..360), camp?: string})` | Unit | A unit or complete building, standing from the next tick; its handle takes orders at once, carried out when it stands. A building stands on the building grid (footprint edges at -0.5 + 2k, facing in 90-degree steps), on the map, over no building or resource, or is refused. A unit of nobody's may join a camp of the map's. Its name is created.<n>, n counting every creation of the match in order (keep the handle; never write the number). |
| `Unit.Activate(unit: Unit)` | — | Brings in a placement the map holds for the script. |
| `Unit.Remove(unit: Unit)` | — | Takes the unit out of the match without a death. |
| `Unit.Find(filter?: UnitFilter)` | {Unit} | Living units and buildings that match, in the order they came into the match, at most 1,000. *(reads)* |
| `Unit.FindInfo(filter?: UnitFilter)` | {table} | Unit.GetInfo of every unit Unit.Find finds, in one call: a script that weighs many units reads them so. *(reads)* |
| `Unit.FindNearest(x: number, y: number, filter?: UnitFilter)` | Unit | The nearest living unit or building to a point that matches the filter (as Unit.Find); nil when none. *(reads)* |
| `Unit.IsValid(unit: Unit)` | boolean | Whether the unit exists (alive, fallen or placed for later). *(reads)* |
| `Unit.IsAlive(unit: Unit)` | boolean | Whether it stands and lives. *(reads)* |
| `Unit.IsHero(unit: Unit)` | boolean | Whether it is a hero (an image of one is not). *(reads)* |
| `Unit.IsBuilding(unit: Unit)` | boolean | Whether it is a building. *(reads)* |
| `Unit.IsItem(unit: Unit)` | boolean | Whether it is an item lying on the ground. *(reads)* |
| `Unit.GetInfo(unit: Unit)` | table | {unit, name, definition, owner, health, maxHealth, mana, maxMana, level, hero (an image of one is not), building, item, x, y, facing, armour, healthRegen, manaRegen (a second), radius (its body, cells), contained, speed? (cells a second), order? (Enum.Order), target? (the unit it fights or chases), range?, damage?, cooldown?, windup?, missileSpeed? (its weapon: reach between bodies, a blow before armour, seconds between blows and before one lands, cells a second; a tower's is its crew's)}; nil when gone. *(reads)* |
| `Unit.GetOrder(unit: Unit)` | table? | Its current order: {kind: Enum.Order, target?: Unit, x?, y?, binding?}; nil when it has none. *(reads)* |
| `Unit.GetBounty(unit: Unit)` | table | What killing it pays its killer at the match's reward rate: a list of {item, amount}, one for each currency. *(reads)* |
| `Unit.GetAttackDamage(unit: Unit, target: Unit)` | integer | What one of its blows deals the target, after the target's armour (a tower's, its crew's); nil outside a match. *(reads)* |
| `Unit.GetName(unit: Unit)` | string | The name the script knows it by. *(reads)* |
| `Unit.GetDefinition(unit: Unit)` | id | Its definition. *(reads)* |
| `Unit.GetOwner(unit: Unit)` | Player | Who holds it. *(reads)* |
| `Unit.SetOwner(unit: Unit, owner: Player)` | — | Hands a military unit to another player. |
| `Unit.GetHealth(unit: Unit)` | integer | Its health (nil when gone). *(reads)* |
| `Unit.GetMaxHealth(unit: Unit)` | integer | Its most health. *(reads)* |
| `Unit.SetHealth(unit: Unit, health: integer(0..1e6))` | — | Sets its health (at least 1, at most its most). |
| `Unit.AddHealth(unit: Unit, amount: integer(0..1e6))` | — | Restores that much health. |
| `Unit.GetMana(unit: Unit)` | integer | Its mana (nil when it has none). *(reads)* |
| `Unit.SetMana(unit: Unit, mana: integer(0..1e6))` | — | Sets its mana (at most its pool). |
| `Unit.Damage(unit: Unit, amount: integer(1..100000), source?: Unit)` | boolean | Deals spell damage, as from the source when given; false when it cannot be hurt. |
| `Unit.Kill(unit: Unit)` | boolean | Kills it, whatever shields it; false when it cannot die. |
| `Unit.Restore(unit: Unit)` | — | Restores its health and mana. |
| `Unit.GetPosition(unit: Unit)` | number, number | Where it stands, in cells. *(reads)* |
| `Unit.SetPosition(unit: Unit, x: cell, y: cell)` | — | Puts it there at once, ending what it does. |
| `Unit.GetFacing(unit: Unit)` | number | Degrees it faces, clockwise from north. *(reads)* |
| `Unit.SetFacing(unit: Unit, degrees: number(-3600..3600))` | — | Turns it at once. |
| `Unit.GetLevel(unit: Unit)` | integer | A hero's level. *(reads)* |
| `Unit.AddExperience(unit: Unit, amount: integer(0..1e6))` | — | Experience for a hero, up to its last level (and a campaign's level cap). |
| `Unit.Revive(unit: Unit, x: cell, y: cell)` | — | A fallen hero stands again there, whole. |
| `Unit.SetDefinition(unit: Unit, definition: id, owner: Player, camp?: string)` | boolean | Turns an ordinary unit into another. |
| `Unit.GetItems(unit: Unit)` | {id} | The items a hero carries, in slot order. *(reads)* |
| `Unit.SetBonus(unit: Unit, bonus: Bonus)` | — | The unit's own stat bonuses, replacing earlier ones. Health and mana keep their share. |
| `Unit.SetStat(unit: Unit, stat: string(64), value?: number(-1e6..1e6), bonus?: number(-1e6..1e6))` | — | One of the map's stats (mission.stats) shown for the unit when selected, with the part of it that is a bonus; nil clears it. |
| `Unit.GetWareStock(unit: Unit, item: id)` | integer | How many of a ware a shop has left. *(reads)* |
| `Unit.SetWareStock(unit: Unit, item: id, count: integer(0..999))` | — | How many of a ware a shop has left; 0 sells it out until it restocks. |
| `Unit.GetItemCharges(unit: Unit, item: id)` | integer | The charges shown on an item a hero carries; nil without. *(reads)* |
| `Unit.SetItemCharges(unit: Unit, item: id, charges?: integer(0..9999))` | — | Sets the charges shown on an item a hero carries (nil clears them): a count the script keeps itself. |
| `Unit.HasItem(unit: Unit, item: id)` | boolean | Whether a hero carries the item. *(reads)* |
| `Unit.AddItem(unit: Unit, item: id)` | boolean | Puts the item in a free slot. |
| `Unit.RemoveItem(unit: Unit, item: id)` | boolean | Takes the item away. |
| `Unit.IsInRegion(unit: Unit, region: Region)` | boolean | Whether it stands in the region. *(reads)* |
| `Unit.HasArrived(unit: Unit, x: cell, y: cell)` | boolean | Whether it stands there with nothing to do. *(reads)* |
| `Unit.IssueMove(unit: Unit, x: cell, y: cell)` | — | Orders a walk. |
| `Unit.IssueAttackMove(unit: Unit, x: cell, y: cell)` | — | Orders an attack-move. |
| `Unit.IssueAttack(unit: Unit, target: Unit)` | — | Orders an attack on a target. |
| `Unit.IssueFollow(unit: Unit, target: Unit)` | — | Orders it to follow a unit. |
| `Unit.IssueStop(unit: Unit)` | — | Stops what it does. |
| `Unit.IssueRoute(unit: Unit, regions: {Region})` | — | Attack-moves through the regions in turn (a lane). |
| `Unit.IssueCast(unit: Unit, binding: string(64), target?: Unit\|cell, y?: cell)` | — | Orders an ability by its binding on the unit (a carried item's use as item-<slot>): at a unit, a point (x, y), or itself when no target; the unit walks into range first. |
| `Unit.IssueHold(unit: Unit)` | — | Holds its ground: it fights only what comes within its reach. |
| `Unit.IssuePickup(unit: Unit, item: Unit)` | — | Walks to an item on the ground and takes it. |
| `Unit.IssueUseItem(unit: Unit, item: id, target?: Unit\|cell, y?: cell)` | — | Uses a carried item: its ability at a unit, a point (x, y) or itself when no target, or its plain use. |
| `Unit.GetItemCooldown(unit: Unit, item: id)` | number | Seconds until a carried item's use is ready again (0: ready). *(reads)* |
| `Unit.GetWares(unit: Unit, buyer?: Unit)` | {table} | A shop's listed wares, each {item, stock, price, parts}: the price a list of {item, amount}; to a buyer, what it pays for an item with a recipe bought whole and how many of its carried parts go in (D208). *(reads)* |
| `Unit.IssueBuy(unit: Unit, shop: Unit, item: id)` | — | Buys a ware as the unit's owner would: the shop hands it to the owner's buyer in its reach, or a home shop puts it in the stash. |
| `Unit.IssueSell(unit: Unit, item: id, shop: Unit)` | — | Carries a carried item to the shop and sells it. |
| `Unit.GetAbilities(unit: Unit)` | {table} | Its abilities in order, each {binding, ability, rank, cooldown}: rank 0 is not learned, cooldown the seconds until ready. *(reads)* |
| `Unit.GetNextLearn(unit: Unit)` | string? | The ability binding a computer would learn next with the hero (breadth first, an ultimate as soon as it may); nil without a point to spend. *(reads)* |
| `Unit.IssueLearn(unit: Unit, binding: string(64))` | — | Learns the next rank of an ability as its owner would: with a skill point, at the level it needs. |
| `Unit.FindCast(unit: Unit, options?: {heroPlay?: boolean, retreating?: boolean})` | table? | The cast a computer would make with the unit now, among what its owner sees: {binding, target?, x?, y?} (an item's use as item-<slot>, which IssueCast takes); nil when none is worth it. heroPlay weighs enemy heroes above creeps, keeps ultimates for heroes and spends little mana on creeps; retreating casts at enemies only to stop a hero chasing it. *(reads)* |
| `Unit.GetAbilityRank(unit: Unit, binding: string(64))` | integer | The rank learned of the ability (0: not learned). *(reads)* |
| `Unit.SetAbilityRank(unit: Unit, binding: string(64), rank: integer)` | — | Sets the rank learned of the ability, 0 to its last. |
| `Unit.GetCooldown(unit: Unit, binding: string(64))` | number | Seconds until the ability is ready again (0: ready). *(reads)* |
| `Unit.ResetCooldown(unit: Unit, binding?: string(64))` | — | Makes the ability ready again, or all of the unit's. |
| `Unit.AddStatus(unit: Unit, ability: id, status: string(64), options?: {seconds?: number(0.025..86400), rank?: integer(1..20), source?: Unit})` | — | Puts one of an ability's statuses on the unit, friend or foe. |
| `Unit.RemoveStatus(unit: Unit, ability: id, status?: string(64))` | — | Takes the ability's status off the unit, or all of its statuses. |
| `Unit.HasStatus(unit: Unit, ability: id, status?: string(64))` | boolean | Whether the unit holds the ability's status, or any of its statuses. *(reads)* |
| `Unit.IsTurning(unit?: Unit)` | boolean | Whether the unit (any unit when absent) still turns toward a scripted facing. *(reads)* |
| `Unit.IssueFace(unit: Unit, x: cell, y: cell)` | — | Turns it toward a point. |
| `Unit.PlayAnimation(unit: Unit, animation: name(32), loop?: boolean)` | — | Plays a clip of its model (held with loop); idle ends it. Presentation only. |
| `Unit.SetAsleep(unit: Unit, asleep: boolean)` | — | Asleep with no order and its health whole, it picks no fight of its own (Warcraft III's sleeping creeps) until an order wakes it. |
| `Unit.Say(unit: Unit, line: key, options?: {seconds?: number(0.5..60), speaker?: key(80), players?: Audience})` | — | The unit says a line to an audience (everyone when absent). |

## Item

Items on the ground.

| Function | Returns | |
|---|---|---|
| `Item.Create(definition: id, x: cell, y: cell)` | Unit | An item lying on the ground. |
| `Item.GetInfo(item: id)` | table | What an item is: {kind (Equipment, Consumable), price? (a list of {item, amount}), tier?, damage?, armour?, maxHealth?, onPickup?, modifiers? (its stats by their authored names), abilities (its use among them), parts? (its recipe), usedIn (recipes it is a part of)}. *(reads)* |

## Region

The map's regions (circles).

| Function | Returns | |
|---|---|---|
| `Region.Get(id: string)` | Region | A region of the map; nil when there is none. *(reads)* |
| `Region.GetId(region: Region)` | string | Its id. *(reads)* |
| `Region.GetCenter(region: Region)` | number, number | Its middle, in cells. *(reads)* |
| `Region.GetRadius(region: Region)` | number | Its radius, in cells. *(reads)* |
| `Region.HasPoint(region: Region, x: number, y: number)` | boolean | Whether a point lies in it. *(reads)* |
| `Region.FindUnits(region: Region, filter?: UnitFilter)` | {Unit} | Living units in it (filter as Unit.Find). *(reads)* |

## Timer

Timers in game time; each fires `Timer`.

| Function | Returns | |
|---|---|---|
| `Timer.After(seconds: number(0.025..86400), name: string, data?: any)` | Timer | Fires Timer once, after that long in game time. |
| `Timer.Every(seconds: number(0.025..86400), name: string, data?: any)` | Timer | Fires Timer every that long in game time. |
| `Timer.Get(name: string)` | Timer | A running timer by name; nil when there is none. *(reads)* |
| `Timer.GetName(timer: Timer)` | string | Its name. *(reads)* |
| `Timer.GetRemaining(timer: Timer)` | number | Seconds until it fires (nil when stopped). *(reads)* |
| `Timer.Remove(timer: Timer)` | — | Stops it. |

## Event

Handlers (`Event.On`, the script's top level only) and the script's own events.

| Function | Returns | |
|---|---|---|
| `Event.Raise(name: string, data?: any)` | — | A Custom event, heard in the next run. |

## Store

What the script keeps between runs.

| Function | Returns | |
|---|---|---|
| `Store.Get(key: string)` | any | What the script kept under the key. *(reads)* |
| `Store.Set(key: string, value: any)` | — | Keeps a value (nil removes it): numbers, text, booleans, handles, lists and tables of them. |

## Vision

What players see.

| Function | Returns | |
|---|---|---|
| `Vision.Reveal(audience: Audience, x: cell, y: cell, radius: number(0.5..64), seconds: number(0.025..86400), options?: {detect?: boolean, terrain?: boolean})` | — | Shows an area to players for a while (detect: concealed units too; terrain = false: see over cliffs). |

## Doodad

The map's scenery objects.

| Function | Returns | |
|---|---|---|
| `Doodad.Get(id: string)` | Doodad? | A scenery object of the map by its id; nil when there is none. *(reads)* |
| `Doodad.Find(filter?: {near?: {x: number, y: number, radius: number(0..4096)}, assets?: id\|{id}, limit?: integer(1..100)})` | {Doodad} | Scenery objects, nearest first when near a point. *(reads)* |
| `Doodad.GetPosition(doodad: Doodad)` | number, number | Its cell, x and y. *(reads)* |
| `Doodad.GetAsset(doodad: Doodad)` | id | Its scenery asset. *(reads)* |
| `Doodad.IsVisible(doodad: Doodad)` | boolean | Whether it shows. *(reads)* |
| `Doodad.SetVisible(doodad: Doodad, visible: boolean)` | — | Shows or hides it; hidden, the ground it blocked is open (a fallen gate, a cleared rockslide). |

## Selection

What players have selected.

| Function | Returns | |
|---|---|---|
| `Selection.Set(players: Audience, units: {Unit})` | — | Selects the units for those players, once ({} clears their selection). |

## PersistentStore

What the map keeps for each player across matches.

| Function | Returns | |
|---|---|---|
| `PersistentStore.Get(player: Player, key: string)` | any | What the map keeps for the player across matches under the key. *(reads)* |
| `PersistentStore.Set(player: Player, key: string, value: any)` | — | Keeps a value for the player's next matches on this map (nil removes it): numbers, text, booleans, lists and tables of them. |
| `PersistentStore.GetKeys(player: Player)` | {string} | The keys the player's store holds, sorted. *(reads)* |
| `PersistentStore.IsAvailable(player: Player)` | boolean | Whether the player's store came from a person playing, here or online, and goes back to them. Otherwise it lasts the match only. *(reads)* |

## Rng

The match's seeded randomness.

| Function | Returns | |
|---|---|---|
| `Rng.Integer(low: integer(-1e9..1e9), high: integer(-1e9..1e9))` | integer | A whole number from low to high (the match's seeded randomness). *(reads)* |
| `Rng.Number()` | number | A number from 0 to 1. *(reads)* |
| `Rng.Pick(list: {any})` | any | One of the list. *(reads)* |

## Objective

The map's objectives.

| Function | Returns | |
|---|---|---|
| `Objective.Begin(id: string, players?: Audience)` | — | Starts an objective of the map, shown to an audience (everyone when absent). One primary objective is active for a player at a time: complete or fail it before beginning the next; optional ones (`optional: true` in map.json) run beside it. |
| `Objective.Complete(id: string)` | — | Completes an active objective. |
| `Objective.Fail(id: string)` | — | Fails an active objective. |
| `Objective.GetState(id: string)` | Enum.Objective | Active, Completed, Failed, or nil before it begins. *(reads)* |
| `Objective.SetText(line: key(500), players?: Audience)` | — | The objective line an audience's screens show (everyone's when absent). |

## Talk

Lines with portraits.

| Function | Returns | |
|---|---|---|
| `Talk.Show(speaker: key(80), portrait: id, line: key, options?: {seconds?: number(1..60), cinematic?: boolean, actor?: Unit, players?: Audience})` | — | A line with a portrait to an audience (everyone when absent): the portrait is a definition's (a unit's or hero's id), the actor, when given, a living unit of that definition who speaks it. A cinematic line holds the game until it ends, so only one person may be playing. |
| `Talk.IsBusy(players?: Audience)` | boolean | Whether a line still shows (to anyone of those players). *(reads)* |

## Scene

Scenes (`Scenes.<name>`), cinematic mode and the waits.

| Function | Returns | |
|---|---|---|
| `Scene.Play(name: name(64), options?: {skippable?: boolean, players?: Audience})` | — | Starts Scenes[name]; Escape skips it for its players (everyone when absent) unless it is not skippable. |
| `Scene.GetPlaying()` | string | The scene in play, or nil. *(reads)* |
| `Scene.SetCinematic(on: boolean)` | — | Cinematic mode: letterbox, the interface hidden, commands refused. |
| `Scene.Wait(seconds: number(0..600))` | — | A scene waits. |
| `Scene.WaitArrived(unit: Unit)` | — | A scene waits for the unit's walk to end. |
| `Scene.WaitFacing(unit?: Unit)` | — | A scene waits for turns to end. |
| `Scene.WaitLine()` | — | A scene waits for the line to end. |

## Camera

Saved cameras, shot presets, pans and fades.

| Function | Returns | |
|---|---|---|
| `Camera.Focus(players: Audience, x: cell, y: cell)` | — | Moves those players' cameras to a point, once (during play, not a scene's shot). |
| `Camera.Show(camera: string(64), seconds?: number(0..600))` | — | Cuts or blends to a saved camera. |
| `Camera.Shot(kind: Enum.Shot, subjects: {Unit\|Region}, options?: ShotOptions)` | — | A shot preset on its subjects: one unit, two, or a unit or region for a wide shot. |
| `Camera.Pan(x: cell, y: cell, seconds?: number(0..600))` | — | The saved camera looks at another point. |
| `Camera.Reset(seconds?: number(0..600), x?: cell, y?: cell)` | — | Back to the game's camera. |
| `Camera.FadeOut(seconds?: number(0..600), colour?: string)` | — | Fades to a colour (black, white or #rrggbb). |
| `Camera.FadeIn(seconds?: number(0..600), colour?: string)` | — | Fades back in. |

## Effect

Effects and lights at points.

| Function | Returns | |
|---|---|---|
| `Effect.Play(key: name(64), effect: id, x: cell, y: cell, seconds?: number(0..600))` | — | Plays an effect on the ground at a point. |
| `Effect.PlayLight(key: name(64), x: cell, y: cell, colour: string, intensity: number(0..100), radius: number(0.5..60), options?: {seconds?: number(0..600), height?: number(0..30)})` | — | A point light (white or #rrggbb), ramping on over seconds. |
| `Effect.Remove(key: name(64))` | — | Ends an effect and light at once. |

## Sound

Sounds and music for an audience.

| Function | Returns | |
|---|---|---|
| `Sound.Play(sound: id, options?: {players?: Audience, x?: number, y?: number})` | — | Plays a sound event: on the ground at x, y, else to the listener. |
| `Sound.SetMusic(sound: id, options?: {players?: Audience})` | — | Plays a music event in place of the playlist. |

## Minimap

Minimap pings for an audience.

| Function | Returns | |
|---|---|---|
| `Minimap.Ping(x: number, y: number, options?: {players?: Audience, colour?: string})` | — | Pings the minimap. |

## FloatingText

Text rising over a point for an audience.

| Function | Returns | |
|---|---|---|
| `FloatingText.Show(x: number, y: number, text: key(120)\|number, options?: {players?: Audience, colour?: string})` | — | Text rising over a point. |

## UI

The map's own interface: layouts, node settings for an audience, live bindings.

| Function | Returns | |
|---|---|---|
| `UI.Show(audience: Audience, layout: string(160))` | — | Shows a layout (the map's own, or a built-in: boss-bar, banner, countdown, scoreboard, hero-pick). |
| `UI.Hide(audience: Audience, layout: string(160))` | — | Hides a layout. |
| `UI.SetText(audience: Audience, path: string(160), text: key\|number, args?: table)` | — | A node's text: a key, its arguments by name (numbers, text, content ids for their names). |
| `UI.SetValue(audience: Audience, path: string(160), value: number(0..1))` | — | A bar's fill. |
| `UI.SetImage(audience: Audience, path: string(160), image: id(160))` | — | A node's image: an asset, or a content id (its icon). |
| `UI.SetVisible(audience: Audience, path: string(160), visible: boolean)` | — | Shows or hides a node, the stock interface's too. |
| `UI.SetEnabled(audience: Audience, path: string(160), enabled: boolean)` | — | Enables or disables a button. |
| `UI.SetList(audience: Audience, path: string(160), entries: {table})` | — | A repeat list's entries: each a table of its children's text, or {text, image, value, visible, enabled} (image an asset or a content id). |
| `UI.Bind(audience: Audience, path: string(160), binding: table)` | — | A live value each player's game computes from what it sees: {unit = u, stat = "health"\|"mana"}, {player = p, stock = id}, {timer = name}, {store = key}, {clock = true}. |

## Ai

The computer players.

| Function | Returns | |
|---|---|---|
| `Ai.SetWaves(player: Player, on: boolean)` | — | A computer player's waves on or off. |
| `Ai.SendWave(player: Player)` | — | Sends the next wave at once. |
| `Ai.SetTarget(player: Player, target: Enum.Target\|Region)` | — | Where its waves go. |
| `Ai.SetBehaviour(player: Player, behaviour: Enum.Behaviour)` | — | Its behaviour. |
| `Ai.Start(player: Player)` | — | A dormant computer player starts. |

## Campaign

Campaign variables and the campaign player's tech.

| Function | Returns | |
|---|---|---|
| `Campaign.Get(name: string)` | any | A campaign variable. *(reads)* |
| `Campaign.Set(name: string, value: any)` | — | Sets a campaign variable (a number, text or boolean). |
| `Campaign.Allow(id: id)` | — | Unlocks tech for the rest of the mission. |
| `Campaign.Forbid(id: id)` | — | Locks tech for the rest of the mission. |

## Debug

The script's log, for the map's maker; players never see it.

| Function | Returns | |
|---|---|---|
| `Debug.Log(value: any)` | — | Writes a value to the script's log (map-watch, autoplay and the game's log print it): text as it is, anything else as a literal. Players never see it, and it changes nothing: it costs none of the run's calls, and a run that fails keeps its lines. *(reads)* |

## Tables

Named tables the signatures take.

| Table | Fields | |
|---|---|---|
| `UnitFilter` | `{owners?: {Player}, definitions?: {id}, region?: Region, near?: {x: number, y: number, radius: number(0..1e6)}, heroes?: boolean, kinds?: {Enum.Kind}, visibleTo?: Player, limit?: integer(1..1000)}` | Which living units and buildings a search finds; every field narrows it. |
| `Bonus` | `{maxHealth?: number(-1e5..1e5), maxMana?: number(-1e5..1e5), damage?: number(-1e4..1e4), armour?: number(-1000..1000), healthRegen?: number(-1000..1000), manaRegen?: number(-1000..1000), attackSpeed?: number(-100..1000), moveSpeed?: number(-100..1000), damagePercent?: number(-100..1000)}` | A unit's own stat bonuses: regeneration a second, speeds and damagePercent in percent. |
| `ShotOptions` | `{side?: Enum.Side, distance?: number(1..400), height?: number(-20..200), fov?: number(10..100), roll?: number(-90..90), seconds?: number(0..600)}` | How a shot frames its subjects, and the seconds it blends in. |

## Enum

Each value is its own name (`Enum.Shot.Over == "Over"`).

| Enum | Values |
|---|---|
| `Enum.Event` | MatchStart, Tick, Timer, UnitDied, UnitCreated, UnitEnteredRegion, UnitLeftRegion, ItemSold, ItemPickedUp, HeroLeveled, PlayerDefeated, UIAction, ObjectiveChanged, MatchEnded, ChatMessage, UnitDamaged, AbilityCast, ResearchCompleted, UnitTrained, ConstructionFinished, UnitClicked, Custom |
| `Enum.Objective` | Active, Completed, Failed |
| `Enum.Behaviour` | Passive, Base, Waves, Skirmish |
| `Enum.Target` | Base, Nearest |
| `Enum.Shot` | Single, Over, Two, Wide |
| `Enum.Side` | Left, Right |
| `Enum.Audience` | All |
| `Enum.Alliance` | Ally, Enemy, Team, Neutral |
| `Enum.Kind` | Unit, Building, Item |
| `Enum.Order` | Move, AttackMove, Hold, Patrol, Follow, Attack, Garrison, Gather, Construct, Cast, Pickup, Deliver, Courier |

## Events

`Event.On(Enum.Event.<Name>, handler, filter?)`. A filter's plural field matches the payload's singular one against a list (`units = {a, b}`), a singular field one value (`region = r`).

| Event | Payload |
|---|---|
| `MatchStart` | — |
| `Tick` | tick: integer, seconds: number |
| `Timer` | timer: Timer, name: string, data: any |
| `UnitDied` | unit: Unit, definition: id, owner: Player, hero: boolean, killer?: Player, killerUnit?: Unit, x: number, y: number |
| `UnitCreated` | unit: Unit, definition: id, owner: Player |
| `UnitEnteredRegion` | unit: Unit, region: Region, owner: Player |
| `UnitLeftRegion` | unit: Unit, region: Region, owner: Player |
| `ItemSold` | ware: id, buyer: Unit, shop: Unit, player: Player |
| `ItemPickedUp` | unit: Unit, owner: Player, item: id |
| `HeroLeveled` | unit: Unit, owner: Player, level: integer |
| `PlayerDefeated` | player: Player |
| `UIAction` | player: Player, node: string, action: string, index?: integer |
| `ObjectiveChanged` | id: string, state: Enum.Objective |
| `MatchEnded` | winners: {Player} |
| `ChatMessage` | player: Player, text: string |
| `UnitDamaged` | unit: Unit, owner: Player, definition: id, amount: integer, source?: Unit, sourceOwner?: Player, attack: boolean |
| `AbilityCast` | unit: Unit, owner: Player, ability: id, target?: Unit, x: number, y: number, item?: id |
| `ResearchCompleted` | player: Player, research: id, building: Unit |
| `UnitTrained` | unit: Unit, owner: Player, definition: id, building: Unit |
| `ConstructionFinished` | unit: Unit, owner: Player, definition: id |
| `UnitClicked` | unit: Unit, player: Player |
| `Custom` | name: string, data: any |
