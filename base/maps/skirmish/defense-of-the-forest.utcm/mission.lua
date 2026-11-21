-- Defense of the Forest: lane waves, heroes coming back at their fountain, the wisps that
-- hire them, a little Nectar for everyone, the jungle camps and the River Queen coming back,
-- and the glow wells. West is team 1 (seats 1-3, its colony player 7), East team 2
-- (seats 4-6, its colony player 8). The Hearts are vital: lose yours and your side is out.
-- Each lane has two barracks a side behind its last tower: break one and your waves down
-- that lane come with elite fighters of its kind (melee or ranged) from then on; break all
-- six and your waves come mega down every lane.

local SECOND = 40
local FIRST_WAVE = 20
local WAVE_EVERY = 30
local GROW_EVERY = 600      -- one more fighter a wave every ten minutes
local TRICKLE = 2           -- Nectar for each hero player every two seconds
local WELL_EVERY = 120

local SIDES = {
  {name = "west", colony = 7, fountain = "w-fountain",
   melee = "unit.lanes.ant-warrior", ranged = "unit.lanes.ant-spitter",
   elite = {melee = "unit.lanes.ant-warrior-elite", ranged = "unit.lanes.ant-spitter-elite"},
   mega = {melee = "unit.lanes.ant-warrior-mega", ranged = "unit.lanes.ant-spitter-mega"},
   lanes = {{"w-north", "n-a", "n-b", "n-c", "e-north", "e-heart"},
            {"w-mid", "m-b", "e-mid", "e-heart"},
            {"w-south", "s-a", "s-b", "s-c", "e-south", "e-heart"}}},
  {name = "east", colony = 8, fountain = "e-fountain",
   melee = "unit.lanes.beetle-shield", ranged = "unit.lanes.beetle-bolter",
   elite = {melee = "unit.lanes.beetle-shield-elite", ranged = "unit.lanes.beetle-bolter-elite"},
   mega = {melee = "unit.lanes.beetle-shield-mega", ranged = "unit.lanes.beetle-bolter-mega"},
   lanes = {{"e-north", "n-c", "n-b", "n-a", "w-north", "w-heart"},
            {"e-mid", "m-b", "w-mid", "w-heart"},
            {"e-south", "s-c", "s-b", "s-a", "w-south", "w-heart"}}},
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

local function seconds()
  return mission.tick() // SECOND
end

local function hero_player(p)
  return p ~= nil and p <= 6
end

-- A wave down every lane of a side.
local function wave(side, n)
  local melee = 3 + (seconds() // GROW_EVERY)
  for l, lane in ipairs(side.lanes) do
    local x, y = mission.region(lane[1])
    local elite = "elite." .. side.name .. "." .. LANES[l] .. "."
    for i = 1, melee + 1 do
      local role = "melee"
      if i > melee then role = "ranged" end
      local kind = side[role]
      if mission.get("mega." .. side.name) then
        kind = side.mega[role]
      elseif mission.get(elite .. role) then
        kind = side.elite[role]
      end
      local u = mission.create(kind, side.colony, x + (i % 3) * 2 - 2, y + (i // 3) * 2 - 1)
      mission.walk(u, table.unpack(lane, 2))
    end
  end
end

-- Heroes come back at their side's fountain: 5 seconds and 2 a level.
local function queue_revival(unit, owner)
  local level = mission.level(unit) or 1
  mission.set("rv." .. unit, mission.tick() + (5 + 2 * level) * SECOND)
  mission.set("rvo." .. unit, owner)
  mission.set("revivals", (mission.get("revivals") or "") .. unit .. ";")
end

local function revivals()
  local list = mission.get("revivals")
  if not list then return end
  local left = ""
  for unit in string.gmatch(list, "([^;]+);") do
    local at = mission.get("rv." .. unit)
    if at and mission.tick() >= at then
      local side = SIDES[mission.team(mission.get("rvo." .. unit))]
      local x, y = mission.region(side.fountain)
      mission.revive(unit, x, y)
      mission.set("rv." .. unit, nil)
      mission.set("rvo." .. unit, nil)
    else
      left = left .. unit .. ";"
    end
  end
  if left == "" then left = nil end
  mission.set("revivals", left)
end

-- A camp comes back a while after its last member fell.
local function camps()
  for _, camp in ipairs(CAMPS) do
    local due = "cd." .. camp.id
    if select("#", mission.units("none", camp.id)) == 0 then
      local at = mission.get(due)
      if not at then
        mission.set(due, mission.tick() + camp.every * SECOND)
      elseif mission.tick() >= at then
        for _, u in ipairs(camp.units) do
          mission.create(u[1], "none", u[2], u[3], 0, camp.id)
        end
        mission.set(due, nil)
      end
    end
  end
end

-- A glow grows in each well every two minutes, while none lies there.
local function wells()
  for i, well in ipairs(WELLS) do
    local key = "glow." .. well
    local glow = mission.get(key)
    if not glow or not mission.alive(glow) then
      local x, y = mission.region(well)
      local n = (seconds() // WELL_EVERY + i) % #GLOWS + 1
      mission.set(key, mission.create(GLOWS[n], "none", x, y))
    end
  end
end

function on_start()
  mission.set("wave", FIRST_WAVE * SECOND)
  mission.begin_objective("heart")
end

function on_tick()
  local tick = mission.tick()
  if tick >= mission.get("wave") then
    for _, side in ipairs(SIDES) do wave(side) end
    mission.set("wave", tick + WAVE_EVERY * SECOND)
  end
  if tick % (2 * SECOND) == 0 then
    for _, p in ipairs({mission.players()}) do
      if hero_player(p) then mission.give_stock(p, "item.nectar", TRICKLE) end
    end
  end
  if tick % (5 * SECOND) == 0 then
    camps()
  end
  if tick % (WELL_EVERY * SECOND) == 0 and tick > 0 then
    wells()
  end
  revivals()
end

-- The forest calls out what happens, with the face of who did it.
local function announce(portrait, line, seconds)
  mission.say("speaker.lanes.forest", portrait, "line.defense-of-the-forest." .. line, seconds or 3)
end

-- A player's first hero (the one who made the kill).
local function hero_of(player)
  local heroes = {mission.heroes(player)}
  return heroes[1]
end

local function side_name(player)
  if mission.team(player) == 1 then return "west" end
  return "east"
end

local function hero_killed(unit, killer)
  mission.set("k." .. unit, nil)
  if not hero_player(killer) then return end
  local hero = hero_of(killer)
  if not hero then return end
  local n = (mission.get("k." .. hero) or 0) + 1
  mission.set("k." .. hero, n)
  local face = mission.definition(hero)
  if not mission.get("first-blood") then
    mission.set("first-blood", true)
    announce(face, "first-blood")
  elseif n == 3 then
    announce(face, "on-the-hunt")
  elseif n == 5 then
    announce(face, "feeding-frenzy")
  elseif n >= 7 and n % 2 == 1 then
    announce(face, "apex-predator")
  end
end

function on_death(unit, owner, definition, killer, x, y)
  if hero_player(owner) and mission.level(unit) then
    queue_revival(unit, owner)
    hero_killed(unit, killer)
  end
  local fallen = string.match(unit, "^(%a+)%.tower%.")
  if fallen then
    announce(definition, fallen .. "-tower-falls")
  end
  -- The River Queen leaves her Pearl where she falls.
  if definition == "unit.lanes.river-queen" then
    mission.create("item.lanes.queens-pearl", "none", x, y)
    if killer then announce(definition, side_name(killer) .. "-slays-the-river-queen", 4) end
  end
  -- A barracks falls: the other side's waves down its lane turn elite of its kind.
  local side, lane, role = string.match(unit, "^(%a+)%.barracks%.(%a)%.(%a+)$")
  if side then
    local other = "west"
    if side == "west" then other = "east" end
    mission.set("elite." .. other .. "." .. lane .. "." .. role, true)
    -- Every barracks of a side gone: the other side's waves come mega down every lane.
    local fallen = (mission.get("fallen." .. side) or 0) + 1
    mission.set("fallen." .. side, fallen)
    if fallen >= 6 then
      mission.set("mega." .. other, true)
      announce(definition, other .. "-mega", 4)
    else
      announce(definition, other .. "-elite")
    end
  end
end

-- A wisp leaves once it has hired its hero.
function on_sold(ware, buyer, shop, player)
  if mission.definition(buyer) == "unit.lanes.wisp" then
    mission.remove(buyer)
  end
end
