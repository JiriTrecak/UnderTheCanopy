-- Team roam (OpenHyperAI's mode_team_roam_generic), its generic parts:
--
-- - Help: the nearest allied hero within reach is being hit by an enemy hero (it engages the
--   ally, or the ally lost health to a hero within two and a half seconds) and the numbers
--   there hold: come and hit that enemy, the healthier the more wanted. A core in the
--   laning phase helps only an ally close by.
-- - Last hit: an enemy creep in reach that its next blow kills (what the units engaging it
--   deal before the blow lands counted), not under an enemy tower, where its side holds the
--   numbers, outside a team fight: wanted above every other mode (1500), capped below an
--   attack while laning or pushing (720), as OpenHyperAI caps it.
-- - Creeps at a structure: an enemy creep hitting an allied structure near (the one doing
--   most damage to it first, a siege engine), wanted below a last hit.
-- - Towers: away from home while farming, pushing or defending, its side holding the
--   numbers, an enemy structure in reach that its creeps tank (a tower not shooting it):
--   hit it, the healthier the more wanted.
local Core = require("dotf.bots.core")
local Picture = require("dotf.bots.picture")
local Hero = require("dotf.bots.hero")
local near, far, dist, edge, remap, permille =
  Core.near, Core.far, Core.dist, Core.edge, Core.remap, Core.permille
local count, want = Picture.count, Hero.want

local TeamRoam = {}

-- The desire to clear enemy creeps at an allied structure.
local SHELLING = 700

-- The last hit worth more than any mode.
local function last_hit(B, P)
  if not Hero.suited(B, P) or #Picture.foe_towers_at(P, B.x, B.y) > 0 then return nil end
  local best, best_d
  for _, x in ipairs(P.foe_creeps) do
    local d = dist(x.x, x.y, B.x, B.y)
    if x.lane and d <= near(1200) and edge(B, x) <= B.reach + near(300) and (not best or d < best_d) then
      local guarded = false
      for _, t in ipairs(P.foe_towers) do
        if not t.remembered and dist(t.x, t.y, x.x, x.y) <= t.reach and Picture.tanks(P, t) < 2 then
          guarded = true
        end
      end
      if not guarded
        and count(P.allies, x.x, x.y, near(1000)) >= count(P.foes, x.x, x.y, near(1000))
        and Hero.will_kill(P, x, Hero.blow(B, x) - 1, Hero.delay(B, x), B.unit) then
        best, best_d = x, d
      end
    end
  end
  return best
end

function TeamRoam.desire(B, P, M)
  local t = P.t
  local laning = Core.laning_phase(t, B.worth)
  local function cap(d)
    if (laning or B.plan.mode == "push") and d > 900 then return 720 end
    return d
  end
  -- Help the nearest ally an enemy hero is hitting.
  local busy = Hero.going_on_someone(B) or Hero.retreating(B) and B.plan.desire > 800
  local ally, ally_d
  for _, a in ipairs(P.allies) do
    local d = dist(a.x, a.y, B.x, B.y)
    if a.unit ~= B.unit and d <= near(3500) and (not ally or d < ally_d) then ally, ally_d = a, d end
  end
  if ally and not busy and ally.hp > 0.2 and B.hp >= 0.3 and (not laning or ally_d <= near(1600)) then
    local near_ally = count(P.allies, ally.x, ally.y, near(1200))
    local foes_there = Picture.near(P.foes, ally.x, ally.y, near(1600))
    local w = M.watch_of[ally.name]
    local hit = w and w.by_hero > 0 and w.by_hero + 2.5 >= t
    if near_ally + 1 >= #foes_there then
      local enemy
      for _, e in ipairs(foes_there) do
        if (e.target == ally.unit or hit and edge(e, ally) <= e.reach + 2) and Hero.stands_safe(P, e)
          and (not enemy or e.health < enemy.health) then
          enemy = e
        end
      end
      if enemy then
        return want("team_roam", cap(permille(remap(B.hp, 0, 0.5, 0, 0.98))), enemy.unit)
      end
    end
  end
  -- The last hit.
  if Hero.retreating(B) or Picture.fighting(P, B.x, B.y, near(1200)) >= 2 then return nil end
  local creep = last_hit(B, P)
  if creep then return want("team_roam", cap(1500), creep.unit) end
  -- Enemy creeps shelling an allied structure (a siege engine first): kill them, as Dota's
  -- bots clear the creeps at their towers.
  if B.hp > 0.4 then
    local mine = {}
    for _, k in ipairs(P.ally_structures) do mine[k.unit] = k end
    local best, best_hits
    for _, x in ipairs(P.foe_creeps) do
      local on = x.target and mine[x.target]
      if on and dist(x.x, x.y, B.x, B.y) <= near(1600) and Hero.stands_safe(P, x)
        and count(P.foes, x.x, x.y, near(1200)) <= count(P.allies, x.x, x.y, near(1200)) then
        local hits = Core.dps(x, on)
        if not best or hits > best_hits then best, best_hits = x, hits end
      end
    end
    if best then return want("team_roam", SHELLING, best.unit) end
  end
  -- OpenHyperAI's ShouldAttackTowerCreep: away from home in a mode that may (farming,
  -- pushing, defending), its side holding the numbers, an enemy structure in reach that its
  -- creeps tank: hit it.
  local mode = B.plan.mode
  local may = mode == "farm" or mode == "push" or mode == "defend" or mode == "rune"
    or mode == "ward" or mode == "roam" or mode == "team_roam"
  if may and B.level > 2 and B.hp > 0.38 and not Hero.hit_by_hero(B, t, 2)
    and Hero.from_home(B, P) > far(P, 4600)
    and count(P.allies, B.x, B.y, near(2200)) >= count(P.foes, B.x, B.y, near(2000)) then
    local range = math.min(B.reach + near(150), near(1250))
    local best
    for _, k in ipairs(P.foe_structures) do
      if not k.remembered and edge(B, k) <= range and (not best or k.health < best.health) then
        local tanked = false
        for _, x in ipairs(P.ally_creeps) do
          if x.lane and dist(x.x, x.y, k.x, k.y) <= near(800) then tanked = true; break end
        end
        local ok = tanked and (not k.reach or k.target ~= B.unit and Picture.tanks(P, k) >= 2)
        if ok then
          for _, tw in ipairs(P.foe_towers) do
            if tw.unit ~= k.unit and not tw.remembered and dist(tw.x, tw.y, B.x, B.y) <= tw.reach
              and Picture.tanks(P, tw) < 2 then
              ok = false
            end
          end
        end
        if ok then best = k end
      end
    end
    if best then
      return want("team_roam", cap(permille(remap(B.hp, 0, 0.4, 0, 0.9))), best.unit)
    end
  end
end

function TeamRoam.think(B, P, M, w)
  Core.attack(B, w.target)
end

return TeamRoam
