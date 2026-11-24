-- Founding (docs/story.md, Mission 2). Aurelith's column reaches the glade and plants her
-- standard; she raises a colony (a Brood Mound and a War Nest) and breaks the feral burrows
-- on the ridge and in the den. The feral waves come at 3:00 and 4:40; after the second,
-- Oleander arrives along the west road and joins her. On the side: the Hollow's stragglers
-- in the south-west gullies, the hornets' hoard, the substance spring, a sleeping Alate,
-- and places that say something when she first comes near.
--
-- What must last between runs is in the Store; the scenes (docs/campaign.md "Scenes") branch
-- only on what was stored before they start, and each ends in the state the player should
-- find (Esc skips the rest at once).

local P1 = Player.Get(1)
local FERALS = Player.Get(2) -- the burrows and their waves
local OLEANDERS = Player.Get(3) -- Oleander and his porters, until they join

local QUEEN = Unit.Get("queen")
local TIV = Unit.Get("raider.1")
local OLEANDER = Unit.Get("oleander")
local PORTERS = {Unit.Get("porter.1"), Unit.Get("porter.2")}
local ALATE = Unit.Get("alate-sleeper")
local NEST_HALL = Unit.Get("colony.nest")
local BURROWS_NE = {Unit.Get("burrow.ne.1"), Unit.Get("burrow.ne.2")}
local BURROWS_NW = {Unit.Get("burrow.nw")}
-- The optional ways: the Hollow's stragglers in the south-west gullies (player 4, kneeling
-- by their snail shell until the Queen finds them) and the hornets' hoard on their plateau.
local STRAYS = {Unit.Get("stray.1"), Unit.Get("stray.2"), Unit.Get("stray.3")}
local HORNETS = {Unit.Get("hornets.1"), Unit.Get("hornets.2"), Unit.Get("hornets.3")}
local HOARD = 300 -- amber

local GLADE = Region.Get("glade")
local STRAYS_SHELL = Region.Get("strays")
local ALATE_NEAR = Region.Get("alate-near")

local QUEEN_FACE = "unit.ants.queen"
local OLEANDER_FACE = "unit.ants.royal-alchemist"

-- Where things stand on the map (written by tools/maps/founding.py from the map itself).
local at = {
  address = { 300, 380 },
  alate_away = { 174, 311 },
  meet_oleander = { 176, 334 },
  meet_porter_1 = { 169, 328 },
  meet_porter_2 = { 168, 340 },
  meet_queen = { 192, 334 },
  needler_1 = { 297, 383 },
  needler_2 = { 303, 382 },
  nest = { 246.5, 330.5 },
  pan = { 251, 400 },
  raider_1 = { 292, 384 },
  raider_2 = { 299, 382 },
  raider_3 = { 305, 381 },
  raider_4 = { 291, 384 },
  rise = { 284, 360 },
  spring = { 326, 316 },
  standard = { 284, 360 },
  worker_1 = { 230, 316 },
  worker_2 = { 236, 316 },
  worker_3 = { 240, 316 },
  worker_4 = { 230, 338 },
  worker_5 = { 236, 338 },
}
local fx = {
  standard_planted = "effect.scene.founding.standard-planted",
  alate_sneeze = "effect.scene.founding.alate-sneeze",
  siphon_drawn = "effect.scene.founding.siphon-drawn",
}
local NEST = at.nest

-- The column that arrives in the opening, and where each stands in the glade: the warriors
-- gather on the open ground south-east of the mossy ring, Tiv (raider.1) in front, so she
-- speaks to them looking south-east and the shots on her look back over the glade to the
-- Nest (ground the column has seen: what it has not is still dark).
local COLUMN = {
  {TIV, at.raider_1}, {Unit.Get("raider.2"), at.raider_2}, {Unit.Get("raider.3"), at.raider_3},
  {Unit.Get("raider.4"), at.raider_4},
  {Unit.Get("needler.1"), at.needler_1}, {Unit.Get("needler.2"), at.needler_2},
  {Unit.Get("worker.1"), at.worker_1}, {Unit.Get("worker.2"), at.worker_2}, {Unit.Get("worker.3"), at.worker_3},
  {Unit.Get("worker.4"), at.worker_4}, {Unit.Get("worker.5"), at.worker_5},
}
local RISE = at.rise
local ADDRESS = at.address -- where she turns to speak to her column
-- Singles from a little higher than the presets' own eye: under the canopy the sky is
-- dark, so a shot looks down onto the glade behind its speaker.
local LOOK_DOWN = { height = 15 }
local MEET = {queen = at.meet_queen, oleander = at.meet_oleander, porters = {at.meet_porter_1, at.meet_porter_2}}

-- Places that say something the first time the Queen (or Oleander, once he has joined)
-- comes near: region, speaker, portrait, line.
local FINDS = {
  {"sap", "speaker.aurelith", QUEEN_FACE, "line.founding.sap-from-an-old-root"},
  {"merchant", "speaker.pill-bug-peddler", "building.neutral.merchant", "line.founding.salves-flasks-wraps-for-cold"},
  {"bog", "speaker.aurelith", QUEEN_FACE, "line.founding.toads-mind-their-tongues-and"},
  {"roots", "speaker.aurelith", QUEEN_FACE, "line.founding.the-roots-here-are-awake"},
  {"hornets", "speaker.aurelith", QUEEN_FACE, "line.founding.hornets-leave-them-be-until"},
  {"falls", "speaker.aurelith", QUEEN_FACE, "line.founding.behind-the-water-someone-hid"},
  {"bridge", "speaker.aurelith", QUEEN_FACE, "line.founding.one-root-across-the-ravine"},
  {"ridge", "speaker.aurelith", QUEEN_FACE, "line.founding.their-burrows-this-is-where"},
  {"spring", "speaker.aurelith", QUEEN_FACE, "line.founding.substance-welling-up-raw-at"},
  {"nook", "speaker.aurelith", QUEEN_FACE, "line.founding.a-dew-spring-walled-in"},
  {"mushrooms", "speaker.aurelith", QUEEN_FACE, "line.founding.caplings-let-the-young-warriors"},
  {"den", "speaker.aurelith", QUEEN_FACE, "line.founding.look-at-the-pool-they"},
}

local ACTIVE, COMPLETED = Enum.Objective.Active, Enum.Objective.Completed

local function any_alive(units)
  for _, u in ipairs(units) do
    if u:IsAlive() then
      return true
    end
  end
  return false
end

local function aurelith_says(line, seconds, cinematic)
  Talk.Show("speaker.aurelith", QUEEN_FACE, line, {seconds = seconds, cinematic = cinematic})
end

local function oleander_says(line, seconds)
  Talk.Show("speaker.oleander", OLEANDER_FACE, line, {seconds = seconds, actor = OLEANDER})
end

-- Whether Oleander walks with her now.
local function joined()
  return Store.Get("oleander-joined")
end

-- An optional objective, begun once (it may be begun by its finding or by its time).
local function offer(id)
  if not Objective.GetState(id) then
    Objective.Begin(id)
  end
end

-- Whether a beat that came due may play now: never once the mission is decided, and not
-- while a scene plays (or, when it asks for quiet, while a line still shows): then it
-- comes again a moment later.
local function ready(e, quiet)
  if Store.Get("over") then
    return false
  end
  if Scene.GetPlaying() or (quiet and Talk.IsBusy()) then
    Timer.After(0.1, e.name)
    return false
  end
  return true
end

-- Clicks on the alate (the easter egg counts them).
Event.On(Enum.Event.UnitClicked, function()
  Store.Set("alate.clicks", (Store.Get("alate.clicks") or 0) + 1)
end, { units = { ALATE } })

Event.On(Enum.Event.MatchStart, function()
  Camera.FadeOut(0)
  ALATE:PlayAnimation("sleep", true) -- until the sneeze wakes it
  ALATE:SetAsleep(true)
  for _, stray in ipairs(STRAYS) do
    stray:PlayAnimation("kneel", true) -- resting, until the Queen finds them
  end
  Scene.Play("opening")
  Timer.After(75, "strays")
  Timer.After(178, "ridge-warning") -- the first wave is on its way (3:00)
  Timer.After(345, "oleander") -- after the second (4:40)
end)

-- Defeat: the Nest falls (also while a scene plays).
Event.On(Enum.Event.UnitDied, function()
  if Store.Get("over") then
    return
  end
  Store.Set("over", true)
  Objective.SetText("line.founding.the-nest-has-fallen")
  Match.Lose(P1)
end, {units = {NEST_HALL}})

-- The stragglers are offered a little after the colony is founded.
Event.On(Enum.Event.Timer, function(e)
  if ready(e) then
    offer("strays")
  end
end, {name = "strays"})

Event.On(Enum.Event.Timer, function(e)
  if ready(e) then
    aurelith_says("line.founding.movement-on-the-ridge-and", 6)
  end
end, {name = "ridge-warning"})

-- Oleander comes once the stage is quiet. The Queen meets him if she is near the glade.
Event.On(Enum.Event.Timer, function(e)
  if ready(e, true) then
    Store.Set("queen-near", QUEEN:IsInRegion(GLADE))
    Scene.Play("oleander")
  end
end, {name = "oleander"})

-- The stragglers all fallen before she reached them.
Event.On(Enum.Event.UnitDied, function()
  if Store.Get("over") or Store.Get("strays-done") or any_alive(STRAYS) then
    return
  end
  Store.Set("strays-done", true)
  offer("strays")
  Objective.Fail("strays")
end, {units = STRAYS})

-- The opening: the column comes up the south road into the glade; the Queen climbs the
-- mossy rise and plants her standard.
function Scenes.opening()
  Scene.SetCinematic(true)
  Camera.Show("arrival", 0)
  QUEEN:IssueMove(RISE[1], RISE[2])
  for _, member in ipairs(COLUMN) do
    member[1]:IssueMove(member[2][1], member[2][2])
  end
  Camera.FadeIn(2.5)
  Camera.Pan(at.pan[1], at.pan[2], 6) -- running up the road towards the glade
  Scene.Wait(3)
  Camera.Shot(Enum.Shot.Two, {TIV, QUEEN}) -- Tiv running beside her, the glade before them
  Unit.Say(TIV, "line.founding.my-queen-the-glade-just", {speaker = "speaker.tiv"})
  Camera.Show("glade-mouth", 3)
  Scene.WaitArrived(QUEEN)
  QUEEN:IssueFace(ADDRESS[1], ADDRESS[2])
  Scene.WaitArrived(TIV)
  TIV:IssueFace(RISE[1], RISE[2])
  Scene.WaitFacing()
  Camera.Shot(Enum.Shot.Wide, {QUEEN}, { height = 22 }) -- on the rise, the glade behind her
  QUEEN:PlayAnimation("spell")
  Effect.Play("standard", fx.standard_planted, at.standard[1], at.standard[2])
  Unit.Say(QUEEN, "line.founding.here-we-start-again-and", {speaker = "speaker.aurelith"})
  Camera.Shot(Enum.Shot.Over, {QUEEN, TIV}) -- past her onto Tiv (a single from the ring sees moss)
  Unit.Say(TIV, "line.founding.and-if-the-brood-that", {speaker = "speaker.tiv"})
  Camera.Shot(Enum.Shot.Single, {QUEEN}, LOOK_DOWN)
  Unit.Say(QUEEN, "line.founding.then-they-find-us-ready", {speaker = "speaker.aurelith"})
  Camera.Show("glade-wide", 3)
  Scene.Wait(1.5)
  Objective.Begin("colony")
  Scene.SetCinematic(false)
  Camera.Reset(1.5, NEST[1], NEST[2] + 16)
end

-- After the second wave: Oleander comes along the west road with his porters. The Queen
-- meets him when she is near the glade, else speaks from afar ("queen-near", stored before).
function Scenes.oleander()
  local near = Store.Get("queen-near")
  Ai.SetWaves(FERALS, false)
  Scene.SetCinematic(true)
  Camera.FadeOut(0.6)
  Scene.Wait(0.6)
  Ai.Start(OLEANDERS)
  Camera.Show("west-road", 0)
  OLEANDER:IssueMove(MEET.oleander[1], MEET.oleander[2])
  PORTERS[1]:IssueMove(MEET.porters[1][1], MEET.porters[1][2])
  PORTERS[2]:IssueMove(MEET.porters[2][1], MEET.porters[2][2])
  if near then
    QUEEN:IssueMove(MEET.queen[1], MEET.queen[2])
  end
  Camera.FadeIn(1.2)
  Scene.Wait(1.5)
  -- The shot follows him down the road (the west is unexplored: his own sight lights it).
  Camera.Shot(Enum.Shot.Wide, {OLEANDER})
  Unit.Say(OLEANDER, "line.founding.majesty-hold-your-stings-it", {speaker = "speaker.oleander"})
  Scene.WaitArrived(OLEANDER)
  -- His lines on him (she stands a head taller: over her shoulder looks down on him), hers
  -- over his shoulder; from afar, the Queen speaks over him.
  local function on_oleander(kind)
    if near and kind == "two" then
      Camera.Shot(Enum.Shot.Two, {OLEANDER, QUEEN})
    else
      Camera.Shot(Enum.Shot.Single, {OLEANDER}, { height = 11 })
    end
  end
  if near then
    Scene.WaitArrived(QUEEN)
    QUEEN:IssueFace(MEET.oleander[1], MEET.oleander[2])
    OLEANDER:IssueFace(MEET.queen[1], MEET.queen[2])
    Scene.WaitFacing()
  else
    OLEANDER:IssueFace(NEST[1], NEST[2])
    Scene.WaitFacing()
  end
  on_oleander()
  Unit.Say(OLEANDER, "line.founding.i-had-your-letter-i", {speaker = "speaker.oleander"})
  if near then
    Camera.Shot(Enum.Shot.Over, {OLEANDER, QUEEN})
    Unit.Say(QUEEN, "line.founding.then-tell-me-it-can", {speaker = "speaker.aurelith"})
  else
    aurelith_says("line.founding.then-tell-me-it-can", 5, true)
    Scene.WaitLine()
  end
  on_oleander("two")
  Unit.Say(OLEANDER, "line.founding.not-by-ants-not-yet", {speaker = "speaker.oleander"})
  if near then
    Camera.Shot(Enum.Shot.Single, {QUEEN}, LOOK_DOWN)
    QUEEN:PlayAnimation("spell")
    Unit.Say(QUEEN, "line.founding.then-we-will-learn-their", {speaker = "speaker.aurelith"})
  else
    aurelith_says("line.founding.then-we-will-learn-their", 5, true)
    Scene.WaitLine()
  end
  -- He answers on his own shot, and the camera goes to the spring as he names it.
  on_oleander()
  oleander_says("line.founding.gladly-and-you-have-a", 7.5)
  Scene.Wait(2)
  Camera.Show("spring", 3)
  Scene.WaitLine()
  OLEANDER:SetOwner(P1)
  for _, porter in ipairs(PORTERS) do
    porter:SetDefinition("unit.ants.settler", P1)
  end
  Store.Set("oleander-joined", true)
  Ai.SetWaves(FERALS, true)
  Objective.Begin("spring")
  Scene.SetCinematic(false)
  Camera.Reset(1.5, MEET.oleander[1], MEET.oleander[2])
end

-- Victory: both burrow sites have fallen. Whoever speaks is framed where the fighting left
-- them ("qx"/"ox", stored as the scene starts while they live).
function Scenes.victory()
  Scene.SetCinematic(true)
  -- Together when they stand close: turned to each other, she over his shoulder.
  local both = false
  if Store.Get("qx") and Store.Get("ox") then
    local qx, qy, ox, oy = Store.Get("qx"), Store.Get("qy"), Store.Get("ox"), Store.Get("oy")
    both = (qx - ox) * (qx - ox) + (qy - oy) * (qy - oy) < 30 * 30
    if both then
      QUEEN:IssueFace(ox, oy)
      OLEANDER:IssueFace(qx, qy)
      Scene.WaitFacing()
    end
  end
  if Store.Get("qx") then
    if both then
      Camera.Shot(Enum.Shot.Over, {OLEANDER, QUEEN})
    else
      Camera.Shot(Enum.Shot.Single, {QUEEN}, LOOK_DOWN)
    end
    Unit.Say(QUEEN, "line.founding.the-burrows-are-broken-the", {speaker = "speaker.aurelith"})
  else
    Camera.Show("glade-wide", 0)
    aurelith_says("line.founding.the-burrows-are-broken-the", 4)
    Scene.WaitLine()
  end
  if Store.Get("ox") then
    if both then
      Camera.Shot(Enum.Shot.Two, {OLEANDER, QUEEN})
    else
      Camera.Shot(Enum.Shot.Single, {OLEANDER}, { height = 11 })
    end
    Unit.Say(OLEANDER, "line.founding.then-the-beetles-are-next", {speaker = "speaker.oleander"})
  end
  Camera.Show("victory", 6)
  Scene.Wait(4)
  Camera.FadeOut(2)
  Scene.Wait(2)
  Match.Win(P1)
end

-- The first time the Queen (or Oleander) comes near a place, it speaks.
local function discoveries()
  if Talk.IsBusy() then
    return
  end
  for _, find in ipairs(FINDS) do
    local id = find[1]
    local key = "found-" .. id
    local region = Region.Get(id)
    if not Store.Get(key) and (QUEEN:IsInRegion(region) or (joined() and OLEANDER:IsInRegion(region))) then
      Store.Set(key, true)
      if id == "spring" and joined() then
        oleander_says("line.founding.look-at-it-shine-raw", 7)
      else
        Talk.Show(find[2], find[3], find[4], {seconds = 7})
      end
      return
    end
  end
end

-- The Hollow's stragglers: when the Queen (or Oleander) reaches them, they stand and join her.
local function stragglers()
  if Store.Get("strays-done") then
    return false
  end
  local finder = nil
  if QUEEN:IsAlive() and QUEEN:IsInRegion(STRAYS_SHELL) then
    finder = QUEEN
  elseif joined() and OLEANDER:IsAlive() and OLEANDER:IsInRegion(STRAYS_SHELL) then
    finder = OLEANDER
  end
  if not finder then
    return false
  end
  Store.Set("strays-done", true)
  offer("strays")
  local x, y = finder:GetPosition()
  local n = 0
  for _, stray in ipairs(STRAYS) do
    if stray:IsAlive() then
      n = n + 1
      stray:SetOwner(P1)
      stray:IssueMove(x + 4 * n - 8, y + 6)
    end
  end
  Objective.Complete("strays")
  return true
end

-- The hornets' hoard: offered when the Queen first sees their plateau (or once the colony
-- stands); when the last hornet falls, its amber goes to the colony (their standard drops).
local function hoard()
  local state = Objective.GetState("hoard")
  if not state and (Store.Get("found-hornets") or Store.Get("colony-done")) then
    offer("hoard")
    return true
  end
  if state == ACTIVE and not any_alive(HORNETS) then
    P1:AddStock("item.nectar", HOARD)
    Objective.Complete("hoard")
    return true
  end
  return false
end

-- The sleeping Alate in its flower: click it, and it sneezes pollen over everyone near it.
local function alate()
  if Store.Get("sneezed") or (Store.Get("alate.clicks") or 0) < 3 then
    return
  end
  Store.Set("sneezed", true)
  ALATE:PlayAnimation("attack")
  ALATE:SetAsleep(false)
  local x, y = ALATE:GetPosition()
  Effect.Play("sneeze", fx.alate_sneeze, x, y)
  Talk.Show("speaker.sleeping-alate", "unit.ants.winglancer", "line.founding.hhh-hhhh-haa-choo",
    {seconds = 4, actor = ALATE})
  if QUEEN:IsInRegion(ALATE_NEAR) then
    QUEEN:Restore()
  end
  if joined() and OLEANDER:IsInRegion(ALATE_NEAR) then
    OLEANDER:Restore()
  end
  ALATE:IssueMove(at.alate_away[1], at.alate_away[2])
end

-- The mission's beats, one a run, while no scene plays.
Event.On(Enum.Event.Tick, function()
  if Store.Get("over") then
    return
  end
  -- Defeat, also while a scene plays: the Queen fallen with no Sanctuary to raise her.
  if not QUEEN:IsAlive() and P1:GetUnitCount("building.ants.sanctuary") == 0 then
    Store.Set("over", true)
    Objective.SetText("line.founding.aurelith-has-fallen-and-no")
    Match.Lose(P1)
    return
  end
  if Scene.GetPlaying() then
    return
  end
  -- The colony: a Brood Mound and a War Nest.
  if not Store.Get("colony-done") and Match.GetTime() > 5 and P1:GetUnitCount("building.ants.house") >= 1
      and P1:GetUnitCount("building.ants.barracks") >= 1 then
    Store.Set("colony-done", true)
    Objective.Complete("colony")
    Objective.Begin("burrows")
    aurelith_says("line.founding.the-colony-stands-now-we", 7)
    return
  end
  -- The burrows.
  if not Store.Get("ne-down") and not any_alive(BURROWS_NE) then
    Store.Set("ne-down", true)
    aurelith_says("line.founding.the-ridge-burrows-are-broken", 6)
    return
  end
  if not Store.Get("nw-down") and not any_alive(BURROWS_NW) then
    Store.Set("nw-down", true)
    aurelith_says("line.founding.the-den-is-empty-nothing", 6)
    return
  end
  if Store.Get("ne-down") and Store.Get("nw-down") and Store.Get("colony-done") then
    Objective.Complete("burrows")
    Store.Set("over", true)
    if QUEEN:IsAlive() then
      local x, y = QUEEN:GetPosition()
      Store.Set("qx", x)
      Store.Set("qy", y)
    end
    if joined() and OLEANDER:IsAlive() then
      local x, y = OLEANDER:GetPosition()
      Store.Set("ox", x)
      Store.Set("oy", y)
    end
    Scene.Play("victory", {skippable = false})
    return
  end
  -- The optional substance spring (Oleander sets it when she arrives).
  if joined() and Objective.GetState("spring") == ACTIVE
      and P1:GetUnitCount("building.ants.substance-well") >= 1 and not Talk.IsBusy() then
    Objective.Complete("spring")
    Effect.Play("siphon", fx.siphon_drawn, at.spring[1], at.spring[2])
    if OLEANDER:IsAlive() then
      oleander_says("line.founding.there-drawn-not-drunk-that", 7)
    end
    return
  end
  if stragglers() or hoard() then
    return
  end
  alate()
  discoveries()
end)
