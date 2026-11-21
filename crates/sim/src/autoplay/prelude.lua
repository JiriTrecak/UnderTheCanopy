-- The autoplay plan's API (docs/campaign.md "Autoplay"), defined in the plan's own
-- environment before the plan runs. Everything ends in one host function, `call`; the steps
-- that take time yield the plan's coroutine until the host says they are done.

local host, yield = ...

local function call(...)
  return host.call(...)
end

-- Starts a step, then hands the turn back every tick until the step is done.
local function block(...)
  call("begin", ...)
  while true do
    local done, a, b = call("poll")
    if done then
      return a, b
    end
    yield()
  end
end

-- Steps: they take time, and the plan goes on when they are done.
function Go(x, z, how) return block("go", x, z, how) end
function Attack(id) return block("attack", id) end
function Pickup(id, unit) return block("pickup", id, unit) end
function Wait(seconds) return block("wait", seconds) end
function WaitObjective(id, seconds) return block("objective", id, seconds) end
function WaitClock(minutes) return block("clock", minutes) end
function Mass(n, seconds) return block("mass", n, seconds) end

function WaitUntil(test, seconds)
  local deadline = seconds and call("ticks") + math.floor(seconds * 40)
  while not test() do
    if deadline and call("ticks") >= deadline then
      return false
    end
    yield()
  end
  return true
end

-- Standing orders, commands and queries: they answer at once. Each global and the host
-- call it ends in.
local direct = {
  {"Hero", "hero"}, {"Keep", "keep"}, {"Economy", "economy"}, {"Push", "push"},
  {"Click", "click"}, {"Train", "train"}, {"Research", "research"}, {"Build", "build"},
  {"Cast", "cast"}, {"UseItem", "use_item"}, {"Learn", "learn"}, {"Say", "say"},
  {"GetArmySize", "army"}, {"GetArmyCenter", "army_center"}, {"IsAlive", "alive"},
  {"GetPosition", "position"}, {"GetHealthShare", "hp"}, {"GetLevel", "level"},
  {"GetObjective", "objective"}, {"GetStock", "stock"}, {"CountUnits", "count"},
  {"GetScene", "scene"}, {"GetClock", "clock"},
}
for i = 1, #direct do
  local global, name = direct[i][1], direct[i][2]
  _ENV[global] = function(...)
    return call(name, ...)
  end
end
