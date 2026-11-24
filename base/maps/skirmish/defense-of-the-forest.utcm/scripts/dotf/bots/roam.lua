-- Roam: OpenHyperAI's lane gank (mode_roam_generic, ActualGankDesire and CheckLaneToGank),
-- which it ships switched off; here it is on, with its slips mended (the level it reads,
-- mid barred from the roam it allows). In the laning phase the mid hero (from level 6) and
-- the offlaner (from 4), healthy and with mana, look at the other lanes: one where enemy
-- heroes stand, its wave pressed back to its first allied tower, an ally there to fight
-- with. The nearer, the more wanted; more when the enemy there is not more numerous. It
-- commits for 30 seconds, gives up 15 seconds after arriving or when the lane empties, and
-- rests three minutes before the next. Once there, the fight itself is the attack mode's.
local Core = require("dotf.bots.core")
local Picture = require("dotf.bots.picture")
local Hero = require("dotf.bots.hero")
local near, far, dist, remap, permille = Core.near, Core.far, Core.dist, Core.remap, Core.permille
local count, want = Picture.count, Hero.want

local Roam = {}

function Roam.desire(B, P)
  local t = P.t
  local plan = B.plan
  if not Core.laning_phase(t, B.worth) or Hero.hit_by_hero(B, t, 2) then return nil end
  if plan.gank_lane then
    local x, y = Picture.front_at(P, plan.gank_lane)
    if not x then return nil end
    local tired = plan.gank_arrived and t > plan.gank_arrived + 15
    if count(P.foes, x, y, near(1600)) == 0 or tired or t > plan.gank_since + 30 then return nil end
    return want("roam", 900, plan.gank_lane, x, y)
  end
  -- OpenHyperAI's roamers: mid from level 6, a support from 4 (healthy, with mana).
  local able
  if B.pos == 2 then
    able = B.level >= 6 and B.hp > 0.7 and B.mp > 0.5
  else
    able = B.support and B.level >= 4 and B.hp > 0.6 and B.mp > 0.5
  end
  if not able or t < (plan.gank_after or 0) or count(P.foes, B.x, B.y, near(800)) > 0 then
    return nil
  end
  local best, best_lane
  for _, lane in ipairs(P.lane_names) do
    if lane ~= B.lane then
      local x, y = Picture.front_at(P, lane)
      local tower = Picture.outer_tower(P, lane)
      if x and tower then
        local foes = count(P.foes, x, y, near(1600))
        local d = dist(B.x, B.y, x, y)
        local allies = count(P.allies, x, y, near(1200)) - (dist(B.x, B.y, x, y) <= near(1200) and 1 or 0)
        -- An ally to fight beside, and not already more allies there than enemies.
        if foes > 0 and d <= far(P, 4000) and dist(x, y, tower.x, tower.y) <= near(2500)
          and allies > 0 and allies <= foes then
          local desire = remap(d, far(P, 4000), near(600), 0.5, 0.75)
          if foes <= allies then desire = desire + 0.1 end
          if not best or desire > best then best, best_lane = math.min(desire, 0.9), lane end
        end
      end
    end
  end
  if not best then return nil end
  local x, y = Picture.front_at(P, best_lane)
  return want("roam", permille(best), best_lane, x, y)
end

function Roam.think(B, P, M, w)
  local t = P.t
  local plan = B.plan
  if plan.gank_lane ~= w.target then
    plan.gank_lane, plan.gank_since, plan.gank_arrived = w.target, t, nil
  end
  if dist(B.x, B.y, w.x, w.y) <= near(600) and not plan.gank_arrived then plan.gank_arrived = t end
  local x, y = Core.offset(w.x, w.y, P.home_x, P.home_y, near(300))
  Core.go(B, x, y, true)
end

return Roam
