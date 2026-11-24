-- One bot's own hero as its modes see it: its weapon and pools, what hit it lately, and the
-- arithmetic of a blow (how hard, how soon, whether it kills).
local Core = require("dotf.bots.core")
local Picture = require("dotf.bots.picture")
local dist, edge = Core.dist, Core.edge

local Hero = {}

-- Positions (OpenHyperAI's aba_role): 1 the safe-lane carry, 2 mid, 3 the offlaner, 4 and
-- 5 the supports of the off and safe lanes. A side's computer heroes take them in seat
-- order: mid, safe lane, offlane, then a support to the safe lane and one to the offlane,
-- and so on for larger sides. A three-hero side has no supports, so its offlaner takes
-- their duties (wards, answering a defence first, the gank from level 4).
local ROLES = {{"mid", 2}, {"safe", 1}, {"off", 3}, {"safe", 5}, {"off", 4}}

function Hero.role(index, seats)
  local i = index - 1
  local role = ROLES[i % 5 + 1]
  local pos = role[2]
  if i >= 5 then pos = 4 + i % 2 end
  return role[1], pos, pos >= 4 or pos == 3 and seats <= 3
end

-- What one of its blows deals `target` (asked once a run for each target).
function Hero.blow(B, target)
  local cache = B.blows
  local b = cache[target.unit]
  if b == nil then
    b = B.unit:GetAttackDamage(target.unit) or 0
    cache[target.unit] = b
  end
  return b
end

function Hero.dps(B, target)
  return Hero.blow(B, target) / math.max(B.cycle, 0.025)
end

-- Seconds until a blow ordered now lands on `target`: walking into reach, the wind-up, the
-- missile's flight.
function Hero.delay(B, target)
  local gap = edge(B, target)
  local walk = math.max(gap - B.reach, 0) / math.max(B.speed, 0.5)
  local flight = B.missile > 0 and math.min(gap, B.reach) / B.missile or 0
  return walk + flight + B.windup
end

-- Whether it lost health to a hero, a creep or a tower within `secs` seconds.
function Hero.hit_by_hero(B, t, secs) return B.watch.by_hero > 0 and B.watch.by_hero + secs >= t end
function Hero.hit_by_creep(B, t, secs) return B.watch.by_creep > 0 and B.watch.by_creep + secs >= t end
function Hero.hit_by_tower(B, t, secs) return B.watch.by_tower > 0 and B.watch.by_tower + secs >= t end

-- OpenHyperAI's IsRetreating: its last decision was a retreat wanted above half.
function Hero.retreating(B) return B.plan.mode == "retreat" and B.plan.desire > 500 end

-- OpenHyperAI's IsGoingOnSomeone: it attacks, roams or helps an ally.
function Hero.going_on_someone(B)
  local m = B.plan.mode
  return (m == "attack" or m == "roam" or m == "team_roam") and B.plan.target ~= nil
end

function Hero.from_home(B, P) return dist(B.x, B.y, P.home_x, P.home_y) end

-- OpenHyperAI's WillKillTarget: a blow of `damage` ordered now kills `target` with what
-- the units engaging it deal meanwhile (three quarters of it: the blows already swung or
-- loosed are certain, the rest come on average), towers on it included.
function Hero.will_kill(P, target, damage, delay, by)
  local hp = target.health or 0
  if hp <= 0 then return false end
  local meanwhile = 0
  for _, k in ipairs(P.engaging[target.unit] or {}) do
    if k.unit ~= by and edge(k, target) <= (k.reach or 0) + 1 then
      meanwhile = meanwhile + Core.dps(k, target) * delay
    end
  end
  meanwhile = meanwhile + (P.tower_fire[target.unit] or 0) * delay
  return damage + meanwhile * 0.75 >= hp
end

-- The creep of a wave to hit: one a blow kills now (the nearest), else the one it is
-- hitting, else the weakest in reach (OpenHyperAI's GetAttackableWeakestUnit), else the
-- nearest.
function Hero.weakest(B, P, wave)
  local nearest, d_nearest, killable, d_kill
  for _, x in ipairs(wave) do
    local d = dist(x.x, x.y, B.x, B.y)
    if not nearest or d < d_nearest then nearest, d_nearest = x, d end
    if (not killable or d < d_kill)
      and Hero.will_kill(P, x, Hero.blow(B, x), Hero.delay(B, x), B.unit) then
      killable, d_kill = x, d
    end
  end
  if killable then return killable end
  for _, x in ipairs(wave) do
    if x.unit == B.row.target then return x end
  end
  local weak
  for _, x in ipairs(wave) do
    if edge(B, x) <= B.reach + 1 and (not weak or x.health < weak.health) then weak = x end
  end
  return weak or nearest
end

-- Whether the hero may stand at a point: no enemy tower reaches it, or each that does has
-- two creeps of ours to shoot.
local TANKS = 2

function Hero.safe(P, x, y)
  for _, t in ipairs(P.foe_towers) do
    if not t.remembered then
      local dx, dy = t.x - x, t.y - y
      if dx * dx + dy * dy <= t.reach * t.reach and Picture.tanks(P, t) < TANKS then return false end
    end
  end
  return true
end

-- Hero.safe for where a seen unit stands, asked once a run.
function Hero.stands_safe(P, r)
  local safe = r.safe
  if safe == nil then
    safe = Hero.safe(P, r.x, r.y)
    r.safe = safe
  end
  return safe
end

-- A point moved out of the reach of every enemy tower it is unsafe under.
function Hero.out_of_reach(P, x, y)
  for _, t in ipairs(P.foe_towers) do
    if not t.remembered and dist(x, y, t.x, t.y) <= t.reach and Picture.tanks(P, t) < TANKS then
      local fx, fy = x, y
      if dist(x, y, t.x, t.y) <= 0.5 then fx, fy = Core.offset(t.x, t.y, P.home_x, P.home_y, 1) end
      local ux, uy = Core.toward(t.x, t.y, fx, fy)
      x, y = t.x + ux * (t.reach + 2), t.y + uy * (t.reach + 2)
    end
  end
  return x, y
end

-- A point kept out of untanked tower fire.
function Hero.kept_safe(P, x, y)
  if Hero.safe(P, x, y) then return x, y end
  return Hero.out_of_reach(P, x, y)
end

-- OpenHyperAI's IsModeSuitToHitCreep: not low with something hitting it; and a support
-- leaves the last hits to a core within 800 units.
function Hero.suited(B, P)
  if B.pos >= 4 then
    for _, a in ipairs(P.allies) do
      if a.unit ~= B.unit and a.pos and a.pos <= 3 and dist(a.x, a.y, B.x, B.y) <= Core.near(800) then
        return false
      end
    end
  end
  if B.hp >= 0.3 then return true end
  if #Picture.foes_on(P, B.unit) > 0 then return false end
  for _, x in ipairs(P.foe_creeps) do
    if x.target == B.unit then return false end
  end
  for _, t in ipairs(P.foe_towers) do
    if t.target == B.unit then return false end
  end
  return true
end

-- A mode's wish: how much it is wanted, and what it is about.
function Hero.want(mode, desire, target, x, y)
  return {mode = mode, desire = desire, target = target, x = x, y = y}
end

return Hero
