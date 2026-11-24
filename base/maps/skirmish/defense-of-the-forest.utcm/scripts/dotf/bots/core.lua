-- The hero bots' common ground (D198, D219, D223): the numbers they play by, Dota's
-- distances in this map's cells, and the orders they give, each only when it changes what
-- the hero does.
local Core = {}

-- Dota's phases and net-worth marks, for three a side about two thirds of Dota's length
-- (seconds and Nectar).
Core.RULES = {
  early = 600,           -- the early game ends at ten minutes
  late = 1080,           -- the late game begins at eighteen
  endgame = 1440,        -- the last third: two together push deep
  laning = 600,          -- the laning phase: ten minutes,
  laning_poor = 840,     -- fourteen while worth less than
  laning_worth = 8000,
  laning_rich = 7000,    -- laning stays wanted a little below this worth
  front_until = 1020,    -- a farmer walks to a free lane front until then
  rich = 15000,          -- a core this rich groups instead of farming
  power_up_every = 120,  -- the wells' glows
}

local R = Core.RULES

function Core.early(t) return t < R.early end
function Core.late(t) return t > R.late end

-- OpenHyperAI's laning phase: the first ten minutes, or fourteen while poor.
function Core.laning_phase(t, worth)
  return t < R.laning or t < R.laning_poor and worth < R.laning_worth
end

-- Dota units within a fight, in cells (attack ranges match at 70 a cell).
function Core.near(units) return units / 70 end

-- Dota units across the map, in cells: scaled by home to enemy home against Dota's 19,000,
-- since our heroes cross it in about the same time.
function Core.far(P, units) return units * P.span / 19000 end

-- Valve's RemapValClamped: v from a..b onto c..d, clamped (a > b inverts).
function Core.remap(v, a, b, c, d)
  if math.abs(b - a) < 1e-9 then return v >= b and d or c end
  local t = (v - a) / (b - a)
  if t < 0 then t = 0 elseif t > 1 then t = 1 end
  return c + (d - c) * t
end

-- A desire of Dota's 0-to-1 scale, in thousandths.
function Core.permille(x)
  if x >= 0 then return math.floor(x * 1000 + 0.5) end
  return -math.floor(-x * 1000 + 0.5)
end

function Core.dist(ax, ay, bx, by)
  local dx, dy = bx - ax, by - ay
  return math.sqrt(dx * dx + dy * dy)
end

-- A unit vector from a toward b (none when they meet).
function Core.toward(ax, ay, bx, by)
  local d = Core.dist(ax, ay, bx, by)
  if d < 0.01 then return 0, 0 end
  return (bx - ax) / d, (by - ay) / d
end

-- p moved d cells toward t (OpenHyperAI's location offset toward the fountain).
function Core.offset(px, py, tx, ty, d)
  local ux, uy = Core.toward(px, py, tx, ty)
  return px + ux * d, py + uy * d
end

-- The gap between two bodies' edges.
function Core.edge(a, b)
  local d = Core.dist(a.x, a.y, b.x, b.y) - a.radius - b.radius
  return d > 0 and d or 0
end

-- Warcraft III's armour: each point takes 6% of what is left, a negative one adds.
local ARMOUR = 0.06

function Core.armour(value)
  if value >= 0 then return 1 / (1 + ARMOUR * value) end
  return 2 - math.pow(1 - ARMOUR, -value)
end

-- Damage a second `a`'s weapon deals `b` (no weapon: none).
function Core.dps(a, b)
  if not a.damage then return 0 end
  return a.damage * Core.armour(b.armour or 0) / math.max(a.cooldown, 0.025)
end

-- A unit's strength (the skirmish AI's): its health against its armour times its damage.
function Core.power(r)
  if not r.damage then return 0 end
  local p = math.sqrt(math.max(r.health or 0, 0) / Core.armour(r.armour or 0) * r.damage
    / math.max(r.cooldown, 0.025))
  return r.range and r.range > 1.5 and p * 1.2 or p
end

-- Orders. Each is given unless the hero already does it; `bot.plan` keeps what was ordered.

-- An order is given again once its goal is this far from where it should be (cells).
local DRIFT = 2

function Core.go(bot, x, y, attack_move)
  local size = bot.map_size
  x = math.max(1, math.min(size - 2, x))
  y = math.max(1, math.min(size - 2, y))
  local kind = attack_move and "AttackMove" or "Move"
  local plan = bot.plan
  local headed = bot.row.order == kind and plan.okind == kind
    and Core.dist(plan.ox, plan.oy, x, y) <= DRIFT
  if headed or Core.dist(bot.x, bot.y, x, y) <= 1 then return end
  if attack_move then bot.unit:IssueAttackMove(x, y) else bot.unit:IssueMove(x, y) end
  plan.okind, plan.ox, plan.oy, plan.otarget = kind, x, y, nil
end

-- Walks to the spot, and once there holds: it fights only what comes within its reach and
-- is never drawn into the wave.
function Core.stand(bot, x, y)
  if Core.dist(bot.x, bot.y, x, y) > 1.5 then return Core.go(bot, x, y, false) end
  if bot.row.order == "Hold" then return end
  bot.unit:IssueHold()
  bot.plan.okind, bot.plan.otarget = "Hold", nil
end

function Core.attack(bot, target)
  if bot.row.order == "Attack" and bot.plan.otarget == target then return end
  bot.unit:IssueAttack(target)
  bot.plan.okind, bot.plan.otarget = "Attack", target
end

return Core
