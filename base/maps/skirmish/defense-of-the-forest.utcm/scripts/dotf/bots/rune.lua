-- Power-ups (OpenHyperAI's mode_rune_generic, its power runes): only the teammate nearest a
-- power-up goes for it, never against more enemies than allies near or when a hero just
-- hit it hurt, not while the team pushes deep or the base is attacked, not when an enemy
-- hero is nearer it. Its desire is scaled by distance (a core outside the early game wants
-- it more) and by health. A well out of sight is visited shortly before its next glow may
-- be there (one grows every two minutes) by its nearest teammate.
local Core = require("dotf.bots.core")
local Picture = require("dotf.bots.picture")
local Hero = require("dotf.bots.hero")
local Push = require("dotf.bots.push")
local near, far, dist, remap, permille = Core.near, Core.far, Core.dist, Core.remap, Core.permille
local count, want = Picture.count, Hero.want

local Rune = {}

-- A spot counts as in sight with an allied hero or creep this close (cells).
local SIGHT = 10

local function in_sight(P, x, y)
  return count(P.allies, x, y, SIGHT) > 0 or count(P.ally_creeps, x, y, SIGHT) > 0
end

-- OpenHyperAI's GetScaledDesire.
local function scaled(B, P, base, d, max_d)
  local cap
  if d > far(P, 2000)
    and (Core.late(P.t) or dist(B.x, B.y, P.enemy_x, P.enemy_y) < far(P, 5500)) then
    cap = 0.55
  elseif d > far(P, 1200) then
    cap = 0.85
  else
    cap = 0.92
  end
  local x = math.max(0, math.min(base * remap(d, 0, max_d, 1, 0.5), cap))
  if B.hp < 0.6 then x = remap(B.hp, 0, 0.8, 0, x) end
  return x
end

-- Whether `B` is the teammate nearest a point.
local function nearest(B, P, x, y)
  local mine = dist(B.x, B.y, x, y)
  for _, a in ipairs(P.allies) do
    if a.unit ~= B.unit then
      local d = dist(a.x, a.y, x, y)
      if d < mine or d == mine and a.name < B.row.name then return false end
    end
  end
  return true
end

function Rune.desire(B, P)
  local t = P.t
  local enemies = count(P.foes, B.x, B.y, near(1600))
  if enemies > 0 and (enemies > count(P.allies, B.x, B.y, near(1600))
    or Hero.hit_by_hero(B, t, 2) and B.hp < 0.7) then
    return nil
  end
  local anc = P.ancient or {x = P.home_x, y = P.home_y}
  if Push.team_deep(P) or count(P.foes, anc.x, anc.y, far(P, 3200)) > 0 then return nil end
  local core_time = not Core.early(t) and B.core
  -- In sight: the nearest it is the teammate nearest to.
  local seen, seen_d
  for _, u in ipairs(P.power_ups) do
    local d = dist(u.x, u.y, B.x, B.y)
    if nearest(B, P, u.x, u.y) and (not seen or d < seen_d) then seen, seen_d = u, d end
  end
  if seen then
    for _, e in ipairs(P.foes) do
      local de = dist(e.x, e.y, seen.x, seen.y)
      if de + near(300) < seen_d and de <= near(1600) and seen_d > near(600) then return nil end
    end
    local x = scaled(B, P, core_time and 0.75 or 0.5, seen_d, far(P, 4000))
    return want("rune", permille(x), seen.unit, seen.x, seen.y)
  end
  -- A well out of sight, shortly before the next glow.
  local every = Core.RULES.power_up_every
  if t > every - 7 and t % every > every - 15 then
    local spot, spot_d
    for _, well in ipairs(P.config.wells) do
      local d = dist(well[1], well[2], B.x, B.y)
      if not in_sight(P, well[1], well[2]) and nearest(B, P, well[1], well[2]) and d <= far(P, 2400)
        and (not spot or d < spot_d) then
        spot, spot_d = well, d
      end
    end
    if spot then
      return want("rune", permille(scaled(B, P, 0.5, spot_d, near(1600))), nil, spot[1], spot[2])
    end
  end
end

function Rune.think(B, P, M, w)
  if w.target then
    if B.row.order == "Pickup" and B.plan.otarget == w.target then return end
    B.unit:IssuePickup(w.target)
    B.plan.okind, B.plan.otarget = "Pickup", w.target
    return
  end
  if w.x then Core.stand(B, w.x, w.y) end
end

return Rune
