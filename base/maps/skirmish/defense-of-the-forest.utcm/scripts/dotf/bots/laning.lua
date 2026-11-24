-- Laning (OpenHyperAI's mode_laning_generic): wanted most in the first minutes and less as
-- the hero levels, never while enemies stand at the base or a hero hurt it with the enemy
-- stronger. Its think lands last hits (stepping toward a creep that will soon be one),
-- denies allied creeps under half health, and otherwise stands behind the point where the
-- waves meet by the longest attack range near: its own, a quarter of a melee's screen (250
-- units), or an enemy hero's, so neither creeps nor heroes reach it for free.
local Core = require("dotf.bots.core")
local Picture = require("dotf.bots.picture")
local Hero = require("dotf.bots.hero")
local Push = require("dotf.bots.push")
local near, far, dist, edge, permille = Core.near, Core.far, Core.dist, Core.edge, Core.permille
local count, want = Picture.count, Hero.want

local Laning = {}

function Laning.desire(B, P)
  local t = P.t
  -- Enemies at the base: everyone else's business.
  local anc = P.ancient or {x = P.home_x, y = P.home_y}
  local r = far(P, 3200)
  if count(P.foes, anc.x, anc.y, r) > 0 or count(P.foe_creeps, anc.x, anc.y, r) >= 3 then
    return want("laning", 0)
  end
  if Hero.hit_by_hero(B, t, 5) and count(P.foes, B.x, B.y, near(800)) > 0 then
    local fx, fy = Picture.front_at(P, B.lane)
    local off = fx and dist(B.x, B.y, fx, fy) or math.huge
    if not Picture.stronger(P, B.x, B.y, near(1200)) or off > near(700) and B.hp < 0.7 then
      return want("laning", 0)
    end
  end
  if Push.team_deep(P) then return want("laning", 0) end
  local lv = B.level
  local d
  if t <= 10 then d = 0.268
  elseif t <= 9 * 60 and lv <= 7 then d = 0.446
  elseif t <= 12 * 60 and lv <= 11 then d = 0.369
  elseif lv <= 14 and B.worth < Core.RULES.laning_rich then d = 0.2
  else d = 0.01 end
  return want("laning", permille(d))
end

-- OpenHyperAI's last-hit rule: no creep within 750 units of an enemy tower's edge (its
-- fire turns to whoever lands the blow beside it).
local function clear_of_towers(P, r)
  if r.clear ~= nil then return r.clear end
  r.clear = true
  for _, t in ipairs(P.foe_towers) do
    if not t.remembered and dist(t.x, t.y, r.x, r.y) <= t.reach - 10 + near(750) then
      r.clear = false
      break
    end
  end
  return r.clear
end

-- OpenHyperAI's GetBestLastHitCreep: an enemy lane creep a blow kills, or (to step toward)
-- one a blow and seven tenths would; never under an enemy tower nobody tanks.
function Laning.last_hit(B, P)
  if not Hero.suited(B, P) then return nil end
  -- The nearest a blow kills, else the nearest a blow and seven tenths would.
  local reach = near(800) + B.reach
  local kill, kill_d, approach, approach_d
  for _, x in ipairs(P.foe_creeps) do
    local d = dist(x.x, x.y, B.x, B.y)
    if x.lane and d <= reach and (not kill or d < kill_d)
      and Hero.stands_safe(P, x) and clear_of_towers(P, x) then
      local blow, delay = Hero.blow(B, x), Hero.delay(B, x)
      if Hero.will_kill(P, x, blow, delay, B.unit) then
        kill, kill_d = x, d
      elseif (not approach or d < approach_d) and Hero.will_kill(P, x, blow * 1.7, delay, B.unit) then
        approach, approach_d = x, d
      end
    end
  end
  if kill then return kill, false end
  if approach then return approach, true end
end

-- OpenHyperAI's carry rule: an enemy lane creep in reach that two of its blows kill, out of
-- tower fire.
local function two_hits(B, P)
  if not Hero.suited(B, P) then return nil end
  local best
  for _, x in ipairs(P.foe_creeps) do
    if x.lane and edge(B, x) <= B.reach + 1 and Hero.stands_safe(P, x)
      and Hero.will_kill(P, x, Hero.blow(B, x) * 2, Hero.delay(B, x) + B.cycle, B.unit)
      and (not best or x.health < best.health) then
      best = x
    end
  end
  return best
end

-- OpenHyperAI's GetBestDenyCreep: an allied lane creep under half health a blow kills.
local function deny(B, P)
  local best
  for _, x in ipairs(P.ally_creeps) do
    if x.lane and x.hp < 0.49 and dist(x.x, x.y, B.x, B.y) <= math.min(near(1200), B.reach + 4)
      and Hero.will_kill(P, x, Hero.blow(B, x), Hero.delay(B, x), B.unit)
      and (not best or x.health < best.health) then
      best = x
    end
  end
  return best
end

-- Laning on a lane: tower first, then last hits, denies and the stand behind the front.
function Laning.play(B, P, lane)
  if not Hero.safe(P, B.x, B.y) then
    local x, y = Hero.out_of_reach(P, B.x, B.y)
    return Core.go(B, x, y, false)
  end
  local creep, approach = Laning.last_hit(B, P)
  if creep then
    if approach and edge(B, creep) > B.reach * 0.8 then return Core.go(B, creep.x, creep.y, false) end
    return Core.attack(B, creep.unit)
  end
  local denied = deny(B, P)
  if denied then return Core.attack(B, denied.unit) end
  local l = P.lanes[lane]
  local front = Picture.front(l)
  if not front then
    -- No wave out: wait behind the lane's outermost allied tower.
    local tower = Picture.outer_tower(P, lane)
    if tower then
      return Core.stand(B, Core.offset(tower.x, tower.y, P.home_x, P.home_y, 3))
    end
    return Core.stand(B, P.home_x, P.home_y)
  end
  -- No enemy hero near: OpenHyperAI's carry farms then, hitting a creep two blows kill
  -- (the next is the last hit), and stands within its own reach of the front.
  local threats = Picture.near(P.foes, B.x, B.y, near(1600))
  if #threats == 0 then
    local x = two_hits(B, P)
    if x then return Core.attack(B, x.unit) end
  end
  local back
  if #threats > 0 then
    local longest = math.max(B.reach, near(250))
    for _, e in ipairs(threats) do longest = math.max(longest, e.reach) end
    back = longest + B.radius + 1
  else
    back = B.reach * 0.75 + B.radius
  end
  local x, y = Hero.kept_safe(P, Picture.at(l, front - back))
  Core.stand(B, x, y)
end

function Laning.think(B, P)
  Laning.play(B, P, B.lane)
end

return Laning
