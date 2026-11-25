-- Defense of the Forest's hero bots (D198, D219, D223): the map plays its computer seats'
-- heroes itself (mission.computers: script), the way a Dota 2 bot does.
--
-- The decision logic is after OpenHyperAI by Mingyou Xia (MIT; THIRD-PARTY-NOTICES.md),
-- rebuilt for this map rather than translated: every decision each hero scores every
-- mode's desire (0 to 1000 for Dota's 0 to 1; more beats everything) and the most wanted
-- mode runs its think, as Valve's bot framework does. One file per mode, as OpenHyperAI
-- has: laning, retreat, attack, team_roam, roam, farm, push, defend, rune (the wells'
-- glows), ward, items (shopping) and teleport, with powers for abilities and items.
--
-- The sides take turns, one a run (every 4 ticks), five a second each, and each hero of a
-- side decides in four of its turns in five: four times a second, however many a side has.
-- What a side knows is its colony's sight (Unit.FindInfo), never more; what it
-- remembers between runs (heroes seen, each hero's plan, wards, camps found empty, the
-- enemy's structures as last seen) is in Store under "bots.".
--
-- Where three a side or this game differ from Dota, the port adapts and says so where it
-- does: one hero to a lane (a lone push only where no enemy hero is near), far defenders
-- discounted without a ready teleport, a retreat fading over seconds instead of flipping,
-- no enemy net worth (the late game itself stands in for a lead), fights taken only when
-- the side kills clearly faster than it dies, no dive under an untanked tower.
--
-- What a map may change before it calls Bots.Play (its own mission.lua, or a copy of this
-- map): Bots.Modes, the modes in tie order, each {name, module} whose module answers
-- desire(B, P, M) (a want, Hero.want(name, desire), or nil) and think(B, P, M, want); drop
-- one, replace one or add one ("laning" is the fallback and stays). The "shop" mode's
-- module also buys where a hero stands (buy_here): without it the heroes never shop.
-- Bots.Weights scales a mode's desire by name, in percent (none by default):
-- Bots.Weights.farm = 150 farms more, Bots.Weights.ward = 0 never wards.
local Core = require("dotf.bots.core")
local Picture = require("dotf.bots.picture")
local Hero = require("dotf.bots.hero")
local Laning = require("dotf.bots.laning")
local Retreat = require("dotf.bots.retreat")
local Attack = require("dotf.bots.attack")
local TeamRoam = require("dotf.bots.team_roam")
local Roam = require("dotf.bots.roam")
local Farm = require("dotf.bots.farm")
local Push = require("dotf.bots.push")
local Defend = require("dotf.bots.defend")
local Rune = require("dotf.bots.rune")
local Ward = require("dotf.bots.ward")
local Items = require("dotf.bots.items")
local Teleport = require("dotf.bots.teleport")
local Powers = require("dotf.bots.powers")
local dist = Core.dist

local Bots = {}

-- Every mode, in the order a tie between two goes to the earlier (see the top for what a
-- map may change).
Bots.Modes = {
  {"laning", Laning}, {"retreat", Retreat}, {"attack", Attack}, {"team_roam", TeamRoam},
  {"roam", Roam}, {"farm", Farm}, {"push", Push}, {"defend", Defend}, {"rune", Rune},
  {"ward", Ward}, {"shop", Items},
}
Bots.Weights = {}
-- Each mode's module by name, from Bots.Modes as Bots.Play finds it.
local THINK = {}

-- A hero seen this recently is still the watch's: its health lost since counts as damage.
local GAP = 0.75
-- Each hero sits out one turn of its side in REST, staggered by seat, so a turn's
-- decisions stay few.
local REST = 5
-- A cast given is let run this long before the hero decides again (seconds).
local CASTING = 2

local function key(side, what) return "bots." .. side.name .. "." .. what end

-- A side's memory: heroes seen, its heroes' plans, and the rest.
local function load(S)
  local misc = Store.Get(key(S, "misc")) or {}
  local M = {
    watch = Store.Get(key(S, "watch")) or {},
    plans = Store.Get(key(S, "plans")) or {},
    kills = misc.kills or 0, losses = misc.losses or 0,
    wards = misc.wards or {}, cleared = misc.cleared or {}, remembered = misc.remembered or {},
    fallen = {}, taken = 0, lost = 0,
  }
  for _, f in ipairs(Store.Get("bots.fallen") or {}) do
    local ours = f.side == S.name
    table.insert(M.fallen, {ours = ours, barracks = f.barracks, lane = f.lane})
    if ours then M.lost = M.lost + 1 else M.taken = M.taken + 1 end
  end
  M.watch_of, M.plan_of = {}, {}
  for _, w in ipairs(M.watch) do M.watch_of[w.name] = w end
  for _, p in ipairs(M.plans) do M.plan_of[p.name] = p end
  return M
end

local function save(S, M, living)
  local plans = {}
  for _, p in ipairs(M.plans) do
    if living[p.name] then plans[#plans + 1] = p end
  end
  Store.Set(key(S, "watch"), M.watch)
  Store.Set(key(S, "plans"), plans)
  Store.Set(key(S, "misc"), {kills = M.kills, losses = M.losses, wards = M.wards,
                             cleared = M.cleared, remembered = M.remembered})
end

-- Brings the watch over every hero in sight up to date: health, damage taken since it was
-- last seen (decaying), and for allied heroes what dealt it (an enemy hero engaging it, a
-- creep or camp creature, a tower: Dota counts damage with nothing seen as a hero's spell).
local function watch(P, M)
  local t = P.t
  local function update(h, hostile)
    local w = M.watch_of[h.name]
    if not w then
      w = {name = h.name, hp = h.health, hurt = 0, seen = t, hostile = hostile, level = h.level or 1,
           x = h.x, y = h.y, by_hero = 0, by_creep = 0, by_tower = 0, died = 0}
      table.insert(M.watch, w)
      M.watch_of[h.name] = w
    end
    local lost = w.seen + GAP >= t and math.max(w.hp - h.health, 0) or 0
    w.hurt = w.hurt * 7 / 8 + lost
    if lost > 0 and not hostile then
      local heroes = #Picture.foes_on(P, h.unit) > 0
      for _, e in ipairs(P.foes) do
        if not e.target and e.reach > 0 and dist(e.x, e.y, h.x, h.y) <= e.reach + 4 then heroes = true end
      end
      local creeps = false
      for _, list in ipairs({P.foe_creeps, P.neutrals}) do
        for _, c in ipairs(list) do
          if c.target == h.unit then creeps = true end
        end
      end
      local tower = false
      for _, tw in ipairs(P.foe_towers) do
        if tw.target == h.unit or not tw.target and dist(tw.x, tw.y, h.x, h.y) <= tw.reach then
          tower = true
        end
      end
      if heroes or not (creeps or tower) then w.by_hero = t end
      if creeps then w.by_creep = t end
      if tower then w.by_tower = t end
    end
    w.hp, w.seen, w.level, w.x, w.y = h.health, t, h.level or 1, h.x, h.y
  end
  for _, h in ipairs(P.allies) do update(h, false) end
  for _, h in ipairs(P.foes) do update(h, true) end
  -- Enemy heroes are kept (they are counted); allies seen lately only.
  local kept = {}
  for _, w in ipairs(M.watch) do
    if w.hostile or w.seen + 60 > t then kept[#kept + 1] = w end
  end
  M.watch = kept
end

-- The side's hero seats in seat order, with the position each plays (Hero.role).
local function seats(S)
  local list = {}
  for _, p in ipairs(Team.Get(S.team):GetPlayers()) do
    if p ~= S.colony then list[#list + 1] = {player = p, number = p:GetNumber()} end
  end
  table.sort(list, function(a, b) return a.number < b.number end)
  for i, s in ipairs(list) do
    local role
    role, s.pos, s.support = Hero.role(i, #list)
    s.lane = S[role]
  end
  return list
end

local function plan_for(M, name, t)
  local plan = M.plan_of[name]
  if not plan then
    plan = {name = name, mode = "laning", desire = 0, since = t, attack = 0, run_until = 0,
            push_lock = 0}
    table.insert(M.plans, plan)
    M.plan_of[name] = plan
  end
  return plan
end

-- One own hero as its modes see it.
local function bot(seat, row, P, M, config)
  local t = P.t
  local items = row.unit:GetItems()
  local B = {
    unit = row.unit, row = row, player = seat.player, x = row.x, y = row.y, radius = row.radius,
    hp = row.hp, health = row.health, max_hp = math.max(row.maxHealth, 1), mana = row.mana or 0,
    max_mana = row.maxMana, regen = row.healthRegen, mana_regen = row.manaRegen,
    level = row.level or 1, reach = row.range or 1, cycle = row.cooldown or 1,
    windup = row.windup or 0, missile = row.missileSpeed or 0, speed = row.speed or 5,
    lane = seat.lane, pos = seat.pos, support = seat.support, core = seat.pos <= 3,
    plan = plan_for(M, row.name, t), items = items, map_size = config.size, blows = {},
  }
  B.mp = B.max_mana > 0 and B.mana / B.max_mana or 1
  B.watch = M.watch_of[row.name]
  B.gold = seat.player:GetStock(config.gold)
  B.worth = B.gold
  for _, id in ipairs(items) do B.worth = B.worth + Items.listed(id) end
  return B
end

-- Scores every mode for `B` and runs the most wanted one's think.
local function decide(B, P, M, acted)
  local t = P.t
  local plan = B.plan
  local best
  local function consider(w)
    if not w then return end
    if not best or w.desire > best.desire
      or w.desire == best.desire and w.mode == plan.mode and best.mode ~= plan.mode then
      best = w
    end
  end
  -- OpenHyperAI smooths the attack desire every frame (70% of the last, 30% of the new); at
  -- five decisions a second that is about 40% and 60%.
  local smoothed
  for _, m in ipairs(Bots.Modes) do
    local w = m[2].desire(B, P, M)
    if m[1] == "attack" then
      smoothed = (plan.attack * 4 + (w and w.desire or 0) * 6) // 10
      if w then w.desire = smoothed end
    end
    local weight = Bots.Weights[m[1]]
    if w and weight then w.desire = w.desire * weight // 100 end
    consider(w)
  end
  local choice = best or Hero.want("laning", 0)
  if plan.mode ~= choice.mode or plan.target ~= choice.target then plan.since = t end
  -- A gank over rests the next one.
  if plan.mode == "roam" and choice.mode ~= "roam" and plan.gank_lane then
    plan.gank_lane, plan.gank_after = nil, t + 180
  end
  plan.mode, plan.desire, plan.target = choice.mode, choice.desire, choice.target
  plan.attack = math.max(smoothed or 0, 0)
  -- Buying where it stands costs no step; selling at a shop takes this one.
  local shop = THINK.shop
  acted = shop and shop.buy_here and shop.buy_here(B, P) or acted
  if acted then return end
  -- A far goal: teleport toward it when a teleport is ready.
  if Teleport.carries(B, P.config) and Teleport.consider(B, P, choice) then return end
  THINK[choice.mode].think(B, P, M, choice)
end

-- One side's decisions: its picture, then each computer hero in seat order.
local function think(S, E, config)
  local t = Match.GetTime()
  local list = seats(S)
  local playing = {}
  for _, s in ipairs(list) do
    if s.player:IsComputer() then
      s.hero = s.player:GetHeroes()[1]
      if s.hero then playing[#playing + 1] = s end
    end
  end
  if #playing == 0 then return end
  local M = load(S)
  local P = Picture.build(S, E, M.watch, M.remembered, config)
  P.team = #list
  local role_of = {}
  for _, s in ipairs(list) do role_of[s.player] = s end
  for _, a in ipairs(P.allies) do
    local s = role_of[a.owner]
    if s then a.pos, a.support = s.pos, s.support end
  end
  watch(P, M)
  local function fresh(list_of)
    local kept = {}
    for _, x in ipairs(list_of) do
      if x.expires > t then kept[#kept + 1] = x end
    end
    return kept
  end
  M.cleared, M.wards = fresh(M.cleared), fresh(M.wards)
  local turn = Match.GetTick() // 8
  local living = {}
  for i, s in ipairs(playing) do
    local row = P.rows[s.hero]
    if row and row.hero then living[row.name] = true end
    if row and row.hero and (turn + i) % REST ~= 0 then
      Powers.courier(s.player, P)
      local B = bot(s, row, P, M, config)
      local casting = row.order == "Cast"
        and ((B.plan.teleport_until or 0) > t or (B.plan.cast_at or 0) + CASTING > t)
      if casting then
        Teleport.guard(B, P)
      else
        decide(B, P, M, Powers.act(B, P))
      end
    end
  end
  save(S, M, living)
end

-- Each camp's strength (its creatures' at full health), read once at the start: camps come
-- back as they began.
local function camp_strengths(config)
  local rows = Unit.FindInfo({owners = {config.nobody}})
  local out = {}
  for i, camp in ipairs(config.camps) do
    local sum = 0
    for _, r in ipairs(rows) do
      if not r.building and dist(r.x, r.y, camp.x, camp.y) <= camp.radius then
        sum = sum + Core.power({health = r.maxHealth, armour = r.armour, damage = r.damage,
                                cooldown = r.cooldown, range = r.range})
      end
    end
    out[i] = sum
  end
  Store.Set("bots.camps", out)
end

-- A hero seen falling: the side that saw it counts a kill or a loss, and knows it down.
local function fallen_hero(config, e)
  local name = e.unit:GetName()
  local t = Match.GetTime()
  for _, S in ipairs(config.sides) do
    local w
    local list = Store.Get(key(S, "watch")) or {}
    for _, x in ipairs(list) do
      if x.name == name then w = x end
    end
    if w and w.died < t and w.seen + 2 >= t then
      w.died = t
      local misc = Store.Get(key(S, "misc")) or {}
      if w.hostile then
        misc.kills = (misc.kills or 0) + 1
      else
        misc.losses = (misc.losses or 0) + 1
      end
      Store.Set(key(S, "watch"), list)
      Store.Set(key(S, "misc"), misc)
    end
  end
end

-- A structure fallen: its side, lane and kind, for both sides' pressure (the forest calls
-- every fall out).
local function fallen_structure(config, e)
  local name = e.unit:GetName()
  for _, S in ipairs(config.sides) do
    local data = S.structures[name]
    if data then
      local fallen = Store.Get("bots.fallen") or {}
      table.insert(fallen, {name = name, side = S.name, lane = data.lane, barracks = data.barracks})
      Store.Set("bots.fallen", fallen)
    end
  end
end

-- Plays the computer seats of a map whose script drives them. `config`:
-- - `sides`: each {name, team, colony, home {x, y}, heal {x, y}, fountain {x, y, reach},
--   lanes {<lane> = {Region}}, mid, safe, off (lane names), structures {<name> = {lane,
--   tier, barracks, heart}}};
-- - `camps` {{id, x, y, radius}}, `wells` {{x, y}}, `power_ups` {<item> = true};
-- - `shops` {{unit, x, y, reach, stash?}}, `slots`, `gold` (the currency);
-- - `teleports` {<item> = {mana, channel, buildings, heroes, buildings_only}}, `heals`
--   {<item> = true},
--   `wards` {<item> = {range, seconds, radius}};
-- - `courier` {definition, binding};
-- - `respawn(level)`: seconds a hero of that level stays down; `nobody`, `size`.
function Bots.Play(config)
  for _, m in ipairs(Bots.Modes) do THINK[m[1]] = m[2] end
  for _, S in ipairs(config.sides) do
    S.lane_order = {S.mid, S.safe, S.off}
  end
  config.camp_strength = Store.Get("bots.camps") or {}
  Event.On(Enum.Event.MatchStart, function() camp_strengths(config) end)
  Event.On(Enum.Event.Tick, function(e)
    local sides = config.sides
    local i = (e.tick // 4) % #sides + 1
    think(sides[i], sides[i % #sides + 1], config)
  end)
  Event.On(Enum.Event.UnitDied, function(e) fallen_hero(config, e) end, {heroes = true})
  local colonies = {}
  for _, S in ipairs(config.sides) do colonies[#colonies + 1] = S.colony end
  Event.On(Enum.Event.UnitDied, function(e)
    if e.unit:IsBuilding() then fallen_structure(config, e) end
  end, {owners = colonies})
end

return Bots
