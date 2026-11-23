//! The map script API's spec (docs/scripting.md, D202): every function of every namespace,
//! whether it only reads, its arguments and returns as typed signatures, and what it does;
//! the `Enum` tables; the events and their payloads. The sandbox builds its namespaces from
//! it, the API refuses anything else, and the reference docs and the editor's
//! autocomplete are generated from it.
//!
//! Signatures read `name: Type` (`name?: Type` when optional, at the end), types being
//! `Unit`, `Player`, `Team`, `Region`, `Timer`, `number`, `integer`, `string`, `boolean`,
//! `id` (a content id), `key` (a text key), `table`, `any`, `Enum.<Name>`, `{Type}` (a list)
//! and `A|B`.

/// One function of the API.
#[derive(Debug, Clone, Copy)]
pub struct Function {
    /// `Namespace.Function`.
    pub name: &'static str,
    /// Only reads: allowed at the script's top level, and no statement inside a scene.
    pub query: bool,
    pub args: &'static str,
    pub returns: &'static str,
    pub doc: &'static str,
}

const fn f(
    name: &'static str,
    query: bool,
    args: &'static str,
    returns: &'static str,
    doc: &'static str,
) -> Function {
    Function {
        name,
        query,
        args,
        returns,
        doc,
    }
}

const Q: bool = true;
const S: bool = false;

/// Every function, by namespace.
pub const FUNCTIONS: &[Function] = &[
    // Match.
    f(
        "Match.GetTime",
        Q,
        "",
        "number",
        "Seconds of game time since the match began.",
    ),
    f(
        "Match.GetTick",
        Q,
        "",
        "integer",
        "The game tick (40 a second).",
    ),
    f(
        "Match.Win",
        S,
        "who?: Player|Team",
        "",
        "The player's (or team's) side wins; player 1's when absent.",
    ),
    f(
        "Match.Lose",
        S,
        "who?: Player|Team",
        "",
        "The player's (or team's) side loses; player 1's when absent.",
    ),
    f(
        "Match.SetRewardRates",
        S,
        "gold: number, experience: number",
        "",
        "Percent of the authored kill bounties and experience paid from now on (100 each by default; a Turbo mode sets 200).",
    ),
    f(
        "Match.GetOption",
        Q,
        "id: string",
        "string?",
        "The choice the lobby made for one of the map's options (its default when none); nil for an option the map does not declare.",
    ),
    f(
        "Match.IsCampaign",
        Q,
        "",
        "boolean",
        "Whether this is a campaign mission.",
    ),
    f(
        "Match.GetDifficulty",
        Q,
        "",
        "string",
        "The campaign's difficulty (easy, normal, hard).",
    ),
    // Player.
    f(
        "Player.Get",
        Q,
        "number: integer",
        "Player",
        "Player 1 to 32.",
    ),
    f("Player.None", Q, "", "Player", "Nobody: the neutral owner."),
    f(
        "Player.GetAll",
        Q,
        "",
        "{Player}",
        "The players seated in this match.",
    ),
    f(
        "Player.GetNumber",
        Q,
        "player: Player",
        "integer",
        "1 to 32 (0 for nobody).",
    ),
    f(
        "Player.GetTeam",
        Q,
        "player: Player",
        "Team",
        "The player's team.",
    ),
    f(
        "Player.IsAlly",
        Q,
        "player: Player, other: Player",
        "boolean",
        "Whether the two share a side.",
    ),
    f(
        "Player.IsEnemy",
        Q,
        "player: Player, other: Player",
        "boolean",
        "Whether the two are foes.",
    ),
    f(
        "Player.GetStock",
        Q,
        "player: Player, item: id",
        "integer",
        "How much of a currency the player holds.",
    ),
    f(
        "Player.AddStock",
        S,
        "player: Player, item: id, amount: integer",
        "",
        "Adds a currency (takes it with a negative amount, never below nothing).",
    ),
    f(
        "Player.SetStock",
        S,
        "player: Player, item: id, amount: integer",
        "",
        "Sets how much of a currency the player holds.",
    ),
    f(
        "Player.IsComputer",
        Q,
        "player: Player",
        "boolean",
        "Whether a computer plays the seat.",
    ),
    f(
        "Player.GetHeroes",
        Q,
        "player: Player",
        "{Unit}",
        "The player's heroes, fallen ones too (never images).",
    ),
    f(
        "Player.CountUnits",
        Q,
        "player: Player, definition: id",
        "integer",
        "Living, finished units or buildings of a definition.",
    ),
    f(
        "Player.FindUnits",
        Q,
        "player: Player, filter?: table",
        "{Unit}",
        "The player's units matching a filter (see Unit.Find).",
    ),
    f(
        "Player.AddResearch",
        S,
        "player: Player, research: id",
        "",
        "The player knows a research as if finished: its stat bonuses and ranks apply to their units. Maps change stats this way.",
    ),
    f(
        "Player.RemoveResearch",
        S,
        "player: Player, research: id",
        "",
        "The player loses a research and its bonuses.",
    ),
    f(
        "Player.HasResearch",
        Q,
        "player: Player, research: id",
        "boolean",
        "Whether the player knows the research.",
    ),
    f(
        "Player.SetAlliance",
        S,
        "player: Player, other: Player, alliance: Enum.Alliance",
        "",
        "Makes two players allies or enemies whatever their teams, or (Team) as the lobby set them. Victory still counts the lobby's teams.",
    ),
    f(
        "Player.GetAlliance",
        Q,
        "player: Player, other: Player",
        "Enum.Alliance",
        "How two players stand: Ally (or the same player), Enemy or Neutral.",
    ),
    f(
        "Player.ShareVision",
        S,
        "player: Player, other: Player, on: boolean",
        "",
        "The other player sees what the player sees, or stops.",
    ),
    // Team.
    f(
        "Team.Get",
        Q,
        "number: integer",
        "Team",
        "A lobby team (1 to 4).",
    ),
    f(
        "Team.GetNumber",
        Q,
        "team: Team",
        "integer",
        "The team's number.",
    ),
    f(
        "Team.GetPlayers",
        Q,
        "team: Team",
        "{Player}",
        "The seated players of the team.",
    ),
    // Unit.
    f(
        "Unit.Get",
        Q,
        "name: string",
        "Unit",
        "A map placement or a unit the script made, by name; nil when there is none.",
    ),
    f(
        "Unit.Create",
        S,
        "definition: id, owner: Player, x: number, y: number, options?: table",
        "Unit",
        "A unit or complete building, from the next tick (options facing, camp).",
    ),
    f(
        "Unit.Spawn",
        S,
        "unit: Unit",
        "",
        "Brings in a placement the map holds for the script.",
    ),
    f(
        "Unit.Remove",
        S,
        "unit: Unit",
        "",
        "Takes the unit out of the match without a death.",
    ),
    f(
        "Unit.Find",
        Q,
        "filter?: table",
        "{Unit}",
        "Living units and buildings: filter owners, definitions, region, near {x, y, radius}, heroes, kinds (unit, building, item), limit (at most 100).",
    ),
    f(
        "Unit.FindNearest",
        Q,
        "x: number, y: number, filter?: table",
        "Unit",
        "The nearest living unit or building to a point that matches the filter (as Unit.Find); nil when none.",
    ),
    f(
        "Unit.IsValid",
        Q,
        "unit: Unit",
        "boolean",
        "Whether the unit exists (alive, fallen or placed for later).",
    ),
    f(
        "Unit.IsAlive",
        Q,
        "unit: Unit",
        "boolean",
        "Whether it stands and lives.",
    ),
    f(
        "Unit.IsHero",
        Q,
        "unit: Unit",
        "boolean",
        "Whether it is a hero (an image of one is not).",
    ),
    f(
        "Unit.IsBuilding",
        Q,
        "unit: Unit",
        "boolean",
        "Whether it is a building.",
    ),
    f(
        "Unit.IsItem",
        Q,
        "unit: Unit",
        "boolean",
        "Whether it is an item lying on the ground.",
    ),
    f(
        "Unit.GetInfo",
        Q,
        "unit: Unit",
        "table",
        "{name, definition, owner, health, maxHealth, mana, maxMana, level, hero, building, x, y, facing}; nil when gone.",
    ),
    f(
        "Unit.GetName",
        Q,
        "unit: Unit",
        "string",
        "The name the script knows it by.",
    ),
    f(
        "Unit.GetDefinition",
        Q,
        "unit: Unit",
        "id",
        "Its definition.",
    ),
    f("Unit.GetOwner", Q, "unit: Unit", "Player", "Who holds it."),
    f(
        "Unit.SetOwner",
        S,
        "unit: Unit, owner: Player",
        "",
        "Hands a military unit to another player.",
    ),
    f(
        "Unit.GetHealth",
        Q,
        "unit: Unit",
        "integer",
        "Its health (nil when gone).",
    ),
    f(
        "Unit.GetMaxHealth",
        Q,
        "unit: Unit",
        "integer",
        "Its most health.",
    ),
    f(
        "Unit.SetHealth",
        S,
        "unit: Unit, health: integer",
        "",
        "Sets its health (at least 1, at most its most).",
    ),
    f(
        "Unit.Heal",
        S,
        "unit: Unit, amount: integer",
        "",
        "Restores that much health.",
    ),
    f(
        "Unit.GetMana",
        Q,
        "unit: Unit",
        "integer",
        "Its mana (nil when it has none).",
    ),
    f(
        "Unit.SetMana",
        S,
        "unit: Unit, mana: integer",
        "",
        "Sets its mana (at most its pool).",
    ),
    f(
        "Unit.Damage",
        S,
        "unit: Unit, amount: integer, source?: Unit",
        "boolean",
        "Deals damage, as from the source when given.",
    ),
    f("Unit.Kill", S, "unit: Unit", "boolean", "Kills it."),
    f(
        "Unit.Recover",
        S,
        "unit: Unit",
        "",
        "Restores its health and mana.",
    ),
    f(
        "Unit.GetPosition",
        Q,
        "unit: Unit",
        "number, number",
        "Where it stands, in cells.",
    ),
    f(
        "Unit.SetPosition",
        S,
        "unit: Unit, x: number, y: number",
        "",
        "Puts it there at once, ending what it does.",
    ),
    f(
        "Unit.GetFacing",
        Q,
        "unit: Unit",
        "number",
        "Degrees it faces, clockwise from north.",
    ),
    f(
        "Unit.SetFacing",
        S,
        "unit: Unit, degrees: number",
        "",
        "Turns it at once.",
    ),
    f(
        "Unit.GetLevel",
        Q,
        "unit: Unit",
        "integer",
        "A hero's level.",
    ),
    f(
        "Unit.AddExperience",
        S,
        "unit: Unit, amount: integer",
        "",
        "Experience for a hero, up to its last level (and a campaign's level cap).",
    ),
    f(
        "Unit.Revive",
        S,
        "unit: Unit, x: number, y: number",
        "",
        "A fallen hero stands again there, whole.",
    ),
    f(
        "Unit.Transform",
        S,
        "unit: Unit, definition: id, owner: Player, camp?: string",
        "boolean",
        "Turns an ordinary unit into another.",
    ),
    f(
        "Unit.GetItems",
        Q,
        "unit: Unit",
        "{id}",
        "The items a hero carries, in slot order.",
    ),
    f(
        "Unit.SetBonus",
        S,
        "unit: Unit, bonus: table",
        "",
        "The unit's own stat bonuses, replacing earlier ones: maxHealth, maxMana, damage, armor, healthRegen, manaRegen (a second), attackSpeed, moveSpeed, damagePercent (percent). Health and mana keep their share.",
    ),
    f(
        "Unit.SetStat",
        S,
        "unit: Unit, stat: string, value?: number, bonus?: number",
        "",
        "One of the map's stats (mission.stats) shown for the unit when selected, with the part of it that is a bonus; nil clears it.",
    ),
    f(
        "Unit.GetWareStock",
        Q,
        "unit: Unit, item: id",
        "integer",
        "How many of a ware a shop has left.",
    ),
    f(
        "Unit.SetWareStock",
        S,
        "unit: Unit, item: id, count: integer",
        "",
        "How many of a ware a shop has left; 0 sells it out until it restocks.",
    ),
    f(
        "Unit.GetItemCharges",
        Q,
        "unit: Unit, item: id",
        "integer",
        "The charges shown on an item a hero carries; nil without.",
    ),
    f(
        "Unit.SetItemCharges",
        S,
        "unit: Unit, item: id, charges?: integer",
        "",
        "Sets the charges shown on an item a hero carries (nil clears them); a script's own count, such as Spark Reed's.",
    ),
    f(
        "Unit.HasItem",
        Q,
        "unit: Unit, item: id",
        "boolean",
        "Whether a hero carries the item.",
    ),
    f(
        "Unit.GiveItem",
        S,
        "unit: Unit, item: id",
        "boolean",
        "Puts the item in a free slot.",
    ),
    f(
        "Unit.TakeItem",
        S,
        "unit: Unit, item: id",
        "boolean",
        "Takes the item away.",
    ),
    f(
        "Unit.IsInRegion",
        Q,
        "unit: Unit, region: Region",
        "boolean",
        "Whether it stands in the region.",
    ),
    f(
        "Unit.HasArrived",
        Q,
        "unit: Unit, x: number, y: number",
        "boolean",
        "Whether it stands there with nothing to do.",
    ),
    f(
        "Unit.IssueMove",
        S,
        "unit: Unit, x: number, y: number",
        "",
        "Orders a walk.",
    ),
    f(
        "Unit.IssueAttackMove",
        S,
        "unit: Unit, x: number, y: number",
        "",
        "Orders an attack-move.",
    ),
    f(
        "Unit.IssueAttack",
        S,
        "unit: Unit, target: Unit",
        "",
        "Orders an attack on a target.",
    ),
    f(
        "Unit.IssueFollow",
        S,
        "unit: Unit, target: Unit",
        "",
        "Orders it to follow a unit.",
    ),
    f("Unit.IssueStop", S, "unit: Unit", "", "Stops what it does."),
    f(
        "Unit.IssueRoute",
        S,
        "unit: Unit, regions: {Region}",
        "",
        "Attack-moves through the regions in turn (a lane).",
    ),
    f(
        "Unit.IssueCast",
        S,
        "unit: Unit, binding: string, target?: Unit|number, y?: number",
        "",
        "Orders an ability by its binding on the unit: at a unit, a point (x, y), or itself when no target; the unit walks into range first.",
    ),
    f(
        "Unit.GetAbilities",
        Q,
        "unit: Unit",
        "{table}",
        "Its abilities in order, each {binding, ability, rank, cooldown}: rank 0 is not learned, cooldown the seconds until ready.",
    ),
    f(
        "Unit.GetAbilityRank",
        Q,
        "unit: Unit, binding: string",
        "integer",
        "The rank learned of the ability (0: not learned).",
    ),
    f(
        "Unit.SetAbilityRank",
        S,
        "unit: Unit, binding: string, rank: integer",
        "",
        "Sets the rank learned of the ability, 0 to its last.",
    ),
    f(
        "Unit.GetCooldown",
        Q,
        "unit: Unit, ability: id",
        "number",
        "Seconds until the ability is ready again (0: ready).",
    ),
    f(
        "Unit.ResetCooldown",
        S,
        "unit: Unit, ability?: id",
        "",
        "Makes the ability ready again, or all of the unit's.",
    ),
    f(
        "Unit.AddStatus",
        S,
        "unit: Unit, ability: id, status: string, options?: table",
        "",
        "Puts one of an ability's statuses on the unit, friend or foe (options seconds, rank, source).",
    ),
    f(
        "Unit.RemoveStatus",
        S,
        "unit: Unit, ability: id, status?: string",
        "",
        "Takes the ability's status off the unit, or all of its statuses.",
    ),
    f(
        "Unit.HasStatus",
        Q,
        "unit: Unit, ability: id, status?: string",
        "boolean",
        "Whether the unit holds the ability's status, or any of its statuses.",
    ),
    f(
        "Unit.IsTurning",
        Q,
        "unit?: Unit",
        "boolean",
        "Whether the unit (any unit when absent) still turns toward a scripted facing.",
    ),
    f(
        "Unit.IssueFace",
        S,
        "unit: Unit, x: number, y: number",
        "",
        "Turns it toward a point.",
    ),
    f(
        "Unit.Animate",
        S,
        "unit: Unit, animation: string, loop?: boolean",
        "",
        "Plays a clip of its model (held with loop).",
    ),
    f(
        "Unit.GetClicks",
        Q,
        "unit: Unit",
        "integer",
        "How often player 1 clicked it.",
    ),
    // Item.
    f(
        "Item.Create",
        S,
        "definition: id, x: number, y: number",
        "Unit",
        "An item lying on the ground.",
    ),
    // Region.
    f(
        "Region.Get",
        Q,
        "id: string",
        "Region",
        "A region of the map; nil when there is none.",
    ),
    f("Region.GetId", Q, "region: Region", "string", "Its id."),
    f(
        "Region.GetCenter",
        Q,
        "region: Region",
        "number, number",
        "Its middle, in cells.",
    ),
    f(
        "Region.GetRadius",
        Q,
        "region: Region",
        "number",
        "Its radius, in cells.",
    ),
    f(
        "Region.Contains",
        Q,
        "region: Region, x: number, y: number",
        "boolean",
        "Whether a point lies in it.",
    ),
    f(
        "Region.FindUnits",
        Q,
        "region: Region, filter?: table",
        "{Unit}",
        "Living units in it (filter as Unit.Find).",
    ),
    // Timer.
    f(
        "Timer.After",
        S,
        "seconds: number, name: string, data?: any",
        "Timer",
        "Fires Timer once, after that long in game time.",
    ),
    f(
        "Timer.Every",
        S,
        "seconds: number, name: string, data?: any",
        "Timer",
        "Fires Timer every that long in game time.",
    ),
    f(
        "Timer.Get",
        Q,
        "name: string",
        "Timer",
        "A running timer by name; nil when there is none.",
    ),
    f("Timer.GetName", Q, "timer: Timer", "string", "Its name."),
    f(
        "Timer.GetRemaining",
        Q,
        "timer: Timer",
        "number",
        "Seconds until it fires (nil when stopped).",
    ),
    f("Timer.Cancel", S, "timer: Timer", "", "Stops it."),
    // Event (Event.On lives in the sandbox).
    f(
        "Event.Raise",
        S,
        "name: string, data?: any",
        "",
        "A Custom event, heard in the next run.",
    ),
    // Store.
    f(
        "Store.Get",
        Q,
        "key: string",
        "any",
        "What the script kept under the key.",
    ),
    f(
        "Store.Set",
        S,
        "key: string, value: any",
        "",
        "Keeps a value (nil removes it): numbers, text, booleans, handles, lists and tables of them.",
    ),
    f(
        "Camera.Focus",
        S,
        "players: Player|Team|{Player}, x: number, y: number",
        "",
        "Moves those players' cameras to a point, once (during play, not a scene's shot).",
    ),
    f(
        "Selection.Set",
        S,
        "players: Player|Team|{Player}, units: {Unit}",
        "",
        "Selects the units for those players, once ({} clears their selection).",
    ),
    // Doodad.
    f(
        "Doodad.Get",
        Q,
        "id: string",
        "Doodad?",
        "A scenery object of the map by its id; nil when there is none.",
    ),
    f(
        "Doodad.Find",
        Q,
        "filter?: table",
        "{Doodad}",
        "Scenery objects: filter near {x, y, radius} (nearest first), assets, limit (at most 100).",
    ),
    f(
        "Doodad.GetPosition",
        Q,
        "doodad: Doodad",
        "number, number",
        "Its cell, x and y.",
    ),
    f(
        "Doodad.GetAsset",
        Q,
        "doodad: Doodad",
        "id",
        "Its scenery asset.",
    ),
    f(
        "Doodad.IsVisible",
        Q,
        "doodad: Doodad",
        "boolean",
        "Whether it shows.",
    ),
    f(
        "Doodad.SetVisible",
        S,
        "doodad: Doodad, visible: boolean",
        "",
        "Shows or hides it; hidden, the ground it blocked is open (a fallen gate, a cleared rockslide).",
    ),
    // Vision.
    f(
        "Vision.Reveal",
        S,
        "audience: Audience, x: number, y: number, radius: number, seconds: number, options?: table",
        "",
        "Shows an area to players for a while (options detect: concealed units too; terrain = false: see over cliffs).",
    ),
    // PersistentStore.
    f(
        "PersistentStore.Get",
        Q,
        "player: Player, key: string",
        "any",
        "What the map keeps for the player across matches under the key.",
    ),
    f(
        "PersistentStore.Set",
        S,
        "player: Player, key: string, value: any",
        "",
        "Keeps a value for the player's next matches on this map (nil removes it): numbers, text, booleans, lists and tables of them.",
    ),
    f(
        "PersistentStore.GetKeys",
        Q,
        "player: Player",
        "{string}",
        "The keys the player's store holds, sorted.",
    ),
    f(
        "PersistentStore.IsAvailable",
        Q,
        "player: Player",
        "boolean",
        "Whether the player's store came from their file and goes back to it: a person playing on this machine. Otherwise it lasts the match only.",
    ),
    // Rng.
    f(
        "Rng.Integer",
        Q,
        "low: integer, high: integer",
        "integer",
        "A whole number from low to high (the match's seeded randomness).",
    ),
    f("Rng.Number", Q, "", "number", "A number from 0 to 1."),
    f("Rng.Pick", Q, "list: {any}", "any", "One of the list."),
    // Objective.
    f(
        "Objective.Begin",
        S,
        "id: string",
        "",
        "Starts an objective of the map.",
    ),
    f(
        "Objective.Complete",
        S,
        "id: string",
        "",
        "Completes an active objective.",
    ),
    f(
        "Objective.Fail",
        S,
        "id: string",
        "",
        "Fails an active objective.",
    ),
    f(
        "Objective.GetState",
        Q,
        "id: string",
        "Enum.Objective",
        "Active, Completed, Failed, or nil before it begins.",
    ),
    f(
        "Objective.SetText",
        S,
        "line: key",
        "",
        "The objective line the screen shows.",
    ),
    // Talk.
    f(
        "Talk.Say",
        S,
        "speaker: key, portrait: id, line: key, options?: table",
        "",
        "A line with a portrait (options seconds, cinematic, actor).",
    ),
    f(
        "Talk.Speak",
        S,
        "unit: Unit, line: key, options?: table",
        "",
        "The unit says a line (options seconds, speaker).",
    ),
    f(
        "Talk.IsBusy",
        Q,
        "",
        "boolean",
        "Whether a line is still showing.",
    ),
    // Scene.
    f(
        "Scene.Play",
        S,
        "name: string, options?: table",
        "",
        "Starts Scenes[name] (options skippable).",
    ),
    f(
        "Scene.GetPlaying",
        Q,
        "",
        "string",
        "The scene in play, or nil.",
    ),
    f(
        "Scene.SetCinematic",
        S,
        "on: boolean",
        "",
        "Cinematic mode: letterbox, the interface hidden, commands refused.",
    ),
    f("Scene.Wait", S, "seconds: number", "", "A scene waits."),
    f(
        "Scene.WaitArrived",
        S,
        "unit: Unit",
        "",
        "A scene waits for the unit's walk to end.",
    ),
    f(
        "Scene.WaitFacing",
        S,
        "unit?: Unit",
        "",
        "A scene waits for turns to end.",
    ),
    f(
        "Scene.WaitLine",
        S,
        "",
        "",
        "A scene waits for the line to end.",
    ),
    f(
        "Scene.Begin",
        S,
        "x: number, y: number",
        "",
        "A scripted camera scene at a point (commands refused).",
    ),
    f(
        "Scene.Follow",
        S,
        "unit: Unit",
        "",
        "A scripted camera scene on a unit.",
    ),
    f("Scene.End", S, "", "", "Ends a scripted camera scene."),
    // Camera.
    f(
        "Camera.To",
        S,
        "camera: string, seconds?: number",
        "",
        "Cuts or blends to a saved camera.",
    ),
    f(
        "Camera.Shot",
        S,
        "kind: Enum.Shot, subjects: {Unit|Region}, options?: table",
        "",
        "A shot preset on actors (options side (Enum.Side), distance, height, fov, roll, seconds).",
    ),
    f(
        "Camera.Pan",
        S,
        "x: number, y: number, seconds?: number",
        "",
        "The saved camera looks at another point.",
    ),
    f(
        "Camera.Reset",
        S,
        "seconds?: number, x?: number, y?: number",
        "",
        "Back to the game's camera.",
    ),
    f(
        "Camera.FadeOut",
        S,
        "seconds?: number, colour?: string",
        "",
        "Fades to a colour.",
    ),
    f(
        "Camera.FadeIn",
        S,
        "seconds?: number, colour?: string",
        "",
        "Fades back in.",
    ),
    // Effect.
    f(
        "Effect.Play",
        S,
        "key: string, effect: id, x: number, y: number, seconds?: number",
        "",
        "Plays an effect on the ground at a point.",
    ),
    f(
        "Effect.Light",
        S,
        "key: string, x: number, y: number, colour: string, intensity: number, radius: number, options?: table",
        "",
        "A point light (options seconds, height).",
    ),
    f(
        "Effect.Stop",
        S,
        "key: string",
        "",
        "Ends an effect and light at once.",
    ),
    // Sound, Minimap, FloatingText: what an audience hears and sees once (options players:
    // a Player, a Team or a list of players; everyone when absent).
    f(
        "Sound.Play",
        S,
        "sound: id, options?: table",
        "",
        "Plays a sound event (options players, x, y: on the ground there, else to the listener).",
    ),
    f(
        "Sound.SetMusic",
        S,
        "sound: id, options?: table",
        "",
        "Plays a music event in place of the playlist (options players).",
    ),
    f(
        "Minimap.Ping",
        S,
        "x: number, y: number, options?: table",
        "",
        "Pings the minimap (options players, colour).",
    ),
    f(
        "FloatingText.Show",
        S,
        "x: number, y: number, text: key|number, options?: table",
        "",
        "Text rising over a point (options players, colour).",
    ),
    // UI: the map's own interface. Every call names its audience first: Enum.Audience.All,
    // a Player, a Team or a list of players. Paths join node ids from a layout's name
    // ("boss-bar/health"); stock interface nodes are addressed the same way ("hud/...").
    f(
        "UI.Show",
        S,
        "audience: Audience, layout: string",
        "",
        "Shows a layout (the map's own, or a built-in: boss-bar, banner, countdown, scoreboard, hero-pick).",
    ),
    f(
        "UI.Hide",
        S,
        "audience: Audience, layout: string",
        "",
        "Hides a layout.",
    ),
    f(
        "UI.SetText",
        S,
        "audience: Audience, path: string, text: key|number, args?: table",
        "",
        "A node's text: a key, its arguments by name (numbers, text, content ids for their names).",
    ),
    f(
        "UI.SetValue",
        S,
        "audience: Audience, path: string, value: number",
        "",
        "A bar's fill, 0 to 1.",
    ),
    f(
        "UI.SetImage",
        S,
        "audience: Audience, path: string, image: id",
        "",
        "A node's image: an asset, or a content id (its icon).",
    ),
    f(
        "UI.SetVisible",
        S,
        "audience: Audience, path: string, visible: boolean",
        "",
        "Shows or hides a node, the stock interface's too.",
    ),
    f(
        "UI.SetEnabled",
        S,
        "audience: Audience, path: string, enabled: boolean",
        "",
        "Enables or disables a button.",
    ),
    f(
        "UI.SetList",
        S,
        "audience: Audience, path: string, entries: {table}",
        "",
        "A repeat list's entries: each a table of its children's text, or {text, image, value, visible, enabled} (image an asset or a content id).",
    ),
    f(
        "UI.Bind",
        S,
        "audience: Audience, path: string, binding: table",
        "",
        "A live value each player's game computes from what it sees: {unit = u, stat = \"health\"|\"mana\"}, {player = p, stock = id}, {timer = name}, {store = key}, {clock = true}.",
    ),
    // Ai.
    f(
        "Ai.SetWaves",
        S,
        "player: Player, on: boolean",
        "",
        "A computer player's waves on or off.",
    ),
    f(
        "Ai.AttackNow",
        S,
        "player: Player",
        "",
        "Sends the next wave at once.",
    ),
    f(
        "Ai.SetTarget",
        S,
        "player: Player, target: Enum.Target|Region",
        "",
        "Where its waves go.",
    ),
    f(
        "Ai.SetBehaviour",
        S,
        "player: Player, behaviour: Enum.Behaviour",
        "",
        "Its behaviour.",
    ),
    f(
        "Ai.Wake",
        S,
        "player: Player",
        "",
        "A dormant computer player starts.",
    ),
    // Campaign.
    f(
        "Campaign.Get",
        Q,
        "name: string",
        "any",
        "A campaign variable.",
    ),
    f(
        "Campaign.Set",
        S,
        "name: string, value: any",
        "",
        "Sets a campaign variable (a number, text or boolean).",
    ),
    f(
        "Campaign.Allow",
        S,
        "id: id",
        "",
        "Unlocks tech for the rest of the mission.",
    ),
    f(
        "Campaign.Forbid",
        S,
        "id: id",
        "",
        "Locks tech for the rest of the mission.",
    ),
];

/// The `Enum` tables: each value is its own name.
pub const ENUMS: &[(&str, &[&str])] = &[
    (
        "Event",
        &[
            "MatchStart",
            "Tick",
            "Timer",
            "UnitDied",
            "UnitCreated",
            "UnitEnteredRegion",
            "UnitLeftRegion",
            "ItemSold",
            "ItemPickedUp",
            "HeroLeveled",
            "PlayerDefeated",
            "UIAction",
            "ObjectiveChanged",
            "MatchEnded",
            "ChatMessage",
            "UnitDamaged",
            "AbilityCast",
            "ResearchCompleted",
            "UnitTrained",
            "ConstructionFinished",
            "Custom",
        ],
    ),
    ("Objective", &["Active", "Completed", "Failed"]),
    ("Behaviour", &["Passive", "Base", "Waves", "Skirmish"]),
    ("Target", &["Base", "Nearest"]),
    ("Shot", &["Single", "Over", "Two", "Wide"]),
    ("Side", &["Left", "Right"]),
    ("Audience", &["All"]),
    ("Alliance", &["Ally", "Enemy", "Team", "Neutral"]),
];

/// The events and their payload fields (docs, the editor's completion).
pub const EVENTS: &[(&str, &str)] = &[
    ("MatchStart", ""),
    ("Tick", "tick: integer, seconds: number"),
    ("Timer", "timer: Timer, name: string, data: any"),
    (
        "UnitDied",
        "unit: Unit, definition: id, owner: Player, hero: boolean, killer?: Player, killerUnit?: Unit, x: number, y: number",
    ),
    ("UnitCreated", "unit: Unit, definition: id, owner: Player"),
    (
        "UnitEnteredRegion",
        "unit: Unit, region: Region, owner: Player",
    ),
    (
        "UnitLeftRegion",
        "unit: Unit, region: Region, owner: Player",
    ),
    (
        "ItemSold",
        "ware: id, buyer: Unit, shop: Unit, player: Player",
    ),
    ("ItemPickedUp", "unit: Unit, owner: Player, item: id"),
    ("HeroLeveled", "unit: Unit, owner: Player, level: integer"),
    ("PlayerDefeated", "player: Player"),
    (
        "UIAction",
        "player: Player, node: string, action: string, index?: integer",
    ),
    ("ObjectiveChanged", "id: string, state: Enum.Objective"),
    ("MatchEnded", "winners: {Player}"),
    ("ChatMessage", "player: Player, text: string"),
    (
        "UnitDamaged",
        "unit: Unit, owner: Player, definition: id, amount: integer, source?: Unit, sourceOwner?: Player, attack: boolean",
    ),
    (
        "AbilityCast",
        "unit: Unit, owner: Player, ability: id, target?: Unit, x: number, y: number, item?: id",
    ),
    (
        "ResearchCompleted",
        "player: Player, research: id, building: Unit",
    ),
    (
        "UnitTrained",
        "unit: Unit, owner: Player, definition: id, building: Unit",
    ),
    (
        "ConstructionFinished",
        "unit: Unit, owner: Player, definition: id",
    ),
    ("Custom", "name: string, data: any"),
];

/// Every function's qualified name, for the sandbox.
pub fn names() -> Vec<&'static str> {
    FUNCTIONS.iter().map(|f| f.name).collect()
}

/// The function of that name.
pub fn function(name: &str) -> Option<&'static Function> {
    FUNCTIONS.iter().find(|f| f.name == name)
}

/// Each namespace's one line, in the reference's order.
pub const NAMESPACES: &[(&str, &str)] = &[
    (
        "Match",
        "The match itself: its clock, its end, how it is played.",
    ),
    ("Player", "The seats: their stock, heroes, units and sides."),
    ("Team", "The sides players play on."),
    (
        "Unit",
        "Units, buildings and items lying on the ground: reading, changing and ordering them.",
    ),
    ("Item", "Items on the ground."),
    ("Region", "The map's regions (circles)."),
    ("Timer", "Timers in game time; each fires `Timer`."),
    (
        "Event",
        "Handlers (`Event.On`, the script's top level only) and the script's own events.",
    ),
    ("Store", "What the script keeps between runs."),
    ("Vision", "What players see."),
    ("Doodad", "The map's scenery objects."),
    ("Selection", "What players have selected."),
    (
        "PersistentStore",
        "What the map keeps for each player across matches.",
    ),
    ("Rng", "The match's seeded randomness."),
    ("Objective", "The map's objectives."),
    ("Talk", "Lines with portraits and lines units speak."),
    (
        "Scene",
        "Scenes (`Scenes.<name>`), cinematic mode and the waits.",
    ),
    ("Camera", "Saved cameras, shot presets, pans and fades."),
    ("Effect", "Effects and lights at points."),
    ("Sound", "Sounds and music for an audience."),
    ("Minimap", "Minimap pings for an audience."),
    ("FloatingText", "Text rising over a point for an audience."),
    (
        "UI",
        "The map's own interface: layouts, node settings for an audience, live bindings.",
    ),
    ("Ai", "The computer players."),
    (
        "Campaign",
        "Campaign variables and the campaign player's tech.",
    ),
];

/// The handle kinds whose namespace's functions are their methods.
const HANDLES: [&str; 6] = ["Unit", "Player", "Team", "Region", "Timer", "Doodad"];

/// One `name: Type` (or `name?: Type`) of a signature.
fn fields(signature: &str) -> Vec<(&str, bool, &str)> {
    if signature.trim().is_empty() {
        return Vec::new();
    }
    signature
        .split(", ")
        .map(|part| {
            let (name, ty) = part.split_once(": ").unwrap_or((part, "any"));
            match name.strip_suffix('?') {
                Some(name) => (name, true, ty),
                None => (name, false, ty),
            }
        })
        .collect()
}

/// A spec type as the editor's Lua annotations spell it.
fn lua_type(ty: &str) -> String {
    ty.split('|')
        .map(|t| match t {
            "id" | "key" => "string".to_string(),
            "Audience" => "Player|Team|Player[]|Enum.Audience".to_string(),
            "any" => "any".to_string(),
            t if t.starts_with('{') && t.ends_with('}') => {
                format!("{}[]", lua_type(&t[1..t.len() - 1]))
            }
            t => t.to_string(),
        })
        .collect::<Vec<_>>()
        .join("|")
}

/// The reference page (`docs/scripting-reference.md`): every namespace's functions, the
/// enums and the events.
pub fn reference() -> String {
    let mut out = String::from(
        "# Map script reference\n\nGenerated from `crates/sim/src/mission/spec.rs` by `just script-docs`; do not edit. The design and the rules are in [scripting.md](scripting.md).\n\nA function marked *reads* only reads: it may run at the script's top level, and inside a scene it is no statement. Every other function changes the match: from handlers and scenes only. A handle's namespace functions are its methods (`unit:GetHealth()` is `Unit.GetHealth(unit)`).\n",
    );
    for (ns, line) in NAMESPACES {
        out.push_str(&format!(
            "\n## {ns}\n\n{line}\n\n| Function | Returns | |\n|---|---|---|\n"
        ));
        for f in FUNCTIONS
            .iter()
            .filter(|f| f.name.split('.').next() == Some(ns))
        {
            let args = f.args.replace('|', "\\|");
            let returns = if f.returns.is_empty() {
                "—".into()
            } else {
                f.returns.replace('|', "\\|")
            };
            let reads = if f.query { " *(reads)*" } else { "" };
            out.push_str(&format!(
                "| `{}({args})` | {returns} | {}{reads} |\n",
                f.name,
                f.doc.replace('|', "\\|")
            ));
        }
    }
    out.push_str("\n## Enum\n\nEach value is its own name (`Enum.Shot.Over == \"Over\"`).\n\n| Enum | Values |\n|---|---|\n");
    for (name, values) in ENUMS {
        out.push_str(&format!("| `Enum.{name}` | {} |\n", values.join(", ")));
    }
    out.push_str("\n## Events\n\n`Event.On(Enum.Event.<Name>, handler, filter?)`. A filter's plural field matches the payload's singular one against a list (`units = {a, b}`), a singular field one value (`region = r`).\n\n| Event | Payload |\n|---|---|\n");
    for (name, payload) in EVENTS {
        let payload = if payload.is_empty() { "—" } else { payload };
        out.push_str(&format!("| `{name}` | {} |\n", payload.replace('|', "\\|")));
    }
    out
}

/// The editor's Lua annotations (LuaLS `---@meta`): the namespaces, handle classes with
/// their methods, the enums and every event's payload.
pub fn annotations() -> String {
    let mut out = String::from(
        "---@meta\n-- Under the Canopy's map script API, generated from crates/sim/src/mission/spec.rs\n-- by `just script-docs`; do not edit.\n",
    );
    for (name, values) in ENUMS {
        let quoted: Vec<String> = values.iter().map(|v| format!("\"{v}\"")).collect();
        out.push_str(&format!("\n---@alias Enum.{name} {}\n", quoted.join("|")));
    }
    out.push_str("\nEnum = {\n");
    for (name, values) in ENUMS {
        out.push_str(&format!("  {name} = {{\n"));
        for v in *values {
            out.push_str(&format!("    {v} = \"{v}\", ---@type Enum.{name}\n"));
        }
        out.push_str("  },\n");
    }
    out.push_str("}\n");
    for (name, payload) in EVENTS {
        out.push_str(&format!("\n---@class {name}Event\n"));
        for (field, optional, ty) in fields(payload) {
            let ty = lua_type(ty);
            let ty = if optional { format!("{ty}?") } else { ty };
            out.push_str(&format!("---@field {field} {ty}\n"));
        }
    }
    for (ns, line) in NAMESPACES {
        out.push_str(&format!("\n-- {line}\n"));
        if HANDLES.contains(ns) {
            out.push_str(&format!("---@class {ns}\n{ns} = {{}}\n"));
        } else {
            out.push_str(&format!("{ns} = {{}}\n"));
        }
        for f in FUNCTIONS
            .iter()
            .filter(|f| f.name.split('.').next() == Some(ns))
        {
            out.push_str(&format!("\n--- {}\n", f.doc));
            let mut params: Vec<String> = Vec::new();
            for (i, (name, optional, ty)) in fields(f.args).into_iter().enumerate() {
                let name = if i == 0 && HANDLES.contains(ns) && ty == *ns {
                    "self"
                } else {
                    name
                };
                let mark = if optional { "?" } else { "" };
                out.push_str(&format!("---@param {name}{mark} {}\n", lua_type(ty)));
                params.push(name.to_string());
            }
            for ret in f.returns.split(", ").filter(|r| !r.is_empty()) {
                out.push_str(&format!("---@return {}\n", lua_type(ret)));
            }
            out.push_str(&format!("function {}({}) end\n", f.name, params.join(", ")));
        }
    }
    out.push_str("\n--- Calls `handler` with the event's payload each time it happens; `filter` narrows it.\n");
    for (name, _) in EVENTS {
        out.push_str(&format!(
            "---@overload fun(event: \"{name}\", handler: fun(e: {name}Event), filter?: table)\n"
        ));
    }
    out.push_str("---@param event Enum.Event\n---@param handler fun(e: table)\n---@param filter? table\nfunction Event.On(event, handler, filter) end\n");
    out.push_str("\n--- The script's scenes: `function Scenes.name() … end`, started with `Scene.Play(\"name\")`.\n---@type table<string, fun()>\nScenes = {}\n");
    out
}
