-- Farm (OpenHyperAI's mode_farm_generic with aba_site): after the laning phase, while the
-- hero is poor for its level ("time to farm") and the game not late. Never with an enemy
-- hero at the base, near it when the enemy is stronger or engaging it, beside an ally's
-- fight it could join, with the whole team together (it groups instead), or with a last
-- enemy hero alive. Its desire rises with health, capped from 0.3 at ten minutes to 0.6 at
-- twenty:
--
-- - An enemy wave within reach: farm it (a creep one blow kills, else the one it was
--   hitting, else the weakest), out of tower fire.
-- - No wave near: the nearest lane front with no enemy hero by it (OpenHyperAI sets this
--   place and never walks there; here it walks).
-- - A camp: the nearest it can beat (camps on the enemy's side count half again as far),
--   that no ally is nearer or at; found empty, it is left until the next minute (camps come
--   back each minute, as Dota's).
local Core = require("dotf.bots.core")
local Picture = require("dotf.bots.picture")
local Hero = require("dotf.bots.hero")
local Push = require("dotf.bots.push")
local near, far, dist, remap, permille = Core.near, Core.far, Core.dist, Core.remap, Core.permille
local count, want = Picture.count, Hero.want

local Farm = {}

-- OpenHyperAI's IsTimeToFarm for a core: poor for its level.
local function time_to_farm(B)
  local lv, nw = B.level, B.worth
  return lv < 10 and nw < 5000 or lv < 15 and nw < 10000 or lv < 20 and nw < 16000
    or lv < 25 and nw < 21000
end

local function cleared(M, id)
  for _, c in ipairs(M.cleared) do
    if c.camp == id then return true end
  end
  return false
end

-- The camp it would farm: the nearest (the enemy's side half again as far) it can beat,
-- with no ally nearer it or at it, not found empty this minute.
local function camp(B, P, M)
  local mine = Core.power(B.row)
  local best, best_d
  for i, site in ipairs(P.config.camps) do
    local strength = P.config.camp_strength[i]
    if not cleared(M, site.id) and strength and mine >= strength * 1.3 and B.hp > 0.6 then
      local d = dist(B.x, B.y, site.x, site.y)
      local taken = false
      for _, a in ipairs(P.allies) do
        local da = dist(a.x, a.y, site.x, site.y)
        if a.unit ~= B.unit and (da <= near(800) or da + 4 < d and da <= far(P, 2000)) then
          taken = true
        end
      end
      if not taken then
        if dist(site.x, site.y, P.home_x, P.home_y) > dist(site.x, site.y, P.enemy_x, P.enemy_y) then
          d = d * 1.5
        end
        if d <= far(P, 15000) and (not best or d < best_d) then best, best_d = i, d end
      end
    end
  end
  return best
end

-- What farm goes for: a wave, a lane front, or a camp (by its index).
local WAVE, FRONT = "wave", "front"

function Farm.desire(B, P, M)
  local t = P.t
  if Core.laning_phase(t, B.worth) or t < 50 then return nil end
  if Picture.foes_alive(P) <= 1 and P.foes_known >= 2 and #P.allies >= 2 then return nil end
  -- A push window, or a lead late: the side pushes instead.
  local pr = Push.pressure(P, M)
  if pr.window or pr.lead >= 2 and Core.late(t) then return nil end
  local anc = P.ancient or {x = P.home_x, y = P.home_y}
  if count(P.foes, anc.x, anc.y, far(P, 3000)) > 0 then return nil end
  if count(P.foes, B.x, B.y, near(1600)) > 0
    and (not Picture.stronger(P, B.x, B.y, near(1600)) or #Picture.foes_on(P, B.unit) > 0) then
    return nil
  end
  -- An ally's fight near: join it rather than farm.
  for _, a in ipairs(Picture.near(P.allies, B.x, B.y, near(1600))) do
    if a.unit ~= B.unit and Picture.on_foe_hero(P, a)
      and Picture.fighting(P, a.x, a.y, near(1200)) + 1 >= count(P.foes, a.x, a.y, near(1200)) then
      return nil
    end
  end
  local fight = Picture.fight_location(P)
  if fight and dist(fight[1], fight[2], B.x, B.y) <= near(2500) and B.level >= 18 then return nil end
  -- The team together (a group: three-fifths of the side) late, or mid's: no farming.
  local group = Picture.group(P)
  for _, a in ipairs(P.allies) do
    if count(P.allies, a.x, a.y, near(1600)) >= group then
      if Core.late(t) or B.pos == 2 or B.worth >= Core.RULES.rich then return nil end
      break
    end
  end
  local cap = remap(t, 600, 1200, 0.3, 0.6)
  if B.core and time_to_farm(B) and B.plan.mode ~= "defend" and not Core.late(t)
    and (t > 480 or B.level >= 8) then
    if dist(B.x, B.y, P.enemy_x, P.enemy_y) > far(P, 4000) then
      local sx, sy, n = 0, 0, 0
      for _, x in ipairs(P.foe_creeps) do
        if x.lane and dist(x.x, x.y, B.x, B.y) <= near(1600) then sx, sy, n = sx + x.x, sy + x.y, n + 1 end
      end
      if n > 0 then
        local d = math.min(remap(B.hp, 0.2, 0.4, 0.7, 0.75), cap)
        return want("farm", permille(d), WAVE, sx / n, sy / n)
      end
    end
    -- OpenHyperAI walks to a free lane front until 25 minutes (17 at our length).
    if t < Core.RULES.front_until then
      local fx, fy, fd
      for _, l in ipairs(P.lane_names) do
        local x, y = Picture.front_at(P, l)
        if x and count(P.foes, x, y, near(1400)) == 0 then
          local d = dist(x, y, B.x, B.y)
          if not fd or d < fd then fx, fy, fd = x, y, d end
        end
      end
      if fx then
        local d = math.min(remap(B.hp, 0.2, 0.35, 0.7, 0.75), cap)
        return want("farm", permille(d), FRONT, fx, fy)
      end
    end
    local i = camp(B, P, M)
    if i then
      if B.health <= 200 then return want("farm", 100, i) end
      return want("farm", permille(math.min(remap(B.hp, 0.2, 0.4, 0.7, 0.9), cap)), i)
    end
  end
  if Core.late(t) or B.level >= 18 then
    local i = camp(B, P, M)
    if i then return want("farm", permille(math.min(0.25, cap)), i) end
  end
end

function Farm.think(B, P, M, w)
  local t = P.t
  -- A tower hitting it: well away from it.
  for _, tw in ipairs(P.foe_towers) do
    if not tw.remembered and dist(tw.x, tw.y, B.x, B.y) <= near(1600)
      and (tw.target == B.unit
        or Hero.hit_by_tower(B, t, 5) and dist(tw.x, tw.y, B.x, B.y) <= tw.reach + 2) then
      local x, y = Core.offset(tw.x, tw.y, P.home_x, P.home_y, tw.reach + 4)
      return Core.go(B, x, y, false)
    end
  end
  if w.target == WAVE or w.target == FRONT then
    local wave = {}
    for _, x in ipairs(P.foe_creeps) do
      if x.lane and dist(x.x, x.y, B.x, B.y) <= near(900) + B.reach and Hero.stands_safe(P, x) then
        wave[#wave + 1] = x
      end
    end
    local creep = Hero.weakest(B, P, wave)
    if creep then return Core.attack(B, creep.unit) end
    if w.x then
      local x, y = Hero.kept_safe(P, w.x, w.y)
      Core.go(B, x, y, false)
    end
    return
  end
  local site = P.config.camps[w.target]
  if not site then return end
  local weakest
  for _, x in ipairs(P.neutrals) do
    if dist(x.x, x.y, site.x, site.y) <= site.radius + 8 and (not weakest or x.health < weakest.health) then
      weakest = x
    end
  end
  if weakest then return Core.attack(B, weakest.unit) end
  if dist(B.x, B.y, site.x, site.y) <= near(600) then
    -- Empty: until the next minute.
    table.insert(M.cleared, {camp = site.id, expires = (t // 60 + 1) * 60})
    return
  end
  Core.go(B, site.x, site.y, false)
end

return Farm
