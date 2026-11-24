-- What one side's bots know this run, sorted out once for all its heroes: the heroes, lane
-- creeps, camp creatures, power-ups and items in its sight (Unit.FindInfo through its
-- colony's eyes), its own and the enemy's structures (the enemy's as last seen), what each
-- seen unit engages, the towers with their reach, and the three lanes with each side's
-- creep front on them. Nothing here sees through fog: an enemy structure's fall is the only
-- thing known unseen, and the forest calls that out to everyone.
local Core = require("dotf.bots.core")
local near, dist = Core.near, Core.dist

local Picture = {}

-- A creep further than this from its lane's path (cells) is on none.
local OFF_LANE = 24
local KINDS = {Enum.Kind.Unit, Enum.Kind.Building, Enum.Kind.Item}

-- A lane's path: points from home to the enemy's home, with the distance along it to each.
local function path(points)
  local along = {0}
  for i = 2, #points do
    along[i] = along[i - 1] + dist(points[i - 1][1], points[i - 1][2], points[i][1], points[i][2])
  end
  return {points = points, along = along, length = along[#points]}
end

-- The point s cells along a lane.
function Picture.at(lane, s)
  local pts, along = lane.points, lane.along
  if s <= 0 then return pts[1][1], pts[1][2] end
  for i = 2, #pts do
    if s <= along[i] then
      local d = along[i] - along[i - 1]
      local t = d > 0 and (s - along[i - 1]) / d or 0
      return pts[i - 1][1] + (pts[i][1] - pts[i - 1][1]) * t,
        pts[i - 1][2] + (pts[i][2] - pts[i - 1][2]) * t
    end
  end
  return pts[#pts][1], pts[#pts][2]
end

-- Where a point lies along a lane, and how far off it.
function Picture.project(lane, x, y)
  local pts = lane.points
  local best_s, best_off = 0, math.huge
  for i = 2, #pts do
    local ax, ay = pts[i - 1][1], pts[i - 1][2]
    local dx, dy = pts[i][1] - ax, pts[i][2] - ay
    local len2 = dx * dx + dy * dy
    local t = 0
    if len2 > 0 then
      t = ((x - ax) * dx + (y - ay) * dy) / len2
      if t < 0 then t = 0 elseif t > 1 then t = 1 end
    end
    local off = dist(x, y, ax + dx * t, ay + dy * t)
    if off < best_off then
      best_s, best_off = lane.along[i - 1] + t * math.sqrt(len2), off
    end
  end
  return best_s, best_off
end

-- The front where the waves meet (OpenHyperAI's lane front): the allied front, or the
-- enemy's when it stands nearer home; none with neither wave out.
function Picture.front(lane)
  if lane.ours and lane.theirs then return math.min(lane.ours, lane.theirs) end
  return lane.ours or lane.theirs
end

local function centre(region)
  local x, y = region:GetCenter()
  return {x, y}
end

-- Builds the picture of side S (its config: colony, lanes, structures) against side E.
-- `watch` is the side's memory of heroes seen; `remembered` its enemy structures' health
-- as last seen (kept up to date here).
function Picture.build(S, E, watch, remembered, config)
  local t = Match.GetTime()
  local P = {
    t = t, S = S, E = E, config = config,
    home_x = S.home[1], home_y = S.home[2], enemy_x = E.home[1], enemy_y = E.home[2],
    allies = {}, foes = {}, ally_creeps = {}, foe_creeps = {}, neutrals = {},
    ally_towers = {}, foe_towers = {}, ally_structures = {}, foe_structures = {},
    power_ups = {}, loot = {}, rows = {}, lanes = {}, lane_names = S.lane_order,
    -- Towers' damage a second on each unit they shoot.
    tower_fire = {},
  }
  P.span = math.max(1, dist(P.home_x, P.home_y, P.enemy_x, P.enemy_y))
  -- Who stands where: own side, enemy, nobody.
  local relation = {}
  local function side_of(owner)
    local r = relation[owner]
    if r == nil then
      if owner == config.nobody then r = "none"
      elseif owner:IsAlly(S.colony) then r = "ally"
      elseif owner:IsEnemy(S.colony) then r = "enemy"
      else r = "other" end
      relation[owner] = r
    end
    return r
  end
  local seen = {}
  for _, r in ipairs(Unit.FindInfo({visibleTo = S.colony, kinds = KINDS})) do
    P.rows[r.unit] = r
    local rel = side_of(r.owner)
    r.side = rel
    if r.item then
      if config.power_ups[r.definition] then
        P.power_ups[#P.power_ups + 1] = r
      else
        P.loot[#P.loot + 1] = r
      end
    elseif r.building then
      seen[r.name] = r
    elseif not r.contained then
      r.hp = (r.health or 0) / math.max(r.maxHealth, 1)
      r.reach = r.range or 0
      if r.hero then
        r.might = Picture.might(r)
        local list = rel == "ally" and P.allies or rel == "enemy" and P.foes
        if list then list[#list + 1] = r end
      elseif r.range then
        local list = rel == "none" and P.neutrals or rel == "ally" and P.ally_creeps
          or rel == "enemy" and P.foe_creeps
        if list then list[#list + 1] = r end
      end
    end
  end
  -- Who engages whom, for the blows on their way to a unit.
  P.engaging = {}
  local function engages(list)
    for _, r in ipairs(list) do
      if r.target then
        local on = P.engaging[r.target]
        if not on then on = {}; P.engaging[r.target] = on end
        on[#on + 1] = r
      end
    end
  end
  engages(P.allies); engages(P.foes); engages(P.ally_creeps); engages(P.foe_creeps)
  engages(P.neutrals)
  Picture.structures(P, seen, remembered)
  Picture.lanes(P)
  -- Enemy heroes ever seen, and those down: seen falling and not seen alive since.
  local known, down = 0, 0
  for _, w in ipairs(watch) do
    if w.hostile then
      known = known + 1
      if w.died > w.seen and w.died + config.respawn(w.level) > t then down = down + 1 end
    end
  end
  P.foes_known, P.foes_down = known, down
  return P
end

-- Every standing structure of both colonies: own ones as they are (in sight), the
-- enemy's as seen now or last seen; each with its lane, tier and whether it shoots.
function Picture.structures(P, seen, remembered)
  local S, E = P.S, P.E
  local standing = Unit.FindInfo({owners = {S.colony, E.colony}, kinds = {Enum.Kind.Building}})
  for _, b in ipairs(standing) do
    local ours = b.owner == S.colony
    local data = (ours and S or E).structures[b.name]
    if data then
      local r = seen[b.name]
      local k = {
        unit = b.unit, name = b.name, x = b.x, y = b.y, radius = b.radius,
        maxHealth = b.maxHealth, lane = data.lane, tier = data.tier, barracks = data.barracks,
        heart = data.heart, armour = b.armour, damage = b.damage, cooldown = b.cooldown,
        range = b.range,
      }
      if r then
        k.health, k.target = r.health, r.target
        if not ours then remembered[b.name] = r.health end
      else
        k.remembered = not ours
        k.health = ours and b.health or (remembered[b.name] or b.maxHealth)
      end
      k.hp = k.health / math.max(k.maxHealth, 1)
      table.insert(ours and P.ally_structures or P.foe_structures, k)
      if b.range then
        k.reach = b.range + b.radius + 1
        k.dps = (b.damage or 0) / math.max(b.cooldown or 1, 0.025)
        k.power = Core.power({health = k.health, armour = b.armour, damage = b.damage,
                              cooldown = b.cooldown, range = b.range})
        table.insert(ours and P.ally_towers or P.foe_towers, k)
        if k.target then P.tower_fire[k.target] = (P.tower_fire[k.target] or 0) + k.dps end
      end
      if data.heart then
        if ours then P.ancient = k else P.foe_ancient = k end
      end
    end
  end
end

-- The three lanes as the side sees them: its paths, and how far along each side's foremost
-- creep stands. A creep is on the lane of the route point nearest it, measured along the
-- two stretches beside that point.
function Picture.lanes(P)
  local S = P.S
  local points = {}
  for _, name in ipairs(S.lane_order) do
    local pts = {S.home}
    for _, region in ipairs(S.lanes[name]) do pts[#pts + 1] = centre(region) end
    pts[#pts + 1] = P.E.home
    local lane = path(pts)
    P.lanes[name] = lane
    for i = 2, #pts - 1 do points[#points + 1] = {pts[i][1], pts[i][2], name, i} end
  end
  -- A wave stands together: its creeps share the nearest route point, found once for each
  -- patch of ground.
  local nearest = {}
  local function place(list, ours)
    for _, c in ipairs(list) do
      local cx, cy = c.x, c.y
      local patch = cx // 6 * 1000 + cy // 6
      local near_point = nearest[patch]
      if not near_point then
        local near_d = math.huge
        for _, p in ipairs(points) do
          local dx, dy = p[1] - cx, p[2] - cy
          local d = dx * dx + dy * dy
          if d < near_d then near_point, near_d = p, d end
        end
        nearest[patch] = near_point
      end
      local lane = P.lanes[near_point[3]]
      local s, off = Picture.stretch(lane, near_point[4], cx, cy)
      if off <= OFF_LANE then
        c.lane = near_point[3]
        if ours then
          if not lane.ours or s > lane.ours then lane.ours = s end
        elseif not lane.theirs or s < lane.theirs then
          lane.theirs = s
        end
      end
    end
  end
  place(P.ally_creeps, true)
  place(P.foe_creeps, false)
end

-- Where a point lies along a lane near its `i`th point (the stretches before and after it),
-- and how far off it.
function Picture.stretch(lane, i, x, y)
  local pts, along = lane.points, lane.along
  local best_s, best_off = 0, math.huge
  for k = i, i + 1 do
    local a, b = pts[k - 1], pts[k]
    local dx, dy = b[1] - a[1], b[2] - a[2]
    local len2 = dx * dx + dy * dy
    local t = 0
    if len2 > 0 then
      t = ((x - a[1]) * dx + (y - a[2]) * dy) / len2
      if t < 0 then t = 0 elseif t > 1 then t = 1 end
    end
    local ox, oy = a[1] + dx * t - x, a[2] + dy * t - y
    local off = math.sqrt(ox * ox + oy * oy)
    if off < best_off then best_s, best_off = along[k - 1] + t * math.sqrt(len2), off end
  end
  return best_s, best_off
end

-- A hero's fighting strength with its spells: its weapon and health, a quarter more for
-- each spell taken to be ready (one for every two levels, at most three).
function Picture.might(r)
  local ready = math.min(((r.level or 1) + 1) // 2, 3)
  r.power = Core.power(r)
  return r.power * (1 + 0.25 * ready)
end

-- Queries.

function Picture.near(list, x, y, r)
  local out = {}
  for _, h in ipairs(list) do
    if dist(h.x, h.y, x, y) <= r then out[#out + 1] = h end
  end
  return out
end

-- How many of a list stand within r of a point. Modes ask the same of a hero's place many
-- times a decision, so the answers for the latest point asked are kept with the list.
function Picture.count(list, x, y, r)
  local memo = list.memo
  if memo and memo.x == x and memo.y == y then
    local n = memo[r]
    if n then return n end
  else
    memo = {x = x, y = y}
    list.memo = memo
  end
  local n, r2 = 0, r * r
  for _, h in ipairs(list) do
    local dx, dy = h.x - x, h.y - y
    if dx * dx + dy * dy <= r2 then n = n + 1 end
  end
  memo[r] = n
  return n
end

-- A group in OpenHyperAI's sense: three of Dota's five, so three-fifths of the side, never
-- fewer than three.
function Picture.group(P) return math.max((P.team * 3 + 4) // 5, 3) end

-- Most of the enemy team: three-fifths of those known, never fewer than three.
function Picture.most_foes(P) return math.max((P.foes_known * 3 + 4) // 5, 3) end

function Picture.foes_alive(P) return math.max(P.foes_known - P.foes_down, 0) end

-- The enemy towers in sight whose reach covers a point.
function Picture.foe_towers_at(P, x, y)
  local out = {}
  for _, t in ipairs(P.foe_towers) do
    if not t.remembered and dist(t.x, t.y, x, y) <= t.reach then out[#out + 1] = t end
  end
  return out
end

-- Allied creeps inside a tower's reach: they draw its fire.
function Picture.tanks(P, t)
  if not t.tanks then t.tanks = Picture.count(P.ally_creeps, t.x, t.y, t.reach - 0.5) end
  return t.tanks
end

-- OpenHyperAI's WeAreStronger: the allied heroes' strength near a point (with allied
-- towers close by) against the enemy heroes' there.
function Picture.stronger(P, x, y, r)
  local memo = P.stronger_memo
  if memo and memo.x == x and memo.y == y then
    if memo[r] ~= nil then return memo[r] end
  else
    memo = {x = x, y = y}
    P.stronger_memo = memo
  end
  memo[r] = Picture.strength(P, x, y, r)
  return memo[r]
end

function Picture.strength(P, x, y, r)
  local ours, theirs = 0, 0
  for _, t in ipairs(P.ally_towers) do
    if dist(t.x, t.y, x, y) <= near(600) + t.reach - 10 then ours = ours + t.power end
  end
  for _, h in ipairs(P.allies) do
    if h.hp > 0.1 and dist(h.x, h.y, x, y) <= r then ours = ours + h.might end
  end
  for _, h in ipairs(P.foes) do
    if h.hp > 0.1 and dist(h.x, h.y, x, y) <= r then theirs = theirs + h.might end
  end
  return ours > theirs
end

-- The enemy heroes engaging a unit (attacking or chasing it).
function Picture.foes_on(P, unit)
  local out = {}
  for _, h in ipairs(P.foes) do
    if h.target == unit then out[#out + 1] = h end
  end
  return out
end

local function on_foe_hero(P, h)
  local t = h.target and P.rows[h.target]
  return t ~= nil and t.hero and t.side == "enemy"
end

-- Allied heroes near a point engaging an enemy hero (OpenHyperAI's team fight counts two).
function Picture.fighting(P, x, y, r)
  local n = 0
  for _, a in ipairs(P.allies) do
    if dist(a.x, a.y, x, y) <= r and on_foe_hero(P, a) then n = n + 1 end
  end
  return n
end

function Picture.on_foe_hero(P, h) return on_foe_hero(P, h) end

-- OpenHyperAI's GetTeamFightLocation: the centre of the allies fighting where two or more
-- of them engage enemy heroes and two or more enemy heroes stand.
function Picture.fight_location(P)
  if P.fight ~= nil then return P.fight end
  P.fight = false
  local r = near(1500)
  for _, a in ipairs(P.allies) do
    if Picture.fighting(P, a.x, a.y, r) >= 2
      and Picture.count(P.foes, a.x, a.y, near(1400)) >= 2 then
      local sx, sy, n = 0, 0, 0
      for _, x in ipairs(Picture.near(P.allies, a.x, a.y, near(1400))) do
        if on_foe_hero(P, x) then sx, sy, n = sx + x.x, sy + x.y, n + 1 end
      end
      n = math.max(n, 1)
      P.fight = {sx / n, sy / n}
      break
    end
  end
  return P.fight
end

-- How far out a point stands: toward the enemy positive (a structure's place on its lane).
local function outward(P, x, y)
  return dist(x, y, P.home_x, P.home_y) - dist(x, y, P.enemy_x, P.enemy_y)
end

-- The outermost allied tower of a lane, if any stands.
function Picture.outer_tower(P, lane)
  local best
  for _, t in ipairs(P.ally_towers) do
    if t.lane == lane and (not best or outward(P, t.x, t.y) > outward(P, best.x, best.y)) then
      best = t
    end
  end
  return best
end

-- The enemy structure of a lane nearest our side (its outermost), if any is known.
function Picture.foe_outer(P, lane)
  local best
  for _, k in ipairs(P.foe_structures) do
    if k.lane == lane and not k.heart
      and (not best or outward(P, k.x, k.y) < outward(P, best.x, best.y)) then
      best = k
    end
  end
  return best
end

-- The lane's point where the waves meet, if any wave is out.
function Picture.front_at(P, lane)
  local l = P.lanes[lane]
  local s = Picture.front(l)
  if s then return Picture.at(l, s) end
end

return Picture
