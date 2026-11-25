---@meta
-- Under the Canopy's map script API, generated from crates/sim/src/mission/spec.rs
-- by `just script-docs`; do not edit.

---@alias Enum.Event "MatchStart"|"Tick"|"Timer"|"UnitDied"|"UnitCreated"|"UnitEnteredRegion"|"UnitLeftRegion"|"ItemSold"|"ItemPickedUp"|"HeroLeveled"|"PlayerDefeated"|"UIAction"|"ObjectiveChanged"|"MatchEnded"|"ChatMessage"|"UnitDamaged"|"AbilityCast"|"ResearchCompleted"|"UnitTrained"|"ConstructionFinished"|"UnitClicked"|"Custom"

---@alias Enum.Objective "Active"|"Completed"|"Failed"

---@alias Enum.Behaviour "Passive"|"Base"|"Waves"|"Skirmish"

---@alias Enum.Target "Base"|"Nearest"

---@alias Enum.Shot "Single"|"Over"|"Two"|"Wide"

---@alias Enum.Side "Left"|"Right"

---@alias Enum.Audience "All"

---@alias Enum.Alliance "Ally"|"Enemy"|"Team"|"Neutral"

---@alias Enum.Kind "Unit"|"Building"|"Item"

---@alias Enum.Order "Move"|"AttackMove"|"Hold"|"Patrol"|"Follow"|"Attack"|"Garrison"|"Gather"|"Construct"|"Cast"|"Pickup"|"Deliver"|"Courier"

Enum = {
  Event = {
    MatchStart = "MatchStart", ---@type Enum.Event
    Tick = "Tick", ---@type Enum.Event
    Timer = "Timer", ---@type Enum.Event
    UnitDied = "UnitDied", ---@type Enum.Event
    UnitCreated = "UnitCreated", ---@type Enum.Event
    UnitEnteredRegion = "UnitEnteredRegion", ---@type Enum.Event
    UnitLeftRegion = "UnitLeftRegion", ---@type Enum.Event
    ItemSold = "ItemSold", ---@type Enum.Event
    ItemPickedUp = "ItemPickedUp", ---@type Enum.Event
    HeroLeveled = "HeroLeveled", ---@type Enum.Event
    PlayerDefeated = "PlayerDefeated", ---@type Enum.Event
    UIAction = "UIAction", ---@type Enum.Event
    ObjectiveChanged = "ObjectiveChanged", ---@type Enum.Event
    MatchEnded = "MatchEnded", ---@type Enum.Event
    ChatMessage = "ChatMessage", ---@type Enum.Event
    UnitDamaged = "UnitDamaged", ---@type Enum.Event
    AbilityCast = "AbilityCast", ---@type Enum.Event
    ResearchCompleted = "ResearchCompleted", ---@type Enum.Event
    UnitTrained = "UnitTrained", ---@type Enum.Event
    ConstructionFinished = "ConstructionFinished", ---@type Enum.Event
    UnitClicked = "UnitClicked", ---@type Enum.Event
    Custom = "Custom", ---@type Enum.Event
  },
  Objective = {
    Active = "Active", ---@type Enum.Objective
    Completed = "Completed", ---@type Enum.Objective
    Failed = "Failed", ---@type Enum.Objective
  },
  Behaviour = {
    Passive = "Passive", ---@type Enum.Behaviour
    Base = "Base", ---@type Enum.Behaviour
    Waves = "Waves", ---@type Enum.Behaviour
    Skirmish = "Skirmish", ---@type Enum.Behaviour
  },
  Target = {
    Base = "Base", ---@type Enum.Target
    Nearest = "Nearest", ---@type Enum.Target
  },
  Shot = {
    Single = "Single", ---@type Enum.Shot
    Over = "Over", ---@type Enum.Shot
    Two = "Two", ---@type Enum.Shot
    Wide = "Wide", ---@type Enum.Shot
  },
  Side = {
    Left = "Left", ---@type Enum.Side
    Right = "Right", ---@type Enum.Side
  },
  Audience = {
    All = "All", ---@type Enum.Audience
  },
  Alliance = {
    Ally = "Ally", ---@type Enum.Alliance
    Enemy = "Enemy", ---@type Enum.Alliance
    Team = "Team", ---@type Enum.Alliance
    Neutral = "Neutral", ---@type Enum.Alliance
  },
  Kind = {
    Unit = "Unit", ---@type Enum.Kind
    Building = "Building", ---@type Enum.Kind
    Item = "Item", ---@type Enum.Kind
  },
  Order = {
    Move = "Move", ---@type Enum.Order
    AttackMove = "AttackMove", ---@type Enum.Order
    Hold = "Hold", ---@type Enum.Order
    Patrol = "Patrol", ---@type Enum.Order
    Follow = "Follow", ---@type Enum.Order
    Attack = "Attack", ---@type Enum.Order
    Garrison = "Garrison", ---@type Enum.Order
    Gather = "Gather", ---@type Enum.Order
    Construct = "Construct", ---@type Enum.Order
    Cast = "Cast", ---@type Enum.Order
    Pickup = "Pickup", ---@type Enum.Order
    Deliver = "Deliver", ---@type Enum.Order
    Courier = "Courier", ---@type Enum.Order
  },
}

--- Which living units and buildings a search finds; every field narrows it.
---@class UnitFilter
---@field owners? Player[]
---@field definitions? string[]
---@field region? Region
---@field near? {x: number, y: number, radius: number}
---@field heroes? boolean
---@field kinds? Enum.Kind[]
---@field visibleTo? Player
---@field limit? integer

--- A unit's own stat bonuses: regeneration a second, speeds and damagePercent in percent.
---@class Bonus
---@field maxHealth? number
---@field maxMana? number
---@field damage? number
---@field armour? number
---@field healthRegen? number
---@field manaRegen? number
---@field attackSpeed? number
---@field moveSpeed? number
---@field damagePercent? number

--- How a shot frames its subjects, and the seconds it blends in.
---@class ShotOptions
---@field side? Enum.Side
---@field distance? number
---@field height? number
---@field fov? number
---@field roll? number
---@field seconds? number

---@class MatchStartEvent

---@class TickEvent
---@field tick integer
---@field seconds number

---@class TimerEvent
---@field timer Timer
---@field name string
---@field data any

---@class UnitDiedEvent
---@field unit Unit
---@field definition string
---@field owner Player
---@field hero boolean
---@field killer Player?
---@field killerUnit Unit?
---@field x number
---@field y number

---@class UnitCreatedEvent
---@field unit Unit
---@field definition string
---@field owner Player

---@class UnitEnteredRegionEvent
---@field unit Unit
---@field region Region
---@field owner Player

---@class UnitLeftRegionEvent
---@field unit Unit
---@field region Region
---@field owner Player

---@class ItemSoldEvent
---@field ware string
---@field buyer Unit
---@field shop Unit
---@field player Player

---@class ItemPickedUpEvent
---@field unit Unit
---@field owner Player
---@field item string

---@class HeroLeveledEvent
---@field unit Unit
---@field owner Player
---@field level integer

---@class PlayerDefeatedEvent
---@field player Player

---@class UIActionEvent
---@field player Player
---@field node string
---@field action string
---@field index integer?

---@class ObjectiveChangedEvent
---@field id string
---@field state Enum.Objective

---@class MatchEndedEvent
---@field winners Player[]

---@class ChatMessageEvent
---@field player Player
---@field text string

---@class UnitDamagedEvent
---@field unit Unit
---@field owner Player
---@field definition string
---@field amount integer
---@field source Unit?
---@field sourceOwner Player?
---@field attack boolean

---@class AbilityCastEvent
---@field unit Unit
---@field owner Player
---@field ability string
---@field target Unit?
---@field x number
---@field y number
---@field item string?

---@class ResearchCompletedEvent
---@field player Player
---@field research string
---@field building Unit

---@class UnitTrainedEvent
---@field unit Unit
---@field owner Player
---@field definition string
---@field building Unit

---@class ConstructionFinishedEvent
---@field unit Unit
---@field owner Player
---@field definition string

---@class UnitClickedEvent
---@field unit Unit
---@field player Player

---@class CustomEvent
---@field name string
---@field data any

-- The match itself: its clock, its end, how it is played.
Match = {}

--- Seconds of game time since the match began.
---@return number
function Match.GetTime() end

--- The game tick (40 a second).
---@return integer
function Match.GetTick() end

--- The player's (or team's) side wins.
---@param who Player|Team
function Match.Win(who) end

--- The player's (or team's) side loses.
---@param who Player|Team
function Match.Lose(who) end

--- Percent of the authored kill bounties and experience paid from now on (100 each by default).
---@param gold number
---@param experience number
function Match.SetRewardRates(gold, experience) end

--- The choice the lobby made for one of the map's options (its default when none); nil for an option the map does not declare.
---@param id string
---@return string?
function Match.GetOption(id) end

--- Whether this is a campaign mission.
---@return boolean
function Match.IsCampaign() end

--- The campaign's difficulty (easy, normal, hard).
---@return string
function Match.GetDifficulty() end

-- The seats: their stock, heroes, units and sides.
---@class Player
Player = {}

--- Player 1 to 32.
---@param number integer
---@return Player
function Player.Get(number) end

--- Nobody: the neutral owner.
---@return Player
function Player.None() end

--- The players seated in this match.
---@return Player[]
function Player.GetAll() end

--- 1 to 32 (0 for nobody).
---@param self Player
---@return integer
function Player.GetNumber(self) end

--- The player's team.
---@param self Player
---@return Team
function Player.GetTeam(self) end

--- Whether the two share a side.
---@param self Player
---@param other Player
---@return boolean
function Player.IsAlly(self, other) end

--- Whether the two are foes.
---@param self Player
---@param other Player
---@return boolean
function Player.IsEnemy(self, other) end

--- How much of a currency the player holds.
---@param self Player
---@param item string
---@return integer
function Player.GetStock(self, item) end

--- Adds a currency (takes it with a negative amount, never below nothing).
---@param self Player
---@param item string
---@param amount integer
function Player.AddStock(self, item, amount) end

--- Sets how much of a currency the player holds.
---@param self Player
---@param item string
---@param amount integer
function Player.SetStock(self, item, amount) end

--- Whether a computer plays the seat.
---@param self Player
---@return boolean
function Player.IsComputer(self) end

--- The player's heroes, fallen ones too (never images).
---@param self Player
---@return Unit[]
function Player.GetHeroes(self) end

--- Living, finished units or buildings of a definition.
---@param self Player
---@param definition string
---@return integer
function Player.GetUnitCount(self, definition) end

--- The player's units matching a filter (as Unit.Find).
---@param self Player
---@param filter? UnitFilter
---@return Unit[]
function Player.FindUnits(self, filter) end

--- The items waiting in the player's stash for its courier (D214), in order.
---@param self Player
---@return string[]
function Player.GetStash(self) end

--- The player knows a research as if finished: its stat bonuses and ranks apply to their units. Maps change stats this way.
---@param self Player
---@param research string
function Player.AddResearch(self, research) end

--- The player loses a research and its bonuses.
---@param self Player
---@param research string
function Player.RemoveResearch(self, research) end

--- Whether the player knows the research.
---@param self Player
---@param research string
---@return boolean
function Player.HasResearch(self, research) end

--- Makes two players allies or enemies whatever their teams, or (Team) as the lobby set them. Victory still counts the lobby's teams.
---@param self Player
---@param other Player
---@param alliance Enum.Alliance
function Player.SetAlliance(self, other, alliance) end

--- How two players stand: Ally (or the same player), Enemy or Neutral.
---@param self Player
---@param other Player
---@return Enum.Alliance
function Player.GetAlliance(self, other) end

--- The other player sees what the player sees, or stops.
---@param self Player
---@param other Player
---@param on boolean
function Player.SetSharedVision(self, other, on) end

-- The sides players play on.
---@class Team
Team = {}

--- A team of the match, 1 to 32.
---@param number integer
---@return Team
function Team.Get(number) end

--- The team's number.
---@param self Team
---@return integer
function Team.GetNumber(self) end

--- The seated players of the team.
---@param self Team
---@return Player[]
function Team.GetPlayers(self) end

-- Units, buildings and items lying on the ground: reading, changing and ordering them.
---@class Unit
Unit = {}

--- A map placement or a unit the script made, by name; nil when there is none.
---@param name string
---@return Unit
function Unit.Get(name) end

--- A unit or complete building, standing from the next tick; its handle takes orders at once, carried out when it stands. A building stands on the building grid (footprint edges at -0.5 + 2k, facing in 90-degree steps), on the map, over no building or resource, or is refused. A unit of nobody's may join a camp of the map's. Its name is created.<n>, n counting every creation of the match in order (keep the handle; never write the number).
---@param definition string
---@param owner Player
---@param x number
---@param y number
---@param options? {facing?: number, camp?: string}
---@return Unit
function Unit.Create(definition, owner, x, y, options) end

--- Brings in a placement the map holds for the script.
---@param self Unit
function Unit.Activate(self) end

--- Takes the unit out of the match without a death.
---@param self Unit
function Unit.Remove(self) end

--- Living units and buildings that match, in the order they came into the match, at most 1,000.
---@param filter? UnitFilter
---@return Unit[]
function Unit.Find(filter) end

--- Unit.GetInfo of every unit Unit.Find finds, in one call: a script that weighs many units reads them so.
---@param filter? UnitFilter
---@return table[]
function Unit.FindInfo(filter) end

--- The nearest living unit or building to a point that matches the filter (as Unit.Find); nil when none.
---@param x number
---@param y number
---@param filter? UnitFilter
---@return Unit
function Unit.FindNearest(x, y, filter) end

--- Whether the unit exists (alive, fallen or placed for later).
---@param self Unit
---@return boolean
function Unit.IsValid(self) end

--- Whether it stands and lives.
---@param self Unit
---@return boolean
function Unit.IsAlive(self) end

--- Whether it is a hero (an image of one is not).
---@param self Unit
---@return boolean
function Unit.IsHero(self) end

--- Whether it is a building.
---@param self Unit
---@return boolean
function Unit.IsBuilding(self) end

--- Whether it is an item lying on the ground.
---@param self Unit
---@return boolean
function Unit.IsItem(self) end

--- {unit, name, definition, owner, health, maxHealth, mana, maxMana, level, hero (an image of one is not), building, item, x, y, facing, armour, healthRegen, manaRegen (a second), radius (its body, cells), contained, speed? (cells a second), order? (Enum.Order), target? (the unit it fights or chases), range?, damage?, cooldown?, windup?, missileSpeed? (its weapon: reach between bodies, a blow before armour, seconds between blows and before one lands, cells a second; a tower's is its crew's)}; nil when gone.
---@param self Unit
---@return table
function Unit.GetInfo(self) end

--- Its current order: {kind: Enum.Order, target?: Unit, x?, y?, binding?}; nil when it has none.
---@param self Unit
---@return table?
function Unit.GetOrder(self) end

--- What killing it pays its killer at the match's reward rate: a list of {item, amount}, one for each currency.
---@param self Unit
---@return table
function Unit.GetBounty(self) end

--- What one of its blows deals the target, after the target's armour (a tower's, its crew's); nil outside a match.
---@param self Unit
---@param target Unit
---@return integer
function Unit.GetAttackDamage(self, target) end

--- The name the script knows it by.
---@param self Unit
---@return string
function Unit.GetName(self) end

--- Its definition.
---@param self Unit
---@return string
function Unit.GetDefinition(self) end

--- Who holds it.
---@param self Unit
---@return Player
function Unit.GetOwner(self) end

--- Hands a military unit to another player.
---@param self Unit
---@param owner Player
function Unit.SetOwner(self, owner) end

--- Its health (nil when gone).
---@param self Unit
---@return integer
function Unit.GetHealth(self) end

--- Its most health.
---@param self Unit
---@return integer
function Unit.GetMaxHealth(self) end

--- Sets its health (at least 1, at most its most).
---@param self Unit
---@param health integer
function Unit.SetHealth(self, health) end

--- Restores that much health.
---@param self Unit
---@param amount integer
function Unit.AddHealth(self, amount) end

--- Its mana (nil when it has none).
---@param self Unit
---@return integer
function Unit.GetMana(self) end

--- Sets its mana (at most its pool).
---@param self Unit
---@param mana integer
function Unit.SetMana(self, mana) end

--- Deals spell damage, as from the source when given; false when it cannot be hurt.
---@param self Unit
---@param amount integer
---@param source? Unit
---@return boolean
function Unit.Damage(self, amount, source) end

--- Kills it, whatever shields it; false when it cannot die.
---@param self Unit
---@return boolean
function Unit.Kill(self) end

--- Restores its health and mana.
---@param self Unit
function Unit.Restore(self) end

--- Where it stands, in cells.
---@param self Unit
---@return number
---@return number
function Unit.GetPosition(self) end

--- Puts it there at once, ending what it does.
---@param self Unit
---@param x number
---@param y number
function Unit.SetPosition(self, x, y) end

--- Degrees it faces, clockwise from north.
---@param self Unit
---@return number
function Unit.GetFacing(self) end

--- Turns it at once.
---@param self Unit
---@param degrees number
function Unit.SetFacing(self, degrees) end

--- A hero's level.
---@param self Unit
---@return integer
function Unit.GetLevel(self) end

--- Experience for a hero, up to its last level (and a campaign's level cap).
---@param self Unit
---@param amount integer
function Unit.AddExperience(self, amount) end

--- A fallen hero stands again there, whole.
---@param self Unit
---@param x number
---@param y number
function Unit.Revive(self, x, y) end

--- Turns an ordinary unit into another.
---@param self Unit
---@param definition string
---@param owner Player
---@param camp? string
---@return boolean
function Unit.SetDefinition(self, definition, owner, camp) end

--- The items a hero carries, in slot order.
---@param self Unit
---@return string[]
function Unit.GetItems(self) end

--- The unit's own stat bonuses, replacing earlier ones. Health and mana keep their share.
---@param self Unit
---@param bonus Bonus
function Unit.SetBonus(self, bonus) end

--- One of the map's stats (mission.stats) shown for the unit when selected, with the part of it that is a bonus; nil clears it.
---@param self Unit
---@param stat string
---@param value? number
---@param bonus? number
function Unit.SetStat(self, stat, value, bonus) end

--- How many of a ware a shop has left.
---@param self Unit
---@param item string
---@return integer
function Unit.GetWareStock(self, item) end

--- How many of a ware a shop has left; 0 sells it out until it restocks.
---@param self Unit
---@param item string
---@param count integer
function Unit.SetWareStock(self, item, count) end

--- The charges shown on an item a hero carries; nil without.
---@param self Unit
---@param item string
---@return integer
function Unit.GetItemCharges(self, item) end

--- Sets the charges shown on an item a hero carries (nil clears them): a count the script keeps itself.
---@param self Unit
---@param item string
---@param charges? integer
function Unit.SetItemCharges(self, item, charges) end

--- Whether a hero carries the item.
---@param self Unit
---@param item string
---@return boolean
function Unit.HasItem(self, item) end

--- Puts the item in a free slot.
---@param self Unit
---@param item string
---@return boolean
function Unit.AddItem(self, item) end

--- Takes the item away.
---@param self Unit
---@param item string
---@return boolean
function Unit.RemoveItem(self, item) end

--- Whether it stands in the region.
---@param self Unit
---@param region Region
---@return boolean
function Unit.IsInRegion(self, region) end

--- Whether it stands there with nothing to do.
---@param self Unit
---@param x number
---@param y number
---@return boolean
function Unit.HasArrived(self, x, y) end

--- Orders a walk.
---@param self Unit
---@param x number
---@param y number
function Unit.IssueMove(self, x, y) end

--- Orders an attack-move.
---@param self Unit
---@param x number
---@param y number
function Unit.IssueAttackMove(self, x, y) end

--- Orders an attack on a target.
---@param self Unit
---@param target Unit
function Unit.IssueAttack(self, target) end

--- Orders it to follow a unit.
---@param self Unit
---@param target Unit
function Unit.IssueFollow(self, target) end

--- Stops what it does.
---@param self Unit
function Unit.IssueStop(self) end

--- Attack-moves through the regions in turn (a lane).
---@param self Unit
---@param regions Region[]
function Unit.IssueRoute(self, regions) end

--- Orders an ability by its binding on the unit (a carried item's use as item-<slot>): at a unit, a point (x, y), or itself when no target; the unit walks into range first.
---@param self Unit
---@param binding string
---@param target? Unit|number
---@param y? number
function Unit.IssueCast(self, binding, target, y) end

--- Holds its ground: it fights only what comes within its reach.
---@param self Unit
function Unit.IssueHold(self) end

--- Walks to an item on the ground and takes it.
---@param self Unit
---@param item Unit
function Unit.IssuePickup(self, item) end

--- Uses a carried item: its ability at a unit, a point (x, y) or itself when no target, or its plain use.
---@param self Unit
---@param item string
---@param target? Unit|number
---@param y? number
function Unit.IssueUseItem(self, item, target, y) end

--- Seconds until a carried item's use is ready again (0: ready).
---@param self Unit
---@param item string
---@return number
function Unit.GetItemCooldown(self, item) end

--- A shop's listed wares, each {item, stock, price, parts}: the price a list of {item, amount}; to a buyer, what it pays for an item with a recipe bought whole and how many of its carried parts go in (D208).
---@param self Unit
---@param buyer? Unit
---@return table[]
function Unit.GetWares(self, buyer) end

--- Buys a ware as the unit's owner would: the shop hands it to the owner's buyer in its reach, or a home shop puts it in the stash.
---@param self Unit
---@param shop Unit
---@param item string
function Unit.IssueBuy(self, shop, item) end

--- Carries a carried item to the shop and sells it.
---@param self Unit
---@param item string
---@param shop Unit
function Unit.IssueSell(self, item, shop) end

--- Its abilities in order, each {binding, ability, rank, cooldown}: rank 0 is not learned, cooldown the seconds until ready.
---@param self Unit
---@return table[]
function Unit.GetAbilities(self) end

--- The ability binding a computer would learn next with the hero (breadth first, an ultimate as soon as it may); nil without a point to spend.
---@param self Unit
---@return string?
function Unit.GetNextLearn(self) end

--- Learns the next rank of an ability as its owner would: with a skill point, at the level it needs.
---@param self Unit
---@param binding string
function Unit.IssueLearn(self, binding) end

--- The cast a computer would make with the unit now, among what its owner sees: {binding, target?, x?, y?} (an item's use as item-<slot>, which IssueCast takes); nil when none is worth it. heroPlay weighs enemy heroes above creeps, keeps ultimates for heroes and spends little mana on creeps; retreating casts at enemies only to stop a hero chasing it.
---@param self Unit
---@param options? {heroPlay?: boolean, retreating?: boolean}
---@return table?
function Unit.FindCast(self, options) end

--- The rank learned of the ability (0: not learned).
---@param self Unit
---@param binding string
---@return integer
function Unit.GetAbilityRank(self, binding) end

--- Sets the rank learned of the ability, 0 to its last.
---@param self Unit
---@param binding string
---@param rank integer
function Unit.SetAbilityRank(self, binding, rank) end

--- Seconds until the ability is ready again (0: ready).
---@param self Unit
---@param binding string
---@return number
function Unit.GetCooldown(self, binding) end

--- Makes the ability ready again, or all of the unit's.
---@param self Unit
---@param binding? string
function Unit.ResetCooldown(self, binding) end

--- Puts one of an ability's statuses on the unit, friend or foe.
---@param self Unit
---@param ability string
---@param status string
---@param options? {seconds?: number, rank?: integer, source?: Unit}
function Unit.AddStatus(self, ability, status, options) end

--- Takes the ability's status off the unit, or all of its statuses.
---@param self Unit
---@param ability string
---@param status? string
function Unit.RemoveStatus(self, ability, status) end

--- Whether the unit holds the ability's status, or any of its statuses.
---@param self Unit
---@param ability string
---@param status? string
---@return boolean
function Unit.HasStatus(self, ability, status) end

--- Whether the unit (any unit when absent) still turns toward a scripted facing.
---@param self? Unit
---@return boolean
function Unit.IsTurning(self) end

--- Turns it toward a point.
---@param self Unit
---@param x number
---@param y number
function Unit.IssueFace(self, x, y) end

--- Plays a clip of its model (held with loop); idle ends it. Presentation only.
---@param self Unit
---@param animation string
---@param loop? boolean
function Unit.PlayAnimation(self, animation, loop) end

--- Asleep with no order and its health whole, it picks no fight of its own (Warcraft III's sleeping creeps) until an order wakes it.
---@param self Unit
---@param asleep boolean
function Unit.SetAsleep(self, asleep) end

--- The unit says a line to an audience (everyone when absent).
---@param self Unit
---@param line string
---@param options? {seconds?: number, speaker?: string, players?: Enum.Audience|Player|Team|Player[]}
function Unit.Say(self, line, options) end

-- Items on the ground.
Item = {}

--- An item lying on the ground.
---@param definition string
---@param x number
---@param y number
---@return Unit
function Item.Create(definition, x, y) end

--- What an item is: {kind (Equipment, Consumable), price? (a list of {item, amount}), tier?, damage?, armour?, maxHealth?, onPickup?, modifiers? (its stats by their authored names), abilities (its use among them), parts? (its recipe), usedIn (recipes it is a part of)}.
---@param item string
---@return table
function Item.GetInfo(item) end

-- The map's regions (circles).
---@class Region
Region = {}

--- A region of the map; nil when there is none.
---@param id string
---@return Region
function Region.Get(id) end

--- Its id.
---@param self Region
---@return string
function Region.GetId(self) end

--- Its middle, in cells.
---@param self Region
---@return number
---@return number
function Region.GetCenter(self) end

--- Its radius, in cells.
---@param self Region
---@return number
function Region.GetRadius(self) end

--- Whether a point lies in it.
---@param self Region
---@param x number
---@param y number
---@return boolean
function Region.HasPoint(self, x, y) end

--- Living units in it (filter as Unit.Find).
---@param self Region
---@param filter? UnitFilter
---@return Unit[]
function Region.FindUnits(self, filter) end

-- Timers in game time; each fires `Timer`.
---@class Timer
Timer = {}

--- Fires Timer once, after that long in game time.
---@param seconds number
---@param name string
---@param data? any
---@return Timer
function Timer.After(seconds, name, data) end

--- Fires Timer every that long in game time.
---@param seconds number
---@param name string
---@param data? any
---@return Timer
function Timer.Every(seconds, name, data) end

--- A running timer by name; nil when there is none.
---@param name string
---@return Timer
function Timer.Get(name) end

--- Its name.
---@param self Timer
---@return string
function Timer.GetName(self) end

--- Seconds until it fires (nil when stopped).
---@param self Timer
---@return number
function Timer.GetRemaining(self) end

--- Stops it.
---@param self Timer
function Timer.Remove(self) end

-- Handlers (`Event.On`, the script's top level only) and the script's own events.
Event = {}

--- A Custom event, heard in the next run.
---@param name string
---@param data? any
function Event.Raise(name, data) end

-- What the script keeps between runs.
Store = {}

--- What the script kept under the key.
---@param key string
---@return any
function Store.Get(key) end

--- Keeps a value (nil removes it): numbers, text, booleans, handles, lists and tables of them.
---@param key string
---@param value any
function Store.Set(key, value) end

-- What players see.
Vision = {}

--- Shows an area to players for a while (detect: concealed units too; terrain = false: see over cliffs).
---@param audience Enum.Audience|Player|Team|Player[]
---@param x number
---@param y number
---@param radius number
---@param seconds number
---@param options? {detect?: boolean, terrain?: boolean}
function Vision.Reveal(audience, x, y, radius, seconds, options) end

-- The map's scenery objects.
---@class Doodad
Doodad = {}

--- A scenery object of the map by its id; nil when there is none.
---@param id string
---@return Doodad?
function Doodad.Get(id) end

--- Scenery objects, nearest first when near a point.
---@param filter? {near?: {x: number, y: number, radius: number}, assets?: string|string[], limit?: integer}
---@return Doodad[]
function Doodad.Find(filter) end

--- Its cell, x and y.
---@param self Doodad
---@return number
---@return number
function Doodad.GetPosition(self) end

--- Its scenery asset.
---@param self Doodad
---@return string
function Doodad.GetAsset(self) end

--- Whether it shows.
---@param self Doodad
---@return boolean
function Doodad.IsVisible(self) end

--- Shows or hides it; hidden, the ground it blocked is open (a fallen gate, a cleared rockslide).
---@param self Doodad
---@param visible boolean
function Doodad.SetVisible(self, visible) end

-- What players have selected.
Selection = {}

--- Selects the units for those players, once ({} clears their selection).
---@param players Enum.Audience|Player|Team|Player[]
---@param units Unit[]
function Selection.Set(players, units) end

-- What the map keeps for each player across matches.
PersistentStore = {}

--- What the map keeps for the player across matches under the key.
---@param player Player
---@param key string
---@return any
function PersistentStore.Get(player, key) end

--- Keeps a value for the player's next matches on this map (nil removes it): numbers, text, booleans, lists and tables of them.
---@param player Player
---@param key string
---@param value any
function PersistentStore.Set(player, key, value) end

--- The keys the player's store holds, sorted.
---@param player Player
---@return string[]
function PersistentStore.GetKeys(player) end

--- Whether the player's store came from a person playing, here or online, and goes back to them. Otherwise it lasts the match only.
---@param player Player
---@return boolean
function PersistentStore.IsAvailable(player) end

-- The match's seeded randomness.
Rng = {}

--- A whole number from low to high (the match's seeded randomness).
---@param low integer
---@param high integer
---@return integer
function Rng.Integer(low, high) end

--- A number from 0 to 1.
---@return number
function Rng.Number() end

--- One of the list.
---@param list any[]
---@return any
function Rng.Pick(list) end

-- The map's objectives.
Objective = {}

--- Starts an objective of the map, shown to an audience (everyone when absent). One primary objective is active for a player at a time: complete or fail it before beginning the next; optional ones (`optional: true` in map.json) run beside it.
---@param id string
---@param players? Enum.Audience|Player|Team|Player[]
function Objective.Begin(id, players) end

--- Completes an active objective.
---@param id string
function Objective.Complete(id) end

--- Fails an active objective.
---@param id string
function Objective.Fail(id) end

--- Active, Completed, Failed, or nil before it begins.
---@param id string
---@return Enum.Objective
function Objective.GetState(id) end

--- The objective line an audience's screens show (everyone's when absent).
---@param line string
---@param players? Enum.Audience|Player|Team|Player[]
function Objective.SetText(line, players) end

-- Lines with portraits.
Talk = {}

--- A line with a portrait to an audience (everyone when absent): the portrait is a definition's (a unit's or hero's id), the actor, when given, a living unit of that definition who speaks it. A cinematic line holds the game until it ends, so only one person may be playing.
---@param speaker string
---@param portrait string
---@param line string
---@param options? {seconds?: number, cinematic?: boolean, actor?: Unit, players?: Enum.Audience|Player|Team|Player[]}
function Talk.Show(speaker, portrait, line, options) end

--- Whether a line still shows (to anyone of those players).
---@param players? Enum.Audience|Player|Team|Player[]
---@return boolean
function Talk.IsBusy(players) end

-- Scenes (`Scenes.<name>`), cinematic mode and the waits.
Scene = {}

--- Starts Scenes[name]; Escape skips it for its players (everyone when absent) unless it is not skippable.
---@param name string
---@param options? {skippable?: boolean, players?: Enum.Audience|Player|Team|Player[]}
function Scene.Play(name, options) end

--- The scene in play, or nil.
---@return string
function Scene.GetPlaying() end

--- Cinematic mode: letterbox, the interface hidden, commands refused.
---@param on boolean
function Scene.SetCinematic(on) end

--- A scene waits.
---@param seconds number
function Scene.Wait(seconds) end

--- A scene waits for the unit's walk to end.
---@param unit Unit
function Scene.WaitArrived(unit) end

--- A scene waits for turns to end.
---@param unit? Unit
function Scene.WaitFacing(unit) end

--- A scene waits for the line to end.
function Scene.WaitLine() end

-- Saved cameras, shot presets, pans and fades.
Camera = {}

--- Moves those players' cameras to a point, once (during play, not a scene's shot).
---@param players Enum.Audience|Player|Team|Player[]
---@param x number
---@param y number
function Camera.Focus(players, x, y) end

--- Cuts or blends to a saved camera.
---@param camera string
---@param seconds? number
function Camera.Show(camera, seconds) end

--- A shot preset on its subjects: one unit, two, or a unit or region for a wide shot.
---@param kind Enum.Shot
---@param subjects (Unit|Region)[]
---@param options? ShotOptions
function Camera.Shot(kind, subjects, options) end

--- The saved camera looks at another point.
---@param x number
---@param y number
---@param seconds? number
function Camera.Pan(x, y, seconds) end

--- Back to the game's camera.
---@param seconds? number
---@param x? number
---@param y? number
function Camera.Reset(seconds, x, y) end

--- Fades to a colour (black, white or #rrggbb).
---@param seconds? number
---@param colour? string
function Camera.FadeOut(seconds, colour) end

--- Fades back in.
---@param seconds? number
---@param colour? string
function Camera.FadeIn(seconds, colour) end

-- Effects and lights at points.
Effect = {}

--- Plays an effect on the ground at a point.
---@param key string
---@param effect string
---@param x number
---@param y number
---@param seconds? number
function Effect.Play(key, effect, x, y, seconds) end

--- A point light (white or #rrggbb), ramping on over seconds.
---@param key string
---@param x number
---@param y number
---@param colour string
---@param intensity number
---@param radius number
---@param options? {seconds?: number, height?: number}
function Effect.PlayLight(key, x, y, colour, intensity, radius, options) end

--- Ends an effect and light at once.
---@param key string
function Effect.Remove(key) end

-- Sounds and music for an audience.
Sound = {}

--- Plays a sound event: on the ground at x, y, else to the listener.
---@param sound string
---@param options? {players?: Enum.Audience|Player|Team|Player[], x?: number, y?: number}
function Sound.Play(sound, options) end

--- Plays a music event in place of the playlist.
---@param sound string
---@param options? {players?: Enum.Audience|Player|Team|Player[]}
function Sound.SetMusic(sound, options) end

-- Minimap pings for an audience.
Minimap = {}

--- Pings the minimap.
---@param x number
---@param y number
---@param options? {players?: Enum.Audience|Player|Team|Player[], colour?: string}
function Minimap.Ping(x, y, options) end

-- Text rising over a point for an audience.
FloatingText = {}

--- Text rising over a point.
---@param x number
---@param y number
---@param text string|number
---@param options? {players?: Enum.Audience|Player|Team|Player[], colour?: string}
function FloatingText.Show(x, y, text, options) end

-- The map's own interface: layouts, node settings for an audience, live bindings.
UI = {}

--- Shows a layout (the map's own, or a built-in: boss-bar, banner, countdown, scoreboard, hero-pick).
---@param audience Enum.Audience|Player|Team|Player[]
---@param layout string
function UI.Show(audience, layout) end

--- Hides a layout.
---@param audience Enum.Audience|Player|Team|Player[]
---@param layout string
function UI.Hide(audience, layout) end

--- A node's text: a key, its arguments by name (numbers, text, content ids for their names).
---@param audience Enum.Audience|Player|Team|Player[]
---@param path string
---@param text string|number
---@param args? table
function UI.SetText(audience, path, text, args) end

--- A bar's fill.
---@param audience Enum.Audience|Player|Team|Player[]
---@param path string
---@param value number
function UI.SetValue(audience, path, value) end

--- A node's image: an asset, or a content id (its icon).
---@param audience Enum.Audience|Player|Team|Player[]
---@param path string
---@param image string
function UI.SetImage(audience, path, image) end

--- Shows or hides a node, the stock interface's too.
---@param audience Enum.Audience|Player|Team|Player[]
---@param path string
---@param visible boolean
function UI.SetVisible(audience, path, visible) end

--- Enables or disables a button.
---@param audience Enum.Audience|Player|Team|Player[]
---@param path string
---@param enabled boolean
function UI.SetEnabled(audience, path, enabled) end

--- A repeat list's entries: each a table of its children's text, or {text, image, value, visible, enabled} (image an asset or a content id).
---@param audience Enum.Audience|Player|Team|Player[]
---@param path string
---@param entries table[]
function UI.SetList(audience, path, entries) end

--- A live value each player's game computes from what it sees: {unit = u, stat = "health"|"mana"}, {player = p, stock = id}, {timer = name}, {store = key}, {clock = true}.
---@param audience Enum.Audience|Player|Team|Player[]
---@param path string
---@param binding table
function UI.Bind(audience, path, binding) end

-- The computer players.
Ai = {}

--- A computer player's waves on or off.
---@param player Player
---@param on boolean
function Ai.SetWaves(player, on) end

--- Sends the next wave at once.
---@param player Player
function Ai.SendWave(player) end

--- Where its waves go.
---@param player Player
---@param target Enum.Target|Region
function Ai.SetTarget(player, target) end

--- Its behaviour.
---@param player Player
---@param behaviour Enum.Behaviour
function Ai.SetBehaviour(player, behaviour) end

--- A dormant computer player starts.
---@param player Player
function Ai.Start(player) end

-- Campaign variables and the campaign player's tech.
Campaign = {}

--- A campaign variable.
---@param name string
---@return any
function Campaign.Get(name) end

--- Sets a campaign variable (a number, text or boolean).
---@param name string
---@param value any
function Campaign.Set(name, value) end

--- Unlocks tech for the rest of the mission.
---@param id string
function Campaign.Allow(id) end

--- Locks tech for the rest of the mission.
---@param id string
function Campaign.Forbid(id) end

-- The script's log, for the map's maker; players never see it.
Debug = {}

--- Writes a value to the script's log (map-watch, autoplay and the game's log print it): text as it is, anything else as a literal. Players never see it, and it changes nothing: it costs none of the run's calls, and a run that fails keeps its lines.
---@param value any
function Debug.Log(value) end

--- Calls `handler` with the event's payload each time it happens; `filter` narrows it.
---@overload fun(event: "MatchStart", handler: fun(e: MatchStartEvent), filter?: table)
---@overload fun(event: "Tick", handler: fun(e: TickEvent), filter?: table)
---@overload fun(event: "Timer", handler: fun(e: TimerEvent), filter?: table)
---@overload fun(event: "UnitDied", handler: fun(e: UnitDiedEvent), filter?: table)
---@overload fun(event: "UnitCreated", handler: fun(e: UnitCreatedEvent), filter?: table)
---@overload fun(event: "UnitEnteredRegion", handler: fun(e: UnitEnteredRegionEvent), filter?: table)
---@overload fun(event: "UnitLeftRegion", handler: fun(e: UnitLeftRegionEvent), filter?: table)
---@overload fun(event: "ItemSold", handler: fun(e: ItemSoldEvent), filter?: table)
---@overload fun(event: "ItemPickedUp", handler: fun(e: ItemPickedUpEvent), filter?: table)
---@overload fun(event: "HeroLeveled", handler: fun(e: HeroLeveledEvent), filter?: table)
---@overload fun(event: "PlayerDefeated", handler: fun(e: PlayerDefeatedEvent), filter?: table)
---@overload fun(event: "UIAction", handler: fun(e: UIActionEvent), filter?: table)
---@overload fun(event: "ObjectiveChanged", handler: fun(e: ObjectiveChangedEvent), filter?: table)
---@overload fun(event: "MatchEnded", handler: fun(e: MatchEndedEvent), filter?: table)
---@overload fun(event: "ChatMessage", handler: fun(e: ChatMessageEvent), filter?: table)
---@overload fun(event: "UnitDamaged", handler: fun(e: UnitDamagedEvent), filter?: table)
---@overload fun(event: "AbilityCast", handler: fun(e: AbilityCastEvent), filter?: table)
---@overload fun(event: "ResearchCompleted", handler: fun(e: ResearchCompletedEvent), filter?: table)
---@overload fun(event: "UnitTrained", handler: fun(e: UnitTrainedEvent), filter?: table)
---@overload fun(event: "ConstructionFinished", handler: fun(e: ConstructionFinishedEvent), filter?: table)
---@overload fun(event: "UnitClicked", handler: fun(e: UnitClickedEvent), filter?: table)
---@overload fun(event: "Custom", handler: fun(e: CustomEvent), filter?: table)
---@param event Enum.Event
---@param handler fun(e: table)
---@param filter? table
function Event.On(event, handler, filter) end

--- The script's scenes: `function Scenes.name() … end`, started with `Scene.Play("name")`.
---@type table<string, fun()>
Scenes = {}
