-- Defend (OpenHyperAI's aba_defend). For each lane, its furthest allied structure under
-- threat (enemy heroes seen near it lately, or enemy creeps in its reach), the more urgent
-- the further in (a first tower less than a second, the base most) and the more hurt. Who
-- goes depends on the threat, by position: one enemy calls mid or the support, two the
-- offlaner too and the carry from near, three or more everyone; and someone of mid and
-- offlane always answers. Cores leave a creep-only push to the support; one enemy hero is
-- left to an ally already there. Its desire falls with the hero's health, with its
-- distance, when hit lately; it is nothing for a first or second tower about to fall,
-- little beside an enemy hero (fights are the attack mode's), little while the team pushes
-- together elsewhere.
--
-- Its think fights the enemy heroes at the structure, then its attackers (the strongest
-- creep first), else stands by it.
local Core = require("dotf.bots.core")
local Picture = require("dotf.bots.picture")
local Hero = require("dotf.bots.hero")
local Push = require("dotf.bots.push")
local Retreat = require("dotf.bots.retreat")
local Laning = require("dotf.bots.laning")
local near, far, dist, remap, permille = Core.near, Core.far, Core.dist, Core.remap, Core.permille
local count, want = Picture.count, Hero.want

local Defend = {}

local function outward(P, k)
  return dist(k.x, k.y, P.home_x, P.home_y) - dist(k.x, k.y, P.enemy_x, P.enemy_y)
end

-- OpenHyperAI's GetFurthestBuildingOnLane: the lane's outermost allied structure, its tier,
-- and how urgent its fall is.
local function furthest(P, lane)
  local bld
  for _, k in ipairs(P.ally_structures) do
    if k.lane == lane and not k.heart and (not bld or outward(P, k) > outward(P, bld)) then bld = k end
  end
  bld = bld or P.ancient
  if not bld then return nil end
  local tier = Push.tier(bld)
  local hp = bld.hp
  local urgent
  if tier == 1 then urgent = remap(hp, 0.25, 1, 0.5, 1)
  elseif tier == 2 then urgent = remap(hp, 0.25, 1, 1, 2)
  elseif tier == 3 then urgent = remap(hp, 0.25, 1, 1.5, 2)
  else urgent = 3 end
  return bld, tier, urgent
end

-- Whether `B` is the hero nearest a structure among those `fits`.
local function nearest(P, B, bld, fits)
  local best, best_d
  for _, a in ipairs(P.allies) do
    if fits(a) then
      local d = dist(a.x, a.y, bld.x, bld.y)
      if not best or d < best_d then best, best_d = a, d end
    end
  end
  return best ~= nil and best.unit == B.unit
end

-- OpenHyperAI's ShouldDefend: by the threat and the hero's position.
local function should_defend(B, P, bld, threat)
  local near_bld = dist(B.x, B.y, bld.x, bld.y) <= far(P, 3200)
  local support = function() return B.support and nearest(P, B, bld, function(a) return a.support end) end
  local yes
  if threat == 0 then yes = false
  elseif threat == 1 then yes = B.pos == 2 or support()
  elseif threat == 2 then yes = B.pos == 2 or B.pos == 3 or support() or near_bld
  else yes = true end
  -- One of mid and offlane always answers: the nearer.
  local flex = nearest(P, B, bld, function(a) return a.pos == 2 or a.pos == 3 end)
  yes = yes or flex and threat > 0
  if yes and Hero.hit_by_hero(B, P.t, 5) then return flex end
  return yes
end

function Defend.desire(B, P, M)
  if B.level < 3 then return nil end
  local t = P.t
  local close = count(P.foes, B.x, B.y, near(900))
  if close > 0 and count(P.allies, B.x, B.y, near(900)) >= close then return want("defend", 300) end
  -- The team pushing together elsewhere: don't split.
  local group = Picture.group(P)
  for _, a in ipairs(P.allies) do
    if a.unit ~= B.unit and count(P.allies, a.x, a.y, near(1600)) >= group then
      for _, s in ipairs(P.foe_structures) do
        if dist(s.x, s.y, a.x, a.y) <= near(1600) then return want("defend", 100) end
      end
    end
  end
  local recently_hit = Hero.hit_by_hero(B, t, 5) or Hero.hit_by_tower(B, t, 5)
  if count(P.foes, B.x, B.y, near(1600)) > 0 then return want("defend", 100) end
  local best
  local function consider(w)
    if not best or w.desire > best.desire then best = w end
  end
  for _, lane in ipairs(P.lane_names) do
    local bld, tier, urgent = furthest(P, lane)
    if bld then
      local floor_level = (B.pos == 1 or B.pos == 2) and 6 or B.pos == 3 and 5 or 4
      local d_lane = dist(B.x, B.y, bld.x, bld.y)
      if not (lane ~= B.lane and d_lane > far(P, 3000) and B.level < floor_level) then
        local heroes = Retreat.seen_foes(P, M, bld.x, bld.y, near(1800), 5)
        local creeps = count(P.foe_creeps, bld.x, bld.y, near(1600))
        local should = should_defend(B, P, bld,
          Retreat.seen_foes(P, M, bld.x, bld.y, near(1600), 5) + math.floor(creeps * 0.2))
        local quiet = Retreat.seen_foes(P, M, bld.x, bld.y, near(1200), 5) == 0
        local standing_by = want("defend", 100, bld.unit, bld.x, bld.y)
        if not should and (d_lane > far(P, 4000) and quiet
          or quiet and count(P.allies, bld.x, bld.y, near(1600)) >= 1) then
          consider(standing_by)
        else
          -- The lane's need: enemy heroes near, creeps in its reach.
          local need = remap(heroes + creeps * 0.25, 0, 3, 0, 1)
          if need > 0 then
            local enemies = Retreat.seen_foes(P, M, bld.x, bld.y, near(2500), 5)
            local allies = count(P.allies, bld.x, bld.y, near(2500))
            local ally_there = false
            for _, a in ipairs(P.allies) do
              if a.unit ~= B.unit and dist(a.x, a.y, bld.x, bld.y) <= near(1600) then ally_there = true end
            end
            if enemies == 0 and (ally_there or not B.support) then
              consider(standing_by)
            elseif enemies == 1 and (allies > 1 or ally_there and Push.level_lead(P, M) >= 0) then
              consider(standing_by)
            else
              local max = math.min((tier >= 3 and allies >= enemies and 1 or 0.98) + (should and 0.1 or 0), 1)
              local floor_d = should and 0.25 or 0.1
              local d = remap(B.hp, 0.75, 0.2, remap(need * urgent, 0, 1, floor_d, max), 0.25)
              local e = P.rows[B.plan.target]
              if e and e.hero and e.side == "enemy" and e.hp < 0.6 and B.hp > e.hp
                and dist(e.x, e.y, B.x, B.y) < near(1500) then
                d = d * 0.4
              end
              if d_lane > far(P, 4000) then
                if quiet or Hero.hit_by_hero(B, t, 2) then d = d * 0.5 end
                d = remap(d_lane / far(P, 4000), 0, 2, d, 0.1)
              end
              local hp = bld.hp
              local doomed = tier == 1 and hp <= 0.15 or tier == 2 and hp <= 0.10
              -- Lost: about to fall with more attackers than defenders can match; the next
              -- structure is defended instead.
              local defenders = count(P.allies, bld.x, bld.y, near(1600))
                - (dist(B.x, B.y, bld.x, bld.y) <= near(1600) and 1 or 0) + 1
              local lost = tier < 4 and hp < 0.25
                and Retreat.seen_foes(P, M, bld.x, bld.y, near(1600), 5) > defenders
              if not doomed and not lost then
                if recently_hit then d = d * 0.4 end
                consider(want("defend", permille(d), bld.unit, bld.x, bld.y))
              end
            end
          end
        end
      end
    end
  end
  return best
end

function Defend.think(B, P, M, w)
  local bld = w.target and P.rows[w.target]
  if not bld then return Laning.play(B, P, B.lane) end
  local bx, by = bld.x, bld.y
  local search = math.max(B.reach, near(900))
  local enemy
  for _, e in ipairs(Picture.near(P.foes, bx, by, near(1600))) do
    if dist(e.x, e.y, B.x, B.y) <= search and (not enemy or e.health < enemy.health) then enemy = e end
  end
  if enemy then return Core.attack(B, enemy.unit) end
  if count(P.foes, bx, by, near(1600)) == 0 then
    local target = {x = bx, y = by, armour = 0}
    local best, best_dps
    for _, x in ipairs(P.foe_creeps) do
      if dist(x.x, x.y, B.x, B.y) <= near(900) + B.reach then
        local d = Core.dps(x, target)
        if not best or d > best_dps then best, best_dps = x, d end
      end
    end
    if best then return Core.attack(B, best.unit) end
  end
  local x, y = Core.offset(bx, by, P.enemy_x, P.enemy_y, 3)
  Core.go(B, x, y, true)
end

return Defend
