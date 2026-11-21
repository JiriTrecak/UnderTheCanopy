-- Defense of the Forest: the hero pick at the start, lane waves, heroes coming back at
-- their fountain, a little Nectar for everyone, the jungle camps and the River Queen coming back,
-- and the glow wells. West is team 1 (seats 1-3, its colony player 7), East team 2
-- (seats 4-6, its colony player 8). The Hearts are vital: lose yours and your side is out.
-- Each lane has two barracks a side behind its last tower: break one and your waves down
-- that lane come with elite fighters of its kind (melee or ranged) from then on; break all
-- six and your waves come mega down every lane.

local FIRST_WAVE = 20
local WAVE_EVERY = 30
local GROW_EVERY = 600      -- one more fighter a wave every ten minutes
local TRICKLE = 2           -- Nectar for each hero player every two seconds
local WELL_EVERY = 120
local PICK_TIME = 30        -- then whoever has not chosen gets a random hero

local function route(...)
  local regions = {}
  for i, id in ipairs({...}) do regions[i] = Region.Get(id) end
  return regions
end

local SIDES = {
  {name = "west", colony = Player.Get(7), fountain = Region.Get("w-fountain"),
   melee = "unit.lanes.ant-warrior", ranged = "unit.lanes.ant-spitter",
   elite = {melee = "unit.lanes.ant-warrior-elite", ranged = "unit.lanes.ant-spitter-elite"},
   mega = {melee = "unit.lanes.ant-warrior-mega", ranged = "unit.lanes.ant-spitter-mega"},
   lanes = {route("w-north", "n-a", "n-b", "n-c", "e-north", "e-heart"),
            route("w-mid", "m-b", "e-mid", "e-heart"),
            route("w-south", "s-a", "s-b", "s-c", "e-south", "e-heart")}},
  {name = "east", colony = Player.Get(8), fountain = Region.Get("e-fountain"),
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

-- Each player's number and side, asked once a run (a run has 256 API calls).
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
  return n >= 1 and n <= 6
end

local function side_of(player)
  local side = SIDE[player]
  if not side then
    side = SIDES[player:GetTeam():GetNumber()]
    SIDE[player] = side
  end
  return side
end

-- The forest calls out what happens, with the face of who did it.
local function announce(portrait, line, seconds)
  Talk.Say("speaker.lanes.forest", portrait, "line.defense-of-the-forest." .. line,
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
  return row, top_slot(hero, definition)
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
  for _, p in ipairs(Player.GetAll()) do
    if hero_player(p) then
      local side = side_of(p).name
      local row, slot = stats_row(p)
      table.insert(rows[side], row)
      table.insert(slots[side], slot)
      career(p)
    end
  end
  UI.SetList(ALL, "stats/board/west", rows.west)
  UI.SetList(ALL, "stats/board/east", rows.east)
  UI.SetList(ALL, "topbar/bar/west", slots.west)
  UI.SetList(ALL, "topbar/bar/east", slots.east)
end

-- A wave down every lane of a side.
local function wave(side)
  local melee = 3 + Match.GetTime() // GROW_EVERY
  for l, lane in ipairs(side.lanes) do
    local x, y = lane[1]:GetCenter()
    local elite = "elite." .. side.name .. "." .. LANES[l] .. "."
    for i = 1, melee + 1 do
      local role = i > melee and "ranged" or "melee"
      local kind = side[role]
      if Store.Get("mega." .. side.name) then
        kind = side.mega[role]
      elseif Store.Get(elite .. role) then
        kind = side.elite[role]
      end
      local u = Unit.Create(kind, side.colony, x + (i % 3) * 2 - 2, y + (i // 3) * 2 - 1)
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
  Objective.Begin("heart")
  UI.Show(ALL, "topbar")
  UI.Bind(ALL, "topbar/bar/center/clock", {clock = true})
  scoreboard()
  for _, p in ipairs(Player.GetAll()) do add_career(p, "games") end
  -- Half a second off the other timers' beat, so its run is its own.
  Timer.After(0.5, "stats-start")
  Timer.Every(2, "trickle")
  Timer.Every(5, "camps")
  Timer.Every(WELL_EVERY, "wells")
end)

Event.On(Enum.Event.Timer, function()
  for _, side in ipairs(SIDES) do wave(side) end
  Timer.Every(WAVE_EVERY, "waves")
  UI.Bind(ALL, "countdown/panel/time", {timer = "waves"})
end, {name = "first-wave"})

Event.On(Enum.Event.Timer, function()
  for _, side in ipairs(SIDES) do wave(side) end
end, {name = "waves"})

Event.On(Enum.Event.Timer, function()
  for _, p in ipairs(Player.GetAll()) do
    if hero_player(p) then p:AddStock("item.nectar", TRICKLE) end
  end
end, {name = "trickle"})

Event.On(Enum.Event.Timer, function()
  Timer.Every(1, "stats")
end, {name = "stats-start"})

-- The board (each player opens it on their own screen) is refreshed every second.
Event.On(Enum.Event.Timer, stats, {name = "stats"})

-- The winning side's players count the win.
Event.On(Enum.Event.MatchEnded, function(e)
  for _, p in ipairs(e.winners) do add_career(p, "wins") end
end)

-- A camp comes back a while after its last member fell; the River Queen's health shows
-- while she is fought.
Event.On(Enum.Event.Timer, function()
  local queen = Unit.Find({definitions = {RIVER_QUEEN}, limit = 1})[1]
  if queen and queen:GetHealth() < queen:GetMaxHealth() then
    if not Store.Get("boss") then
      Store.Set("boss", true)
      UI.Show(ALL, "boss-bar")
      UI.SetText(ALL, "boss-bar/panel/name", RIVER_QUEEN .. ".name")
      UI.Bind(ALL, "boss-bar/panel/health", {unit = queen, stat = "health"})
      UI.Bind(ALL, "boss-bar/panel/health/value", {unit = queen, stat = "health"})
    end
  elseif Store.Get("boss") then
    Store.Set("boss", nil)
    UI.Hide(ALL, "boss-bar")
  end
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

-- Heroes come back at their side's fountain: 5 seconds and 2 a level.
Event.On(Enum.Event.UnitDied, function(e)
  if not hero_player(e.owner) then return end
  local level = e.unit:GetLevel() or 1
  Timer.After(5 + 2 * level, "revive." .. e.unit:GetName(), {hero = e.unit, side = side_of(e.owner).name})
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

Event.On(Enum.Event.UnitDied, function(e)
  local name = e.unit:GetName()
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

local function give_hero(p, hero)
  local side = side_of(p)
  if not choosing(p) or taken(side, hero) then return false end
  TAKEN[side.name][hero] = number_of(p)
  Store.Set("taken", TAKEN)
  HAS_HERO[p] = true
  local x, y = side.fountain:GetCenter()
  Unit.Create(hero, p, x, y)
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
    if timer then timer:Cancel() end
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
    else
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
