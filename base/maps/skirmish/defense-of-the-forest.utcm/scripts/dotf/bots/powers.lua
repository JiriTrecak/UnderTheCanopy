-- What a bot's hero does with its abilities and items before its mode moves it: learning
-- (breadth first, an ultimate as soon as it may), casting what the abilities' declared AI
-- scores best (Unit.FindCasts) with the hero bots' restraint (D219), using a carried
-- healing or fighting item, taking a camp's reward lying near, and sending the courier off
-- with the stash. Each takes the hero's step for this decision.
local Core = require("dotf.bots.core")
local Picture = require("dotf.bots.picture")
local Items = require("dotf.bots.items")
local dist = Core.dist

local Powers = {}

-- What happens to an enemy hero counts three times in a cast's worth.
local HERO_WEIGHT = 3
-- A spell of its own that reaches no enemy hero (farming creeps) is cast only while this
-- share of the mana pool stays after it (OpenHyperAI's IsAllowedToSpam).
local SPAM_MANA = 0.39

-- Learns through the ordinary command: breadth first (an ability not yet known, the one
-- unlocked latest first, so an ultimate comes as soon as it may), then the order the hero
-- lists its abilities in; a learn-only binding (the attribute bonus) only when nothing else
-- can be learned.
local function learn(B, config)
  if B.unit:GetSkillPoints() <= 0 then return false end
  local best, best_key
  for i, a in ipairs(B.unit:GetAbilities()) do
    if a.next and a.next <= B.level then
      local key = {config.learn_last[a.binding] and 1 or 0, a.rank == 0 and 0 or 1, -a.next, a.rank, i}
      local better = not best
      if best then
        for k = 1, #key do
          if key[k] ~= best_key[k] then better = key[k] < best_key[k]; break end
        end
      end
      if better then best, best_key = a, key end
    end
  end
  if not best then return false end
  B.unit:IssueLearn(best.binding)
  return true
end

-- Casts the first useful one: the latest unlocked first (a cheaper spell cast first would
-- spend the mana the strongest one needs), keeping an ultimate's cost while it waits for
-- mana; a retreating hero casts at enemies only to stop a chaser right on it; an ultimate
-- only on heroes; a spell on creeps only while mana lasts.
local function cast(B, P)
  local casts = B.unit:FindCasts({heroWeight = HERO_WEIGHT})
  if #casts == 0 then return false end
  for i, c in ipairs(casts) do
    c.index = i
    if c.cooldown > 5 then B.long_cooldown = true end
  end
  table.sort(casts, function(a, b)
    if a.unlock ~= b.unlock then return a.unlock > b.unlock end
    return a.index < b.index
  end)
  local ultimate = math.max(casts[1].unlock, 2)
  local retreating = B.plan.mode == "retreat" and B.plan.desire > 500
  local chased = Picture.count(P.foes, B.x, B.y, 4) > 0
  local reserve = 0
  for _, c in ipairs(casts) do
    local own = c.item == nil
    if c.cooldown == 0 and B.mana < c.cost and c.unlock >= ultimate then
      reserve = math.max(reserve, c.cost)
    end
    local usable = c.ready and c.score > 0 and B.mana >= c.cost + reserve
      and not (retreating and not chased and c.preference == "Enemy" and c.intent ~= "Escape")
    if usable and own and c.unlock >= ultimate and c.preference == "Enemy" and not c.raised
      and not c.intent and c.heroScore <= 0 then
      usable = false
    end
    if usable and own and c.cost > 0 and c.preference == "Enemy" and not c.raised
      and c.heroScore <= 0
      and ((B.mana - c.cost) < B.max_mana * SPAM_MANA or retreating) then
      usable = false
    end
    if usable then
      local target = c.target
      if c.item then
        if target then B.unit:IssueUseItem(c.item, target) else B.unit:IssueUseItem(c.item, c.x, c.y) end
      elseif target then
        B.unit:IssueCast(c.binding, target)
      else
        B.unit:IssueCast(c.binding, c.x, c.y)
      end
      B.plan.okind, B.plan.cast_at = "Cast", P.t
      return true
    end
  end
  return false
end

-- Uses a carried item whose use is worth it now: a heal or mana for what is missing, a
-- refresh with abilities cooling down long, a fighting use with an enemy near.
local function use(B, P)
  local missing = B.max_hp - B.health
  for _, id in ipairs(B.items) do
    local i = Items.info(id)
    local a = i.active
    local heal = a and a.heal > 0 and a.heal or i.kind == "Consumable" and (i.heal or 0) or 0
    local worth
    if heal > 0 and missing >= math.min(heal * 0.65, B.max_hp * 0.35) then
      worth = true
    elseif a and a.mana > 0 and B.max_mana - B.mana >= a.mana * 0.65 then
      worth = true
    elseif a and a.healMaxPermille > 0 and missing >= B.max_hp * 0.3 then
      worth = true
    elseif a and (a.reduceCooldown or a.damage > 0 or a.status) then
      local radius = a.radius > 0 and a.radius or 4
      local near = Picture.count(P.foes, B.x, B.y, radius) + Picture.count(P.foe_creeps, B.x, B.y, radius)
        + Picture.count(P.neutrals, B.x, B.y, radius) > 0
      if a.reduceCooldown then
        worth = near and B.long_cooldown
      else
        worth = near
      end
    end
    if worth and B.unit:GetItemCooldown(id) == 0 then
      B.unit:IssueUseItem(id)
      return true
    end
  end
  return false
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

-- Before the hero's mode: learning, casting, an item's use, a reward to take. True when
-- the hero acted.
function Powers.act(B, P)
  return learn(B, P.config) or cast(B, P) or use(B, P) or pickup(B, P)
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
