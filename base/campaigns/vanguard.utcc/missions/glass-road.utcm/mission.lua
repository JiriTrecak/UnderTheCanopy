-- The Glass Road (Act I, Mission Three; docs/story.md). Written by tools/maps/glass_road.py from
-- its template tools/maps/glass_road.lua, its marks (`at`), the caravans' route and spill
-- spots taken from the map; the map package is the source.
--
-- Scenes (docs/campaign.md "Scenes"; each skippable, each ends in the state the player
-- should find):
--   opening   fade in on Aurelith and Oleander walking into the forward camp; Korrath waits;
--             the conversation, cut over the shoulders; he salutes and joins.
--   tunnel    the rubble north of the camp broken: the old tunnel comes up behind the
--             station's west wall.
--   gate      at the foot of the station, Coilkeeper Vosk refuses the Queen from the wall;
--             the War Lodge wakes. Its waves march once the station's gate (the road's
--             way into the forecourt) is broken: until then they could not get out.
--   closing   the station fallen, the Queen at the condenser; Oleander's line; victory.
-- Over play (lines in on_tick): the caravans, the places the Queen finds, Korrath and the
-- rubble, the sleeping engineer (click him three times), Vosk when the station falls.
-- Lose: the camp's Nest falls, or the Queen dies with no Royal Chamber to revive her.
--
-- A scene re-runs from its top every run and passes over what it did: it branches only on
-- variables. on_tick runs first and keeps `live_<hero>` current, so a line goes to the
-- living speaker or, if the speaker has fallen, plays from the portrait alone.
--
-- Later (no capability yet): a kneel for Korrath (he salutes with his cast clip), the
-- condenser's own rising light (the closing fades to violet instead).

local SECOND = 40
-- Where things stand on the map (written by tools/maps/glass_road.py from the map itself).
local at = {
  camp_reset = { 112, 416 },
  cond = { 430, 76 },
  cond_k = { 418, 91 },
  cond_o = { 438, 91 },
  cond_q = { 430, 88 },
  gate_k = { 449, 226 },
  gate_o = { 429, 226 },
  gate_q = { 439, 220 },
  gate_reset = { 439, 222 },
  gate_vosk = { 444, 176 },
  korrath = { 114, 422 },
  o_meet = { 105, 438 },
  q_meet = { 114, 434 },
  rubble = { 80, 392 },
  stand_back = { 494, 128 },
  tunnel_reset = { 72, 388 },
  vosk_post = { 448, 98 },
}
local fx = {
  condenser_wakes = "effect.scene.glass-road.condenser-wakes",
  tunnel_opens = "effect.scene.glass-road.tunnel-opens",
  cart_spill = "effect.scene.glass-road.cart-spill",
  gate_breaks = "effect.scene.glass-road.gate-breaks",
  condenser_glow = "effect.environment.condenser-glow",
}
local SPILLS = { { 14, 328 }, { 38, 341 }, { 62, 330 }, { 85, 344 }, { 110, 334 }, { 134, 345 }, { 158, 332 }, { 180, 348 }, { 206, 341 }, { 229, 355 }, { 248, 336 }, { 274, 340 }, { 297, 326 }, { 322, 336 }, { 343, 319 }, { 370, 319 }, { 382, 295 } }
-- The road: west along the middle of the map, up the main ramp at the east outpost, across the
-- forecourt to the station gate.
local ROUTE = { { 14, 334 }, { 60, 336 }, { 110, 340 }, { 160, 338 }, { 200, 346 }, { 236, 348 }, { 262, 336 }, { 292, 332 }, { 322, 330 }, { 352, 322 }, { 378, 306 }, { 396, 290 }, { 400, 272 }, { 412, 244 }, { 434, 220 } }  -- the last before the station gate
local CARAVANS = 6
-- The station's own guard, by name: in the closing they stand back.
local STAND_BACK = { "vosk", "station.shield.0", "station.shield.1", "station.shield.2", "station.bolter.0", "station.bolter.1", "station.bolter.2", "station.juggernaut.0", "station.warden.0" }
local AMBUSHES = 3
local HEROES = { "queen", "oleander", "korrath" }

local who = {
  queen = { "speaker.aurelith", "unit.ants.queen" },
  oleander = { "speaker.oleander", "unit.ants.royal-alchemist" },
  korrath = { "speaker.korrath", "unit.ants.marshal" },
  vosk = { "speaker.coilkeeper-vosk", "unit.beetles.coilkeeper" },
  engineer = { "Beetle engineer", "unit.beetles.worker" },
}

local function get(key, default)
  local v = mission.get(key)
  if v == nil then return default end
  return v
end

-- A line over play (no waiting): with the speaker's live portrait when it stands.
local function line(id, text, seconds)
  local w = who[id]
  local actor = nil
  if mission.alive(id) then actor = id end
  mission.say(w[1], w[2], text, seconds, false, actor)
end

-- A line in a scene: it waits until spoken. Two statements on either branch.
local function talk(id, text)
  local w = who[id]
  if mission.get("live_" .. id) then
    mission.speak(id, text, nil, w[1])
  else
    -- No seconds: the line reads as long as its text (the same rule as speak).
    mission.say(w[1], w[2], text, nil, false)
  end
  mission.wait_line()
end

local TALKS = {
  caravan = { { "korrath", "line.glass-road.carts-on-the-road-majesty", 7 } },
  ambush1 = { { "korrath", "line.glass-road.that-s-one-cart-that", 4 } },
  ambush2 = { { "oleander", "line.glass-road.salves-flasks-sealed-jars-they", 5 } },
  ambush3 = { { "korrath", "line.glass-road.three-caravans-the-station-will", 5 } },
  rubble = {
    { "korrath", "line.glass-road.majesty-that-rubble-that-s", 5 },
    { "queen", "line.glass-road.a-tunnel-this-far-from", 4 },
    { "korrath", "line.glass-road.our-grandmothers-dug-toward-the", 6 },
  },
  outpost = { { "korrath", "line.glass-road.hornwatch-towers-beetle-guns-never", 6 } },
  toll = { { "oleander", "line.glass-road.an-old-toll-house-the", 5 } },
  bog = { { "oleander", "line.glass-road.toads-in-the-bog-and", 5 } },
  briar = { { "korrath", "line.glass-road.amber-under-those-thorns-clear", 6 } },
  grove = { { "oleander", "line.glass-road.careful-that-is-the-hollow", 6 } },
  glade = { { "queen", "line.glass-road.a-beetle-surveyor-he-never", 5 } },
  fallen = { { "vosk", "line.glass-road.take-it-then-drink-from", 6 } },
  gate_down = { { "korrath", "line.glass-road.the-gate-is-down-majesty", 5 } },
  inside = {
    { "vosk", "line.glass-road.ants-inside-my-walls-seal", 5 },
    { "queen", "line.glass-road.we-came-to-ask-coilkeeper", 4 },
  },
  snore = { { "engineer", "line.glass-road.hnnnk-zzz-pressure-s-fine", 3 } },
  woken = {
    { "engineer", "line.glass-road.wha-ants-i-wasn-t", 5 },
    { "engineer", "line.glass-road.fine-fine-take-this-and", 5 },
  },
}

-- Places the Queen finds, each spoken once: talk, region.
local FINDS = { { "outpost", "outpost-w" }, { "toll", "toll" }, { "bog", "bog" }, { "briar", "briar" },
  { "grove", "grove" }, { "glade", "glade" } }

local function start_talk(name)
  if mission.get("talk") ~= nil or mission.dialogue_busy() then return false end
  mission.set("talk", name)
  mission.set("line", 1)
  return true
end

-- The station gate: two timber leaves across its ramp's foot; shut while both stand.
local function gate_shut()
  return mission.alive("station.gate") and mission.alive("station.gate.1")
end

-- The War Lodge's waves: at once while the station's gate is open, else once it breaks
-- (a closed gate would hold them inside the palisade).
local function waves()
  if gate_shut() then
    mission.set("waves_wait", true)
  else
    mission.ai_waves(2, true)
  end
end

-- Scenes -------------------------------------------------------------------------------

function scenes.opening()
  mission.cinematic(true)
  -- Shot presets (mission.shot) frame each speaker where they stand, so a walk that stops
  -- short of its mark still has its lines on the right faces.
  mission.shot("wide", "camp")
  -- Units placed by the map take orders from the tick after the first.
  mission.wait(0.1)
  -- Already walking into the camp when the picture comes up.
  mission.move("queen", at.q_meet[1], at.q_meet[2])
  mission.move("oleander", at.o_meet[1], at.o_meet[2])
  mission.face("korrath", at.q_meet[1], at.q_meet[2])
  mission.fade_in(3)
  mission.shot("wide", "korrath", { side = "left", seconds = 7 })
  mission.wait_arrived("queen")
  mission.face("queen", at.korrath[1], at.korrath[2])
  mission.face("oleander", at.korrath[1], at.korrath[2])
  mission.face("korrath", at.q_meet[1], at.q_meet[2])
  mission.wait_facing()
  mission.shot("over", "queen", "korrath")
  talk("korrath", "line.glass-road.majesty-your-mother-set-me")
  mission.shot("over", "korrath", "queen")
  talk("queen", "line.glass-road.the-beetles-keep-substance-in")
  mission.shot("single", "oleander")
  talk("oleander", "line.glass-road.they-keep-a-condenser-at")
  mission.shot("over", "queen", "korrath")
  talk("korrath", "line.glass-road.and-when-they-will-not")
  mission.shot("over", "korrath", "queen")
  talk("queen", "line.glass-road.then-i-will-take-it")
  mission.shot("single", "korrath")
  talk("korrath", "line.glass-road.your-mother-would-have-called")
  mission.shot("single", "queen")
  talk("queen", "line.glass-road.my-mother-is-not-here")
  mission.shot("single", "korrath")
  mission.wait(1.2)
  mission.animate("korrath", "kneel", true)
  mission.wait(1)
  talk("korrath", "line.glass-road.then-my-mandibles-are-yours")
  mission.animate("korrath", "idle")
  mission.shot("wide", "outpost-w", { seconds = 4 })
  talk("oleander", "line.glass-road.the-road-runs-north-of")
  mission.set("phase", "road")
  mission.set("caravan_at", 45 * SECOND) -- counted from the end of the opening, below
  mission.begin_objective("speak")
  mission.begin_objective("caravans")
  mission.begin_objective("briar")
  mission.begin_objective("stag")
  mission.cinematic(false)
  mission.camera_reset(1.5, at.camp_reset[1], at.camp_reset[2])
end

function scenes.tunnel()
  mission.cinematic(true)
  if fx.tunnel_opens then
    mission.effect_at("tunnel", fx.tunnel_opens, at.rubble[1], at.rubble[2])
  end
  mission.wait(1)
  mission.camera_to("tunnel-out", 0)
  mission.wait(1)
  talk("korrath", "line.glass-road.it-runs-under-the-road")
  talk("queen", "line.glass-road.then-we-have-not")
  mission.cinematic(false)
  mission.camera_reset(1, at.tunnel_reset[1], at.tunnel_reset[2])
end

function scenes.gate()
  mission.cinematic(true)
  -- Up the ramp at the shut gate, the station's lamps beyond; then in on the gate.
  mission.camera_to("gate-rise", 0)
  mission.move("queen", at.gate_q[1], at.gate_q[2])
  mission.move("oleander", at.gate_o[1], at.gate_o[2])
  mission.move("korrath", at.gate_k[1], at.gate_k[2])
  mission.move("vosk", at.gate_vosk[1], at.gate_vosk[2]) -- on the ramp behind the gate, above it
  mission.shot("wide", "gate", { seconds = 5 })
  -- The station's lamps light Vosk on his ramp: a cold violet over him, the night all round.
  mission.light_at("vosk", at.gate_vosk[1], at.gate_vosk[2], "#c9a8ff", 14, 16, 1, 5)
  mission.wait(2)
  mission.wait_arrived("vosk") -- he comes down from the condenser to answer
  mission.face("vosk", at.gate_q[1], at.gate_q[2])
  mission.face("queen", at.gate_vosk[1], at.gate_vosk[2])
  mission.wait_facing()
  -- Each line on its speaker, where the walk left them: a single from the front, or over
  -- the listener's shoulder.
  mission.shot("single", "queen")
  talk("queen", "line.glass-road.keeper-of-the-glass-i")
  mission.shot("single", "vosk")
  talk("vosk", "line.glass-road.coilkeeper-vosk-i-know-what")
  mission.shot("over", "vosk", "queen")
  talk("queen", "line.glass-road.then-teach-us-your-glass")
  mission.shot("single", "vosk")
  talk("vosk", "line.glass-road.glass-is-not-for-those")
  mission.shot("over", "queen", "vosk")
  talk("vosk", "line.glass-road.turn-your-column-around-the")
  mission.shot("single", "korrath")
  if gate_shut() then
    talk("korrath", "line.glass-road.they-re-waking-the-lodge")
  else
    talk("korrath", "line.glass-road.they-re-opening-the-lodge")
  end
  mission.light_at("vosk", at.gate_vosk[1], at.gate_vosk[2], "#c9a8ff", 0, 16, 2, 5)
  mission.set("phase", "war")
  mission.complete_objective("speak")
  mission.begin_objective("condenser")
  waves()
  mission.cinematic(false)
  mission.move("vosk", at.vosk_post[1], at.vosk_post[2]) -- back from the gate, to his post in the yard
  mission.camera_reset(1.5, at.gate_reset[1], at.gate_reset[2])
  talk("oleander", "line.glass-road.the-condenser-is-behind-that")
end

function scenes.closing()
  mission.cinematic(true)
  mission.shot("wide", "station")
  mission.move("queen", at.cond_q[1], at.cond_q[2])
  mission.move("oleander", at.cond_o[1], at.cond_o[2])
  mission.move("korrath", at.cond_k[1], at.cond_k[2])
  -- Whatever is left of the station's guard stands back by the lodge, out of the shots.
  for i = 1, #STAND_BACK do
    mission.move(STAND_BACK[i], at.stand_back[1] + 4 * (i % 3), at.stand_back[2] + 4 * ((i - 1) // 3))
  end
  mission.shot("wide", "condenser", { seconds = 5 })
  mission.wait_arrived("queen")
  mission.face("queen", at.cond[1], at.cond[2])
  mission.face("oleander", at.cond_q[1], at.cond_q[2])
  mission.face("korrath", at.cond[1], at.cond[2])
  mission.wait_facing()
  -- Seen from the yard's side, never from behind the condenser's glass: her hands on it in
  -- profile, then Oleander over her shoulder.
  mission.shot("two", "queen", "oleander")
  mission.wait(1)
  mission.animate("queen", "cast")
  talk("queen", "line.glass-road.it-s-warm-it-hums")
  mission.shot("over", "queen", "oleander")
  talk("oleander", "line.glass-road.now-we-can-learn-what")
  mission.camera_to("cond-rise", 5)
  -- The condenser wakes to her: its light rises, and keeps rising into the fade.
  mission.effect_at("condenser_hum", fx.condenser_wakes or "effect.buildings.alembic-glow", at.cond[1], at.cond[2])
  mission.light_at("condenser", at.cond[1], at.cond[2], "#9b6cff", 40, 18, 4, 3)
  mission.wait(2)
  if fx.condenser_glow then
    mission.effect_at("condenser_glow", fx.condenser_glow, at.cond[1], at.cond[2])
  end
  mission.fade_out(3, "#2b1450")
  mission.wait(3)
  mission.complete_objective("condenser")
  mission.win()
end

-- The caravans -------------------------------------------------------------------------

local function member(n, role, i)
  return "caravan." .. n .. "." .. role .. "." .. i
end

local function spill(x, z)
  -- The two nearest spots not used yet get one of its goods each.
  local used = get("spilled", 0)
  for _ = 1, 2 do
    local best, bestd = nil, 0
    for i = 1, #SPILLS do
      local bit = 1 << (i - 1)
      if used & bit == 0 then
        local dx, dz = SPILLS[i][1] - x, SPILLS[i][2] - z
        local d = dx * dx + dz * dz
        if best == nil or d < bestd then best, bestd = i, d end
      end
    end
    if best ~= nil then
      used = used | (1 << (best - 1))
      mission.spawn("spill." .. (best - 1))
    end
  end
  mission.set("spilled", used)
end

local function caravans(now)
  local n = get("caravan", -1)
  if n < 0 or not mission.get("caravan_live") then
    -- Between caravans: the next one sets out from the west edge.
    if now < get("caravan_at", 0) or n + 1 >= CARAVANS or mission.get("fallen") then return end
    n = n + 1
    for i = 0, 1 do
      mission.spawn(member(n, "cart", i))
      mission.spawn(member(n, "guard", i))
    end
    mission.set("caravan", n)
    mission.set("caravan_live", true)
    mission.set("waypoint", 1)
    mission.set("heading", 1)
    mission.set("hop_at", now + SECOND)
    if n == 0 then start_talk("caravan") end
    return
  end
  -- The carts: the caravan is ambushed when both are gone.
  local lead = nil
  for i = 0, 1 do
    if lead == nil and mission.alive(member(n, "cart", i)) then lead = member(n, "cart", i) end
  end
  if lead == nil then
    mission.set("caravan_live", false)
    mission.set("caravan_at", now + 100 * SECOND)
    -- Its guards, carts lost, fall back up the road to the station's gate, fighting
    -- whatever they meet: the gate's guard grows with every escort that survives.
    local gate = ROUTE[#ROUTE]
    for i = 0, 1 do
      if mission.alive(member(n, "guard", i)) then
        mission.attack_move(member(n, "guard", i), gate[1] - 4 + 8 * i, gate[2] + 4)
      end
    end
    if fx.cart_spill then
      mission.effect_at("spill", fx.cart_spill, get("cx", ROUTE[1][1]), get("cz", ROUTE[1][2]))
    end
    spill(get("cx", ROUTE[1][1]), get("cz", ROUTE[1][2]))
    local count = get("ambushed", 0) + 1
    mission.set("ambushed", count)
    if count <= AMBUSHES then mission.set("ambush_talk", count) end
    if count == AMBUSHES then mission.complete_objective("caravans") end
    return
  end
  local x, z = mission.position(lead)
  mission.set("cx", x)
  mission.set("cz", z)
  local wp = get("waypoint", 1)
  local target = ROUTE[wp]
  local dx, dz = x - target[1], z - target[2]
  local hop_at = get("hop_at", 0)
  local close = dx * dx + dz * dz <= 25
  if not close and now < hop_at then return end
  if close then
    -- At a waypoint: the next one; at either end, rest and turn back.
    local heading = get("heading", 1)
    if wp + heading > #ROUTE or wp + heading < 1 then
      heading = -heading
      mission.set("heading", heading)
      mission.set("waypoint", wp + heading)
      mission.set("hop_at", now + 14 * SECOND)
      return
    end
    wp = wp + heading
    mission.set("waypoint", wp)
    target = ROUTE[wp]
  end
  -- Send the column on (and again when a hop takes too long: a fight, a crowd).
  local ox, oz = 0, 3
  if wp > 1 and ROUTE[wp][1] == ROUTE[wp - 1][1] then ox, oz = 3, 0 end
  local back = 6 * get("heading", 1)
  for i = 0, 1 do
    local s = 1 - 2 * i
    if mission.alive(member(n, "cart", i)) then
      mission.move(member(n, "cart", i), target[1] + s * ox, target[2] + s * oz)
    end
    if mission.alive(member(n, "guard", i)) then
      -- The guards walk a little behind the carts, ready to fight.
      mission.attack_move(member(n, "guard", i), target[1] + s * 2 * ox - back * oz / 2,
        target[2] + s * 2 * oz - back * ox / 2)
    end
  end
  mission.set("hop_at", now + 30 * SECOND)
end

-- Over play ----------------------------------------------------------------------------

-- The engineer asleep by the toll house: snores while a hero is near; three clicks wake him.
local function engineer(now)
  if get("woken", false) or not mission.alive("engineer") then return end
  if mission.clicks("engineer") >= 3 then
    if start_talk("woken") then
      mission.set("woken", true)
      local given = false
      for i = 1, #HEROES do
        if not given and mission.alive(HEROES[i]) then given = mission.give_item(HEROES[i], "item.moon-dew") end
      end
      local qx, qz = mission.position("queen")
      mission.animate("engineer", "idle")
      if qx ~= nil then mission.face("engineer", qx, qz) end
    end
    return
  end
  if now >= get("snore_at", 0) and mission.in_region("queen", "engineer") and start_talk("snore") then
    mission.set("snore_at", now + 14 * SECOND)
  end
end

local function finds()
  local seen = get("seen", 0)
  for i = 1, #FINDS do
    local bit = 1 << (i - 1)
    if seen & bit == 0 and mission.in_region("queen", FINDS[i][2]) then
      if start_talk(FINDS[i][1]) then mission.set("seen", seen | bit) end
      return
    end
  end
end

-- True when a scene starts.
local function tunnel()
  local t = get("tunnel", 0)
  if t == 2 then return false end
  if not mission.alive("tunnel.rubble") then
    mission.set("tunnel", 2)
    mission.spawn("tunnel.in")
    mission.spawn("tunnel.out")
    mission.play("tunnel")
    return true
  end
  if t == 0 and mission.alive("korrath") and mission.in_region("queen", "rubble") and start_talk("rubble") then
    mission.set("tunnel", 1)
  end
  return false
end

function on_start()
  mission.set("phase", "opening")
  for i = 1, #HEROES do mission.set("live_" .. HEROES[i], true) end
  mission.set("live_vosk", true)
  mission.animate("engineer", "sleep", true) -- until three clicks wake him
  mission.fade_out(0)
  mission.play("opening")
end

function on_tick()
  local now = mission.tick()
  if not mission.alive("camp.nest") then
    mission.lose()
    return
  end
  if not mission.alive("queen") and mission.count("player.1", "building.ants.sanctuary") == 0 then
    mission.lose()
    return
  end
  for i = 1, #HEROES do mission.set("live_" .. HEROES[i], mission.alive(HEROES[i])) end
  mission.set("live_vosk", mission.alive("vosk"))
  if mission.playing() then return end

  -- A talk in progress: its next line once the last is spoken.
  local talk_name = mission.get("talk")
  if talk_name ~= nil and not mission.dialogue_busy() then
    local lines = TALKS[talk_name]
    local i = get("line", 1)
    if i > #lines then
      mission.set("talk", nil)
    else
      line(lines[i][1], lines[i][2], lines[i][3])
      mission.set("line", i + 1)
    end
  end

  local phase = get("phase", "opening")
  if phase == "opening" then return end
  if get("started", 0) == 0 then
    -- The opening is over (played or skipped): the caravans' clock starts now.
    mission.set("started", now)
    mission.set("caravan_at", now + get("caravan_at", 0))
  end
  caravans(now)
  local a = mission.get("ambush_talk")
  if a ~= nil and start_talk("ambush" .. a) then mission.set("ambush_talk", nil) end
  engineer(now)
  if tunnel() then return end
  finds()

  -- The optional places off the road: the briar amber (its reward is amber, and the field
  -- for a second nest), the Hollow Stag's grove (its crest drops where the camp falls).
  if not get("briar_done", false) and not mission.alive("briar.0") and not mission.alive("briar.1") then
    mission.set("briar_done", true)
    mission.complete_objective("briar")
    mission.give_stock("player.1", "item.nectar", 300)
  end
  if not get("stag_done", false) and not mission.alive("stag.0") and not mission.alive("stag.1")
      and not mission.alive("stag.2") then
    mission.set("stag_done", true)
    mission.complete_objective("stag")
  end

  if phase == "road" then
    if mission.in_region("queen", "gate") or mission.in_region("queen", "forecourt") then
      mission.set("talk", nil)
      mission.play("gate")
    elseif mission.in_region("queen", "station") then
      -- In by the old tunnel, before ever knocking at the gate: no parley.
      mission.set("phase", "war")
      mission.complete_objective("speak")
      mission.begin_objective("condenser")
      waves()
      mission.set("talk", nil)
      start_talk("inside")
    end
  elseif phase == "war" then
    if mission.get("waves_wait") and not gate_shut() then
      mission.set("waves_wait", nil)
      if fx.gate_breaks then
        mission.effect_at("gate", fx.gate_breaks, at.gate_reset[1], at.gate_reset[2] - 16)
      end
      if not mission.get("fallen") then
        -- The lodge rouses: its first wave marches a minute and a half after the gate falls.
        mission.set("waves_at", now + 90 * SECOND)
        mission.set("pending_gate", true)
      end
    end
    if mission.get("waves_at") and now >= mission.get("waves_at") then
      mission.set("waves_at", nil)
      if not mission.get("fallen") then mission.ai_waves(2, true) end
    end
    if mission.get("pending_gate") and start_talk("gate_down") then mission.set("pending_gate", nil) end
    if not mission.get("fallen") and not mission.alive("station.bastion") then
      mission.set("fallen", true)
      mission.ai_waves(2, false)
      mission.ai_behaviour(2, "passive")
      mission.objective("line.glass-road.bring-aurelith-to-the-condenser")
      if mission.alive("vosk") then
        mission.set("talk", nil)
        mission.set("pending_fallen", true)
      end
    end
    if mission.get("pending_fallen") and start_talk("fallen") then mission.set("pending_fallen", nil) end
    if mission.get("fallen") and mission.in_region("queen", "condenser") then
      mission.set("phase", "closing")
      mission.set("talk", nil)
      mission.play("closing")
    end
  end
end
