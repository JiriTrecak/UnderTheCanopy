-- Teleports (OpenHyperAI's item_tpscroll consideration in ability_item_usage_generic): a
-- carried item whose use takes the hero to a friendly unit or building far away (the map's
-- seed and wings, config.teleports).
--
-- After the decision picks a mode, the mode gives a goal: the structure it defends, the
-- front it pushes, the ally whose fight it joins, the lane it ganks, its lane after
-- healing, the fountain when it retreats far from it, a shop it walks to. When that goal is
-- far (OpenHyperAI's 5500 units, scaled to the map) it teleports to the friendly unit or
-- building nearest the goal that the item may target, if the landing saves most of the
-- walk. Never with an enemy hero near it or hitting it lately, by an enemy tower, onto an
-- enemy hero, with the use cooling down or short of mana; never to a fight or a push where
-- allies already outnumber the enemy. A channel is broken off (refunded) when an enemy hero
-- comes near or hits it.
local Core = require("dotf.bots.core")
local Picture = require("dotf.bots.picture")
local Hero = require("dotf.bots.hero")
local near, far, dist = Core.near, Core.far, Core.dist
local count = Picture.count

local Teleport = {}

-- Whether the hero carries an item whose use teleports.
function Teleport.carries(B, config)
  for _, item in ipairs(B.items) do
    if config.teleports[item] then return true end
  end
  return false
end

-- The ready teleport the hero carries, the quickest to channel.
local function ready(B, config)
  local best, best_data
  for _, item in ipairs(B.items) do
    local data = config.teleports[item]
    if data and B.mana >= data.mana and (not best or data.channel < best_data.channel)
      and B.unit:GetItemCooldown(item) == 0 then
      best, best_data = item, data
    end
  end
  return best, best_data
end

-- The goal of the mode a want won with, and whether the side's group there matters (a
-- fight, a defence, a push: not when allies already outnumber the enemy there).
local function goal(B, P, w)
  local m = w.mode
  if m == "retreat" and w.desire > 500 and B.level >= 3 then return P.S.heal[1], P.S.heal[2], false end
  if m == "shop" then return w.x, w.y, false end
  if m == "defend" and w.desire > 500 and w.x then return w.x, w.y, true end
  if m == "push" and w.desire > 500 then
    local x, y = Picture.front_at(P, w.target)
    if x then return x, y, true end
  end
  if (m == "attack" or m == "roam") and w.x then return w.x, w.y, true end
  if m == "laning" then
    local x, y = Picture.front_at(P, B.lane)
    if x then return x, y, false end
  end
  if m == "farm" and w.x then return w.x, w.y, false end
end

-- Teleports toward the far goal of the mode that won; true when it did.
function Teleport.consider(B, P, w)
  local gx, gy, group = goal(B, P, w)
  if not gx then return false end
  local walk = dist(B.x, B.y, gx, gy)
  if walk <= far(P, 5500) then return false end
  -- Safe to channel: no enemy hero near or hitting it, no enemy tower over it.
  if count(P.foes, B.x, B.y, near(1600)) > 0 or Hero.hit_by_hero(B, P.t, 3) then return false end
  for _, t in ipairs(P.foe_towers) do
    if dist(t.x, t.y, B.x, B.y) <= t.reach + near(888) - 12 then return false end
  end
  -- Not into a defence already lost: the structure nearly down, outnumbered there.
  if w.mode == "defend" then
    local k = P.rows[w.target]
    if k and (k.health or 0) / math.max(k.maxHealth, 1) < 0.3
      and count(P.foes, gx, gy, near(1600)) > count(P.allies, gx, gy, near(1600)) + 1 then
      return false
    end
  end
  -- Enough allies there already.
  if group then
    local allies = count(P.allies, gx, gy, near(1600))
      - (dist(B.x, B.y, gx, gy) <= near(1600) and 1 or 0)
    if allies > count(P.foes, gx, gy, near(1600)) then return false end
  end
  local item, data = ready(B, P.config)
  if not item then return false end
  local best, best_d
  local function landing(k, building, hero)
    if k.unit == B.unit then return end
    if data.buildings_only and not building or hero and not data.heroes or building and not data.buildings then
      return
    end
    if count(P.foes, k.x, k.y, near(1200)) > 0 then return end
    for _, t in ipairs(P.foe_towers) do
      if not t.remembered and dist(t.x, t.y, k.x, k.y) <= t.reach then return end
    end
    local d = dist(k.x, k.y, gx, gy)
    if not best or d < best_d then best, best_d = k, d end
  end
  for _, k in ipairs(P.ally_structures) do landing(k, true, false) end
  for _, k in ipairs(P.ally_creeps) do landing(k, false, false) end
  for _, k in ipairs(P.allies) do landing(k, false, true) end
  -- The landing must save most of the walk.
  if not best or best_d + far(P, 1500) > walk * 0.5 then return false end
  B.unit:IssueUseItem(item, best.unit)
  B.plan.okind, B.plan.teleport_until = "Cast", P.t + data.channel
  return true
end

-- A hero channelling a teleport stops it (refunded) when an enemy hero comes near or hits it.
function Teleport.guard(B, P)
  if not B.plan.teleport_until or B.plan.teleport_until <= P.t then return end
  local hit = B.watch.by_hero > 0 and B.watch.by_hero + 1 >= P.t
  if hit or count(P.foes, B.x, B.y, near(1000)) > 0 then
    local x, y = Core.offset(B.x, B.y, P.S.heal[1], P.S.heal[2], 4)
    B.unit:IssueMove(x, y)
    B.plan.okind, B.plan.ox, B.plan.oy, B.plan.teleport_until = "Move", x, y, nil
  end
end

return Teleport
