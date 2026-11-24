-- Push (OpenHyperAI's aba_push). Its desire for a lane, from level 3 with the whole team at
-- 6: none while enemies stand at the base, never alone against most of the enemy alive, nor
-- two down; capped near the enemy base unless three together, when hurt, beside a fight it
-- holds the numbers in; then half, more for a level lead and for each enemy hero down,
-- times its health, up to 0.82. Late, every hero takes the team's lane: the one whose
-- front the allies stand nearest, fewer enemy heroes by it, the furthest pushed halved,
-- allies already there counted; before that each core pushes the lane nearest it. Near the
-- enemy ancient with it open, it hits the ancient.
--
-- Its think stands at the allied front (ahead for a healthy melee, behind for range, back
-- when outnumbered), backs off when a tower shoots it, clears the enemy creeps first (not
-- those under or past a tower), then hits the structure that scores best (barracks first,
-- then towers, the ancient last; near it and near the front; none another tower guards
-- untanked), keeping it a while.
local Core = require("dotf.bots.core")
local Picture = require("dotf.bots.picture")
local Hero = require("dotf.bots.hero")
local near, far, dist, remap, permille = Core.near, Core.far, Core.dist, Core.remap, Core.permille
local count, want = Picture.count, Hero.want

local Push = {}

-- Our average hero level against the enemy's (as last seen).
function Push.level_lead(P, M)
  local ours, n = 0, 0
  for _, a in ipairs(P.allies) do ours, n = ours + (a.level or 1), n + 1 end
  ours = ours / math.max(n, 1)
  local theirs, m = 0, 0
  for _, w in ipairs(M.watch) do
    if w.hostile then theirs, m = theirs + w.level, m + 1 end
  end
  if m == 0 then return 0 end
  return ours - theirs / m
end

-- What drives a side to commit (beyond OpenHyperAI, whose bots end Dota games on net worth
-- and Roshan): a window while enemy heroes are down and more of us live, a lead in levels,
-- kills and structures as seen, the lanes whose enemy barracks are down (their waves come
-- stronger).
function Push.pressure(P, M)
  if P.pressure then return P.pressure end
  local team = math.max(P.team, 1)
  local lead = Push.level_lead(P, M) + (M.kills - M.losses) / team / 2
    + (M.taken - M.lost) * 0.4
  local broken = {}
  for _, f in ipairs(M.fallen) do
    if not f.ours and f.barracks then broken[f.lane] = true end
  end
  local window = P.foes_down >= 1 and #P.allies > Picture.foes_alive(P)
  P.pressure = {window = window, lead = lead, broken = broken, on = window or lead >= 2}
  return P.pressure
end

-- A structure's tier on its lane: 1 the outermost, counting inward; the ancient 4.
function Push.tier(k) return k.heart and 4 or k.tier end

-- OpenHyperAI's IsTeamPushingSecondTierOrHighGround: an ally with two others near stands
-- by an enemy tower past the first tier or the enemy ancient.
function Push.team_deep(P)
  if P.deep ~= nil then return P.deep end
  P.deep = false
  local group = Picture.group(P)
  for _, a in ipairs(P.allies) do
    if count(P.allies, a.x, a.y, near(2000)) >= group then
      for _, t in ipairs(P.foe_towers) do
        if Push.tier(t) >= 2 and dist(t.x, t.y, a.x, a.y) <= near(2000) then P.deep = true end
      end
      local anc = P.foe_ancient
      if anc and dist(anc.x, anc.y, a.x, a.y) <= near(3000) then P.deep = true end
    end
  end
  return P.deep
end

-- OpenHyperAI's WhichLaneToPush, the same for every hero of the team: the allies' summed
-- distance to each lane's front, a twentieth more per enemy hero near it, halved for the
-- lane pushed furthest, halved again with its enemy barracks down, divided by the allies
-- already there; the middle on a tie.
function Push.team_lane(P, M)
  if P.team_lane then return P.team_lane end
  local fronts, depth = {}, {}
  for _, l in ipairs(P.lane_names) do
    local lane = P.lanes[l]
    if lane.ours then
      fronts[l] = {Picture.at(lane, lane.ours)}
    else
      local t = Picture.outer_tower(P, l)
      fronts[l] = t and {t.x, t.y} or {P.home_x, P.home_y}
    end
    local k = Picture.foe_outer(P, l)
    depth[l] = k and dist(k.x, k.y, P.enemy_x, P.enemy_y) or 0
  end
  local deepest
  for _, l in ipairs(P.lane_names) do
    local all = true
    for _, o in ipairs(P.lane_names) do
      if o ~= l and not (depth[l] + 4 < depth[o]) then all = false end
    end
    if all then deepest = l; break end
  end
  local broken = Push.pressure(P, M).broken
  local best, best_lane = math.huge, P.lane_names[1]
  for _, l in ipairs(P.lane_names) do
    local x, y = fronts[l][1], fronts[l][2]
    local score = 0
    for _, a in ipairs(P.allies) do score = score + dist(a.x, a.y, x, y) end
    local enemies = 0
    for _, w in ipairs(M.watch) do
      if w.hostile and w.died <= w.seen and dist(w.x, w.y, x, y) <= near(1600) then
        enemies = enemies + 1
      end
    end
    score = score * (1 + 0.05 * enemies)
    if deepest == l then score = score * 0.5 end
    if broken[l] then score = score * 0.5 end
    score = score / (1 + 0.25 * count(P.allies, x, y, near(1600)))
    if score < best then best, best_lane = score, l end
  end
  P.team_lane = best_lane
  return best_lane
end

-- The lane `B` pushes: late, in a window or with a clear lead the team's, before that the
-- one whose allied front is nearest it.
local function choose(B, P, M, pr)
  if Core.late(P.t) or pr.on then return Push.team_lane(P, M) end
  local best, best_d = B.lane, math.huge
  for _, l in ipairs(P.lane_names) do
    local lane = P.lanes[l]
    if lane.ours then
      local x, y = Picture.at(lane, lane.ours)
      local d = dist(x, y, B.x, B.y)
      if d < best_d then best, best_d = l, d end
    end
  end
  return best
end

function Push.desire(B, P, M)
  if B.level < 3 then return nil end
  local t = P.t
  local pr = Push.pressure(P, M)
  -- OpenHyperAI's ceiling, higher in a window or with a clear lead.
  local max = pr.window and 0.9 or pr.lead >= 2 and 0.88 or 0.82
  local allies_here = count(P.allies, B.x, B.y, near(1600))
  local enemies_here = count(P.foes, B.x, B.y, near(1600))
  local alive_allies, alive_enemies = #P.allies, Picture.foes_alive(P)
  local lane = choose(B, P, M, pr)
  local anc = P.ancient or {x = P.home_x, y = P.home_y}
  local function wanted(d) return want("push", permille(d), lane) end
  if count(P.foes, anc.x, anc.y, far(P, 2200)) > 0 then return wanted(0.05) end
  local l = P.lanes[lane]
  -- Never alone (a third of the side near at most) against most of the enemy team alive
  -- (Dota's five have two to a lane; three a side have one): then it pushes only a lane no
  -- enemy hero was seen near lately, and from the late game the team gathers.
  if allies_here * 3 <= math.max(P.team, 3) and alive_enemies >= Picture.most_foes(P)
    and not Core.late(t) and not pr.on then
    if not l.ours then return nil end
    local x, y = Picture.at(l, l.ours)
    for _, w in ipairs(M.watch) do
      if w.hostile and w.died <= w.seen and w.seen + 10 >= t
        and dist(w.x, w.y, x, y) <= far(P, 3000) then
        return nil
      end
    end
  end
  if alive_allies + 2 <= alive_enemies then return nil end
  -- Deep in the enemy base only together: three-fifths of the side; in a push window, or
  -- in the last third of a match, two together suffice.
  local together
  if pr.window or t >= Core.RULES.endgame then
    together = allies_here >= math.min(2, alive_allies)
  else
    together = allies_here * 5 >= math.max(P.team, 3) * 3
  end
  if l.ours then
    local fx, fy = Picture.at(l, l.ours)
    if dist(fx, fy, P.enemy_x, P.enemy_y) < far(P, 5000)
      and (not together or alive_allies < alive_enemies) then
      max = math.min(max, 0.08)
    end
  end
  if B.hp < 0.5 then max = math.min(max, 0.25) end
  local close = count(P.foes, B.x, B.y, near(900))
  if close > 0 and allies_here >= close then max = math.min(max, 0.3) end
  if lane ~= B.lane and Core.laning_phase(t, B.worth) then return wanted(0.02) end
  for _, a in ipairs(P.allies) do
    if (a.level or 1) < 6 then return nil end
  end
  if B.plan.mode == "defend" and B.plan.desire >= 800 then max = 0.75 end
  local push = 0.5
  if count(P.foes, anc.x, anc.y, far(P, 4500)) > 0
    and count(P.allies, anc.x, anc.y, far(P, 4500)) == 0 then
    max = 0.65
  end
  local lead = Push.level_lead(P, M)
  if allies_here < enemies_here and allies_here < alive_enemies and alive_allies < alive_enemies then
    if lead > 2 and allies_here + 1 >= enemies_here then
      max = math.min(max, 0.6)
    else
      return wanted(0.1)
    end
  end
  -- The enemy ancient open and near: hit it.
  local fa = P.foe_ancient
  if fa and not fa.remembered and Core.edge(B, fa) < near(1000) and fa.hp > 0 and B.hp > 0.5 then
    return want("push", 980, lane, fa.x, fa.y)
  end
  local numbers = alive_enemies == 0 or alive_allies >= alive_enemies
    or lead > 2 and alive_allies + 1 >= alive_enemies
  if not numbers then return wanted(lane == "mid" and 0.1 or 0.02) end
  if lead > 0 then push = push + remap(lead, 0, 8, 0, 0.8) end
  if alive_allies > alive_enemies then
    push = push + remap(alive_allies - alive_enemies, 1, 3, 0.1, 0.4)
  end
  -- OpenHyperAI's net worth lead grows through a match; the enemy's is unknown here, so the
  -- late game itself stands in for it.
  push = push + remap(t, 900, 1500, 0, 0.8) + remap(t, 1440, 1920, 0, 0.5)
  -- A window (enemy heroes down) or a clear lead: the side commits.
  if pr.window then push = push + 0.4 + 0.2 * P.foes_down end
  if pr.lead >= 2 then push = push + 0.3 end
  if pr.broken[lane] then push = push + 0.2 end
  -- Commit or leave: a push under way with the numbers fades slowly (a window ends with the
  -- enemy respawn, often before the group arrives); outnumbered, it leaves.
  local d = remap(push * B.hp, 0, 1, 0, max)
  if B.plan.mode == "push" and allies_here >= math.max(enemies_here, 1) and B.hp >= 0.5
    and B.plan.desire <= 950 then
    d = math.max(d, (B.plan.desire - 5) / 1000)
  end
  return wanted(d)
end

function Push.think(B, P, M, w)
  local t = P.t
  local pr = Push.pressure(P, M)
  local l = P.lanes[w.target]
  -- Where to stand along the lane, from the allied front.
  local range_units = B.reach * 70
  local delta = math.min(math.max(math.min(B.hp, 0.7) * 800 - 500
    + remap(range_units, 300, 700, 0, -300), -200), 250)
  local allies = count(P.allies, B.x, B.y, near(1600))
  local enemies = count(P.foes, B.x, B.y, near(1600))
  if allies < enemies then
    local r = 0
    for _, e in ipairs(Picture.near(P.foes, B.x, B.y, near(1600))) do r = math.max(r, e.reach * 70) end
    local lead = Push.level_lead(P, M) > 1
    if enemies > allies or B.hp < 0.3 then
      if lead and B.hp > 0.4 then
        delta = math.max(-80 - 0.25 * r, -200)
      else
        delta = math.max(-120 - 0.35 * r, -300)
      end
    elseif lead and B.hp > 0.5 then
      delta = math.max(-20 - 0.1 * r, -50)
    else
      delta = math.max(-50 - 0.2 * r, -100)
    end
  end
  local front = l.ours or Picture.project(l, B.x, B.y)
  local sx, sy = Picture.at(l, front + near(delta))
  -- A tower shooting it: back behind the front.
  local creeps_here = count(P.ally_creeps, B.x, B.y, near(1200))
  local tower, d_tower
  for _, tw in ipairs(P.foe_towers) do
    local d = dist(tw.x, tw.y, B.x, B.y)
    if not tw.remembered and d <= near(1200) + tw.reach - 10 and (not tower or d < d_tower) then
      tower, d_tower = tw, d
    end
  end
  if tower then
    local secs = creeps_here <= 2 and 4 or 2
    if tower.target == B.unit or Hero.hit_by_tower(B, t, secs) then
      local five = tower.dps * 5 - B.regen * 5
      if five / math.max(B.health, 1) > 0.15 or creeps_here > 2 then
        local bx, by = Picture.at(l, front + near(math.min(delta - 200, -300)))
        if dist(bx, by, tower.x, tower.y) <= tower.reach then
          bx, by = Core.offset(tower.x, tower.y, P.home_x, P.home_y, tower.reach + 3)
        end
        return Core.go(B, bx, by, false)
      end
    end
  end
  -- The enemy ancient: with allies or creeps on it.
  local fa = P.foe_ancient
  if fa and not fa.remembered and Core.edge(B, fa) < near(1000) then
    local on, creeps = 0, 0
    for _, x in ipairs(P.allies) do if x.target == fa.unit then on = on + 1 end end
    for _, x in ipairs(P.ally_creeps) do if x.target == fa.unit then creeps = creeps + 1 end end
    if on >= 2 or creeps >= 3 or count(P.allies, fa.x, fa.y, near(1600)) >= Picture.group(P) then
      return Core.attack(B, fa.unit)
    end
  end
  -- Clear the wave first: not creeps under a tower or past it.
  local wave = {}
  for _, x in ipairs(P.foe_creeps) do
    if dist(x.x, x.y, B.x, B.y) <= near(1600) and (not tower
      or dist(x.x, x.y, P.home_x, P.home_y) < dist(tower.x, tower.y, P.home_x, P.home_y)
      and dist(x.x, x.y, tower.x, tower.y) > tower.reach) then
      wave[#wave + 1] = x
    end
  end
  local creep = Hero.weakest(B, P, wave)
  if creep then return Core.attack(B, creep.unit) end
  -- The structure that scores best, kept a while.
  local function score(k)
    if k.remembered or dist(B.x, B.y, k.x, k.y) > near(2600) then return nil end
    -- Not yet one another tower guards with nothing to tank it.
    for _, tw in ipairs(P.foe_towers) do
      if tw.unit ~= k.unit and not tw.remembered and dist(tw.x, tw.y, k.x, k.y) <= tw.reach
        and Picture.tanks(P, tw) < 2 then
        return nil
      end
    end
    local base
    if k.heart then base = 1.8
    elseif not k.reach then base = 0
    elseif Push.tier(k) >= 3 then base = 0.5
    else base = 2 end
    return base + 0.35 * (dist(B.x, B.y, k.x, k.y) / near(2000))
      + 0.2 * (dist(k.x, k.y, sx, sy) / near(2500))
  end
  local best, best_score, current, current_score
  for _, k in ipairs(P.foe_structures) do
    local s = score(k)
    if s and (not best or s < best_score) then best, best_score = k, s end
    if s and k.unit == B.plan.push_target then current, current_score = k, s end
  end
  local pick, fresh
  if current and best and (t < B.plan.push_lock or best_score + 0.25 >= current_score) then
    pick, fresh = current, false
  elseif best then
    pick, fresh = best, true
  elseif current then
    pick, fresh = current, false
  end
  if pick then
    -- A tower only while two allied creeps tank it, or in a push window with no enemy hero
    -- by it and its fire on something else (OpenHyperAI hits towers freely and backs off
    -- when shot; with these towers that fed heroes and lost tower fights).
    local tanked = not pick.reach or Picture.tanks(P, pick) >= 2
      or pr.window and count(P.foes, pick.x, pick.y, near(1600)) == 0 and pick.target ~= B.unit
    if tanked then
      B.plan.push_target = pick.unit
      B.plan.push_lock = t + (fresh and 1.2 or 0.6)
      return Core.attack(B, pick.unit)
    end
  end
  sx, sy = Hero.kept_safe(P, sx, sy)
  Core.go(B, sx, sy, true)
end

return Push
