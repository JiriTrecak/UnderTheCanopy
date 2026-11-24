-- Attack (OpenHyperAI's mode_attack_generic): for each enemy hero within six seconds'
-- walk, what its allies there deal it in three seconds against its health, what the
-- enemies near deal this hero (towers too) against its own. It is wanted (900) when its
-- side is stronger and deals a fifth of the target's health, or holds the numbers there and
-- deals three tenths, either way surviving the enemy's three seconds with room to spare;
-- most (1000) when a team fight is on within ten seconds. In the laning phase it harasses
-- an enemy hero within reach while nothing hits it and its side holds the numbers, and
-- stops when creeps would take a quarter of its health. An ally's fight within reach (a
-- support's, or anyone's after the laning phase) calls it too. Its think steps out of a
-- tower's fire and picks the target worth most: within reach, hurt, hit by allies, with the
-- numbers on its side.
local Core = require("dotf.bots.core")
local Picture = require("dotf.bots.picture")
local Hero = require("dotf.bots.hero")
local near, far, dist, edge, remap, permille =
  Core.near, Core.far, Core.dist, Core.edge, Core.remap, Core.permille
local count, want = Picture.count, Hero.want

local Attack = {}

-- Seconds a fighter walks to a fight.
local REACH_SECS = 6

local function travel(h, to)
  return math.max(edge(h, to) - (h.reach or 0), 0) / math.max(h.speed or 5, 0.5)
end

-- What a hero deals a target in three seconds: its weapon, with its ready spells counted
-- as in its strength.
local function three_seconds(h, target)
  return Core.dps(h, target) * 3 * math.max(h.might / math.max(h.power, 1e-6), 1)
end

-- OpenHyperAI's target score: within reach, hurt, hit by allies attacking it, the numbers
-- near; half near an enemy tower before the late game.
function Attack.score(B, P, e)
  local d = math.max(dist(B.x, B.y, e.x, e.y), 0.5)
  local allied = 0
  for _, a in ipairs(P.allies) do
    if (a.unit == B.unit or a.target == e.unit) and dist(a.x, a.y, e.x, e.y) <= near(1200) then
      allied = allied + Core.dps(a, e) * 5
    end
  end
  local numbers = count(P.allies, B.x, B.y, near(900)) - count(P.foes, B.x, B.y, near(900))
  local x = remap(numbers, -4, 4, 0, 1.6)
  -- e^x - 1, by its series.
  local grow = x + x * x / 2 + x * x * x / 6 + x * x * x * x / 24
  local tower = 1
  if not Core.late(P.t) then
    for _, t in ipairs(P.foe_towers) do
      if dist(t.x, t.y, e.x, e.y) <= near(800) + t.reach - 10 then tower = 0.5; break end
    end
  end
  return math.min(math.max(B.reach, 1) / d, 1) * (1.05 - e.hp) * allied * (grow + 0.05) * tower
end

function Attack.desire(B, P)
  local t = P.t
  local laning = Core.laning_phase(t, B.worth)
  if laning then
    local creeps = -B.regen * 5
    for _, x in ipairs(P.foe_creeps) do
      if x.target == B.unit and dist(x.x, x.y, B.x, B.y) <= near(600) then
        creeps = creeps + Core.dps(x, B.row) * 5
      end
    end
    if creeps >= 0.25 * B.health then return want("attack", 0) end
  end
  local fight = Picture.fight_location(P)
  -- What the enemy near deals this hero in three seconds, towers included (once).
  local theirs
  local function incoming()
    if theirs then return theirs end
    theirs = 0
    for _, x in ipairs(P.foes) do
      if x.hp >= 0.25 and travel(x, B.row) <= REACH_SECS then
        theirs = theirs + three_seconds(x, B.row)
      end
    end
    for _, tw in ipairs(P.foe_towers) do
      if not tw.remembered and dist(tw.x, tw.y, B.x, B.y) <= near(1200) + tw.reach - 10
        and (tw.target == B.unit or Picture.tanks(P, tw) < 2) then
        theirs = theirs + tw.dps * 3
      end
    end
    return theirs
  end
  local best_d, best_score, best
  local function consider(d, score, e)
    if not best or d > best_d or d == best_d and score > best_score then
      best_d, best_score, best = d, score, e
    end
  end
  for _, e in ipairs(P.foes) do
    local d = dist(B.x, B.y, e.x, e.y)
    local t_me = travel(B.row, e)
    local reachable
    if laning then reachable = d <= near(1600) else reachable = t_me <= REACH_SECS end
    if reachable then
      local e_health = e.health or 0
      -- Never after a hero under its tower that no creeps tank, unless the kill is certain
      -- or three push together late (OpenHyperAI leaves this to its retreat's tower rules,
      -- which come too late in a three-a-side lane).
      local certain = e_health <= Hero.blow(B, e) * 2 and edge(B, e) <= B.reach + 1
      local guarded = not Hero.stands_safe(P, e)
      local group = Core.late(t) and count(P.allies, B.x, B.y, near(1600)) >= Picture.group(P)
      if not guarded or certain or group then
        local ours = -(e.healthRegen or 0) * 3
        for _, a in ipairs(P.allies) do
          if travel(a, e) <= REACH_SECS
            and (a.unit == B.unit or a.target == e.unit or edge(a, e) <= a.reach + near(200)) then
            ours = ours + three_seconds(a, e)
          end
        end
        for _, tw in ipairs(P.ally_towers) do
          if dist(tw.x, tw.y, e.x, e.y) <= tw.reach then ours = ours + tw.dps * 3 end
        end
        local numbers = count(P.allies, e.x, e.y, near(1200)) >= count(P.foes, e.x, e.y, near(1200))
        if laning and not Hero.hit_by_hero(B, t, 3) and not Hero.hit_by_creep(B, t, 2) and numbers
          and not Hero.retreating(B) and edge(B, e) <= B.reach and Hero.stands_safe(P, e) then
          consider(900, Attack.score(B, P, e), e)
        else
          local theirs = incoming()
          local lives = B.health > 1.15 * theirs
          -- And it kills clearly faster than it dies (three a side trade evenly otherwise;
          -- OpenHyperAI's thresholds alone take every even fight).
          local faster = e_health * theirs * 1.3 < B.health * math.max(ours, 1)
          local b1 = Picture.stronger(P, B.x, B.y, near(1600)) and ours >= 0.2 * e_health
            and lives and faster
          local b2 = numbers and ours >= 0.3 * e_health and lives and faster
          -- A team fight calls it while it would live through it or the numbers hold there.
          local b3 = (lives or numbers) and fight
            and math.max(dist(fight[1], fight[2], B.x, B.y) - B.reach, 0) / math.max(B.speed, 0.5) <= 10
          if b1 or b2 or b3 then
            local desire = 500
            if d <= near(2000) or t_me <= 10 then
              local towered = false
              for _, tw in ipairs(P.foe_towers) do
                if tw.target == B.unit then towered = true end
              end
              if laning and B.plan.mode == "attack" and (Hero.hit_by_tower(B, t, 2) or towered) then
                desire = 100
              elseif b3 then
                desire = 1000
              else
                desire = 900
              end
            end
            consider(desire, Attack.score(B, P, e), e)
          end
        end
      end
    end
  end
  if best then return want("attack", best_d, best.unit) end
  -- An ally's fight: an ally within reach engages an enemy hero near it.
  if B.support or not laning then
    for _, a in ipairs(P.allies) do
      if a.unit ~= B.unit and dist(a.x, a.y, B.x, B.y) <= far(P, 4000) then
        local e = a.target and P.rows[a.target]
        if e and e.hero and e.side == "enemy" and dist(e.x, e.y, a.x, a.y) <= near(1600) then
          -- Half the side at most comes (never fewer than two): the nearest.
          local mine = dist(B.x, B.y, a.x, a.y)
          local nearer = 0
          for _, x in ipairs(P.allies) do
            if x.unit ~= B.unit and x.unit ~= a.unit and dist(x.x, x.y, a.x, a.y) < mine then
              nearer = nearer + 1
            end
          end
          if nearer < math.max(P.team // 2, 2) then
            local even = count(P.allies, e.x, e.y, near(1600)) >= count(P.foes, e.x, e.y, near(1600))
            if even or Picture.stronger(P, a.x, a.y, near(1200)) then
              return want("attack", permille(0.9), e.unit, a.x, a.y)
            end
          end
        end
      end
    end
  end
end

function Attack.think(B, P, M, w)
  -- A tower shooting it outside a team fight: away from it when it hurts.
  if Picture.fighting(P, B.x, B.y, near(1600)) < 2 then
    for _, tw in ipairs(P.foe_towers) do
      if tw.target == B.unit then
        local incoming = tw.dps * 3
        for _, e in ipairs(Picture.foes_on(P, B.unit)) do incoming = incoming + Core.dps(e, B.row) * 3 end
        for _, x in ipairs(P.foe_creeps) do
          if x.target == B.unit then incoming = incoming + Core.dps(x, B.row) * 3 end
        end
        if incoming / (B.health + B.regen * 3) >= 0.2 then
          local ux, uy = Core.toward(tw.x, tw.y, B.x, B.y)
          local away = tw.reach + near(800) * 0.5
          return Core.go(B, tw.x + ux * away, tw.y + uy * away, false)
        end
        break
      end
    end
  end
  -- The best target near; else the wanted one (an ally's fight: walk there first).
  local target, best
  for _, e in ipairs(Picture.near(P.foes, B.x, B.y, near(1200))) do
    local s = Attack.score(B, P, e)
    if not target or s > best then target, best = e.unit, s end
  end
  target = target or w.target
  if w.x and target == w.target then
    local e = P.rows[w.target]
    if not e or dist(e.x, e.y, B.x, B.y) > near(1600) then
      return Core.go(B, w.x, w.y, true)
    end
  end
  if target then Core.attack(B, target) end
end

return Attack
