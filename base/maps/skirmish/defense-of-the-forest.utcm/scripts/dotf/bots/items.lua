-- Items (the generic rules of OpenHyperAI's item_purchase_generic, with this map's shops):
-- equipment that suits the hero (damage and attack for fighters, mana and cooldowns for
-- casters) from a shop in reach, or from a home shop with a stash wherever it stands, the
-- courier carrying it; with no slot free it sells its weakest item at a shop in reach for
-- one worth twice as much. Consumables as OpenHyperAI buys them: a healing one in the
-- laning phase when low far from home with none carried; a teleport kept at hand from the
-- second minute; the support's ward when it carries none and has room. A core values
-- travel (equipment that teleports) double past the early game. Walking to a shop is a mode
-- of its own, wanted little and only with no enemy near.
local Core = require("dotf.bots.core")
local Picture = require("dotf.bots.picture")
local Hero = require("dotf.bots.hero")
local near, far, dist = Core.near, Core.far, Core.dist
local want = Hero.want

local Items = {}

-- A hero with a free slot and the price walks to a shop this near (cells).
local SHOP_REACH = 36
-- How often a hero weighs the shops (seconds): a shop's wares are many.
local SHOPPING = 3

-- What an item is, asked once a run.
local info_of = {}
function Items.info(id)
  local i = info_of[id]
  if not i then
    i = Item.GetInfo(id)
    info_of[id] = i
  end
  return i
end

local function price_total(price)
  local n = 0
  for _, c in ipairs(price or {}) do n = n + c.amount end
  return n
end

-- The listed price of an item, in its total goods.
function Items.listed(id) return price_total(Items.info(id).price) end

-- An item's worth as the skirmish AI weighs it: its tier, or its plain stats.
local function item_value(i)
  if i.tier and i.tier > 0 then return i.tier * 250 end
  if i.kind == "Equipment" then return i.damage * 8 + i.armour * 20 + i.maxHealth end
  if i.kind == "Consumable" then return (i.heal or 0) * 0.5 end
  return 0
end

-- How well an item suits a hero: its stats weighed for a fighter (damage, attack speed,
-- life steal, attack range) or a caster (mana, its regeneration, cooldowns, spell life
-- steal), as a factor of about 0.6 to 1.5; 1 for an item without stats.
local function fit(i, caster)
  if i.kind ~= "Equipment" then return 1 end
  local m = i.modifiers or {}
  local function n(v) return v and math.max(v, 0) or 0 end
  local fighter = i.damage * 8 + n(m.damage) * 8 + n(m.attackSpeedPermille) * 0.5
    + n(m.damagePermille) * 0.5 + n(m.lifestealPermille) * 0.5 + n(m.attackRange) * 20
  local spells = n(m.maxMana) * 0.5 + n(m.manaRegenPerSecond) * 40 + n(m.cooldownReductionPermille)
    + n(m.spellLifestealPermille) * 0.5 + n(m.castRange) * 10
  local both = i.maxHealth + n(m.maxHp) + (i.armour + n(m.armor)) * 20
    + n(m.healthRegenPerSecond) * 30 + n(m.moveSpeedPermille)
  local a, c = 1.5, 0.5
  if caster then a, c = 0.5, 1.5 end
  return (both + fighter * a + spells * c + 1) / (both + fighter + spells + 1)
end

-- What equipment is worth to a hero: its stats' value, or (for worth beyond flat stats)
-- half its price, whichever is more, times how well it suits the hero.
local function item_worth(id, caster)
  local i = Items.info(id)
  if i.kind ~= "Equipment" then return item_value(i) end
  return math.max(item_value(i), Items.listed(id) * 0.5) * fit(i, caster)
end

local function count_of(list, id)
  local n = 0
  for _, x in ipairs(list) do if x == id then n = n + 1 end end
  return n
end

-- What an item is worth to a hero holding `held`: its own worth, less for a second of one
-- already held, more for a part of a recipe (D198), the more of it the hero holds.
local function wanted(held, id, value)
  local out = value(id)
  if count_of(held, id) > 0 then out = out * 0.3 end
  for _, result in ipairs(Items.info(id).usedIn) do
    local parts = Items.info(result).parts or {}
    -- Only a copy the recipe still lacks brings it closer.
    if count_of(parts, id) > count_of(held, id) then
      local free = {}
      for i, h in ipairs(held) do free[i] = h end
      local have = 0
      for _, p in ipairs(parts) do
        for i, h in ipairs(free) do
          if h == p then free[i] = false; have = have + 1; break end
        end
      end
      local again = count_of(held, result) > 0 and 0.3 or 1
      out = math.max(out, value(result) * (have + 1) / #parts * again)
    end
  end
  return out
end

-- The player's net worth (OpenHyperAI's): the goods it holds and its hero's items at their
-- listed price.
function Items.worth(B, config)
  local n = B.player:GetStock(config.gold)
  for _, id in ipairs(B.items) do n = n + Items.listed(id) end
  return n
end

local function affordable(B, price, config)
  for _, c in ipairs(price) do
    if c.item == config.gold then
      if B.gold < c.amount then return false end
    elseif B.player:GetStock(c.item) < c.amount then
      return false
    end
  end
  return true
end

local function any(list, test)
  for _, id in ipairs(list) do
    if test(id) then return true end
  end
  return false
end

local function heals(id)
  local i = Items.info(id)
  return i.kind == "Consumable" and ((i.heal or 0) > 0 or i.active and i.active.heal > 0)
end

-- What `B` would buy now: the shop, the ware, the item to sell first when full, and whether
-- the shop sells to it where it stands.
local function pick(B, P)
  local config = P.config
  local stashed = B.player:GetStash()
  local held = {}
  for _, id in ipairs(B.items) do held[#held + 1] = id end
  for _, id in ipairs(stashed) do held[#held + 1] = id end
  local free = config.slots - #B.items
  local caster = B.max_mana * 10 >= B.max_hp * 6
  local travels = false
  for _, id in ipairs(B.items) do
    if config.teleports[id] and Items.info(id).kind == "Equipment" then travels = true end
  end
  local function value(id)
    local boost = B.core and not Core.early(P.t) and not travels and config.teleports[id]
    return item_worth(id, caster) * (boost and 2 or 1)
  end
  local weakest, low
  for _, id in ipairs(B.items) do
    local v = value(id)
    if not weakest or v < low then weakest, low = id, v end
  end
  -- Shops, and whether each sells to the hero where it stands: in range, or a home shop
  -- with a stash it has room in.
  local shops = {}
  for _, s in ipairs(P.S.shops) do
    local d = dist(s.x, s.y, B.x, B.y)
    local home = s.stash and #stashed < s.stash and free > #stashed
    shops[#shops + 1] = {
      shop = s, d = d, here = d <= s.reach or home,
      -- Full, it would sell for something much better wherever that is sold.
      reach = d <= SHOP_REACH or home or free == 0,
    }
  end
  local function wares(s)
    if not s.wares then s.wares = s.shop.unit:GetWares(B.unit) end
    return s.wares
  end
  -- Consumables first, as OpenHyperAI buys them.
  local laning = Core.laning_phase(P.t, B.worth)
  local tests = {
    {laning and B.level < 6 and B.hp < 0.5 and free >= 1 and Hero.from_home(B, P) > far(P, 2000)
       and not any(held, heals),
     heals},
    {P.t > 90 and free >= 1 and not Items.carries(held, config.teleports),
     function(id) return config.teleports[id] and Items.info(id).kind == "Consumable" end},
    {B.support and P.t > 60 and free >= 2 and not Items.carries(held, config.wards),
     function(id) return config.wards[id] ~= nil end},
  }
  for _, test in ipairs(tests) do
    if test[1] then
      local best, best_price, best_shop
      for _, s in ipairs(shops) do
        if s.reach then
          for _, w in ipairs(wares(s)) do
            if w.stock > 0 and affordable(B, w.price, config) and test[2](w.item) then
              local p = Items.listed(w.item)
              if not best or p < best_price then best, best_price, best_shop = w.item, p, s end
            end
          end
        end
      end
      if best then return {shop = best_shop.shop, ware = best, here = best_shop.here} end
    end
  end
  local best, best_value, best_shop, best_room
  for _, s in ipairs(shops) do
    if s.reach then
      for _, w in ipairs(wares(s)) do
        if w.stock > 0 and affordable(B, w.price, config) and Items.info(w.item).kind == "Equipment" then
          local room = free > 0 or w.parts > 0
          if room or free == 0 then
            local v = wanted(held, w.item, value)
            if v > 0 and (not best or v > best_value) then
              best, best_value, best_shop, best_room = w.item, v, s, room
            end
          end
        end
      end
    end
  end
  if not best then return nil end
  if not best_room then
    -- Full: sell the weakest item at a shop in reach for one worth twice as much. Away from
    -- every shop it walks to the nearest (OpenHyperAI goes home to buy).
    if not weakest or best_value < low * 2 then return nil end
    local seller
    for _, s in ipairs(shops) do
      if s.d <= s.shop.reach then seller = s; break end
    end
    local here = seller ~= nil
    if not seller then
      for _, s in ipairs(shops) do
        if not seller or s.d < seller.d then seller = s end
      end
    end
    return {shop = seller.shop, ware = best, sell = weakest, here = here}
  end
  -- With few slots left, only what clearly beats the weakest item held.
  if free <= 2 and weakest and best_value < low * 1.3 then return nil end
  return {shop = best_shop.shop, ware = best, here = best_shop.here}
end

function Items.carries(held, set)
  for _, id in ipairs(held) do
    if set[id] then return true end
  end
  return false
end

-- The purchase weighed for `B` this run (at most once a second).
-- With nothing to buy, the shops are weighed again once the hero has this much more
-- Nectar, or after a while.
local RICHER = 150
local IDLE = 15

local function weighed(B, P)
  if B.shopping == nil then
    local plan = B.plan
    local due = (plan.shop_at or 0) <= P.t
      and (not plan.shop_gold or B.gold >= plan.shop_gold + RICHER or plan.shop_at + IDLE <= P.t)
    if not due then
      B.shopping = false
    else
      B.shopping = pick(B, P) or false
      plan.shop_at = P.t + SHOPPING
      plan.shop_gold = not B.shopping and B.gold or nil
    end
  end
  return B.shopping or nil
end

-- Walking to a shop: wanted a little, with no enemy hero near.
function Items.desire(B, P)
  if Picture.count(P.foes, B.x, B.y, near(1600) + 6) > 0 or B.hp < 0.5 then return nil end
  local x = weighed(B, P)
  if not x or x.here then return nil end
  -- A trip to sell for an upgrade is worth more than one to fill a slot.
  return want("shop", x.sell and 450 or 300, x.shop.unit, x.shop.x, x.shop.y)
end

function Items.think(B, P)
  local x = weighed(B, P)
  if not x then return end
  if x.sell and x.here then
    B.unit:IssueSell(x.sell, x.shop.unit)
    B.plan.okind = "Deliver"
    return
  end
  if not x.here then Core.go(B, x.shop.x, x.shop.y, false) end
end

-- Buys what `B` wants where it stands (in a shop's range, or through the home shop's
-- stash): the shop acts, the hero's step is not spent. At a shop it first sells its
-- weakest item for a much better one, with no enemy hero near. True when the hero acted.
function Items.buy_here(B, P)
  local x = weighed(B, P)
  if not x or not x.here then return false end
  if x.sell then
    if Picture.count(P.foes, B.x, B.y, near(1600)) == 0 then
      B.unit:IssueSell(x.sell, x.shop.unit)
      B.plan.okind = "Deliver"
      return true
    end
    return false
  end
  B.unit:IssueBuy(x.shop.unit, x.ware)
  -- Bought: the next purchase is weighed at the next decision.
  B.plan.shop_at = 0
  return false
end

return Items
