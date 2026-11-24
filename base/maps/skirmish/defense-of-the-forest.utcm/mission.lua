-- Defense of the Forest: the hero pick at the start, lane waves, heroes coming back at
-- their fountain, Dota 2's economy (7.42) and its strength, agility and intelligence, the jungle camps and the River Queen coming back,
-- and the glow wells. West is team 1 (the odd seats, its colony player 17), East team 2
-- (the even seats, its colony player 18): the first six seats play three a side, all sixteen
-- eight a side. The Hearts are vital: lose yours and your side is out.
-- Each lane has two barracks a side behind its last tower: break one and your waves down
-- that lane come with elite fighters of its kind (melee or ranged) from then on; break all
-- six and your waves come mega down every lane.

local FIRST_WAVE = 20
local WAVE_EVERY = 30
local TRICKLE = 3           -- Nectar for each hero player every two seconds (90 a minute)
local PASSIVE_XP = 5        -- experience for every hero every six seconds (50 a minute)
local WELL_EVERY = 120
local PICK_TIME = 30        -- then whoever has not chosen gets a random hero

local function route(...)
  local regions = {}
  for i, id in ipairs({...}) do regions[i] = Region.Get(id) end
  return regions
end

local SIDES = {
  {name = "west", colony = Player.Get(17), fountain = Region.Get("w-fountain"),
   melee = "unit.lanes.ant-warrior", ranged = "unit.lanes.ant-spitter",
   elite = {melee = "unit.lanes.ant-warrior-elite", ranged = "unit.lanes.ant-spitter-elite"},
   mega = {melee = "unit.lanes.ant-warrior-mega", ranged = "unit.lanes.ant-spitter-mega"},
   lanes = {route("w-north", "n-a", "n-b", "n-c", "e-north", "e-heart"),
            route("w-mid", "m-b", "e-mid", "e-heart"),
            route("w-south", "s-a", "s-b", "s-c", "e-south", "e-heart")}},
  {name = "east", colony = Player.Get(18), fountain = Region.Get("e-fountain"),
   melee = "unit.lanes.beetle-shield", ranged = "unit.lanes.beetle-bolter",
   elite = {melee = "unit.lanes.beetle-shield-elite", ranged = "unit.lanes.beetle-bolter-elite"},
   mega = {melee = "unit.lanes.beetle-shield-mega", ranged = "unit.lanes.beetle-bolter-mega"},
   lanes = {route("e-north", "n-c", "n-b", "n-a", "w-north", "w-heart"),
            route("e-mid", "m-b", "w-mid", "w-heart"),
            route("e-south", "s-c", "s-b", "s-a", "w-south", "w-heart")}},
}

local CAMPS = {
  {id = "camp.nw-small", every = 60, units = {{"unit.neutral.capling", 138, 128}, {"unit.neutral.capling", 142, 128}, {"unit.neutral.thorn-slinger", 140, 130}}},
  {id = "camp.sw-small", every = 60, units = {{"unit.neutral.capling", 138, 320}, {"unit.neutral.capling", 142, 320}, {"unit.neutral.thorn-slinger", 140, 322}}},
  {id = "camp.ne-small", every = 60, units = {{"unit.neutral.capling", 306, 128}, {"unit.neutral.capling", 310, 128}, {"unit.neutral.thorn-slinger", 308, 130}}},
  {id = "camp.se-small", every = 60, units = {{"unit.neutral.capling", 306, 320}, {"unit.neutral.capling", 310, 320}, {"unit.neutral.thorn-slinger", 308, 322}}},
  {id = "camp.nw-medium", every = 60, units = {{"unit.neutral.bloom-witch", 182, 128}, {"unit.neutral.twigcaster", 180, 130}, {"unit.neutral.twigcaster", 184, 130}}},
  {id = "camp.sw-medium", every = 60, units = {{"unit.neutral.bloom-witch", 182, 320}, {"unit.neutral.twigcaster", 180, 322}, {"unit.neutral.twigcaster", 184, 322}}},
  {id = "camp.ne-medium", every = 60, units = {{"unit.neutral.bloom-witch", 266, 128}, {"unit.neutral.twigcaster", 264, 130}, {"unit.neutral.twigcaster", 268, 130}}},
  {id = "camp.se-medium", every = 60, units = {{"unit.neutral.bloom-witch", 266, 320}, {"unit.neutral.twigcaster", 264, 322}, {"unit.neutral.twigcaster", 268, 322}}},
  {id = "camp.nw-large", every = 60, units = {{"unit.neutral.briar-hulk", 150, 176}, {"unit.neutral.nest-mother", 154, 176}, {"unit.neutral.briar-hulk", 152, 179}}},
  {id = "camp.sw-large", every = 60, units = {{"unit.neutral.briar-hulk", 150, 272}, {"unit.neutral.nest-mother", 154, 272}, {"unit.neutral.briar-hulk", 152, 275}}},
  {id = "camp.ne-large", every = 60, units = {{"unit.neutral.briar-hulk", 294, 176}, {"unit.neutral.nest-mother", 298, 176}, {"unit.neutral.briar-hulk", 296, 179}}},
  {id = "camp.se-large", every = 60, units = {{"unit.neutral.briar-hulk", 294, 272}, {"unit.neutral.nest-mother", 298, 272}, {"unit.neutral.briar-hulk", 296, 275}}},
  {id = "camp.nw-pull", every = 60, units = {{"unit.neutral.bloom-witch", 118, 148}, {"unit.neutral.twigcaster", 116, 150}, {"unit.neutral.twigcaster", 120, 150}}},
  {id = "camp.sw-pull", every = 60, units = {{"unit.neutral.bloom-witch", 118, 300}, {"unit.neutral.twigcaster", 116, 302}, {"unit.neutral.twigcaster", 120, 302}}},
  {id = "camp.ne-pull", every = 60, units = {{"unit.neutral.bloom-witch", 330, 148}, {"unit.neutral.twigcaster", 328, 150}, {"unit.neutral.twigcaster", 332, 150}}},
  {id = "camp.se-pull", every = 60, units = {{"unit.neutral.bloom-witch", 330, 300}, {"unit.neutral.twigcaster", 328, 302}, {"unit.neutral.twigcaster", 332, 302}}},
  {id = "camp.river-queen", every = 300, units = {{"unit.lanes.river-queen", 224, 122}}},
}

local LANES = {"n", "m", "s"}
local WELLS = {"well-n", "well-s"}
local GLOWS = {"item.lanes.glow-of-might", "item.lanes.glow-of-life"}
local NOBODY = Player.None()
local ALL = Enum.Audience.All
local RIVER_QUEEN = "unit.lanes.river-queen"

-- Each player's number and side, asked once a run (a run has 4,096 API calls).
local NUMBER, SIDE = {}, {}

local function number_of(p)
  local n = NUMBER[p]
  if not n then
    n = p:GetNumber()
    NUMBER[p] = n
  end
  return n
end

local function hero_player(p)
  local n = p and number_of(p) or 0
  return n >= 1 and n <= 16
end

local function side_of(player)
  local side = SIDE[player]
  if not side then
    side = SIDES[player:GetTeam():GetNumber()]
    SIDE[player] = side
  end
  return side
end

-- Turbo (the lobby's Game mode) doubles gold and experience: passive income here, the
-- engine's kill bounties and experience through Match.SetRewardRates.
local function rate()
  return Match.GetOption("mode") == "turbo" and 2 or 1
end

-- Strength, agility and intelligence (D206), Dota's: each hero's base, gain a level and
-- primary attribute ("all" for a universal hero). Each point of strength gives 22 health and
-- 0.1 regeneration, of agility 1/6 armour and 1% attack speed, of intelligence 12 mana and
-- 0.05 regeneration; each point of the primary one a point of damage (a universal hero 0.45
-- of each).
local ATTRIBUTES = {
  ["unit.lanes.reaver"] = {primary = "str", str = {24, 3.2}, agi = {18, 1.6}, int = {16, 1.4}},
  ["unit.lanes.thornblade"] = {primary = "agi", str = {18, 2.0}, agi = {24, 3.0}, int = {15, 1.4}},
  ["unit.lanes.arcwright"] = {primary = "int", str = {18, 2.0}, agi = {15, 1.4}, int = {25, 3.4}},
  ["unit.lanes.root-seer"] = {primary = "int", str = {19, 2.2}, agi = {16, 1.5}, int = {23, 3.0}},
  ["unit.lanes.herald"] = {primary = "all", str = {21, 2.4}, agi = {20, 2.2}, int = {21, 2.4}},
  ["unit.lanes.shellwarden"] = {primary = "str", str = {26, 3.4}, agi = {12, 1.2}, int = {16, 1.6}},
  ["unit.ants.marshal"] = {primary = "str", str = {25, 2.9}, agi = {17, 1.8}, int = {15, 1.5}},
  ["unit.ants.queen"] = {primary = "int", str = {18, 2.1}, agi = {16, 1.6}, int = {24, 3.2}},
  ["unit.ants.royal-alchemist"] = {primary = "all", str = {20, 2.3}, agi = {19, 2.0}, int = {20, 2.3}},
  ["unit.beetles.coilkeeper"] = {primary = "int", str = {17, 1.9}, agi = {15, 1.5}, int = {26, 3.6}},
  ["unit.beetles.forgemaster"] = {primary = "agi", str = {19, 2.0}, agi = {23, 2.8}, int = {17, 1.6}},
  ["unit.beetles.hornbreaker"] = {primary = "str", str = {25, 3.1}, agi = {19, 1.9}, int = {14, 1.3}},
}
local FOREST_HEROES = require("dotf.forest_heroes")
for _, hero in ipairs(FOREST_HEROES.heroes) do ATTRIBUTES[hero] = FOREST_HEROES.attributes[hero] end

-- Attributes items give, by item id: {str, agi, int}.
local ITEM_ATTRIBUTES = require("dotf.items")

-- A hero's attributes at its level with its items and its Attribute Bonus rank (+2 each
-- a rank): totals and the items' part.
local function attributes(definition, level, items, learned)
  local a = ATTRIBUTES[definition]
  if not a then return nil end
  local total, bonus = {}, {str = 0, agi = 0, int = 0}
  for _, item in ipairs(items) do
    local given = ITEM_ATTRIBUTES[item]
    if given then
      bonus.str, bonus.agi, bonus.int = bonus.str + given[1], bonus.agi + given[2], bonus.int + given[3]
    end
  end
  for _, k in ipairs({"str", "agi", "int"}) do
    total[k] = math.floor(a[k][1] + a[k][2] * (level - 1)) + 2 * learned + bonus[k]
  end
  return total, bonus, a.primary
end

-- What attributes do, as the unit's own bonuses.
local function attribute_bonus(total, primary)
  local damage = primary == "all" and (total.str + total.agi + total.int) * 0.45 or total[primary]
  return {
    maxHealth = total.str * 22, healthRegen = total.str * 0.1,
    armour = total.agi / 6, attackSpeed = total.agi,
    maxMana = total.int * 12, manaRegen = total.int * 0.05,
    damage = damage,
  }
end

-- Applies a hero's attributes when they changed since the last time (kept in `known`).
local function apply_attributes(hero, definition, level, items, known)
  local total, bonus, primary =
    attributes(definition, level, items, hero:GetAbilityRank("attribute-bonus"))
  if not total then return end
  local key = table.concat({total.str, total.agi, total.int, bonus.str, bonus.agi, bonus.int}, ",")
  local name = hero:GetName()
  if known[name] == key then return end
  known[name] = key
  hero:SetBonus(attribute_bonus(total, primary))
  hero:SetStat("strength", total.str, bonus.str)
  hero:SetStat("agility", total.agi, bonus.agi)
  hero:SetStat("intelligence", total.int, bonus.int)
end

-- The forest calls out what happens, with the face of who did it.
local function announce(portrait, line, seconds)
  Talk.Show("speaker.lanes.forest", portrait, "line.defense-of-the-forest." .. line,
    {seconds = seconds or 3})
end

-- The kills each side's heroes made, in the middle of the bar at the top.
local function scoreboard()
  UI.SetText(ALL, "topbar/bar/center/west-kills", Store.Get("kills.west") or 0)
  UI.SetText(ALL, "topbar/bar/center/east-kills", Store.Get("kills.east") or 0)
end

-- A hero's place in the bar at the top (ui/topbar.json): its portrait, dimmed with the
-- seconds to its return while fallen, and a dot for its ultimate (its last ability):
-- hidden until learned, red while it cools down, green when ready.
local function top_slot(hero, definition)
  if not hero then
    return {portrait = {visible = false}, dead = {visible = false}, time = {visible = false},
            ready = {visible = false}, cooling = {visible = false}}
  end
  local slot = {portrait = {image = definition, visible = true}}
  local alive = hero:IsAlive()
  slot.dead = {visible = not alive}
  slot.time = {visible = false}
  if not alive then
    local back = Timer.Get("revive." .. hero:GetName())
    if back then
      slot.time = {text = math.ceil(back:GetRemaining()), visible = true}
    end
  end
  local abilities = alive and hero:GetAbilities() or {}
  local ultimate = abilities[#abilities]
  local learned = ultimate ~= nil and ultimate.rank > 0
  slot.ready = {visible = learned and ultimate.cooldown == 0}
  slot.cooling = {visible = learned and ultimate.cooldown > 0}
  return slot
end

-- The scores board (Tab, ui/stats.json): every hero with their level, kills, deaths, Nectar
-- and items.
local function stats_row(p)
  local n = p:GetNumber()
  local row = {
    kills = Store.Get("kills.p" .. n) or 0,
    deaths = Store.Get("deaths.p" .. n) or 0,
    nectar = p:GetStock("item.nectar"),
  }
  for i = 1, 6 do
    row["items/item" .. i] = {visible = false}
  end
  local hero = p:GetHeroes()[1]
  if not hero then
    row.hero = "ui.defense-of-the-forest.pick.choosing"
    row.portrait = {visible = false}
    return row, top_slot(nil)
  end
  local definition = hero:GetDefinition()
  row.hero = definition .. ".name"
  row.portrait = {image = definition, visible = true}
  row.level = hero:GetLevel() or 1
  local items = hero:GetItems()
  for i, item in ipairs(items) do
    row["items/item" .. i] = {image = item, visible = true}
  end
  return row, top_slot(hero, definition), {hero, definition, row.level, items}
end

-- Each player's career on this map, kept across matches (PersistentStore): games, wins,
-- hero kills and deaths, shown to that player alone under the board.
local CAREER = {"games", "wins", "kills", "deaths"}

local function add_career(p, key)
  if hero_player(p) then
    PersistentStore.Set(p, key, (PersistentStore.Get(p, key) or 0) + 1)
  end
end

local function career(p)
  if not PersistentStore.IsAvailable(p) then return end
  local args = {}
  for _, key in ipairs(CAREER) do args[key] = PersistentStore.Get(p, key) or 0 end
  UI.SetText(p, "stats/board/record", "ui.defense-of-the-forest.stats.record", args)
  UI.SetVisible(p, "stats/board/record", true)
end

local function stats()
  local rows, slots = {west = {}, east = {}}, {west = {}, east = {}}
  local known = Store.Get("attributes") or {}
  local changed = false
  for _, p in ipairs(Player.GetAll()) do
    if hero_player(p) then
      local side = side_of(p).name
      local row, slot, hero = stats_row(p)
      table.insert(rows[side], row)
      table.insert(slots[side], slot)
      career(p)
      if hero and hero[1]:IsAlive() then
        local before = known[hero[1]:GetName()]
        apply_attributes(hero[1], hero[2], hero[3], hero[4], known)
        changed = changed or known[hero[1]:GetName()] ~= before
      end
    end
  end
  if changed then Store.Set("attributes", known) end
  UI.SetList(ALL, "stats/board/west", rows.west)
  UI.SetList(ALL, "stats/board/east", rows.east)
  UI.SetList(ALL, "topbar/bar/west", slots.west)
  UI.SetList(ALL, "topbar/bar/east", slots.east)
end

-- Dota's creep upgrades: every seven and a half minutes the waves come stronger, each
-- upgrade adding health and damage by role.
local UPGRADE_EVERY = 450
local UPGRADE = {melee = {health = 12, damage = 1}, ranged = {health = 12, damage = 2},
                 siege = {health = 16, damage = 3}}

-- A unit the script makes joins the world when the script's run ends, so each wave
-- creep takes its upgrades as it arrives (UnitCreated, below).
local ROLE = {}

local CATAPULT = "unit.lanes.catapult"
local SIEGE_EVERY = 4

-- A wave down every lane of a side; `siege` adds a catapult to each.
local function wave(side, siege)
  -- Dota's waves: three melee and a ranged fighter, one more melee from 15:00 and one
  -- more ranged from 35:00.
  local time = Match.GetTime()
  local melee = time >= 900 and 4 or 3
  local ranged = time >= 2100 and 2 or 1
  local mega = Store.Get("mega." .. side.name)
  for l, lane in ipairs(side.lanes) do
    local x, y = lane[1]:GetCenter()
    local elite = "elite." .. side.name .. "." .. LANES[l] .. "."
    local kinds = {}
    for _, role in ipairs({"melee", "ranged"}) do
      kinds[role] = mega and side.mega[role] or Store.Get(elite .. role) and side.elite[role]
        or side[role]
    end
    for i = 1, melee + ranged do
      local role = i > melee and "ranged" or "melee"
      local kind = kinds[role]
      local u = Unit.Create(kind, side.colony, x + (i % 3) * 2 - 2, y + (i // 3) * 2 - 1)
      u:IssueRoute({table.unpack(lane, 2)})
    end
    -- Every fourth wave brings a catapult behind the rest.
    if siege then
      local u = Unit.Create(CATAPULT, side.colony, x, y + 3)
      u:IssueRoute({table.unpack(lane, 2)})
    end
  end
end

-- The waves begin once every hero player has a hero.
local function begin_waves()
  if Store.Get("waves-begun") then return end
  Store.Set("waves-begun", true)
  Timer.After(FIRST_WAVE, "first-wave")
  UI.Show(ALL, "countdown")
  UI.SetText(ALL, "countdown/panel/label", "ui.defense-of-the-forest.next-wave")
  UI.Bind(ALL, "countdown/panel/time", {timer = "first-wave"})
end

Event.On(Enum.Event.MatchStart, function()
  if rate() == 2 then Match.SetRewardRates(200, 200) end
  UI.Show(ALL, "topbar")
  UI.Bind(ALL, "topbar/bar/center/clock", {clock = true})
  scoreboard()
  for _, p in ipairs(Player.GetAll()) do add_career(p, "games") end
  -- Half a second off the other timers' beat, so its run is its own.
  Timer.After(0.5, "stats-start")
  Timer.Every(2, "trickle")
  Timer.Every(6, "wisdom")
  Timer.Every(5, "camps")
  Timer.Every(WELL_EVERY, "wells")
  Timer.Every(1, "gourds")
end)

-- The waves sent so far; every SIEGE_EVERY-th brings catapults.
local function next_wave()
  local n = (Store.Get("wave-count") or 0) + 1
  Store.Set("wave-count", n)
  local siege = n % SIEGE_EVERY == 0
  for _, side in ipairs(SIDES) do wave(side, siege) end
end

Event.On(Enum.Event.Timer, function()
  next_wave()
  Timer.Every(WAVE_EVERY, "waves")
  UI.Bind(ALL, "countdown/panel/time", {timer = "waves"})
end, {name = "first-wave"})

Event.On(Enum.Event.Timer, next_wave, {name = "waves"})

for _, side in ipairs(SIDES) do
  for _, set in ipairs({side, side.elite, side.mega}) do
    ROLE[set.melee], ROLE[set.ranged] = "melee", "ranged"
  end
end
ROLE[CATAPULT] = "siege"

Event.On(Enum.Event.UnitCreated, function(e)
  local k = math.floor(Match.GetTime() / UPGRADE_EVERY)
  local step = UPGRADE[ROLE[e.definition]]
  if k > 0 and step then
    e.unit:SetBonus({maxHealth = step.health * k, damage = step.damage * k})
  end
end, {owners = {SIDES[1].colony, SIDES[2].colony}})

Event.On(Enum.Event.Timer, function()
  local gold = TRICKLE * rate()
  for _, p in ipairs(Player.GetAll()) do
    if hero_player(p) then p:AddStock("item.nectar", gold) end
  end
end, {name = "trickle"})

-- Every hero grows a little by itself, even while fallen (Dota's passive experience).
Event.On(Enum.Event.Timer, function()
  local xp = PASSIVE_XP * rate()
  for _, p in ipairs(Player.GetAll()) do
    if hero_player(p) then
      local hero = p:GetHeroes()[1]
      if hero then hero:AddExperience(xp) end
    end
  end
end, {name = "wisdom"})

Event.On(Enum.Event.Timer, function()
  Timer.Every(1, "stats")
end, {name = "stats-start"})

-- The board (each player opens it on their own screen) is refreshed every second.
Event.On(Enum.Event.Timer, stats, {name = "stats"})

-- The winning side's players count the win.
Event.On(Enum.Event.MatchEnded, function(e)
  for _, p in ipairs(e.winners) do add_career(p, "wins") end
end)

-- The River Queen's health shows while she is fought: from a blow she takes until she has
-- gone a while without one.
local BOSS_CALM = 8
Event.On(Enum.Event.UnitDamaged, function(e)
  Store.Set("boss-hit", Match.GetTime())
  if not Store.Get("boss") then
    Store.Set("boss", true)
    UI.Show(ALL, "boss-bar")
    UI.SetText(ALL, "boss-bar/panel/name", RIVER_QUEEN .. ".name")
    UI.Bind(ALL, "boss-bar/panel/health", {unit = e.unit, stat = "health"})
    UI.Bind(ALL, "boss-bar/panel/health/value", {unit = e.unit, stat = "health"})
  end
end, {definitions = {RIVER_QUEEN}})

local function boss_calm()
  local queen = Unit.Find({definitions = {RIVER_QUEEN}, limit = 1})[1]
  local hit = Store.Get("boss-hit")
  if Store.Get("boss") and not (queen and hit and Match.GetTime() - hit < BOSS_CALM) then
    Store.Set("boss", nil)
    UI.Hide(ALL, "boss-bar")
  end
end
Event.On(Enum.Event.Timer, boss_calm, {name = "gourds"})

-- A camp comes back a while after its last member fell.
Event.On(Enum.Event.Timer, function()
  for i, camp in ipairs(CAMPS) do
    local back = "camp." .. camp.id
    if not Timer.Get(back) and #Region.Get(camp.id):FindUnits({owners = {NOBODY}}) == 0 then
      Timer.After(camp.every, back, {camp = i})
    end
  end
end, {name = "camps"})

Event.On(Enum.Event.Timer, function(e)
  if not (e.data and e.data.camp) then return end
  local camp = CAMPS[e.data.camp]
  for _, u in ipairs(camp.units) do
    Unit.Create(u[1], NOBODY, u[2], u[3], {camp = camp.id})
  end
end)

-- A glow grows in each well every two minutes, while none lies there.
Event.On(Enum.Event.Timer, function()
  for i, well in ipairs(WELLS) do
    local key = "glow." .. well
    local glow = Store.Get(key)
    if not glow or not glow:IsAlive() then
      local x, y = Region.Get(well):GetCenter()
      local n = (Match.GetTime() // WELL_EVERY + i) % #GLOWS + 1
      Store.Set(key, Item.Create(GLOWS[n], x, y))
    end
  end
end, {name = "wells"})

-- Dota's respawn time by level (Turbo a quarter shorter).
local RESPAWN = {12, 15, 18, 21, 24, 26, 28, 30, 32, 34, 36, 44, 46, 48, 50, 52, 54, 65, 70, 75,
                 80, 85, 90, 95, 100}

local function respawn(level)
  return RESPAWN[math.min(math.max(level, 1), #RESPAWN)] * (rate() == 2 and 0.75 or 1)
end

-- Gold to every hero player of a side.
local function side_gold(side, amount)
  for _, p in ipairs(Player.GetAll()) do
    if hero_player(p) and side_of(p) == side then p:AddStock("item.nectar", amount) end
  end
end

-- Heroes come back at their side's fountain. A hero kill pays Dota's bounty: 100 and 10 a
-- level of the fallen (135 more for the first blood) to the killer, or shared by the other
-- side's heroes when creeps or towers landed it.
Event.On(Enum.Event.UnitDied, function(e)
  if not hero_player(e.owner) then return end
  local level = e.unit:GetLevel() or 1
  Timer.After(respawn(level), "revive." .. e.unit:GetName(), {hero = e.unit, side = side_of(e.owner).name})
  local gold = (100 + 10 * level + (Store.Get("first-blood") and 0 or 135)) * rate()
  if hero_player(e.killer) then
    e.killer:AddStock("item.nectar", gold)
  elseif e.killer and e.killer ~= NOBODY then
    local side = side_of(e.owner) == SIDES[1] and SIDES[2] or SIDES[1]
    side_gold(side, gold // 3)
  end
  -- The kill streaks the forest calls out, and the scores.
  Store.Set("k." .. e.unit:GetName(), nil)
  local deaths = "deaths.p" .. e.owner:GetNumber()
  Store.Set(deaths, (Store.Get(deaths) or 0) + 1)
  add_career(e.owner, "deaths")
  if not hero_player(e.killer) then return end
  local killer = "kills.p" .. e.killer:GetNumber()
  Store.Set(killer, (Store.Get(killer) or 0) + 1)
  add_career(e.killer, "kills")
  local hero = e.killer:GetHeroes()[1]
  if not hero then return end
  local kills = "kills." .. side_of(e.killer).name
  Store.Set(kills, (Store.Get(kills) or 0) + 1)
  scoreboard()
  local n = (Store.Get("k." .. hero:GetName()) or 0) + 1
  Store.Set("k." .. hero:GetName(), n)
  local face = hero:GetDefinition()
  if not Store.Get("first-blood") then
    Store.Set("first-blood", true)
    announce(face, "first-blood")
  elseif n == 3 then
    announce(face, "on-the-hunt")
  elseif n == 5 then
    announce(face, "feeding-frenzy")
  elseif n >= 7 and n % 2 == 1 then
    announce(face, "apex-predator")
  end
end, {heroes = true})

Event.On(Enum.Event.Timer, function(e)
  if not (e.data and e.data.hero) then return end
  local fountain = e.data.side == "west" and SIDES[1].fountain or SIDES[2].fountain
  e.data.hero:Revive(fountain:GetCenter())
end)

-- Dota's building gold (7.42): every hero of the side that broke it, and more to the hero
-- who landed the last blow. Towers by their tier (1 outer to 4 by the Heart).
local BUILDING_GOLD = {
  ["tower"] = {75, 100}, ["tower-t2"] = {100, 125}, ["tower-t3"] = {125, 150}, ["tower-t4"] = {150, 175},
  ["melee-barracks"] = {125, 100}, ["ranged-barracks"] = {100, 100},
}

Event.On(Enum.Event.UnitDied, function(e)
  local name = e.unit:GetName()
  local kind = string.match(e.definition, "^building%.lanes%.%a+%-(.+)$")
  local paid = kind and BUILDING_GOLD[kind]
  if paid then
    local owner_side = string.match(name, "^(%a+)%.") == "west" and SIDES[1] or SIDES[2]
    local breakers = owner_side == SIDES[1] and SIDES[2] or SIDES[1]
    side_gold(breakers, paid[1] * rate())
    local last = hero_player(e.killer) and side_of(e.killer) == breakers
    if last then e.killer:AddStock("item.nectar", paid[2] * rate()) end
    -- Each paid player sees their gold rise over the ruin.
    for _, p in ipairs(Player.GetAll()) do
      if hero_player(p) and side_of(p) == breakers then
        local gold = paid[1] * rate() + ((last and p == e.killer) and paid[2] * rate() or 0)
        FloatingText.Show(e.x, e.y, "+" .. gold, {players = {p}, colour = "#ffd34d"})
      end
    end
  end
  local fallen = string.match(name, "^(%a+)%.tower%.")
  if fallen then
    announce(e.definition, fallen .. "-tower-falls")
  end
  -- A barracks falls: the other side's waves down its lane turn elite of its kind.
  local side, lane, role = string.match(name, "^(%a+)%.barracks%.(%a)%.(%a+)$")
  if side then
    local other = side == "west" and "east" or "west"
    Store.Set("elite." .. other .. "." .. lane .. "." .. role, true)
    -- Every barracks of a side gone: the other side's waves come mega down every lane.
    local count = (Store.Get("fallen." .. side) or 0) + 1
    Store.Set("fallen." .. side, count)
    if count >= 6 then
      Store.Set("mega." .. other, true)
      announce(e.definition, other .. "-mega", 4)
    else
      announce(e.definition, other .. "-elite")
    end
  end
end, {owners = {SIDES[1].colony, SIDES[2].colony}})

-- The River Queen leaves her Pearl where she falls.
Event.On(Enum.Event.UnitDied, function(e)
  Item.Create("item.lanes.queens-pearl", e.x, e.y)
  Store.Set("boss", nil)
  UI.Hide(ALL, "boss-bar")
  if e.killer and e.killer ~= NOBODY then
    announce(e.definition, side_of(e.killer).name .. "-slays-the-river-queen", 4)
    -- Dota's Roshan: 125 to every hero of the side (the last hit's 245 is her bounty).
    side_gold(side_of(e.killer), 125 * rate())
  end
end, {definitions = {RIVER_QUEEN}})

-- The hero pick (ui/pick.json): each hero player chooses one of the heroes, each once a
-- side; the lobby's Heroes option Random, "-random", computer players and the end of the
-- pick time choose at random. A hero comes at its side's fountain.
local HEROES = {
  "unit.lanes.reaver", "unit.lanes.thornblade", "unit.lanes.arcwright",
  "unit.lanes.root-seer", "unit.lanes.herald", "unit.lanes.shellwarden",
  "unit.ants.marshal", "unit.ants.queen", "unit.ants.royal-alchemist",
  "unit.beetles.coilkeeper", "unit.beetles.forgemaster", "unit.beetles.hornbreaker",
}
for _, hero in ipairs(FOREST_HEROES.heroes) do table.insert(HEROES, hero) end

local function hero_players()
  local out = {}
  for _, p in ipairs(Player.GetAll()) do
    if hero_player(p) then table.insert(out, p) end
  end
  return out
end

-- The heroes each side has, by the number of the player who took them.
local TAKEN

local function taken(side, hero)
  TAKEN = TAKEN or Store.Get("taken") or {west = {}, east = {}}
  return TAKEN[side.name][hero]
end

local HAS_HERO = {}

local function choosing(p)
  if HAS_HERO[p] == nil then HAS_HERO[p] = #p:GetHeroes() > 0 end
  return not HAS_HERO[p]
end

-- What one player sees: the heroes, theirs ringed and their side's taken ones marked, the
-- chosen hero's portrait and words, and their side's picks.
local function pick_view(p)
  local side = side_of(p)
  local choice = HEROES[Store.Get("choice.p" .. number_of(p)) or 0]
  local cards = {}
  for i, hero in ipairs(HEROES) do
    local gone = taken(side, hero) ~= nil
    cards[i] = {portrait = {image = hero}, name = hero .. ".name", enabled = not gone,
                ring = {visible = hero == choice}, taken = {visible = gone}}
  end
  UI.SetList(p, "pick/panel/heroes", cards)
  local shown = choice or HEROES[1]
  UI.SetImage(p, "pick/panel/details/portrait", shown)
  UI.SetText(p, "pick/panel/details/name", shown .. ".name")
  UI.SetText(p, "pick/panel/details/description", shown .. ".description")
  UI.SetEnabled(p, "pick/panel/details/confirm", choice ~= nil and not taken(side, choice))
  -- Each teammate's hero, by who took it (a hero made this run is not yet found).
  local theirs = {}
  for _, hero in ipairs(HEROES) do
    local n = taken(side, hero)
    if n then theirs[n] = hero end
  end
  local team = {}
  for _, q in ipairs(hero_players()) do
    if side_of(q) == side then
      local definition = theirs[number_of(q)]
      table.insert(team, {
        portrait = definition and {image = definition, visible = true} or {visible = false},
        hero = definition and definition .. ".name" or "ui.defense-of-the-forest.pick.choosing"})
    end
  end
  UI.SetList(p, "pick/panel/team", team)
end

local function pick_views()
  for _, p in ipairs(hero_players()) do
    if choosing(p) and not p:IsComputer() then pick_view(p) end
  end
end

local function all_chosen()
  for _, p in ipairs(hero_players()) do
    if choosing(p) then return false end
  end
  return true
end

-- Each hero player's courier (D214), as Dota's: it waits at the fountain, fetches the
-- stash and carries it to its hero, and comes back 50 seconds and 7 a hero level after it
-- falls.
local COURIER = "unit.lanes.courier"

local function courier_for(p)
  local x, y = side_of(p).fountain:GetCenter()
  Unit.Create(COURIER, p, x + 3, y + 3)
end

Event.On(Enum.Event.UnitDied, function(e)
  if not hero_player(e.owner) then return end
  local hero = e.owner:GetHeroes()[1]
  local level = hero and hero:GetLevel() or 1
  Timer.After((50 + 7 * level) * (rate() == 2 and 0.5 or 1), "courier.p" .. e.owner:GetNumber(),
    {courier = e.owner:GetNumber()})
end, {definitions = {COURIER}})

Event.On(Enum.Event.Timer, function(e)
  if not (e.data and e.data.courier) then return end
  for _, p in ipairs(Player.GetAll()) do
    if p:GetNumber() == e.data.courier then courier_for(p) end
  end
end)

local function give_hero(p, hero)
  local side = side_of(p)
  if not choosing(p) or taken(side, hero) then return false end
  TAKEN[side.name][hero] = number_of(p)
  Store.Set("taken", TAKEN)
  HAS_HERO[p] = true
  local x, y = side.fountain:GetCenter()
  Unit.Create(hero, p, x, y)
  courier_for(p)
  UI.Hide(p, "pick")
  return true
end

local function random_hero(p)
  local free = {}
  for _, hero in ipairs(HEROES) do
    if not taken(side_of(p), hero) then table.insert(free, hero) end
  end
  if #free > 0 then give_hero(p, Rng.Pick(free)) end
end

-- After any pick: everyone still choosing sees it, and the waves begin when none is left.
local function picked()
  if all_chosen() then
    local timer = Timer.Get("pick")
    if timer then timer:Remove() end
    begin_waves()
  else
    pick_views()
  end
end

Event.On(Enum.Event.Timer, function()
  local random = Match.GetOption("heroes") == "random"
  for _, p in ipairs(hero_players()) do
    if random or p:IsComputer() then
      random_hero(p)
    elseif choosing(p) then
      UI.Show(p, "pick")
      UI.Bind(p, "pick/panel/time", {timer = "pick"})
    end
  end
  if not all_chosen() then Timer.After(PICK_TIME, "pick") end
  picked()
end, {name = "stats-start"})

Event.On(Enum.Event.Timer, function()
  for _, p in ipairs(hero_players()) do
    if choosing(p) then random_hero(p) end
  end
  picked()
end, {name = "pick"})

Event.On(Enum.Event.UIAction, function(e)
  local p = e.player
  if not (hero_player(p) and choosing(p)) then return end
  if e.action == "select" and e.index then
    Store.Set("choice.p" .. number_of(p), e.index)
    pick_view(p)
  elseif e.action == "confirm" then
    local hero = HEROES[Store.Get("choice.p" .. number_of(p)) or 0]
    if hero then give_hero(p, hero) end
    picked()
  elseif e.action == "random" then
    random_hero(p)
    picked()
  end
end)

Event.On(Enum.Event.ChatMessage, function(e)
  if e.text == "-random" and hero_player(e.player) and choosing(e.player) then
    random_hero(e.player)
    picked()
  end
end)

-- The shop's items the script finishes (D209). The Gilding Claw turns its creep into
-- nectar; the Dew Gourd's three sips (its charges, D213) fill again at the fountain.
local GOURD = "item.lanes.dew-gourd"
local GOURD_SIPS = 3
local GILD_NECTAR = 160
local GILD_XP = 100

Event.On(Enum.Event.AbilityCast, function(e)
  if e.item == "item.lanes.gilding-claw" and e.target and e.target:Kill() then
    e.owner:AddStock("item.nectar", GILD_NECTAR * rate())
    e.unit:AddExperience(GILD_XP)
  end
end)

Event.On(Enum.Event.Timer, function()
  for _, side in ipairs(SIDES) do
    for _, hero in ipairs(side.fountain:FindUnits({heroes = true})) do
      if hero:HasItem(GOURD) then hero:SetItemCharges(GOURD, GOURD_SIPS) end
    end
  end
end, {name = "gourds"})

-- The computer seats' heroes are the map's own bots (mission.computers: script), told the
-- map as data: each side's lanes (the routes its waves walk), structures, fountain and
-- shops; the camps, the wells and their glows; the items they treat apart.
local Bots = require("dotf.bots")

-- A side's structures by name: their lane, tier on it (1 the outermost; the base's 3), and
-- what they are.
local function structures(side)
  local out = {[side .. ".heart"] = {lane = "mid", tier = 4, heart = true},
               [side .. ".tower.1"] = {lane = "mid", tier = 3},
               [side .. ".tower.2"] = {lane = "mid", tier = 3}}
  for _, lane in ipairs({{"north", "n", {9, 6, 3}}, {"mid", "m", {10, 7, 4}}, {"south", "s", {11, 8, 5}}}) do
    for tier, n in ipairs(lane[3]) do
      out[side .. ".tower." .. n] = {lane = lane[1], tier = tier}
    end
    for _, kind in ipairs({"melee", "ranged"}) do
      out[side .. ".barracks." .. lane[2] .. "." .. kind] = {lane = lane[1], tier = 3, barracks = true}
    end
  end
  return out
end

local function point(region) return {region:GetCenter()} end

local function shop(name, reach, stash)
  local unit = Unit.Get(name)
  local x, y = unit:GetPosition()
  return {unit = unit, x = x, y = y, reach = reach, stash = stash}
end

-- Each side's own home shop (with its stash) and both secret shops; reach is the shop's
-- range past its footprint.
local SECRET_SHOPS = {shop("west.secret-shop", 9), shop("east.secret-shop", 9)}

local function bot_side(side, team, safe, off)
  local fx, fy = Unit.Get(side.name .. ".fountain"):GetPosition()
  local home = point(side.fountain)
  return {
    name = side.name, team = team, colony = side.colony, home = home, heal = home,
    fountain = {x = fx, y = fy, reach = 13},
    lanes = {north = side.lanes[1], mid = side.lanes[2], south = side.lanes[3]},
    mid = "mid", safe = safe, off = off,
    structures = structures(side.name),
    shops = {shop(side.name .. ".shop", 29, 6), SECRET_SHOPS[1], SECRET_SHOPS[2]},
  }
end

local camps = {}
for i, camp in ipairs(CAMPS) do
  local x, y = 0, 0
  for _, u in ipairs(camp.units) do x, y = x + u[2], y + u[3] end
  camps[i] = {id = camp.id, x = x / #camp.units, y = y / #camp.units, radius = 9}
end

local power_ups = {}
for _, glow in ipairs(GLOWS) do power_ups[glow] = true end

Bots.Play({
  -- Both sides' left lanes face the other's right: the West's safe lane is the south.
  sides = {bot_side(SIDES[1], 1, "south", "north"), bot_side(SIDES[2], 2, "north", "south")},
  camps = camps,
  wells = {point(Region.Get(WELLS[1])), point(Region.Get(WELLS[2]))},
  power_ups = power_ups,
  slots = 6,
  gold = "item.nectar",
  teleports = {
    ["item.lanes.homeward-seed"] = {mana = 75, channel = 3, buildings = true, buildings_only = true},
    ["item.lanes.wayfarer-wings"] = {mana = 0, channel = 3, buildings = true},
    ["item.lanes.wayfarer-wings-ii"] = {mana = 0, channel = 3, buildings = true},
  },
  -- What heals when used (a hero low in its lane buys one).
  heals = {["item.lanes.sunberry"] = true},
  wards = {
    ["item.lanes.watcher-bloom"] = {range = 7, seconds = 360, radius = 23},
    ["item.lanes.vigil-moth"] = {range = 7, seconds = 420, radius = 15},
  },
  courier = {definition = COURIER, binding = "deliver"},
  respawn = respawn,
  nobody = NOBODY,
  size = 448,
})
