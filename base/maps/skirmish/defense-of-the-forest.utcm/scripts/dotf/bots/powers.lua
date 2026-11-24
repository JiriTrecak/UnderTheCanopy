-- What a bot's hero does with its abilities and items before its mode moves it: learning
-- and casting as the engine's computers decide (Unit.GetNextLearn, Unit.FindCast, with the
-- hero bots' restraint, D219; item uses among the casts), taking a camp's reward lying
-- near, and sending the courier off with the stash. Each takes the hero's step for this
-- decision.
local Core = require("dotf.bots.core")
local Picture = require("dotf.bots.picture")
local Items = require("dotf.bots.items")
local dist = Core.dist

local Powers = {}

-- Learns what a computer learns next (breadth first, an ultimate as soon as it may).
local function learn(B)
  local binding = B.unit:GetNextLearn()
  if not binding then return false end
  B.unit:IssueLearn(binding)
  return true
end

-- Casts what a computer casts now (its abilities' and items' declared AI), as a hero bot
-- plays it: enemy heroes above creeps, ultimates for heroes, little mana on creeps, and
-- while retreating only at a hero chasing it.
local function cast(B, P)
  local c = B.unit:FindCast({heroPlay = true, retreating = B.plan.mode == "retreat" and B.plan.desire > 500})
  if not c then return false end
  if c.target then B.unit:IssueCast(c.binding, c.target) else B.unit:IssueCast(c.binding, c.x, c.y) end
  B.plan.okind, B.plan.cast_at = "Cast", P.t
  return true
end

-- Takes the most valuable item lying within six cells while a slot is free and no hostile
-- is near.
local function pickup(B, P)
  if #B.items >= P.config.slots or B.row.order == "Pickup" then return false end
  for _, list in ipairs({P.foes, P.foe_creeps, P.neutrals}) do
    if Picture.count(list, B.x, B.y, 9) > 0 then return false end
  end
  local best, best_value, best_d
  for _, it in ipairs(P.loot) do
    local d = dist(it.x, it.y, B.x, B.y)
    if d <= 6 then
      local v = Items.listed(it.definition)
      if not best or v > best_value or v == best_value and d < best_d then
        best, best_value, best_d = it, v, d
      end
    end
  end
  if not best then return false end
  B.unit:IssuePickup(best.unit)
  B.plan.okind, B.plan.otarget = "Pickup", best.unit
  return true
end

-- Before the hero's mode: learning, casting, a reward to take. True when
-- the hero acted.
function Powers.act(B, P)
  return learn(B) or cast(B, P) or pickup(B, P)
end

-- Sends an idle courier off with what waits in the stash (D214).
function Powers.courier(player, P)
  local courier = P.config.courier
  if #player:GetStash() == 0 then return end
  for _, c in ipairs(player:FindUnits({definitions = {courier.definition}, limit = 1})) do
    local row = P.rows[c]
    if row and not row.order and c:GetCooldown(courier.binding) == 0 then
      c:IssueCast(courier.binding)
    end
  end
end

return Powers
