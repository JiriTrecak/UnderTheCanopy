-- Retreat (OpenHyperAI's mode_retreat_generic). Its desire, in its order:
--
-- - Low (under 30%) with two enemy heroes near and just hit by one: certain.
-- - Low on mana near home, not in a team fight: home to refill.
-- - At the fountain short of health or mana: stay.
-- - In the laning phase (or low) with creeps hitting it for more than 15% of its health
--   over three seconds: out of the wave.
-- - "Should run" (above everything for a few seconds): next to the enemy fountain, diving a
--   tower early or past it, chasing a healthy hero deep with no kill in sight early, caught
--   alone by most of the enemy team.
-- - Otherwise 1 - (h + 1 - (1 - h)^4) / 2 of its health and mana with five seconds'
--   regeneration (h = 0.8 health + 0.2 mana), more for each enemy hero beyond its allies
--   near (counting those seen in the last five seconds and a tower that would take half its
--   health), more when the enemy is stronger, less far from home with nobody near, much
--   less in the laning phase while no hero hits it (above 40% health; OpenHyperAI's 25% fed
--   heroes here), and a lot when an enemy tower targets it. Once it wins, it fades over a
--   few seconds.
--
-- Its think walks home (Valve's retreat goes to the fountain); each decision weighs it
-- again, so a hero pushed out of creep aggro is back in lane as soon as it is not wanted.
local Core = require("dotf.bots.core")
local Picture = require("dotf.bots.picture")
local Hero = require("dotf.bots.hero")
local near, far, dist, edge, remap, permille =
  Core.near, Core.far, Core.dist, Core.edge, Core.remap, Core.permille
local count, want = Picture.count, Hero.want

local Retreat = {}

-- Whether the hero stands in its fountain's restoration.
function Retreat.in_fountain(B, P)
  local f = P.S.fountain
  return dist(B.x, B.y, f.x, f.y) <= f.reach - 1
end

-- Enemy heroes seen near a point within the last `secs` seconds (alive as seen).
function Retreat.seen_foes(P, M, x, y, r, secs)
  local n = 0
  for _, w in ipairs(M.watch) do
    if w.hostile and w.died <= w.seen and w.seen + secs >= P.t and dist(w.x, w.y, x, y) <= r then
      n = n + 1
    end
  end
  return n
end

-- OpenHyperAI's RetreatWhenTowerTargetedDesire: an enemy tower close by that targets it, or
-- a chase under it with no kill in five seconds; not in a team fight or a group push.
local function tower_targeted(B, P, towers, team_fight)
  -- OpenHyperAI stops at ten minutes; with one hero to a lane it holds until three stand
  -- together.
  local grouped = count(P.allies, B.x, B.y, near(1600)) >= Picture.group(P)
  if P.t > 600 and grouped or team_fight or B.plan.mode == "push" and grouped then return 0 end
  local tower
  for _, t in ipairs(towers) do
    if dist(t.x, t.y, B.x, B.y) <= near(800) + t.reach - 10 then tower = t; break end
  end
  if not tower then return 0 end
  if Hero.going_on_someone(B) then
    local e = P.rows[B.plan.target]
    if e and e.hero and e.side == "enemy"
      and Hero.dps(B, e) * 5 * 1.2 / math.max(e.health or 1, 1) < 0.88 then
      return 0.9
    end
  end
  if tower.target == B.unit then return 0.9 end
  return 0
end

-- OpenHyperAI's ShouldRun: seconds to run for, or none.
local function should_run(B, P, M, enemies)
  local t = P.t
  local to_enemy_home = dist(B.x, B.y, P.enemy_x, P.enemy_y)
  if to_enemy_home < near(1000) then return 2 end
  if Retreat.in_fountain(B, P) and B.plan.mode ~= "retreat" and B.hp + B.mp < 1.7 then return 3 end
  local target = P.rows[B.plan.target]
  if target and not (target.hero and target.side == "enemy") then target = nil end
  if B.level < 6 and t > 30 and t < 480 and to_enemy_home < far(P, 8111) and target
    and target.hp > 0.35
    and (edge(B, target) > B.reach + near(150) or Hero.blow(B, target) * 2.33 < target.health) then
    return 3
  end
  local fa = P.foe_ancient or {x = P.enemy_x, y = P.enemy_y}
  local tower, d_tower
  for _, tw in ipairs(P.foe_towers) do
    local d = dist(tw.x, tw.y, B.x, B.y)
    if not tw.remembered and d <= near(898) + tw.reach - 10 and (not tower or d < d_tower) then
      tower, d_tower = tw, d
    end
  end
  if tower and B.level < 16 and dist(B.x, B.y, fa.x, fa.y) > near(2100)
    and dist(B.x, B.y, fa.x, fa.y) < dist(tower.x, tower.y, fa.x, fa.y) - near(250) then
    if not target and B.plan.target == nil then return 4 end
    if target and Picture.foes_alive(P) > 2 then
      local helped = false
      for _, a in ipairs(P.allies) do
        if a.unit ~= B.unit and a.target == target.unit and edge(a, target) <= a.reach + near(100) then
          helped = true
        end
      end
      if not helped then return 3 end
    end
  end
  if B.level <= 10 and (enemies > 0 or B.health < 800) then
    local short = near(B.lane == "mid" and 980 or 898)
    local alone = count(P.allies, B.x, B.y, near(1600)) <= 1
    for _, tw in ipairs(P.foe_towers) do
      if not tw.remembered and Picture.tanks(P, tw) < 2 then
        if (B.level <= 5 or t < 300) and dist(tw.x, tw.y, B.x, B.y) <= short + tw.reach - 10 then
          return 2
        end
        if B.level <= 9 and tw.target == B.unit and alone then return 2 end
      end
    end
  end
  -- Alone against most of the enemy team (four of Dota's five; all three here).
  local alone = count(P.allies, B.x, B.y, near(1600)) <= 1
  local mode = B.plan.mode
  if alone and mode ~= "laning" and mode ~= "retreat" and mode ~= "team_roam"
    and (B.level <= 1 or B.level > 5) and Hero.from_home(B, P) > near(1400) then
    local seen = math.max(Retreat.seen_foes(P, M, B.x, B.y, near(1000), 2), enemies)
    local caught = count(P.foes, B.x, B.y, near(700)) >= 2
    if seen >= Picture.most_foes(P) and mode ~= "attack" and not caught then return 4 end
    if B.level >= 9 and B.level <= 17 and seen >= 2 and not caught
      and not Picture.stronger(P, B.x, B.y, near(1600)) then
      return 3
    end
  end
end

function Retreat.desire(B, P, M)
  local t = P.t
  local hp, mp = B.hp, B.mp
  local enemies = count(P.foes, B.x, B.y, near(1600))
  local team_fight = Picture.fighting(P, B.x, B.y, near(1200)) >= 2
  local stronger = Picture.stronger(P, B.x, B.y, near(1600))
  local function wanted(d) return want("retreat", permille(d)) end
  if hp < 0.3 and enemies >= 2 and Hero.hit_by_hero(B, t, 1) then
    return wanted(remap(hp, 0.5, 0, 0.75, 1))
  end
  local from_home = Hero.from_home(B, P)
  if B.max_mana > 0 and mp < 0.4 and from_home <= far(P, 4000) and not team_fight then
    return wanted(remap(hp, 0.9, 0.2, 0.75, 0.9))
  end
  if Retreat.in_fountain(B, P) and (hp <= 0.9 or B.max_mana > 0 and mp <= 0.8) then
    return wanted(remap(hp, 0.9, 0.5, 0.75, 1))
  end
  local laning = Core.laning_phase(t, B.worth)
  if laning or hp < 0.35 then
    local damage = 0
    for _, list in ipairs({P.foe_creeps, P.neutrals}) do
      for _, x in ipairs(list) do
        if x.target == B.unit and dist(x.x, x.y, B.x, B.y) <= near(1200) then
          damage = damage + Core.dps(x, B.row) * 3
        end
      end
    end
    if damage / (B.health + B.regen * 3) > 0.15 then
      return wanted(remap(hp, 0.9, 0.5, 0.75, 0.9))
    end
  end
  if B.plan.run_until > t then return want("retreat", 1100) end
  local secs = should_run(B, P, M, enemies)
  if secs then return want("retreat", 1100, secs) end
  -- Enemy heroes near: those in sight, or more seen within five seconds.
  local unseen = Retreat.seen_foes(P, M, B.x, B.y, near(3200), 5)
  local foes = math.max(enemies, unseen)
  local towers = {}
  for _, tw in ipairs(P.foe_towers) do
    if not tw.remembered and dist(tw.x, tw.y, B.x, B.y) <= near(1200) + tw.reach - 10 then
      towers[#towers + 1] = tw
      local shoots = tw.target == B.unit or Picture.tanks(P, tw) < 2
      if shoots and (tw.dps * 5 - B.regen * 5) / math.max(B.health, 1) >= 0.5 then
        foes = foes + 1
      end
    end
  end
  local allies = count(P.allies, B.x, B.y, near(1600))
  if laning and count(P.foe_creeps, B.x, B.y, near(1200)) <= 1 then
    for _, tw in ipairs(P.ally_towers) do
      if dist(tw.x, tw.y, B.x, B.y) <= tw.reach then allies = allies + 1; break end
    end
  end
  local hp5 = math.min(hp + B.regen * 5 / B.max_hp, 1)
  local mp5 = B.max_mana > 0 and math.min(mp + B.mana_regen * 5 / B.max_mana, 1) or 1
  local health = hp5 * 0.8 + mp5 * 0.2
  local low = 1 - health
  local d = 1 - (health + 1 - low * low * low * low) / 2
  local targeting = #Picture.foes_on(P, B.unit)
  if foes > 0 then
    if foes > allies then
      d = d + (foes - allies) * (0.75 / 4)
      if laning then d = d + targeting * (0.75 / 4) end
    end
    if not stronger and foes >= allies then d = d + 0.25 end
  end
  if from_home > far(P, 4000) and foes == 0 and unseen == 0 and #towers == 0 then d = d - 0.25 end
  if laning and not Hero.hit_by_hero(B, t, 3) and hp > 0.4 and from_home > far(P, 4000)
    and targeting == 0 then
    d = d - 0.75
  end
  d = d + tower_targeted(B, P, towers, team_fight)
  -- Once it won, a retreat fades over a few seconds rather than flipping back the moment
  -- nothing hits it (Valve's frame-by-frame modes do not ping-pong at our pace).
  if B.plan.mode == "retreat" and B.plan.desire > 500 and B.plan.desire <= 1000 and hp5 < 0.7 then
    d = math.max(d, (B.plan.desire - 30) / 1000)
  end
  return wanted(math.min(d, 1))
end

-- Where to walk toward a point without crossing an enemy tower's fire: past the first
-- tower (that no creeps tank) whose reach the straight way crosses, at its side; else the
-- point itself.
function Retreat.around(P, fx, fy, tx, ty)
  local dx, dy = tx - fx, ty - fy
  local len2 = dx * dx + dy * dy
  if len2 < 1 then return tx, ty end
  local len = math.sqrt(len2)
  local first_s, wx, wy
  for _, tw in ipairs(P.foe_towers) do
    if Picture.tanks(P, tw) < 2 then
      local s = ((tw.x - fx) * dx + (tw.y - fy) * dy) / len2
      if s < 0 then s = 0 elseif s > 1 then s = 1 end
      local qx, qy = fx + dx * s, fy + dy * s
      local clear = tw.reach + 2
      if not (dist(qx, qy, tw.x, tw.y) >= clear or s <= 0 and dist(fx, fy, tw.x, tw.y) >= clear) then
        -- Beside the tower on the side the way passes (the hero's side when it runs
        -- straight through), a little past its reach.
        local nx, ny = -dy / len, dx / len
        local side = (qx - tw.x) * nx + (qy - tw.y) * ny
        local sign
        if math.abs(side) > 0.1 then
          sign = side > 0 and 1 or -1
        else
          sign = (fx - tw.x) * nx + (fy - tw.y) * ny >= 0 and 1 or -1
        end
        if not first_s or s < first_s then
          first_s = s
          wx, wy = tw.x + nx * sign * (tw.reach + 3), tw.y + ny * sign * (tw.reach + 3)
        end
      end
    end
  end
  if first_s and dist(fx, fy, wx, wy) > 2 then return wx, wy end
  return tx, ty
end

function Retreat.think(B, P, M, w)
  local t = P.t
  if w.target and B.plan.run_until <= t then B.plan.run_until = t + w.target end
  -- Out of a fight toward the fountain; there it waits.
  if Retreat.in_fountain(B, P) then return Core.stand(B, B.x, B.y) end
  -- Out of an enemy tower's fire first when on its home side (past it, the way home runs
  -- by it anyway).
  local home_side = true
  for _, tw in ipairs(Picture.foe_towers_at(P, B.x, B.y)) do
    if dist(B.x, B.y, P.home_x, P.home_y) >= dist(tw.x, tw.y, P.home_x, P.home_y) then
      home_side = false
    end
  end
  if not Hero.safe(P, B.x, B.y) and home_side then
    local x, y = Hero.out_of_reach(P, B.x, B.y)
    return Core.go(B, x, y, false)
  end
  local heal = P.S.heal
  local x, y = Retreat.around(P, B.x, B.y, heal[1], heal[2])
  Core.go(B, x, y, false)
end

return Retreat
