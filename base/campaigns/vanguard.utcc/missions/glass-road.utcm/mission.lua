-- The Glass Road (Act I, Mission Three; docs/story.md). Its marks (`at`), the caravans' route
-- and the spill spots were taken from the map by tools/maps/glass_road.py; the map package is
-- the source.
--
-- Scenes (docs/campaign.md "Scenes"; each skippable, each ends in the state the player
-- should find):
--   opening   fade in on Aurelith and Oleander walking into the forward camp; Korrath waits;
--             the conversation, cut over the shoulders; he kneels and joins.
--   tunnel    the rubble north of the camp broken: the old tunnel comes up behind the
--             station's west wall.
--   gate      at the foot of the station, Coilkeeper Vosk refuses the Queen from the wall;
--             the War Lodge wakes. Its waves march once the station's gate (the road's
--             way into the forecourt) is broken: until then they could not get out.
--   closing   the station fallen, the Queen at the condenser; Oleander's line; victory.
-- Over play (the Tick handler, never while a scene plays): the caravans, the places the Queen
-- finds, Korrath and the rubble, the sleeping engineer (click him three times), the gate
-- breaking, Vosk when the station falls.
-- Lose: the camp's Nest falls, or the Queen dies with no Royal Chamber to revive her.
--
-- A scene re-runs from its top every run and passes over what it did, so it branches only on
-- the store. The Tick handler runs before it and keeps `live_<speaker>` current: a line goes
-- to the living speaker or, if the speaker has fallen, plays from the portrait alone.

-- Where things stand on the map.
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
local AMBUSHES = 3
local ROYAL_CHAMBER = "building.ants.sanctuary"

local P1, LODGE = Player.Get(1), Player.Get(2)

local QUEEN = Unit.Get("queen")
local OLEANDER = Unit.Get("oleander")
local KORRATH = Unit.Get("korrath")
local VOSK = Unit.Get("vosk")
local ENGINEER = Unit.Get("engineer")
local NEST = Unit.Get("camp.nest")
local RUBBLE = Unit.Get("tunnel.rubble")
local BASTION = Unit.Get("station.bastion")
-- The station gate: two timber leaves across its ramp's foot.
local GATE_LEAVES = { Unit.Get("station.gate"), Unit.Get("station.gate.1") }
local BRIAR = { Unit.Get("briar.0"), Unit.Get("briar.1") }
local STAG = { Unit.Get("stag.0"), Unit.Get("stag.1"), Unit.Get("stag.2") }
-- The station's own guard: in the closing they stand back.
local STAND_BACK = { VOSK, Unit.Get("station.shield.0"), Unit.Get("station.shield.1"),
  Unit.Get("station.bolter.0"), Unit.Get("station.bolter.1"), Unit.Get("station.warden.0") }

local CAMP = Region.Get("camp")
local GATE = Region.Get("gate")
local FORECOURT = Region.Get("forecourt")
local STATION = Region.Get("station")
local CONDENSER = Region.Get("condenser")
local RUBBLE_FIELD = Region.Get("rubble")
local ENGINEER_NOOK = Region.Get("engineer")
local OUTPOST = Region.Get("outpost-w")

local WHO = {
  queen = { speaker = "speaker.aurelith", portrait = "unit.ants.queen", unit = QUEEN },
  oleander = { speaker = "speaker.oleander", portrait = "unit.ants.royal-alchemist", unit = OLEANDER },
  korrath = { speaker = "speaker.korrath", portrait = "unit.ants.marshal", unit = KORRATH },
  vosk = { speaker = "speaker.coilkeeper-vosk", portrait = "unit.beetles.coilkeeper", unit = VOSK },
  engineer = { speaker = "speaker.beetle-engineer", portrait = "unit.beetles.worker", unit = ENGINEER },
}
local HEROES = { "queen", "oleander", "korrath" }
-- Whose standing the scenes ask after (`live_<id>`).
local SPEAKERS = { "queen", "oleander", "korrath", "vosk" }

-- A line over play (no waiting): with the speaker's live portrait when it stands.
local function line(id, text, seconds)
  local w = WHO[id]
  local actor = nil
  if w.unit:IsAlive() then actor = w.unit end
  Talk.Show(w.speaker, w.portrait, text, { seconds = seconds, cinematic = false, actor = actor })
end

-- A line in a scene: it waits until spoken. Two statements on either branch.
local function talk(id, text)
  local w = WHO[id]
  if Store.Get("live_" .. id) then
    Unit.Say(w.unit, text, { speaker = w.speaker })
  else
    -- No seconds: the line reads as long as its text (the same rule as Unit.Say).
    Talk.Show(w.speaker, w.portrait, text, { cinematic = false })
  end
  Scene.WaitLine()
end

-- Talks over play, line by line: speaker, line, seconds.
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
local FINDS = { { "outpost", OUTPOST }, { "toll", Region.Get("toll") }, { "bog", Region.Get("bog") },
  { "briar", Region.Get("briar") }, { "grove", Region.Get("grove") }, { "glade", Region.Get("glade") } }

-- Starts a talk unless one is under way or a line still shows.
local function start_talk(name)
  if Store.Get("talk") ~= nil or Talk.IsBusy() then return false end
  Store.Set("talk", name)
  Store.Set("line", 1)
  return true
end

-- Shut while both leaves stand.
local function gate_shut()
  return GATE_LEAVES[1]:IsAlive() and GATE_LEAVES[2]:IsAlive()
end

-- The War Lodge's waves: at once while the station's gate is open, else once it breaks
-- (a closed gate would hold them inside the palisade).
local function waves()
  if gate_shut() then
    Store.Set("waves_wait", true)
  else
    Ai.SetWaves(LODGE, true)
  end
end

-- Scenes -------------------------------------------------------------------------------

function Scenes.opening()
  Scene.SetCinematic(true)
  -- Shot presets frame each speaker where they stand, so a walk that stops short of its
  -- mark still has its lines on the right faces.
  Camera.Shot(Enum.Shot.Wide, { CAMP })
  -- Units placed by the map take orders from the tick after the first.
  Scene.Wait(0.1)
  -- Already walking into the camp when the picture comes up.
  QUEEN:IssueMove(at.q_meet[1], at.q_meet[2])
  OLEANDER:IssueMove(at.o_meet[1], at.o_meet[2])
  KORRATH:IssueFace(at.q_meet[1], at.q_meet[2])
  Camera.FadeIn(3)
  Camera.Shot(Enum.Shot.Wide, { KORRATH }, { side = Enum.Side.Left, seconds = 7 })
  Scene.WaitArrived(QUEEN)
  QUEEN:IssueFace(at.korrath[1], at.korrath[2])
  OLEANDER:IssueFace(at.korrath[1], at.korrath[2])
  KORRATH:IssueFace(at.q_meet[1], at.q_meet[2])
  Scene.WaitFacing()
  Camera.Shot(Enum.Shot.Over, { QUEEN, KORRATH })
  talk("korrath", "line.glass-road.majesty-your-mother-set-me")
  Camera.Shot(Enum.Shot.Over, { KORRATH, QUEEN })
  talk("queen", "line.glass-road.the-beetles-keep-substance-in")
  Camera.Shot(Enum.Shot.Single, { OLEANDER })
  talk("oleander", "line.glass-road.they-keep-a-condenser-at")
  Camera.Shot(Enum.Shot.Over, { QUEEN, KORRATH })
  talk("korrath", "line.glass-road.and-when-they-will-not")
  Camera.Shot(Enum.Shot.Over, { KORRATH, QUEEN })
  talk("queen", "line.glass-road.then-i-will-take-it")
  Camera.Shot(Enum.Shot.Single, { KORRATH })
  talk("korrath", "line.glass-road.your-mother-would-have-called")
  Camera.Shot(Enum.Shot.Single, { QUEEN })
  talk("queen", "line.glass-road.my-mother-is-not-here")
  Camera.Shot(Enum.Shot.Single, { KORRATH })
  Scene.Wait(1.2)
  KORRATH:PlayAnimation("kneel", true)
  Scene.Wait(1)
  talk("korrath", "line.glass-road.then-my-mandibles-are-yours")
  KORRATH:PlayAnimation("idle")
  Camera.Shot(Enum.Shot.Wide, { OUTPOST }, { seconds = 4 })
  talk("oleander", "line.glass-road.the-road-runs-north-of")
  Store.Set("phase", "road")
  -- Played or skipped, the opening is over: the caravans' clock starts (heard next run).
  Event.Raise("road")
  Objective.Begin("speak")
  Objective.Begin("caravans")
  Objective.Begin("briar")
  Objective.Begin("stag")
  Scene.SetCinematic(false)
  Camera.Reset(1.5, at.camp_reset[1], at.camp_reset[2])
end

function Scenes.tunnel()
  Scene.SetCinematic(true)
  Effect.Play("tunnel", fx.tunnel_opens, at.rubble[1], at.rubble[2])
  Scene.Wait(1)
  Camera.Show("tunnel-out", 0)
  Scene.Wait(1)
  talk("korrath", "line.glass-road.it-runs-under-the-road")
  talk("queen", "line.glass-road.then-we-have-not")
  Scene.SetCinematic(false)
  Camera.Reset(1, at.tunnel_reset[1], at.tunnel_reset[2])
end

function Scenes.gate()
  Scene.SetCinematic(true)
  -- Up the ramp at the shut gate, the station's lamps beyond; then in on the gate.
  Camera.Show("gate-rise", 0)
  QUEEN:IssueMove(at.gate_q[1], at.gate_q[2])
  OLEANDER:IssueMove(at.gate_o[1], at.gate_o[2])
  KORRATH:IssueMove(at.gate_k[1], at.gate_k[2])
  VOSK:IssueMove(at.gate_vosk[1], at.gate_vosk[2]) -- on the ramp behind the gate, above it
  Camera.Shot(Enum.Shot.Wide, { GATE }, { seconds = 5 })
  -- The station's lamps light Vosk on his ramp: a cold violet over him, the night all round.
  Effect.PlayLight("vosk", at.gate_vosk[1], at.gate_vosk[2], "#c9a8ff", 14, 16, { seconds = 1, height = 5 })
  Scene.Wait(2)
  Scene.WaitArrived(VOSK) -- he comes down from the condenser to answer
  VOSK:IssueFace(at.gate_q[1], at.gate_q[2])
  QUEEN:IssueFace(at.gate_vosk[1], at.gate_vosk[2])
  Scene.WaitFacing()
  -- Each line on its speaker, where the walk left them: a single from the front, or over
  -- the listener's shoulder.
  Camera.Shot(Enum.Shot.Single, { QUEEN })
  talk("queen", "line.glass-road.keeper-of-the-glass-i")
  Camera.Shot(Enum.Shot.Single, { VOSK })
  talk("vosk", "line.glass-road.coilkeeper-vosk-i-know-what")
  Camera.Shot(Enum.Shot.Over, { VOSK, QUEEN })
  talk("queen", "line.glass-road.then-teach-us-your-glass")
  Camera.Shot(Enum.Shot.Single, { VOSK })
  talk("vosk", "line.glass-road.glass-is-not-for-those")
  Camera.Shot(Enum.Shot.Over, { QUEEN, VOSK })
  talk("vosk", "line.glass-road.turn-your-column-around-the")
  Camera.Shot(Enum.Shot.Single, { KORRATH })
  if gate_shut() then
    talk("korrath", "line.glass-road.they-re-waking-the-lodge")
  else
    talk("korrath", "line.glass-road.they-re-opening-the-lodge")
  end
  Effect.PlayLight("vosk", at.gate_vosk[1], at.gate_vosk[2], "#c9a8ff", 0, 16, { seconds = 2, height = 5 })
  Store.Set("phase", "war")
  Objective.Complete("speak")
  Objective.Begin("condenser")
  waves()
  Scene.SetCinematic(false)
  VOSK:IssueMove(at.vosk_post[1], at.vosk_post[2]) -- back from the gate, to his post in the yard
  Camera.Reset(1.5, at.gate_reset[1], at.gate_reset[2])
  talk("oleander", "line.glass-road.the-condenser-is-behind-that")
end

function Scenes.closing()
  Scene.SetCinematic(true)
  Camera.Shot(Enum.Shot.Wide, { STATION })
  QUEEN:IssueMove(at.cond_q[1], at.cond_q[2])
  OLEANDER:IssueMove(at.cond_o[1], at.cond_o[2])
  KORRATH:IssueMove(at.cond_k[1], at.cond_k[2])
  -- Whatever is left of the station's guard stands back by the lodge, out of the shots.
  for i, guard in ipairs(STAND_BACK) do
    guard:IssueMove(at.stand_back[1] + 4 * (i % 3), at.stand_back[2] + 4 * ((i - 1) // 3))
  end
  Camera.Shot(Enum.Shot.Wide, { CONDENSER }, { seconds = 5 })
  Scene.WaitArrived(QUEEN)
  QUEEN:IssueFace(at.cond[1], at.cond[2])
  OLEANDER:IssueFace(at.cond_q[1], at.cond_q[2])
  KORRATH:IssueFace(at.cond[1], at.cond[2])
  Scene.WaitFacing()
  -- Seen from the yard's side, never from behind the condenser's glass: her hands on it in
  -- profile, then Oleander over her shoulder.
  Camera.Shot(Enum.Shot.Two, { QUEEN, OLEANDER })
  Scene.Wait(1)
  QUEEN:PlayAnimation("cast")
  talk("queen", "line.glass-road.it-s-warm-it-hums")
  Camera.Shot(Enum.Shot.Over, { QUEEN, OLEANDER })
  talk("oleander", "line.glass-road.now-we-can-learn-what")
  Camera.Show("cond-rise", 5)
  -- The condenser wakes to her: its light rises, and keeps rising into the fade.
  Effect.Play("condenser_hum", fx.condenser_wakes, at.cond[1], at.cond[2])
  Effect.PlayLight("condenser", at.cond[1], at.cond[2], "#9b6cff", 40, 18, { seconds = 4, height = 3 })
  Scene.Wait(2)
  Effect.Play("condenser_glow", fx.condenser_glow, at.cond[1], at.cond[2])
  Camera.FadeOut(3, "#2b1450")
  Scene.Wait(3)
  Objective.Complete("condenser")
  Match.Win(P1)
end

-- The caravans -------------------------------------------------------------------------

local function member(n, role, i)
  return Unit.Get("caravan." .. n .. "." .. role .. "." .. i)
end

local function spill(x, z)
  -- The two nearest spots not used yet get one of its goods each.
  local used = Store.Get("spilled") or 0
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
      Unit.Get("spill." .. (best - 1)):Activate()
    end
  end
  Store.Set("spilled", used)
end

-- Two carts and two guards walk the road end to end and back, resting at either end; the
-- next sets out 100 seconds after one is ambushed (timer `caravan`).
local function caravans()
  local n = Store.Get("caravan") or -1
  if n < 0 or not Store.Get("caravan_live") then
    -- Between caravans: the next one sets out from the west edge.
    if Timer.Get("caravan") or n + 1 >= CARAVANS or Store.Get("fallen") then return end
    n = n + 1
    for i = 0, 1 do
      member(n, "cart", i):Activate()
      member(n, "guard", i):Activate()
    end
    Store.Set("caravan", n)
    Store.Set("caravan_live", true)
    Store.Set("waypoint", 1)
    Store.Set("heading", 1)
    Timer.After(1, "caravan.hop")
    if n == 0 then start_talk("caravan") end
    return
  end
  -- The carts: the caravan is ambushed when both are gone.
  local lead = nil
  for i = 0, 1 do
    local cart = member(n, "cart", i)
    if lead == nil and cart:IsAlive() then lead = cart end
  end
  if lead == nil then
    Store.Set("caravan_live", false)
    Timer.After(100, "caravan")
    -- Its guards, carts lost, fall back up the road to the station's gate, fighting
    -- whatever they meet: the gate's guard grows with every escort that survives.
    local gate = ROUTE[#ROUTE]
    for i = 0, 1 do
      local guard = member(n, "guard", i)
      if guard:IsAlive() then guard:IssueAttackMove(gate[1] - 4 + 8 * i, gate[2] + 4) end
    end
    local x, z = Store.Get("cx") or ROUTE[1][1], Store.Get("cz") or ROUTE[1][2]
    Effect.Play("spill", fx.cart_spill, x, z)
    spill(x, z)
    local count = (Store.Get("ambushed") or 0) + 1
    Store.Set("ambushed", count)
    if count <= AMBUSHES then Store.Set("ambush_talk", count) end
    if count == AMBUSHES then Objective.Complete("caravans") end
    return
  end
  local x, z = lead:GetPosition()
  Store.Set("cx", x)
  Store.Set("cz", z)
  local wp = Store.Get("waypoint") or 1
  local target = ROUTE[wp]
  local dx, dz = x - target[1], z - target[2]
  local close = dx * dx + dz * dz <= 25
  -- Between waypoints the column walks on until its hop runs out (timer `caravan.hop`).
  if not close and Timer.Get("caravan.hop") then return end
  if close then
    -- At a waypoint: the next one; at either end, rest and turn back.
    local heading = Store.Get("heading") or 1
    if wp + heading > #ROUTE or wp + heading < 1 then
      heading = -heading
      Store.Set("heading", heading)
      Store.Set("waypoint", wp + heading)
      Timer.After(14, "caravan.hop")
      return
    end
    wp = wp + heading
    Store.Set("waypoint", wp)
    target = ROUTE[wp]
  end
  -- Send the column on (and again when a hop takes too long: a fight, a crowd).
  local ox, oz = 0, 3
  if wp > 1 and ROUTE[wp][1] == ROUTE[wp - 1][1] then ox, oz = 3, 0 end
  local back = 6 * (Store.Get("heading") or 1)
  for i = 0, 1 do
    local s = 1 - 2 * i
    local cart, guard = member(n, "cart", i), member(n, "guard", i)
    if cart:IsAlive() then
      cart:IssueMove(target[1] + s * ox, target[2] + s * oz)
    end
    if guard:IsAlive() then
      -- The guards walk a little behind the carts, ready to fight.
      guard:IssueAttackMove(target[1] + s * 2 * ox - back * oz / 2,
        target[2] + s * 2 * oz - back * ox / 2)
    end
  end
  Timer.After(30, "caravan.hop")
end

-- Over play ----------------------------------------------------------------------------

-- The engineer asleep by the toll house: snores while the Queen is near (at most every 14
-- seconds, timer `snore`); three clicks wake him.
local function engineer()
  if Store.Get("woken") or not ENGINEER:IsAlive() then return end
  if (Store.Get("engineer.clicks") or 0) >= 3 then
    if start_talk("woken") then
      Store.Set("woken", true)
      local given = false
      for _, id in ipairs(HEROES) do
        local hero = WHO[id].unit
        if not given and hero:IsAlive() then given = hero:AddItem("item.moon-dew") end
      end
      local qx, qz = QUEEN:GetPosition()
      ENGINEER:PlayAnimation("idle")
      ENGINEER:SetAsleep(false)
      if qx ~= nil then ENGINEER:IssueFace(qx, qz) end
    end
    return
  end
  if not Timer.Get("snore") and QUEEN:IsInRegion(ENGINEER_NOOK) and start_talk("snore") then
    Timer.After(14, "snore")
  end
end

local function finds()
  local seen = Store.Get("seen") or 0
  for i, find in ipairs(FINDS) do
    local bit = 1 << (i - 1)
    if seen & bit == 0 and QUEEN:IsInRegion(find[2]) then
      if start_talk(find[1]) then Store.Set("seen", seen | bit) end
      return
    end
  end
end

-- Korrath speaks of the rubble when the Queen comes by; broken, it opens the old tunnel.
-- True when the tunnel's scene starts.
local function tunnel()
  local t = Store.Get("tunnel") or 0
  if t == 2 then return false end
  if not RUBBLE:IsAlive() then
    Store.Set("tunnel", 2)
    Unit.Get("tunnel.in"):Activate()
    Unit.Get("tunnel.out"):Activate()
    Scene.Play("tunnel")
    return true
  end
  if t == 0 and KORRATH:IsAlive() and QUEEN:IsInRegion(RUBBLE_FIELD) and start_talk("rubble") then
    Store.Set("tunnel", 1)
  end
  return false
end

-- Events -------------------------------------------------------------------------------

-- Clicks on the engineer (the easter egg counts them).
Event.On(Enum.Event.UnitClicked, function()
  Store.Set("engineer.clicks", (Store.Get("engineer.clicks") or 0) + 1)
end, { units = { ENGINEER } })

Event.On(Enum.Event.MatchStart, function()
  Store.Set("phase", "opening")
  for _, id in ipairs(SPEAKERS) do Store.Set("live_" .. id, true) end
  ENGINEER:PlayAnimation("sleep", true) -- until three clicks wake him
  ENGINEER:SetAsleep(true)
  Camera.FadeOut(0)
  Scene.Play("opening")
end)

-- Lose: the camp's Nest falls, or the Queen falls with no Royal Chamber to revive her (she
-- falls, or the last chamber does while she is down).
Event.On(Enum.Event.UnitDied, function() Match.Lose(P1) end, { units = { NEST } })

local function queen_lost()
  if not QUEEN:IsAlive() and P1:GetUnitCount(ROYAL_CHAMBER) == 0 then Match.Lose(P1) end
end
Event.On(Enum.Event.UnitDied, queen_lost, { units = { QUEEN } })
Event.On(Enum.Event.UnitDied, queen_lost, { owners = { P1 }, definitions = { ROYAL_CHAMBER } })

-- The optional places off the road: the briar amber (its reward is amber, and the field for a
-- second nest), the Hollow Stag's grove (its crest drops where the camp falls).
Event.On(Enum.Event.UnitDied, function()
  if Store.Get("briar_done") or BRIAR[1]:IsAlive() or BRIAR[2]:IsAlive() then return end
  Store.Set("briar_done", true)
  Objective.Complete("briar")
  P1:AddStock("item.nectar", 300)
end, { units = BRIAR })

Event.On(Enum.Event.UnitDied, function()
  if Store.Get("stag_done") or STAG[1]:IsAlive() or STAG[2]:IsAlive() or STAG[3]:IsAlive() then
    return
  end
  Store.Set("stag_done", true)
  Objective.Complete("stag")
end, { units = STAG })

-- The opening is over: the first caravan sets out 45 seconds later.
Event.On(Enum.Event.Custom, function() Timer.After(45, "caravan") end, { name = "road" })

-- The lodge rouses: its first wave marches a minute and a half after the gate falls.
Event.On(Enum.Event.Timer, function()
  if not Store.Get("fallen") then Ai.SetWaves(LODGE, true) end
end, { name = "lodge" })

Event.On(Enum.Event.Tick, function()
  for _, id in ipairs(SPEAKERS) do Store.Set("live_" .. id, WHO[id].unit:IsAlive()) end
  if Scene.GetPlaying() then return end

  -- A talk in progress: its next line once the last is spoken.
  local talk_name = Store.Get("talk")
  if talk_name ~= nil and not Talk.IsBusy() then
    local lines = TALKS[talk_name]
    local i = Store.Get("line") or 1
    if i > #lines then
      Store.Set("talk", nil)
    else
      line(lines[i][1], lines[i][2], lines[i][3])
      Store.Set("line", i + 1)
    end
  end

  local phase = Store.Get("phase") or "opening"
  if phase == "opening" then return end
  caravans()
  local a = Store.Get("ambush_talk")
  if a ~= nil and start_talk("ambush" .. a) then Store.Set("ambush_talk", nil) end
  engineer()
  if tunnel() then return end
  finds()

  if phase == "road" then
    if QUEEN:IsInRegion(GATE) or QUEEN:IsInRegion(FORECOURT) then
      Store.Set("talk", nil)
      Scene.Play("gate")
    elseif QUEEN:IsInRegion(STATION) then
      -- In by the old tunnel, before ever knocking at the gate: no parley.
      Store.Set("phase", "war")
      Objective.Complete("speak")
      Objective.Begin("condenser")
      waves()
      Store.Set("talk", nil)
      start_talk("inside")
    end
  elseif phase == "war" then
    if Store.Get("waves_wait") and not gate_shut() then
      Store.Set("waves_wait", nil)
      Effect.Play("gate", fx.gate_breaks, at.gate_reset[1], at.gate_reset[2] - 16)
      if not Store.Get("fallen") then
        Timer.After(90, "lodge")
        Store.Set("pending_gate", true)
      end
    end
    if Store.Get("pending_gate") and start_talk("gate_down") then Store.Set("pending_gate", nil) end
    if not Store.Get("fallen") and not BASTION:IsAlive() then
      Store.Set("fallen", true)
      Ai.SetWaves(LODGE, false)
      Ai.SetBehaviour(LODGE, Enum.Behaviour.Passive)
      Objective.SetText("line.glass-road.bring-aurelith-to-the-condenser")
      if VOSK:IsAlive() then
        Store.Set("talk", nil)
        Store.Set("pending_fallen", true)
      end
    end
    if Store.Get("pending_fallen") and start_talk("fallen") then Store.Set("pending_fallen", nil) end
    if Store.Get("fallen") and QUEEN:IsInRegion(CONDENSER) then
      Store.Set("phase", "closing")
      Store.Set("talk", nil)
      Scene.Play("closing")
    end
  end
end)
