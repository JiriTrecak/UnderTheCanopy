//! The map script API's spec (docs/scripting.md, D202): every function of every namespace,
//! how it takes part in a scene, its arguments and returns as typed signatures, what it
//! does and the implementation that answers it; the `Enum` tables; the named tables; the
//! events and their payloads.
//!
//! The spec is the API: the sandbox builds its namespaces from it, every call's arguments
//! are checked against its signature before its implementation runs ([`Type`]), and the
//! reference docs, the editor's Lua annotations and its API browser are generated from it.
//!
//! Signatures read `name: Type` (`name?: Type` when optional, at the end). Types are the
//! handles `Unit`, `Player`, `Team`, `Region`, `Timer`, `Doodad`; `number` and `integer`
//! (with a range: `integer(1..32)`); `cell` (a coordinate on the map, in cells);
//! `string`, `id` (a content id) and `key` (a text key), with a length (`string(64)`);
//! `name` (letters, digits and underscores); `boolean`; `table`; `any`; `Enum.<Name>`;
//! `Audience` (`Enum.Audience.All`, everyone, observers too; a Player, a Team or a list of
//! players; an optional one absent is everyone); `{Type}` (a
//! list); `{field: Type, …}` (a table of named fields); a named table of [`TABLES`]; and
//! `A|B`. Text is at most 120 characters unless it says otherwise, a key 2,000.

use super::api::{
    Args, Reply, ai, campaign, casts, commands, debug, game, gear, memory, places, players,
    present, scene, story, units,
};
use std::{collections::BTreeMap, sync::LazyLock};

/// One function of the API.
#[derive(Debug, Clone, Copy)]
pub struct Function {
    /// `Namespace.Function`.
    pub name: &'static str,
    pub step: Step,
    /// The signature: what the call's arguments are checked against.
    pub args: &'static str,
    pub returns: &'static str,
    pub doc: &'static str,
    pub(crate) call: Call,
}

impl Function {
    /// Only reads: allowed at the script's top level, and no statement inside a scene.
    pub fn query(&self) -> bool {
        self.step == Step::Read
    }
}

/// An implementation: the call's checked arguments in, its answers out.
pub(crate) type Call = fn(&mut super::api::Api<'_>, &Args) -> Reply;

/// How a function takes part in a scene (docs/scripting.md "Scenes"): every function that
/// does more than read is a numbered statement, and a skip plays each kind its own way.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    /// Only reads.
    Read,
    /// Changes the match; a skip does it as a playing scene would.
    Change,
    /// Presentation a skip drops: the world need not catch up on it.
    Show,
    /// A walk or a turn a skip completes at once.
    Move,
    /// A spoken line: a skip drops it, and the scene waits for it (two statements).
    Line,
    /// A wait: the scene holds until it is over; a skip passes it. Only inside a scene.
    Wait,
}

use Step::{Change as C, Line as L, Move as M, Read as R, Show as P, Wait as W};

const fn f(
    name: &'static str,
    step: Step,
    args: &'static str,
    returns: &'static str,
    doc: &'static str,
    call: Call,
) -> Function {
    Function {
        name,
        step,
        args,
        returns,
        doc,
        call,
    }
}

/// Every function, by namespace.
pub static FUNCTIONS: &[Function] = &[
    // Match.
    f(
        "Match.GetTime",
        R,
        "",
        "number",
        "Seconds of game time since the match began.",
        game::get_time,
    ),
    f(
        "Match.GetTick",
        R,
        "",
        "integer",
        "The game tick (40 a second).",
        game::get_tick,
    ),
    f(
        "Match.Win",
        C,
        "who: Player|Team",
        "",
        "The player's (or team's) side wins.",
        game::win,
    ),
    f(
        "Match.Lose",
        C,
        "who: Player|Team",
        "",
        "The player's (or team's) side loses.",
        game::lose,
    ),
    f(
        "Match.SetRewardRates",
        C,
        "gold: number(0..1000), experience: number(0..1000)",
        "",
        "Percent of the authored kill bounties and experience paid from now on (100 each by default).",
        game::set_reward_rates,
    ),
    f(
        "Match.GetOption",
        R,
        "id: string(64)",
        "string?",
        "The choice the lobby made for one of the map's options (its default when none); nil for an option the map does not declare.",
        game::get_option,
    ),
    f(
        "Match.IsCampaign",
        R,
        "",
        "boolean",
        "Whether this is a campaign mission.",
        game::is_campaign,
    ),
    f(
        "Match.GetDifficulty",
        R,
        "",
        "string",
        "The campaign's difficulty (easy, normal, hard).",
        game::get_difficulty,
    ),
    // Player.
    f(
        "Player.Get",
        R,
        "number: integer(1..32)",
        "Player",
        "Player 1 to 32.",
        players::get,
    ),
    f(
        "Player.None",
        R,
        "",
        "Player",
        "Nobody: the neutral owner.",
        players::nobody,
    ),
    f(
        "Player.GetAll",
        R,
        "",
        "{Player}",
        "The players seated in this match.",
        players::get_all,
    ),
    f(
        "Player.GetNumber",
        R,
        "player: Player",
        "integer",
        "1 to 32 (0 for nobody).",
        players::get_number,
    ),
    f(
        "Player.GetTeam",
        R,
        "player: Player",
        "Team",
        "The player's team.",
        players::get_team,
    ),
    f(
        "Player.IsAlly",
        R,
        "player: Player, other: Player",
        "boolean",
        "Whether the two share a side.",
        players::is_ally,
    ),
    f(
        "Player.IsEnemy",
        R,
        "player: Player, other: Player",
        "boolean",
        "Whether the two are foes.",
        players::is_enemy,
    ),
    f(
        "Player.GetStock",
        R,
        "player: Player, item: id",
        "integer",
        "How much of a currency the player holds.",
        players::get_stock,
    ),
    f(
        "Player.AddStock",
        C,
        "player: Player, item: id, amount: integer(-1e6..1e6)",
        "",
        "Adds a currency (takes it with a negative amount, never below nothing).",
        players::add_stock,
    ),
    f(
        "Player.SetStock",
        C,
        "player: Player, item: id, amount: integer(0..1e6)",
        "",
        "Sets how much of a currency the player holds.",
        players::set_stock,
    ),
    f(
        "Player.IsComputer",
        R,
        "player: Player",
        "boolean",
        "Whether a computer plays the seat.",
        players::is_computer,
    ),
    f(
        "Player.GetHeroes",
        R,
        "player: Player",
        "{Unit}",
        "The player's heroes, fallen ones too (never images).",
        players::get_heroes,
    ),
    f(
        "Player.GetUnitCount",
        R,
        "player: Player, definition: id",
        "integer",
        "Living, finished units or buildings of a definition.",
        players::get_unit_count,
    ),
    f(
        "Player.FindUnits",
        R,
        "player: Player, filter?: UnitFilter",
        "{Unit}",
        "The player's units matching a filter (as Unit.Find).",
        players::find_units,
    ),
    f(
        "Player.GetStash",
        R,
        "player: Player",
        "{id}",
        "The items waiting in the player's stash for its courier (D214), in order.",
        gear::player_get_stash,
    ),
    f(
        "Player.AddResearch",
        C,
        "player: Player, research: id",
        "",
        "The player knows a research as if finished: its stat bonuses and ranks apply to their units. Maps change stats this way.",
        players::add_research,
    ),
    f(
        "Player.RemoveResearch",
        C,
        "player: Player, research: id",
        "",
        "The player loses a research and its bonuses.",
        players::remove_research,
    ),
    f(
        "Player.HasResearch",
        R,
        "player: Player, research: id",
        "boolean",
        "Whether the player knows the research.",
        players::has_research,
    ),
    f(
        "Player.SetAlliance",
        C,
        "player: Player, other: Player, alliance: Enum.Alliance",
        "",
        "Makes two players allies or enemies whatever their teams, or (Team) as the lobby set them. Victory still counts the lobby's teams.",
        players::set_alliance,
    ),
    f(
        "Player.GetAlliance",
        R,
        "player: Player, other: Player",
        "Enum.Alliance",
        "How two players stand: Ally (or the same player), Enemy or Neutral.",
        players::get_alliance,
    ),
    f(
        "Player.SetSharedVision",
        C,
        "player: Player, other: Player, on: boolean",
        "",
        "The other player sees what the player sees, or stops.",
        players::set_shared_vision,
    ),
    // Team.
    f(
        "Team.Get",
        R,
        "number: integer(1..32)",
        "Team",
        "A team of the match, 1 to 32.",
        players::team_get,
    ),
    f(
        "Team.GetNumber",
        R,
        "team: Team",
        "integer",
        "The team's number.",
        players::team_get_number,
    ),
    f(
        "Team.GetPlayers",
        R,
        "team: Team",
        "{Player}",
        "The seated players of the team.",
        players::team_get_players,
    ),
    // Unit.
    f(
        "Unit.Get",
        R,
        "name: string",
        "Unit",
        "A map placement or a unit the script made, by name; nil when there is none.",
        units::get,
    ),
    f(
        "Unit.Create",
        C,
        "definition: id, owner: Player, x: cell, y: cell, options?: {facing?: number(-360..360), camp?: string}",
        "Unit",
        "A unit or complete building, standing from the next tick; its handle takes orders at once, carried out when it stands. A building stands on the building grid (footprint edges at -0.5 + 2k, facing in 90-degree steps), on the map, over no building or resource, or is refused. A unit of nobody's may join a camp of the map's. Its name is created.<n>, n counting every creation of the match in order (keep the handle; never write the number).",
        units::create,
    ),
    f(
        "Unit.Activate",
        C,
        "unit: Unit",
        "",
        "Brings in a placement the map holds for the script.",
        units::activate,
    ),
    f(
        "Unit.Remove",
        C,
        "unit: Unit",
        "",
        "Takes the unit out of the match without a death.",
        units::remove,
    ),
    f(
        "Unit.Find",
        R,
        "filter?: UnitFilter",
        "{Unit}",
        "Living units and buildings that match, in the order they came into the match, at most 1,000.",
        units::find,
    ),
    f(
        "Unit.FindInfo",
        R,
        "filter?: UnitFilter",
        "{table}",
        "Unit.GetInfo of every unit Unit.Find finds, in one call: a script that weighs many units reads them so.",
        units::find_info,
    ),
    f(
        "Unit.FindNearest",
        R,
        "x: number, y: number, filter?: UnitFilter",
        "Unit",
        "The nearest living unit or building to a point that matches the filter (as Unit.Find); nil when none.",
        units::find_nearest,
    ),
    f(
        "Unit.IsValid",
        R,
        "unit: Unit",
        "boolean",
        "Whether the unit exists (alive, fallen or placed for later).",
        units::is_valid,
    ),
    f(
        "Unit.IsAlive",
        R,
        "unit: Unit",
        "boolean",
        "Whether it stands and lives.",
        units::is_alive,
    ),
    f(
        "Unit.IsHero",
        R,
        "unit: Unit",
        "boolean",
        "Whether it is a hero (an image of one is not).",
        units::is_hero,
    ),
    f(
        "Unit.IsBuilding",
        R,
        "unit: Unit",
        "boolean",
        "Whether it is a building.",
        units::is_building,
    ),
    f(
        "Unit.IsItem",
        R,
        "unit: Unit",
        "boolean",
        "Whether it is an item lying on the ground.",
        units::is_item,
    ),
    f(
        "Unit.GetInfo",
        R,
        "unit: Unit",
        "table",
        "{unit, name, definition, owner, health, maxHealth, mana, maxMana, level, hero (an image of one is not), building, item, x, y, facing, armour, healthRegen, manaRegen (a second), radius (its body, cells), contained, speed? (cells a second), order? (Enum.Order), target? (the unit it fights or chases), range?, damage?, cooldown?, windup?, missileSpeed? (its weapon: reach between bodies, a blow before armour, seconds between blows and before one lands, cells a second; a tower's is its crew's)}; nil when gone.",
        units::get_info,
    ),
    f(
        "Unit.GetOrder",
        R,
        "unit: Unit",
        "table?",
        "Its current order: {kind: Enum.Order, target?: Unit, x?, y?, binding?}; nil when it has none.",
        units::get_order,
    ),
    f(
        "Unit.GetBounty",
        R,
        "unit: Unit",
        "table",
        "What killing it pays its killer at the match's reward rate: a list of {item, amount}, one for each currency.",
        units::get_bounty,
    ),
    f(
        "Unit.GetAttackDamage",
        R,
        "unit: Unit, target: Unit",
        "integer",
        "What one of its blows deals the target, after the target's armour (a tower's, its crew's); nil outside a match.",
        units::get_attack_damage,
    ),
    f(
        "Unit.GetName",
        R,
        "unit: Unit",
        "string",
        "The name the script knows it by.",
        units::get_name,
    ),
    f(
        "Unit.GetDefinition",
        R,
        "unit: Unit",
        "id",
        "Its definition.",
        units::get_definition,
    ),
    f(
        "Unit.GetOwner",
        R,
        "unit: Unit",
        "Player",
        "Who holds it.",
        units::get_owner,
    ),
    f(
        "Unit.SetOwner",
        C,
        "unit: Unit, owner: Player",
        "",
        "Hands a military unit to another player.",
        units::set_owner,
    ),
    f(
        "Unit.GetHealth",
        R,
        "unit: Unit",
        "integer",
        "Its health (nil when gone).",
        units::get_health,
    ),
    f(
        "Unit.GetMaxHealth",
        R,
        "unit: Unit",
        "integer",
        "Its most health.",
        units::get_max_health,
    ),
    f(
        "Unit.SetHealth",
        C,
        "unit: Unit, health: integer(0..1e6)",
        "",
        "Sets its health (at least 1, at most its most).",
        units::set_health,
    ),
    f(
        "Unit.AddHealth",
        C,
        "unit: Unit, amount: integer(0..1e6)",
        "",
        "Restores that much health.",
        units::add_health,
    ),
    f(
        "Unit.GetMana",
        R,
        "unit: Unit",
        "integer",
        "Its mana (nil when it has none).",
        units::get_mana,
    ),
    f(
        "Unit.SetMana",
        C,
        "unit: Unit, mana: integer(0..1e6)",
        "",
        "Sets its mana (at most its pool).",
        units::set_mana,
    ),
    f(
        "Unit.Damage",
        C,
        "unit: Unit, amount: integer(1..100000), source?: Unit",
        "boolean",
        "Deals spell damage, as from the source when given; false when it cannot be hurt.",
        units::damage,
    ),
    f(
        "Unit.Kill",
        C,
        "unit: Unit",
        "boolean",
        "Kills it, whatever shields it; false when it cannot die.",
        units::kill,
    ),
    f(
        "Unit.Restore",
        C,
        "unit: Unit",
        "",
        "Restores its health and mana.",
        units::restore,
    ),
    f(
        "Unit.GetPosition",
        R,
        "unit: Unit",
        "number, number",
        "Where it stands, in cells.",
        units::get_position,
    ),
    f(
        "Unit.SetPosition",
        C,
        "unit: Unit, x: cell, y: cell",
        "",
        "Puts it there at once, ending what it does.",
        units::set_position,
    ),
    f(
        "Unit.GetFacing",
        R,
        "unit: Unit",
        "number",
        "Degrees it faces, clockwise from north.",
        units::get_facing,
    ),
    f(
        "Unit.SetFacing",
        C,
        "unit: Unit, degrees: number(-3600..3600)",
        "",
        "Turns it at once.",
        units::set_facing,
    ),
    f(
        "Unit.GetLevel",
        R,
        "unit: Unit",
        "integer",
        "A hero's level.",
        units::get_level,
    ),
    f(
        "Unit.AddExperience",
        C,
        "unit: Unit, amount: integer(0..1e6)",
        "",
        "Experience for a hero, up to its last level (and a campaign's level cap).",
        units::add_experience,
    ),
    f(
        "Unit.Revive",
        C,
        "unit: Unit, x: cell, y: cell",
        "",
        "A fallen hero stands again there, whole.",
        units::revive,
    ),
    f(
        "Unit.SetDefinition",
        C,
        "unit: Unit, definition: id, owner: Player, camp?: string",
        "boolean",
        "Turns an ordinary unit into another.",
        units::set_definition,
    ),
    f(
        "Unit.GetItems",
        R,
        "unit: Unit",
        "{id}",
        "The items a hero carries, in slot order.",
        gear::get_items,
    ),
    f(
        "Unit.SetBonus",
        C,
        "unit: Unit, bonus: Bonus",
        "",
        "The unit's own stat bonuses, replacing earlier ones. Health and mana keep their share.",
        gear::set_bonus,
    ),
    f(
        "Unit.SetStat",
        C,
        "unit: Unit, stat: string(64), value?: number(-1e6..1e6), bonus?: number(-1e6..1e6)",
        "",
        "One of the map's stats (mission.stats) shown for the unit when selected, with the part of it that is a bonus; nil clears it.",
        gear::set_stat,
    ),
    f(
        "Unit.GetWareStock",
        R,
        "unit: Unit, item: id",
        "integer",
        "How many of a ware a shop has left.",
        gear::get_ware_stock,
    ),
    f(
        "Unit.SetWareStock",
        C,
        "unit: Unit, item: id, count: integer(0..999)",
        "",
        "How many of a ware a shop has left; 0 sells it out until it restocks.",
        gear::set_ware_stock,
    ),
    f(
        "Unit.GetItemCharges",
        R,
        "unit: Unit, item: id",
        "integer",
        "The charges shown on an item a hero carries; nil without.",
        gear::get_item_charges,
    ),
    f(
        "Unit.SetItemCharges",
        C,
        "unit: Unit, item: id, charges?: integer(0..9999)",
        "",
        "Sets the charges shown on an item a hero carries (nil clears them): a count the script keeps itself.",
        gear::set_item_charges,
    ),
    f(
        "Unit.HasItem",
        R,
        "unit: Unit, item: id",
        "boolean",
        "Whether a hero carries the item.",
        gear::has_item,
    ),
    f(
        "Unit.AddItem",
        C,
        "unit: Unit, item: id",
        "boolean",
        "Puts the item in a free slot.",
        gear::add_item,
    ),
    f(
        "Unit.RemoveItem",
        C,
        "unit: Unit, item: id",
        "boolean",
        "Takes the item away.",
        gear::remove_item,
    ),
    f(
        "Unit.IsInRegion",
        R,
        "unit: Unit, region: Region",
        "boolean",
        "Whether it stands in the region.",
        units::is_in_region,
    ),
    f(
        "Unit.HasArrived",
        R,
        "unit: Unit, x: cell, y: cell",
        "boolean",
        "Whether it stands there with nothing to do.",
        units::has_arrived,
    ),
    f(
        "Unit.IssueMove",
        M,
        "unit: Unit, x: cell, y: cell",
        "",
        "Orders a walk.",
        units::issue_move,
    ),
    f(
        "Unit.IssueAttackMove",
        M,
        "unit: Unit, x: cell, y: cell",
        "",
        "Orders an attack-move.",
        units::issue_attack_move,
    ),
    f(
        "Unit.IssueAttack",
        C,
        "unit: Unit, target: Unit",
        "",
        "Orders an attack on a target.",
        units::issue_attack,
    ),
    f(
        "Unit.IssueFollow",
        C,
        "unit: Unit, target: Unit",
        "",
        "Orders it to follow a unit.",
        units::issue_follow,
    ),
    f(
        "Unit.IssueStop",
        C,
        "unit: Unit",
        "",
        "Stops what it does.",
        units::issue_stop,
    ),
    f(
        "Unit.IssueRoute",
        C,
        "unit: Unit, regions: {Region}",
        "",
        "Attack-moves through the regions in turn (a lane).",
        units::issue_route,
    ),
    f(
        "Unit.IssueCast",
        C,
        "unit: Unit, binding: string(64), target?: Unit|cell, y?: cell",
        "",
        "Orders an ability by its binding on the unit (a carried item's use as item-<slot>): at a unit, a point (x, y), or itself when no target; the unit walks into range first.",
        gear::issue_cast,
    ),
    f(
        "Unit.IssueHold",
        C,
        "unit: Unit",
        "",
        "Holds its ground: it fights only what comes within its reach.",
        commands::issue_hold,
    ),
    f(
        "Unit.IssuePickup",
        C,
        "unit: Unit, item: Unit",
        "",
        "Walks to an item on the ground and takes it.",
        commands::issue_pickup,
    ),
    f(
        "Unit.IssueUseItem",
        C,
        "unit: Unit, item: id, target?: Unit|cell, y?: cell",
        "",
        "Uses a carried item: its ability at a unit, a point (x, y) or itself when no target, or its plain use.",
        commands::issue_use_item,
    ),
    f(
        "Unit.GetItemCooldown",
        R,
        "unit: Unit, item: id",
        "number",
        "Seconds until a carried item's use is ready again (0: ready).",
        gear::get_item_cooldown,
    ),
    f(
        "Unit.GetWares",
        R,
        "unit: Unit, buyer?: Unit",
        "{table}",
        "A shop's listed wares, each {item, stock, price, parts}: the price a list of {item, amount}; to a buyer, what it pays for an item with a recipe bought whole and how many of its carried parts go in (D208).",
        gear::get_wares,
    ),
    f(
        "Unit.IssueBuy",
        C,
        "unit: Unit, shop: Unit, item: id",
        "",
        "Buys a ware as the unit's owner would: the shop hands it to the owner's buyer in its reach, or a home shop puts it in the stash.",
        commands::issue_buy,
    ),
    f(
        "Unit.IssueSell",
        C,
        "unit: Unit, item: id, shop: Unit",
        "",
        "Carries a carried item to the shop and sells it.",
        commands::issue_sell,
    ),
    f(
        "Unit.GetAbilities",
        R,
        "unit: Unit",
        "{table}",
        "Its abilities in order, each {binding, ability, rank, cooldown}: rank 0 is not learned, cooldown the seconds until ready.",
        gear::get_abilities,
    ),
    f(
        "Unit.GetNextLearn",
        R,
        "unit: Unit",
        "string?",
        "The ability binding a computer would learn next with the hero (breadth first, an ultimate as soon as it may); nil without a point to spend.",
        casts::get_next_learn,
    ),
    f(
        "Unit.IssueLearn",
        C,
        "unit: Unit, binding: string(64)",
        "",
        "Learns the next rank of an ability as its owner would: with a skill point, at the level it needs.",
        commands::issue_learn,
    ),
    f(
        "Unit.FindCast",
        R,
        "unit: Unit, options?: {heroPlay?: boolean, retreating?: boolean}",
        "table?",
        "The cast a computer would make with the unit now, among what its owner sees: {binding, target?, x?, y?} (an item's use as item-<slot>, which IssueCast takes); nil when none is worth it. heroPlay weighs enemy heroes above creeps, keeps ultimates for heroes and spends little mana on creeps; retreating casts at enemies only to stop a hero chasing it.",
        casts::find_cast,
    ),
    f(
        "Unit.GetAbilityRank",
        R,
        "unit: Unit, binding: string(64)",
        "integer",
        "The rank learned of the ability (0: not learned).",
        gear::get_ability_rank,
    ),
    f(
        "Unit.SetAbilityRank",
        C,
        "unit: Unit, binding: string(64), rank: integer",
        "",
        "Sets the rank learned of the ability, 0 to its last.",
        gear::set_ability_rank,
    ),
    f(
        "Unit.GetCooldown",
        R,
        "unit: Unit, binding: string(64)",
        "number",
        "Seconds until the ability is ready again (0: ready).",
        gear::get_cooldown,
    ),
    f(
        "Unit.ResetCooldown",
        C,
        "unit: Unit, binding?: string(64)",
        "",
        "Makes the ability ready again, or all of the unit's.",
        gear::reset_cooldown,
    ),
    f(
        "Unit.AddStatus",
        C,
        "unit: Unit, ability: id, status: string(64), options?: {seconds?: number(0.025..86400), rank?: integer(1..20), source?: Unit}",
        "",
        "Puts one of an ability's statuses on the unit, friend or foe.",
        gear::add_status,
    ),
    f(
        "Unit.RemoveStatus",
        C,
        "unit: Unit, ability: id, status?: string(64)",
        "",
        "Takes the ability's status off the unit, or all of its statuses.",
        gear::remove_status,
    ),
    f(
        "Unit.HasStatus",
        R,
        "unit: Unit, ability: id, status?: string(64)",
        "boolean",
        "Whether the unit holds the ability's status, or any of its statuses.",
        gear::has_status,
    ),
    f(
        "Unit.IsTurning",
        R,
        "unit?: Unit",
        "boolean",
        "Whether the unit (any unit when absent) still turns toward a scripted facing.",
        units::is_turning,
    ),
    f(
        "Unit.IssueFace",
        M,
        "unit: Unit, x: cell, y: cell",
        "",
        "Turns it toward a point.",
        units::issue_face,
    ),
    f(
        "Unit.PlayAnimation",
        P,
        "unit: Unit, animation: name(32), loop?: boolean",
        "",
        "Plays a clip of its model (held with loop); idle ends it. Presentation only.",
        units::play_animation,
    ),
    f(
        "Unit.SetAsleep",
        C,
        "unit: Unit, asleep: boolean",
        "",
        "Asleep with no order and its health whole, it picks no fight of its own (Warcraft III's sleeping creeps) until an order wakes it.",
        units::set_asleep,
    ),
    f(
        "Unit.Say",
        L,
        "unit: Unit, line: key, options?: {seconds?: number(0.5..60), speaker?: key(80), players?: Audience}",
        "",
        "The unit says a line to an audience (everyone when absent).",
        story::unit_say,
    ),
    // Item.
    f(
        "Item.Create",
        C,
        "definition: id, x: cell, y: cell",
        "Unit",
        "An item lying on the ground.",
        units::item_create,
    ),
    f(
        "Item.GetInfo",
        R,
        "item: id",
        "table",
        "What an item is: {kind (Equipment, Consumable), price? (a list of {item, amount}), tier?, damage?, armour?, maxHealth?, onPickup?, modifiers? (its stats by their authored names), abilities (its use among them), parts? (its recipe), usedIn (recipes it is a part of)}.",
        gear::item_get_info,
    ),
    // Region.
    f(
        "Region.Get",
        R,
        "id: string",
        "Region",
        "A region of the map; nil when there is none.",
        places::region_get,
    ),
    f(
        "Region.GetId",
        R,
        "region: Region",
        "string",
        "Its id.",
        places::region_get_id,
    ),
    f(
        "Region.GetCenter",
        R,
        "region: Region",
        "number, number",
        "Its middle, in cells.",
        places::region_get_center,
    ),
    f(
        "Region.GetRadius",
        R,
        "region: Region",
        "number",
        "Its radius, in cells.",
        places::region_get_radius,
    ),
    f(
        "Region.HasPoint",
        R,
        "region: Region, x: number, y: number",
        "boolean",
        "Whether a point lies in it.",
        places::region_has_point,
    ),
    f(
        "Region.FindUnits",
        R,
        "region: Region, filter?: UnitFilter",
        "{Unit}",
        "Living units in it (filter as Unit.Find).",
        places::region_find_units,
    ),
    // Timer.
    f(
        "Timer.After",
        C,
        "seconds: number(0.025..86400), name: string, data?: any",
        "Timer",
        "Fires Timer once, after that long in game time.",
        memory::timer_after,
    ),
    f(
        "Timer.Every",
        C,
        "seconds: number(0.025..86400), name: string, data?: any",
        "Timer",
        "Fires Timer every that long in game time.",
        memory::timer_every,
    ),
    f(
        "Timer.Get",
        R,
        "name: string",
        "Timer",
        "A running timer by name; nil when there is none.",
        memory::timer_get,
    ),
    f(
        "Timer.GetName",
        R,
        "timer: Timer",
        "string",
        "Its name.",
        memory::timer_get_name,
    ),
    f(
        "Timer.GetRemaining",
        R,
        "timer: Timer",
        "number",
        "Seconds until it fires (nil when stopped).",
        memory::timer_get_remaining,
    ),
    f(
        "Timer.Remove",
        C,
        "timer: Timer",
        "",
        "Stops it.",
        memory::timer_remove,
    ),
    // Event.
    f(
        "Event.Raise",
        C,
        "name: string, data?: any",
        "",
        "A Custom event, heard in the next run.",
        memory::event_raise,
    ),
    // Store.
    f(
        "Store.Get",
        R,
        "key: string",
        "any",
        "What the script kept under the key.",
        memory::store_get,
    ),
    f(
        "Store.Set",
        C,
        "key: string, value: any",
        "",
        "Keeps a value (nil removes it): numbers, text, booleans, handles, lists and tables of them.",
        memory::store_set,
    ),
    // Camera.Focus and Selection.Set are cues for their audience.
    f(
        "Camera.Focus",
        C,
        "players: Audience, x: cell, y: cell",
        "",
        "Moves those players' cameras to a point, once (during play, not a scene's shot).",
        present::camera_focus,
    ),
    f(
        "Selection.Set",
        C,
        "players: Audience, units: {Unit}",
        "",
        "Selects the units for those players, once ({} clears their selection).",
        present::selection_set,
    ),
    // Doodad.
    f(
        "Doodad.Get",
        R,
        "id: string",
        "Doodad?",
        "A scenery object of the map by its id; nil when there is none.",
        places::doodad_get,
    ),
    f(
        "Doodad.Find",
        R,
        "filter?: {near?: {x: number, y: number, radius: number(0..4096)}, assets?: id|{id}, limit?: integer(1..100)}",
        "{Doodad}",
        "Scenery objects, nearest first when near a point.",
        places::doodad_find,
    ),
    f(
        "Doodad.GetPosition",
        R,
        "doodad: Doodad",
        "number, number",
        "Its cell, x and y.",
        places::doodad_get_position,
    ),
    f(
        "Doodad.GetAsset",
        R,
        "doodad: Doodad",
        "id",
        "Its scenery asset.",
        places::doodad_get_asset,
    ),
    f(
        "Doodad.IsVisible",
        R,
        "doodad: Doodad",
        "boolean",
        "Whether it shows.",
        places::doodad_is_visible,
    ),
    f(
        "Doodad.SetVisible",
        C,
        "doodad: Doodad, visible: boolean",
        "",
        "Shows or hides it; hidden, the ground it blocked is open (a fallen gate, a cleared rockslide).",
        places::doodad_set_visible,
    ),
    // Vision.
    f(
        "Vision.Reveal",
        C,
        "audience: Audience, x: cell, y: cell, radius: number(0.5..64), seconds: number(0.025..86400), options?: {detect?: boolean, terrain?: boolean}",
        "",
        "Shows an area to players for a while (detect: concealed units too; terrain = false: see over cliffs).",
        places::vision_reveal,
    ),
    // PersistentStore.
    f(
        "PersistentStore.Get",
        R,
        "player: Player, key: string",
        "any",
        "What the map keeps for the player across matches under the key.",
        memory::persistent_get,
    ),
    f(
        "PersistentStore.Set",
        C,
        "player: Player, key: string, value: any",
        "",
        "Keeps a value for the player's next matches on this map (nil removes it): numbers, text, booleans, lists and tables of them.",
        memory::persistent_set,
    ),
    f(
        "PersistentStore.GetKeys",
        R,
        "player: Player",
        "{string}",
        "The keys the player's store holds, sorted.",
        memory::persistent_get_keys,
    ),
    f(
        "PersistentStore.IsAvailable",
        R,
        "player: Player",
        "boolean",
        "Whether the player's store came from a person playing, here or online, and goes back to them. Otherwise it lasts the match only.",
        memory::persistent_is_available,
    ),
    // Rng.
    f(
        "Rng.Integer",
        R,
        "low: integer(-1e9..1e9), high: integer(-1e9..1e9)",
        "integer",
        "A whole number from low to high (the match's seeded randomness).",
        memory::rng_integer,
    ),
    f(
        "Rng.Number",
        R,
        "",
        "number",
        "A number from 0 to 1.",
        memory::rng_number,
    ),
    f(
        "Rng.Pick",
        R,
        "list: {any}",
        "any",
        "One of the list.",
        memory::rng_pick,
    ),
    // Objective.
    f(
        "Objective.Begin",
        C,
        "id: string, players?: Audience",
        "",
        "Starts an objective of the map, shown to an audience (everyone when absent). One primary objective is active for a player at a time: complete or fail it before beginning the next; optional ones (`optional: true` in map.json) run beside it.",
        story::objective_begin,
    ),
    f(
        "Objective.Complete",
        C,
        "id: string",
        "",
        "Completes an active objective.",
        story::objective_complete,
    ),
    f(
        "Objective.Fail",
        C,
        "id: string",
        "",
        "Fails an active objective.",
        story::objective_fail,
    ),
    f(
        "Objective.GetState",
        R,
        "id: string",
        "Enum.Objective",
        "Active, Completed, Failed, or nil before it begins.",
        story::objective_get_state,
    ),
    f(
        "Objective.SetText",
        C,
        "line: key(500), players?: Audience",
        "",
        "The objective line an audience's screens show (everyone's when absent).",
        story::objective_set_text,
    ),
    // Talk.
    f(
        "Talk.Show",
        P,
        "speaker: key(80), portrait: id, line: key, options?: {seconds?: number(1..60), cinematic?: boolean, actor?: Unit, players?: Audience}",
        "",
        "A line with a portrait to an audience (everyone when absent): the portrait is a definition's (a unit's or hero's id), the actor, when given, a living unit of that definition who speaks it. A cinematic line holds the game until it ends, so only one person may be playing.",
        story::talk_show,
    ),
    f(
        "Talk.IsBusy",
        R,
        "players?: Audience",
        "boolean",
        "Whether a line still shows (to anyone of those players).",
        story::talk_is_busy,
    ),
    // Scene.
    f(
        "Scene.Play",
        C,
        "name: name(64), options?: {skippable?: boolean, players?: Audience}",
        "",
        "Starts Scenes[name]; Escape skips it for its players (everyone when absent) unless it is not skippable.",
        scene::play,
    ),
    f(
        "Scene.GetPlaying",
        R,
        "",
        "string",
        "The scene in play, or nil.",
        scene::get_playing,
    ),
    f(
        "Scene.SetCinematic",
        C,
        "on: boolean",
        "",
        "Cinematic mode: letterbox, the interface hidden, commands refused.",
        scene::set_cinematic,
    ),
    f(
        "Scene.Wait",
        W,
        "seconds: number(0..600)",
        "",
        "A scene waits.",
        scene::wait,
    ),
    f(
        "Scene.WaitArrived",
        W,
        "unit: Unit",
        "",
        "A scene waits for the unit's walk to end.",
        scene::wait_arrived,
    ),
    f(
        "Scene.WaitFacing",
        W,
        "unit?: Unit",
        "",
        "A scene waits for turns to end.",
        scene::wait_facing,
    ),
    f(
        "Scene.WaitLine",
        W,
        "",
        "",
        "A scene waits for the line to end.",
        scene::wait_line,
    ),
    // Camera.
    f(
        "Camera.Show",
        C,
        "camera: string(64), seconds?: number(0..600)",
        "",
        "Cuts or blends to a saved camera.",
        scene::camera_show,
    ),
    f(
        "Camera.Shot",
        C,
        "kind: Enum.Shot, subjects: {Unit|Region}, options?: ShotOptions",
        "",
        "A shot preset on its subjects: one unit, two, or a unit or region for a wide shot.",
        scene::camera_shot,
    ),
    f(
        "Camera.Pan",
        C,
        "x: cell, y: cell, seconds?: number(0..600)",
        "",
        "The saved camera looks at another point.",
        scene::camera_pan,
    ),
    f(
        "Camera.Reset",
        C,
        "seconds?: number(0..600), x?: cell, y?: cell",
        "",
        "Back to the game's camera.",
        scene::camera_reset,
    ),
    f(
        "Camera.FadeOut",
        C,
        "seconds?: number(0..600), colour?: string",
        "",
        "Fades to a colour (black, white or #rrggbb).",
        scene::camera_fade_out,
    ),
    f(
        "Camera.FadeIn",
        C,
        "seconds?: number(0..600), colour?: string",
        "",
        "Fades back in.",
        scene::camera_fade_in,
    ),
    // Effect.
    f(
        "Effect.Play",
        C,
        "key: name(64), effect: id, x: cell, y: cell, seconds?: number(0..600)",
        "",
        "Plays an effect on the ground at a point.",
        scene::effect_play,
    ),
    f(
        "Effect.PlayLight",
        C,
        "key: name(64), x: cell, y: cell, colour: string, intensity: number(0..100), radius: number(0.5..60), options?: {seconds?: number(0..600), height?: number(0..30)}",
        "",
        "A point light (white or #rrggbb), ramping on over seconds.",
        scene::effect_play_light,
    ),
    f(
        "Effect.Remove",
        C,
        "key: name(64)",
        "",
        "Ends an effect and light at once.",
        scene::effect_remove,
    ),
    // Sound.
    f(
        "Sound.Play",
        C,
        "sound: id, options?: {players?: Audience, x?: number, y?: number}",
        "",
        "Plays a sound event: on the ground at x, y, else to the listener.",
        present::sound_play,
    ),
    f(
        "Sound.SetMusic",
        C,
        "sound: id, options?: {players?: Audience}",
        "",
        "Plays a music event in place of the playlist.",
        present::sound_set_music,
    ),
    // Minimap.
    f(
        "Minimap.Ping",
        C,
        "x: number, y: number, options?: {players?: Audience, colour?: string}",
        "",
        "Pings the minimap.",
        present::minimap_ping,
    ),
    // FloatingText.
    f(
        "FloatingText.Show",
        C,
        "x: number, y: number, text: key(120)|number, options?: {players?: Audience, colour?: string}",
        "",
        "Text rising over a point.",
        present::floating_text_show,
    ),
    // UI.
    f(
        "UI.Show",
        C,
        "audience: Audience, layout: string(160)",
        "",
        "Shows a layout (the map's own, or a built-in: boss-bar, banner, countdown, scoreboard, hero-pick).",
        present::ui_show,
    ),
    f(
        "UI.Hide",
        C,
        "audience: Audience, layout: string(160)",
        "",
        "Hides a layout.",
        present::ui_hide,
    ),
    f(
        "UI.SetText",
        C,
        "audience: Audience, path: string(160), text: key|number, args?: table",
        "",
        "A node's text: a key, its arguments by name (numbers, text, content ids for their names).",
        present::ui_set_text,
    ),
    f(
        "UI.SetValue",
        C,
        "audience: Audience, path: string(160), value: number(0..1)",
        "",
        "A bar's fill.",
        present::ui_set_value,
    ),
    f(
        "UI.SetImage",
        C,
        "audience: Audience, path: string(160), image: id(160)",
        "",
        "A node's image: an asset, or a content id (its icon).",
        present::ui_set_image,
    ),
    f(
        "UI.SetVisible",
        C,
        "audience: Audience, path: string(160), visible: boolean",
        "",
        "Shows or hides a node, the stock interface's too.",
        present::ui_set_visible,
    ),
    f(
        "UI.SetEnabled",
        C,
        "audience: Audience, path: string(160), enabled: boolean",
        "",
        "Enables or disables a button.",
        present::ui_set_enabled,
    ),
    f(
        "UI.SetList",
        C,
        "audience: Audience, path: string(160), entries: {table}",
        "",
        "A repeat list's entries: each a table of its children's text, or {text, image, value, visible, enabled} (image an asset or a content id).",
        present::ui_set_list,
    ),
    f(
        "UI.Bind",
        C,
        "audience: Audience, path: string(160), binding: table",
        "",
        "A live value each player's game computes from what it sees: {unit = u, stat = \"health\"|\"mana\"}, {player = p, stock = id}, {timer = name}, {store = key}, {clock = true}.",
        present::ui_bind,
    ),
    // Ai.
    f(
        "Ai.SetWaves",
        C,
        "player: Player, on: boolean",
        "",
        "A computer player's waves on or off.",
        ai::set_waves,
    ),
    f(
        "Ai.SendWave",
        C,
        "player: Player",
        "",
        "Sends the next wave at once.",
        ai::send_wave,
    ),
    f(
        "Ai.SetTarget",
        C,
        "player: Player, target: Enum.Target|Region",
        "",
        "Where its waves go.",
        ai::set_target,
    ),
    f(
        "Ai.SetBehaviour",
        C,
        "player: Player, behaviour: Enum.Behaviour",
        "",
        "Its behaviour.",
        ai::set_behaviour,
    ),
    f(
        "Ai.Start",
        C,
        "player: Player",
        "",
        "A dormant computer player starts.",
        ai::start,
    ),
    // Campaign.
    f(
        "Campaign.Get",
        R,
        "name: string",
        "any",
        "A campaign variable.",
        campaign::get,
    ),
    f(
        "Campaign.Set",
        C,
        "name: string, value: any",
        "",
        "Sets a campaign variable (a number, text or boolean).",
        campaign::set,
    ),
    f(
        "Campaign.Allow",
        C,
        "id: id",
        "",
        "Unlocks tech for the rest of the mission.",
        campaign::allow,
    ),
    f(
        "Campaign.Forbid",
        C,
        "id: id",
        "",
        "Locks tech for the rest of the mission.",
        campaign::forbid,
    ),
    // Debug.
    f(
        "Debug.Log",
        R,
        "value: any",
        "",
        "Writes a value to the script's log (map-watch, autoplay and the game's log print it): text as it is, anything else as a literal. Players never see it, and it changes nothing: it costs none of the run's calls, and a run that fails keeps its lines.",
        debug::log,
    ),
];

/// The named tables signatures refer to: each its name, what it is and its fields.
pub const TABLES: &[(&str, &str, &str)] = &[
    (
        "UnitFilter",
        "Which living units and buildings a search finds; every field narrows it.",
        "owners?: {Player}, definitions?: {id}, region?: Region, near?: {x: number, y: number, radius: number(0..1e6)}, heroes?: boolean, kinds?: {Enum.Kind}, visibleTo?: Player, limit?: integer(1..1000)",
    ),
    (
        "Bonus",
        "A unit's own stat bonuses: regeneration a second, speeds and damagePercent in percent.",
        "maxHealth?: number(-1e5..1e5), maxMana?: number(-1e5..1e5), damage?: number(-1e4..1e4), armour?: number(-1000..1000), healthRegen?: number(-1000..1000), manaRegen?: number(-1000..1000), attackSpeed?: number(-100..1000), moveSpeed?: number(-100..1000), damagePercent?: number(-100..1000)",
    ),
    (
        "ShotOptions",
        "How a shot frames its subjects, and the seconds it blends in.",
        "side?: Enum.Side, distance?: number(1..400), height?: number(-20..200), fov?: number(10..100), roll?: number(-90..90), seconds?: number(0..600)",
    ),
];

/// The `Enum` tables: each value is its own name.
pub const ENUMS: &[(&str, &[&str])] = &[
    ("Event", EVENT_NAMES),
    ("Objective", &["Active", "Completed", "Failed"]),
    ("Behaviour", &["Passive", "Base", "Waves", "Skirmish"]),
    ("Target", &["Base", "Nearest"]),
    ("Shot", &["Single", "Over", "Two", "Wide"]),
    ("Side", &["Left", "Right"]),
    ("Audience", &["All"]),
    ("Alliance", &["Ally", "Enemy", "Team", "Neutral"]),
    ("Kind", &["Unit", "Building", "Item"]),
    (
        "Order",
        &[
            "Move",
            "AttackMove",
            "Hold",
            "Patrol",
            "Follow",
            "Attack",
            "Garrison",
            "Gather",
            "Construct",
            "Cast",
            "Pickup",
            "Deliver",
            "Courier",
        ],
    ),
];

/// An event scripts hear (`Enum.Event`), and the fields of its payload.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Event {
    MatchStart,
    Tick,
    Timer,
    UnitDied,
    UnitCreated,
    UnitEnteredRegion,
    UnitLeftRegion,
    ItemSold,
    ItemPickedUp,
    HeroLeveled,
    PlayerDefeated,
    UIAction,
    ObjectiveChanged,
    MatchEnded,
    ChatMessage,
    UnitDamaged,
    AbilityCast,
    ResearchCompleted,
    UnitTrained,
    ConstructionFinished,
    UnitClicked,
    Custom,
}

impl Event {
    pub const ALL: [Event; 22] = [
        Event::MatchStart,
        Event::Tick,
        Event::Timer,
        Event::UnitDied,
        Event::UnitCreated,
        Event::UnitEnteredRegion,
        Event::UnitLeftRegion,
        Event::ItemSold,
        Event::ItemPickedUp,
        Event::HeroLeveled,
        Event::PlayerDefeated,
        Event::UIAction,
        Event::ObjectiveChanged,
        Event::MatchEnded,
        Event::ChatMessage,
        Event::UnitDamaged,
        Event::AbilityCast,
        Event::ResearchCompleted,
        Event::UnitTrained,
        Event::ConstructionFinished,
        Event::UnitClicked,
        Event::Custom,
    ];

    /// Its `Enum.Event` value.
    pub const fn name(self) -> &'static str {
        match self {
            Event::MatchStart => "MatchStart",
            Event::Tick => "Tick",
            Event::Timer => "Timer",
            Event::UnitDied => "UnitDied",
            Event::UnitCreated => "UnitCreated",
            Event::UnitEnteredRegion => "UnitEnteredRegion",
            Event::UnitLeftRegion => "UnitLeftRegion",
            Event::ItemSold => "ItemSold",
            Event::ItemPickedUp => "ItemPickedUp",
            Event::HeroLeveled => "HeroLeveled",
            Event::PlayerDefeated => "PlayerDefeated",
            Event::UIAction => "UIAction",
            Event::ObjectiveChanged => "ObjectiveChanged",
            Event::MatchEnded => "MatchEnded",
            Event::ChatMessage => "ChatMessage",
            Event::UnitDamaged => "UnitDamaged",
            Event::AbilityCast => "AbilityCast",
            Event::ResearchCompleted => "ResearchCompleted",
            Event::UnitTrained => "UnitTrained",
            Event::ConstructionFinished => "ConstructionFinished",
            Event::UnitClicked => "UnitClicked",
            Event::Custom => "Custom",
        }
    }

    /// Its payload's fields, as a signature.
    pub const fn payload(self) -> &'static str {
        match self {
            Event::MatchStart => "",
            Event::Tick => "tick: integer, seconds: number",
            Event::Timer => "timer: Timer, name: string, data: any",
            Event::UnitDied => {
                "unit: Unit, definition: id, owner: Player, hero: boolean, killer?: Player, killerUnit?: Unit, x: number, y: number"
            }
            Event::UnitCreated => "unit: Unit, definition: id, owner: Player",
            Event::UnitEnteredRegion | Event::UnitLeftRegion => {
                "unit: Unit, region: Region, owner: Player"
            }
            Event::ItemSold => "ware: id, buyer: Unit, shop: Unit, player: Player",
            Event::ItemPickedUp => "unit: Unit, owner: Player, item: id",
            Event::HeroLeveled => "unit: Unit, owner: Player, level: integer",
            Event::PlayerDefeated => "player: Player",
            Event::UIAction => "player: Player, node: string, action: string, index?: integer",
            Event::ObjectiveChanged => "id: string, state: Enum.Objective",
            Event::MatchEnded => "winners: {Player}",
            Event::ChatMessage => "player: Player, text: string",
            Event::UnitDamaged => {
                "unit: Unit, owner: Player, definition: id, amount: integer, source?: Unit, sourceOwner?: Player, attack: boolean"
            }
            Event::AbilityCast => {
                "unit: Unit, owner: Player, ability: id, target?: Unit, x: number, y: number, item?: id"
            }
            Event::ResearchCompleted => "player: Player, research: id, building: Unit",
            Event::UnitTrained => "unit: Unit, owner: Player, definition: id, building: Unit",
            Event::ConstructionFinished => "unit: Unit, owner: Player, definition: id",
            Event::UnitClicked => "unit: Unit, player: Player",
            Event::Custom => "name: string, data: any",
        }
    }
}

/// The values of `Enum.Event`.
const EVENT_NAMES: &[&str] = &{
    let mut names = [""; Event::ALL.len()];
    let mut i = 0;
    while i < names.len() {
        names[i] = Event::ALL[i].name();
        i += 1;
    }
    names
};

/// The events and their payload fields (docs, the editor's completion), in `Enum.Event`'s
/// order.
pub const EVENTS: &[(&str, &str)] = &{
    let mut events = [("", ""); Event::ALL.len()];
    let mut i = 0;
    while i < events.len() {
        events[i] = (Event::ALL[i].name(), Event::ALL[i].payload());
        i += 1;
    }
    events
};

/// Every function's qualified name, for the sandbox.
pub fn names() -> Vec<&'static str> {
    FUNCTIONS.iter().map(|f| f.name).collect()
}

/// A function and its parsed signature.
pub(crate) struct Entry {
    pub function: &'static Function,
    pub params: Vec<Field>,
}

/// Every function by name, its signature parsed once.
static ENTRIES: LazyLock<BTreeMap<&'static str, Entry>> = LazyLock::new(|| {
    FUNCTIONS
        .iter()
        .map(|function| {
            let params = fields(function.args)
                .unwrap_or_else(|e| panic!("{}: bad signature: {e}", function.name));
            (function.name, Entry { function, params })
        })
        .collect()
});

/// The function of that name.
pub fn function(name: &str) -> Option<&'static Function> {
    entry(name).map(|e| e.function)
}

pub(crate) fn entry(name: &str) -> Option<&'static Entry> {
    ENTRIES.get(name)
}

/// The parsed signature of the function of that name.
pub fn signature(name: &str) -> Option<&'static [Field]> {
    entry(name).map(|e| e.params.as_slice())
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
    ("Talk", "Lines with portraits."),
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
    (
        "Debug",
        "The script's log, for the map's maker; players never see it.",
    ),
];

/// The handle kinds whose namespace's functions are their methods.
const HANDLES: [&str; 6] = ["Unit", "Player", "Team", "Region", "Timer", "Doodad"];

/// A type of a signature (the module docs list them).
#[derive(Debug, Clone, PartialEq)]
pub enum Type {
    Handle(super::sandbox::Kind),
    /// A finite number, within a range when given.
    Number(Option<(f64, f64)>),
    /// A whole number, within a range when given.
    Integer(Option<(f64, f64)>),
    /// A coordinate on the map, in cells.
    Cell,
    /// Nonempty text of at most that many UTF-16 code units (as maps measure text).
    Text(Text, usize),
    Boolean,
    /// Any table: a list or named fields.
    Table,
    Any,
    /// One of an `Enum` table's values.
    Enum(&'static str, &'static [&'static str]),
    List(Box<Type>),
    /// Named fields: unknown ones are refused.
    Record(Vec<Field>),
    Union(Vec<Type>),
}

/// What text names.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Text {
    String,
    /// A content id.
    Id,
    /// A text key.
    Key,
    /// Letters, digits and underscores, not starting with a digit.
    Name,
}

/// A parameter of a signature, or a field of a named-fields table.
#[derive(Debug, Clone, PartialEq)]
pub struct Field {
    pub name: &'static str,
    pub optional: bool,
    pub ty: Type,
}

/// The fields of a signature (`name: Type, name?: Type`).
fn fields(signature: &'static str) -> Result<Vec<Field>, String> {
    let mut parser = Parser {
        text: signature,
        at: 0,
    };
    let fields = parser.fields()?;
    if parser.at != signature.len() {
        return Err(format!("unexpected text at {}", parser.at));
    }
    Ok(fields)
}

/// A signature parser: a cursor over the spec's text.
struct Parser {
    text: &'static str,
    at: usize,
}

impl Parser {
    fn rest(&self) -> &'static str {
        &self.text[self.at..]
    }

    fn eat(&mut self, token: &str) -> bool {
        let found = self.rest().starts_with(token);
        if found {
            self.at += token.len();
        }
        found
    }

    fn word(&mut self) -> &'static str {
        let rest = self.rest();
        let end = rest
            .find(|c: char| !(c.is_ascii_alphanumeric() || c == '.' || c == '_'))
            .unwrap_or(rest.len());
        self.at += end;
        &rest[..end]
    }

    /// Fields up to the end or a closing brace.
    fn fields(&mut self) -> Result<Vec<Field>, String> {
        let mut fields = Vec::new();
        while !self.rest().is_empty() && !self.rest().starts_with('}') {
            if !fields.is_empty() && !self.eat(", ") {
                return Err(format!("expected , at {}", self.at));
            }
            let name = self.word();
            let optional = self.eat("?");
            if name.is_empty() || !self.eat(": ") {
                return Err(format!("expected name: at {}", self.at));
            }
            let ty = self.ty()?;
            fields.push(Field { name, optional, ty });
        }
        Ok(fields)
    }

    fn ty(&mut self) -> Result<Type, String> {
        let mut options = vec![self.single()?];
        while self.eat("|") {
            options.push(self.single()?);
        }
        Ok(if options.len() == 1 {
            options.remove(0)
        } else {
            Type::Union(options)
        })
    }

    fn single(&mut self) -> Result<Type, String> {
        use super::sandbox::Kind;
        if self.eat("{") {
            // `{name: …}` holds named fields, `{Type}` is a list.
            let rest = self.rest();
            let record = rest
                .find(|c: char| !(c.is_ascii_alphanumeric() || c == '_' || c == '?'))
                .is_some_and(|end| rest[end..].starts_with(": "));
            let ty = if record {
                Type::Record(self.fields()?)
            } else {
                Type::List(Box::new(self.ty()?))
            };
            return if self.eat("}") {
                Ok(ty)
            } else {
                Err(format!("expected }} at {}", self.at))
            };
        }
        let word = self.word();
        let ty = match word {
            "Unit" => Type::Handle(Kind::Unit),
            "Player" => Type::Handle(Kind::Player),
            "Team" => Type::Handle(Kind::Team),
            "Region" => Type::Handle(Kind::Region),
            "Timer" => Type::Handle(Kind::Timer),
            "Doodad" => Type::Handle(Kind::Doodad),
            "Audience" => Type::Union(vec![
                Type::Enum("Audience", enum_values("Audience")?),
                Type::Handle(Kind::Player),
                Type::Handle(Kind::Team),
                Type::List(Box::new(Type::Handle(Kind::Player))),
            ]),
            "number" => Type::Number(self.range()?),
            "integer" => Type::Integer(self.range()?),
            "cell" => Type::Cell,
            "string" => Type::Text(Text::String, self.length()?.unwrap_or(120)),
            "id" => Type::Text(Text::Id, self.length()?.unwrap_or(120)),
            "key" => Type::Text(Text::Key, self.length()?.unwrap_or(2000)),
            "name" => Type::Text(Text::Name, self.length()?.unwrap_or(120)),
            "boolean" => Type::Boolean,
            "table" => Type::Table,
            "any" => Type::Any,
            word if word.starts_with("Enum.") => {
                let name = &word["Enum.".len()..];
                Type::Enum(name, enum_values(name)?)
            }
            word => {
                let (_, _, fields) = TABLES
                    .iter()
                    .find(|(name, _, _)| *name == word)
                    .ok_or_else(|| format!("unknown type {word:?}"))?;
                Type::Record(self::fields(fields)?)
            }
        };
        Ok(ty)
    }

    /// `(low..high)`, when there.
    fn range(&mut self) -> Result<Option<(f64, f64)>, String> {
        if !self.eat("(") {
            return Ok(None);
        }
        let rest = self.rest();
        let end = rest.find(')').ok_or("unclosed range")?;
        let (low, high) = rest[..end].split_once("..").ok_or("expected low..high")?;
        let number = |n: &str| n.parse::<f64>().map_err(|e| format!("{n}: {e}"));
        self.at += end + 1;
        Ok(Some((number(low)?, number(high)?)))
    }

    /// `(n)`, when there.
    fn length(&mut self) -> Result<Option<usize>, String> {
        if !self.eat("(") {
            return Ok(None);
        }
        let rest = self.rest();
        let end = rest.find(')').ok_or("unclosed length")?;
        self.at += end + 1;
        rest[..end].parse().map(Some).map_err(|e| format!("{e}"))
    }
}

fn enum_values(name: &str) -> Result<&'static [&'static str], String> {
    ENUMS
        .iter()
        .find(|(n, _)| *n == name)
        .map(|(_, values)| *values)
        .ok_or_else(|| format!("no Enum.{name}"))
}

/// A type as the editor's Lua annotations spell it.
fn lua_type(ty: &Type) -> String {
    use super::sandbox::Kind;
    match ty {
        Type::Handle(kind) => kind.name().to_string(),
        Type::Number(_) | Type::Cell => "number".into(),
        Type::Integer(_) => "integer".into(),
        Type::Text(..) => "string".into(),
        Type::Boolean => "boolean".into(),
        Type::Table => "table".into(),
        Type::Any => "any".into(),
        Type::Enum(name, _) => format!("Enum.{name}"),
        Type::List(item) => match **item {
            Type::Union(_) => format!("({})[]", lua_type(item)),
            _ => format!("{}[]", lua_type(item)),
        },
        Type::Record(fields) => {
            let named = TABLES
                .iter()
                .find(|(_, _, f)| self::fields(f).ok().as_ref() == Some(fields));
            match named {
                Some((name, _, _)) => (*name).to_string(),
                None => format!(
                    "{{{}}}",
                    fields
                        .iter()
                        .map(|f| format!(
                            "{}{}: {}",
                            f.name,
                            if f.optional { "?" } else { "" },
                            lua_type(&f.ty)
                        ))
                        .collect::<Vec<_>>()
                        .join(", ")
                ),
            }
        }
        Type::Union(options) => {
            // `Audience` reads as itself would: `Enum.Audience|Player|Team|Player[]`.
            let _ = Kind::Unit;
            options.iter().map(lua_type).collect::<Vec<_>>().join("|")
        }
    }
}

/// A return or payload as the annotations spell it (`string?`, `Doodad?`).
fn lua_return(text: &'static str) -> String {
    let (text, optional) = match text.strip_suffix('?') {
        Some(t) => (t, "?"),
        None => (text, ""),
    };
    let ty = Parser { text, at: 0 }
        .ty()
        .unwrap_or_else(|e| panic!("{text}: {e}"));
    format!("{}{optional}", lua_type(&ty))
}

/// The reference page (`docs/scripting-reference.md`): every namespace's functions, the
/// named tables, the enums and the events.
pub fn reference() -> String {
    let mut out = String::from(
        "# Map script reference\n\nGenerated from `crates/sim/src/mission/spec.rs` by `just script-docs`; do not edit. The design and the rules are in [scripting.md](scripting.md).\n\nA function marked *reads* only reads: it may run at the script's top level, and inside a scene it is no statement. Every other function changes the match: from handlers and scenes only. A handle's namespace functions are its methods (`unit:GetHealth()` is `Unit.GetHealth(unit)`).\n\nEvery call's arguments are checked against its signature: `name?` is optional; `integer(1..32)` and `number(0..1)` hold their range; `cell` is a coordinate on the map; text (`string`, an `id` of content, a `key` of the text library) is nonempty and at most 120 characters, a key 2,000, unless a length is given (`string(64)`); a `name` uses letters, digits and underscores; `{Type}` is a list, `{field: Type}` a table of named fields (unknown ones are refused); `Audience` is `Enum.Audience.All` (everyone, observers too, as an optional audience left out is), a Player, a Team or a list of players.\n",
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
            let reads = if f.query() { " *(reads)*" } else { "" };
            out.push_str(&format!(
                "| `{}({args})` | {returns} | {}{reads} |\n",
                f.name,
                f.doc.replace('|', "\\|")
            ));
        }
    }
    out.push_str(
        "\n## Tables\n\nNamed tables the signatures take.\n\n| Table | Fields | |\n|---|---|---|\n",
    );
    for (name, doc, fields) in TABLES {
        out.push_str(&format!(
            "| `{name}` | `{{{}}}` | {doc} |\n",
            fields.replace('|', "\\|")
        ));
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
/// their methods, the named tables, the enums and every event's payload.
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
    for (name, doc, table) in TABLES {
        out.push_str(&format!("\n--- {doc}\n---@class {name}\n"));
        for field in fields(table).expect("a named table's fields") {
            let mark = if field.optional { "?" } else { "" };
            out.push_str(&format!(
                "---@field {}{mark} {}\n",
                field.name,
                lua_type(&field.ty)
            ));
        }
    }
    for (name, payload) in EVENTS {
        out.push_str(&format!("\n---@class {name}Event\n"));
        for field in fields(payload).expect("a payload's fields") {
            let ty = lua_type(&field.ty);
            let ty = if field.optional { format!("{ty}?") } else { ty };
            out.push_str(&format!("---@field {} {ty}\n", field.name));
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
            let mut params: Vec<&str> = Vec::new();
            for (i, field) in entry(f.name).expect("listed").params.iter().enumerate() {
                let own = matches!(&field.ty, Type::Handle(kind) if kind.name() == *ns);
                let name = if i == 0 && HANDLES.contains(ns) && own {
                    "self"
                } else {
                    field.name
                };
                let mark = if field.optional { "?" } else { "" };
                out.push_str(&format!("---@param {name}{mark} {}\n", lua_type(&field.ty)));
                params.push(name);
            }
            for ret in f.returns.split(", ").filter(|r| !r.is_empty()) {
                out.push_str(&format!("---@return {}\n", lua_return(ret)));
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_signature_parses() {
        assert_eq!(ENTRIES.len(), FUNCTIONS.len(), "each name once");
        for (name, payload) in EVENTS {
            fields(payload).unwrap_or_else(|e| panic!("{name}: {e}"));
        }
        let create = &entry("Unit.Create").unwrap().params;
        assert_eq!(create[2].ty, Type::Cell);
        assert!(matches!(&create[4].ty, Type::Record(f) if f.len() == 2 && f[0].optional));
        assert_eq!(
            entry("Player.Get").unwrap().params[0].ty,
            Type::Integer(Some((1.0, 32.0)))
        );
    }
}
