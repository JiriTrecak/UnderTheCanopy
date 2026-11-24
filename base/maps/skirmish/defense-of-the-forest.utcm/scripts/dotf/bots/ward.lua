-- Wards (OpenHyperAI's mode_ward_generic with aba_ward_utility): the team's warder (the
-- position with a support's duties) carrying a ward plants it when nothing keeps it busy
-- (not retreating, fighting, defending or just hit by a hero, not while the team pushes
-- deep or the base is attacked). The spots: ahead of each lane's outermost allied tower,
-- where the lane's fights come, and the wells; never one an own ward still sees (two ward
-- radii, as Dota's 3200 units for 1600 of sight) or one an enemy hero is nearer. Wanted at
-- 0.9 for its health squared, as OpenHyperAI weighs it.
local Core = require("dotf.bots.core")
local Picture = require("dotf.bots.picture")
local Hero = require("dotf.bots.hero")
local Push = require("dotf.bots.push")
local near, far, dist, permille = Core.near, Core.far, Core.dist, Core.permille
local count, want = Picture.count, Hero.want

local Ward = {}

-- The ward the hero carries, if any: its item and what the map says of it.
function Ward.carried(B, config)
  for _, item in ipairs(B.items) do
    local ward = config.wards[item]
    if ward then return item, ward end
  end
end

local function spots(P)
  local out = {}
  for _, lane in ipairs(P.lane_names) do
    local tower = Picture.outer_tower(P, lane)
    if tower then
      local l = P.lanes[lane]
      local s = Picture.project(l, tower.x, tower.y)
      out[#out + 1] = {Picture.at(l, s + near(1600))}
    end
  end
  for _, well in ipairs(P.config.wells) do out[#out + 1] = well end
  return out
end

function Ward.desire(B, P, M)
  if not B.support then return nil end
  local item, ward = Ward.carried(B, P.config)
  if not item then return nil end
  local t = P.t
  local busy = Hero.retreating(B) and B.plan.desire > 750 or B.plan.mode == "rune"
    or B.plan.mode == "defend" or Hero.going_on_someone(B) or #Picture.foes_on(P, B.unit) > 0
    or Hero.hit_by_hero(B, t, 5)
  local anc = P.ancient or {x = P.home_x, y = P.home_y}
  if busy or Push.team_deep(P) or count(P.foes, anc.x, anc.y, far(P, 3200)) > 0 then return nil end
  local seen = 2 * ward.radius
  local best, best_d
  for _, s in ipairs(spots(P)) do
    local x, y = s[1], s[2]
    local covered = false
    for _, w in ipairs(M.wards) do
      if dist(w.x, w.y, x, y) <= seen then covered = true end
    end
    local d = dist(B.x, B.y, x, y)
    if not covered and d <= far(P, 3200) and x > 1 and y > 1 and x < B.map_size - 1
      and y < B.map_size - 1 then
      local closer = false
      for _, e in ipairs(P.foes) do
        if dist(e.x, e.y, x, y) < d then closer = true end
      end
      if not (closer and count(P.foes, x, y, near(1200)) > count(P.allies, x, y, near(1200)))
        and (not best or d < best_d) then
        best, best_d = s, d
      end
    end
  end
  if not best then return nil end
  return want("ward", permille(B.hp * 0.9 * 0.9), nil, best[1], best[2])
end

function Ward.think(B, P, M, w)
  local item, ward = Ward.carried(B, P.config)
  if not item or not w.x then return end
  if dist(B.x, B.y, w.x, w.y) > ward.range - 0.5 then return Core.go(B, w.x, w.y, false) end
  B.unit:IssueUseItem(item, math.floor(w.x), math.floor(w.y))
  B.plan.okind = "Cast"
  table.insert(M.wards, {x = w.x, y = w.y, expires = P.t + ward.seconds})
end

return Ward
