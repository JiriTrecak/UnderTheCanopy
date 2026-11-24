-- The Hollow Brood (Prologue, Mission One; docs/story.md).
--
-- Queen Aurelith's column follows the colony's lantern road up a stream from the south-west
-- to its source, the Hollow: a sunken basin in the north-east whose brood has gone silent.
-- Along the way: caches, the mushroom glade, the junction to the old webs and Tiv's lost
-- patrol (north-west), the ford, a dead sentry, the falls and the sick pool, the climb onto
-- the rim, the hornets' ledge, the survivors behind the rubble east of the rim, the Moonlit
-- Hollow (secret, a ledge past the rim's end) and the frog. Mother Ashka waits in the Hollow.
-- Win when she is put to rest; lose with the Queen.
--
-- Players: 1 the Queen; 8 the feral brood (enemy, passive posts; white: bled pale); 3 the survivors (ally,
-- dormant); 4 Tiv's lost patrol (ally, dormant). Scenes follow docs/campaign.md "Scenes":
-- they branch only on what the store held when they began.

local P1 = Player.Get(1)
local SURVIVORS = Player.Get(3)
local PATROL = Player.Get(4)

local QUEEN = Unit.Get("queen")
local TIV = Unit.Get("tiv")
local ASHKA = Unit.Get("ashka")
local SENTRY = Unit.Get("sentry")
local KESH = Unit.Get("patrol.kesh")
local PATROL2 = Unit.Get("patrol.2")
local NURSE = Unit.Get("nurse")
local SURVIVOR1 = Unit.Get("survivor.1")
local SURVIVOR2 = Unit.Get("survivor.2")
local SURVIVOR3 = Unit.Get("survivor.3")
local RUBBLE = Unit.Get("rubble")
local FROG = Unit.Get("frog")
local WHISTLE = Unit.Get("whistle")
local HEARTSEED = Unit.Get("heartseed")

-- The Queen's column, each a step behind her.
local COLUMN = {
  { Unit.Get("raider.1"), -5, 3 },
  { Unit.Get("raider.2"), -2, 7 },
  { Unit.Get("raider.3"), -9, 6 },
  { Unit.Get("raider.4"), -6, 10 },
  { Unit.Get("needler.1"), -12, 10 },
  { Unit.Get("needler.2"), -9, 14 },
}

-- Who stands guard: the webs over the lost patrol, the rim's picket, the Hollow's gate.
local WEBS = { Unit.Get("webs.0"), Unit.Get("webs.1"), Unit.Get("webs.spitter.0") }
local RIM_PICKET = { Unit.Get("feral.rim.1"), Unit.Get("feral.rim.2") }
local GATE = { Unit.Get("feral.gate.1"), Unit.Get("feral.gate.2"), Unit.Get("feral.gate.3") }

local MUSHROOMS = Region.Get("mushrooms")
local SENTRY_POST = Region.Get("sentry")
local JUNCTION = Region.Get("junction")
local WEBS_MOUTH = Region.Get("webs")
local SICK_POOL = Region.Get("sick")
local SPRING = Region.Get("spring")
local HUSK = Region.Get("husk")
local HORNETS = Region.Get("hornets")
local GLADE = Region.Get("glade")
local RIM = Region.Get("rim")
local HOLLOW = Region.Get("hollow")
local NEST = Region.Get("nest")

-- Where the scenes stage their actors (written with the map by tools/maps/hollow_brood.py).
local at = {
  ashka_meet = { 266, 94 },
  chamber = { 341, 137 },
  frog_hop = { 82, 332 },
  hollow_c = { 258, 100 },
  kesh = { 56, 168 },
  nurse = { 337, 135 },
  nurse_out = { 346, 130 },
  open_reset = { 88, 284 },
  pool = { 244, 100 },
  q_chamber = { 326, 130 },
  rim_q = { 305, 130 },
  rim_t = { 305, 137 },
  s1 = { 342, 130 },
  s2 = { 337, 142 },
  s3 = { 343, 136 },
  sentry_fall = { 158, 203 },
  sentry_q = { 152, 200 },
  sentry_t = { 158, 195 },
  tiv_lead = { 91, 273 },
  tiv_meet = { 83, 294 },
  walk1 = { 78, 299 },
  walk2 = { 88, 284 },
  webs_q = { 72, 176 },
  webs_t = { 64, 175 },
}

-- The scenes' own effects (nil where the content has none).
local fx = {
  sentry_falls = "effect.scene.sentry-falls",
  ashka_rises = "effect.scene.ashka-rises",
  ashka_falls = "effect.scene.ashka-falls",
}

local function near(region)
  return QUEEN:IsInRegion(region) or TIV:IsInRegion(region)
end

local function all_dead(units)
  for _, u in ipairs(units) do
    if u:IsAlive() then
      return false
    end
  end
  return true
end

-- A line outside the scenes, once, when nobody else is speaking. True once said.
local function line(flag, unit, text, speaker)
  if Store.Get(flag) then
    return true
  end
  if Talk.IsBusy() or not unit:IsAlive() then
    return false
  end
  Store.Set(flag, true)
  Unit.Say(unit, text, { speaker = speaker })
  return true
end

-- A line for later: said once its time is up, as soon as nobody else is speaking.
local function line_after(seconds, flag, unit, text, speaker)
  Timer.After(seconds, "line." .. flag, { flag = flag, unit = unit, text = text, speaker = speaker })
end

-- What a scene may branch on, fixed as it starts.
local function play(name)
  Store.Set("tiv_ok", TIV:IsAlive())
  local x, y = QUEEN:GetPosition()
  Store.Set("qx", x)
  Store.Set("qy", y)
  Scene.Play(name)
end

-- The column walks to a point: the Queen in front, the others a step behind (a walk in a
-- scene ends short when the army stands in its way).
local function column(p)
  local x, y = p[1], p[2]
  QUEEN:IssueMove(x, y)
  for _, c in ipairs(COLUMN) do
    c[1]:IssueMove(x + c[2], y + c[3])
  end
end

-- Clicks on the frog (the easter egg counts them).
Event.On(Enum.Event.UnitClicked, function()
  Store.Set("frog.clicks", (Store.Get("frog.clicks") or 0) + 1)
end, { units = { FROG } })

Event.On(Enum.Event.MatchStart, function()
  Camera.FadeOut(0)
  play("opening")
  Timer.Every(5, "ravenous")
end)

-- The column falls with its Queen.
Event.On(Enum.Event.UnitDied, function()
  Match.Lose(P1)
end, { units = { QUEEN } })

-- A Reaver Queen starves without prey (Ravenous); the deep pool feeds Ashka until the
-- Queen comes for her.
Event.On(Enum.Event.Timer, function()
  if Store.Get("opened") and not Scene.GetPlaying() and not Store.Get("ashka_seen") and ASHKA:IsAlive() then
    ASHKA:Restore()
  end
end, { name = "ravenous" })

Event.On(Enum.Event.Timer, function(e)
  local l = e.data
  if not (l and l.flag) or not l.unit:IsAlive() then
    return
  end
  if Scene.GetPlaying() or not line(l.flag, l.unit, l.text, l.speaker) then
    Timer.After(0.1, e.name, l)
  end
end)

-- The webs are cleared: the lost patrol wakes, and Kesh's whistle is the Queen's.
Event.On(Enum.Event.UnitDied, function()
  if Store.Get("patrol_woken") or not all_dead(WEBS) then
    return
  end
  Store.Set("patrol_woken", true)
  Ai.Start(PATROL)
  if not QUEEN:AddItem("item.scout-whistle") then
    WHISTLE:Activate()
  end
end, { units = WEBS })

-- Mother Ashka falls: the closing plays where she lies (where the Queen stands, when she
-- was killed before she was ever seen up close).
Event.On(Enum.Event.UnitDied, function(e)
  local x, y = e.x, e.y
  if not Store.Get("ashka_seen") then
    x, y = QUEEN:GetPosition()
  end
  Store.Set("ax", x)
  Store.Set("ay", y)
end, { units = { ASHKA } })

-- The road, between scenes.
Event.On(Enum.Event.Tick, function()
  if not QUEEN:IsAlive() or Scene.GetPlaying() or not Store.Get("opened") then
    return
  end

  -- The end: Mother Ashka has fallen.
  if not ASHKA:IsAlive() and not Store.Get("closing") then
    Store.Set("closing", true)
    play("closing")
    return
  end

  -- 2. The mushroom circle.
  if not Store.Get("mushrooms") and Store.Get("caches") and QUEEN:IsInRegion(MUSHROOMS) then
    line("mushrooms", TIV, "line.hollow-brood.caplings-they-sleep-in-rings", "speaker.tiv")
  end

  -- 4. The dead sentry: one of the Hollow's watch staggers out of the ferns and falls.
  if not Store.Get("sentry_seen") and QUEEN:IsInRegion(SENTRY_POST) then
    Store.Set("sentry_seen", true)
    play("sentry")
    return
  end

  -- 5. The lost patrol.
  if not Store.Get("patrol_told") and (near(JUNCTION) or near(WEBS_MOUTH)) then
    if line("patrol_line", TIV, "line.hollow-brood.my-queen-my-brother-kesh", "speaker.tiv")
        or not TIV:IsAlive() then
      Store.Set("patrol_told", true)
      Objective.Begin("patrol")
    end
  end
  if Store.Get("patrol_woken") and not Store.Get("patrol_freed") then
    Store.Set("patrol_freed", true)
    play("patrol")
    return
  end

  -- 6. The sick pool.
  if not Store.Get("sick") and near(SICK_POOL) then
    if line("sick", QUEEN, "line.hollow-brood.it-shouldn-t-glow-like", "speaker.aurelith") then
      line_after(3.5, "sick2", TIV, "line.hollow-brood.those-are-hollow-ants-drinking", "speaker.tiv")
    end
  end

  -- Places along the way.
  if not Store.Get("spring") and near(SPRING) then
    line("spring", TIV, "line.hollow-brood.a-sap-spring-rest-here", "speaker.tiv")
  end
  if not Store.Get("husk") and near(HUSK) then
    line("husk", QUEEN, "line.hollow-brood.a-beetle-s-husk-and", "speaker.aurelith")
  end
  if not Store.Get("hornets") and near(HORNETS) then
    line("hornets", TIV, "line.hollow-brood.hornets-unless-you-want-the", "speaker.tiv")
  end
  -- 9. Secret: the Moonlit Hollow.
  if not Store.Get("glade") and QUEEN:IsInRegion(GLADE) then
    line("glade", QUEEN, "line.hollow-brood.an-old-broodkeepers-shrine-and", "speaker.aurelith")
  end

  -- 8. The rim: the Hollow comes into view once its picket is down, or the rubble breaks.
  if not Store.Get("rim") then
    if (near(RIM) and all_dead(RIM_PICKET)) or not RUBBLE:IsAlive() then
      Store.Set("rim", true)
      play("rim")
      return
    end
  elseif not Store.Get("found") and not RUBBLE:IsAlive() then
    if not Store.Get("survivors_woken") then
      Store.Set("survivors_woken", true)
      Ai.Start(SURVIVORS)
      return
    end
    Store.Set("found", true)
    play("survivors")
    return
  end

  -- 11. Mother Ashka, once the way down is clear.
  if not Store.Get("ashka_seen") and ASHKA:IsAlive() then
    if (near(HOLLOW) and all_dead(GATE)) or near(NEST) then
      Store.Set("ashka_seen", true)
      play("ashka")
      return
    end
  end

  -- 10. The easter egg: the frog on the lily pool, clicked ten times.
  if not Store.Get("frog") and FROG:IsAlive() and (Store.Get("frog.clicks") or 0) >= 10 then
    Store.Set("frog", true)
    play("frog")
  end
end)

-- The opening: fade in on the column already running along the root path; Tiv runs up.
function Scenes.opening()
  Scene.SetCinematic(true)
  Camera.Show("open-road", 0)
  column(at.walk1)
  Camera.FadeIn(2.5)
  Camera.Show("open-follow", 6)
  Scene.Wait(1.5)
  TIV:IssueMove(at.tiv_meet[1], at.tiv_meet[2])
  Scene.WaitArrived(QUEEN)
  Scene.WaitArrived(TIV)
  QUEEN:IssueFace(at.tiv_meet[1], at.tiv_meet[2])
  TIV:IssueFace(at.walk1[1], at.walk1[2])
  Scene.WaitFacing()
  Camera.Shot(Enum.Shot.Over, { QUEEN, TIV })
  Unit.Say(TIV, "line.hollow-brood.my-queen-the-hollow-s", { speaker = "speaker.tiv" })
  Unit.Say(TIV, "line.hollow-brood.we-sent-scouts-not-one", { speaker = "speaker.tiv" })
  Camera.Shot(Enum.Shot.Over, { TIV, QUEEN })
  Unit.Say(QUEEN, "line.hollow-brood.mother-ashka-would-never-let", { speaker = "speaker.aurelith" })
  Camera.Shot(Enum.Shot.Single, { QUEEN })
  QUEEN:PlayAnimation("spell")
  Unit.Say(QUEEN, "line.hollow-brood.then-we-go-and-ask", { speaker = "speaker.aurelith" })
  Camera.Show("open-wide", 3)
  column(at.walk2)
  TIV:IssueMove(at.tiv_lead[1], at.tiv_lead[2])
  Scene.Wait(2.5)
  Objective.Begin("reach")
  Store.Set("opened", true)
  -- 1. The caches by the road, a moment after the column sets off.
  line_after(1, "caches", TIV, "line.hollow-brood.hollow-caches-my-queen-their", "speaker.tiv")
  Scene.SetCinematic(false)
  Camera.Reset(1.5, at.walk2[1], at.walk2[2])
end

-- One of the Hollow's watch staggers out of the ferns towards them and falls.
function Scenes.sentry()
  Scene.SetCinematic(true)
  Camera.Show("sentry", 1.2)
  QUEEN:IssueMove(at.sentry_q[1], at.sentry_q[2])
  if Store.Get("tiv_ok") then
    TIV:IssueMove(at.sentry_t[1], at.sentry_t[2])
  end
  SENTRY:Activate()
  SENTRY:IssueMove(at.sentry_fall[1], at.sentry_fall[2])
  Scene.WaitArrived(QUEEN)
  QUEEN:IssueFace(at.sentry_fall[1], at.sentry_fall[2])
  Scene.WaitArrived(SENTRY)
  if Store.Get("tiv_ok") then
    Scene.WaitArrived(TIV)
    TIV:IssueFace(at.sentry_fall[1], at.sentry_fall[2])
  end
  if fx.sentry_falls then
    Effect.Play("sentry_falls", fx.sentry_falls, at.sentry_fall[1], at.sentry_fall[2])
  end
  SENTRY:Damage(5000)
  Camera.Shot(Enum.Shot.Single, { QUEEN })
  Unit.Say(QUEEN, "line.hollow-brood.this-was-one-of-ashka", { speaker = "speaker.aurelith" })
  if Store.Get("tiv_ok") then
    Camera.Shot(Enum.Shot.Over, { QUEEN, TIV })
    Unit.Say(TIV, "line.hollow-brood.split-open-as-if-something", { speaker = "speaker.tiv" })
    Camera.Shot(Enum.Shot.Over, { TIV, QUEEN })
  end
  Unit.Say(QUEEN, "line.hollow-brood.stay-close-whatever-did-this", { speaker = "speaker.aurelith" })
  Scene.SetCinematic(false)
  Camera.Reset(1.2)
end

-- The Queen comes to the webs' mouth; Tiv runs to his brother; Kesh turns from one to the other.
function Scenes.patrol()
  Scene.SetCinematic(true)
  Camera.Show("webs", 1.0)
  QUEEN:IssueMove(at.webs_q[1], at.webs_q[2])
  KESH:IssueFace(at.webs_q[1], at.webs_q[2])
  PATROL2:IssueFace(at.webs_q[1], at.webs_q[2])
  Scene.Wait(0.8)
  if Store.Get("tiv_ok") then
    TIV:IssueMove(at.webs_t[1], at.webs_t[2])
    KESH:IssueFace(at.webs_t[1], at.webs_t[2])
    Camera.Shot(Enum.Shot.Single, { KESH })
    Unit.Say(KESH, "line.hollow-brood.tiv-tiv-i-knew-you", { speaker = "speaker.kesh" })
    Scene.WaitArrived(TIV)
    TIV:IssueFace(at.kesh[1], at.kesh[2])
    Camera.Shot(Enum.Shot.Over, { KESH, TIV })
    Unit.Say(TIV, "line.hollow-brood.hold-still-brother-these-webs", { speaker = "speaker.tiv" })
    KESH:IssueFace(at.webs_q[1], at.webs_q[2])
  else
    Camera.Shot(Enum.Shot.Single, { KESH })
    Unit.Say(KESH, "line.hollow-brood.light-the-queen-s-light", { speaker = "speaker.kesh" })
  end
  Camera.Shot(Enum.Shot.Single, { KESH })
  Unit.Say(KESH, "line.hollow-brood.we-tracked-the-hollow-s", { speaker = "speaker.kesh" })
  QUEEN:IssueFace(at.kesh[1], at.kesh[2])
  Unit.Say(KESH, "line.hollow-brood.take-my-whistle-it-has", { speaker = "speaker.kesh" })
  Camera.Shot(Enum.Shot.Single, { QUEEN })
  Unit.Say(QUEEN, "line.hollow-brood.then-walk-home-with-us", { speaker = "speaker.aurelith" })
  KESH:SetOwner(P1)
  PATROL2:SetOwner(P1)
  if Store.Get("patrol_told") then
    Objective.Complete("patrol")
  end
  Scene.SetCinematic(false)
  Camera.Reset(1.2)
end

-- From the rim the Hollow lies still; someone is digging behind the fallen tunnel.
function Scenes.rim()
  Scene.SetCinematic(true)
  Camera.Show("rim-wide", 1.5)
  QUEEN:IssueMove(at.rim_q[1], at.rim_q[2])
  if Store.Get("tiv_ok") then
    TIV:IssueMove(at.rim_t[1], at.rim_t[2])
  end
  Scene.Wait(1.0)
  Unit.Say(QUEEN, "line.hollow-brood.the-hollow-its-nest-still", { speaker = "speaker.aurelith" })
  QUEEN:IssueFace(at.hollow_c[1], at.hollow_c[2])
  Camera.Shot(Enum.Shot.Single, { QUEEN })
  Unit.Say(QUEEN, "line.hollow-brood.but-nothing-down-there-moves", { speaker = "speaker.aurelith" })
  if Store.Get("tiv_ok") then
    TIV:IssueFace(at.chamber[1], at.chamber[2]) -- towards the fallen tunnel
    Camera.Shot(Enum.Shot.Single, { TIV })
    Unit.Say(TIV, "line.hollow-brood.listen-digging-my-queen-behind", { speaker = "speaker.tiv" })
    Camera.Shot(Enum.Shot.Single, { QUEEN })
  else
    Unit.Say(QUEEN, "line.hollow-brood.listen-someone-is-digging-behind", { speaker = "speaker.aurelith" })
  end
  Unit.Say(QUEEN, "line.hollow-brood.survivors-break-through-to-them", { speaker = "speaker.aurelith" })
  Objective.Complete("reach")
  Objective.Begin("survivors")
  Scene.SetCinematic(false)
  Camera.Reset(1.2, at.rim_q[1], at.rim_q[2])
end

-- The survivors come out of the chamber, kneel to their Queen, and join her.
function Scenes.survivors()
  Scene.SetCinematic(true)
  Camera.Show("chamber", 1.0)
  NURSE:IssueMove(at.nurse[1], at.nurse[2])
  SURVIVOR1:IssueMove(at.s1[1], at.s1[2])
  SURVIVOR2:IssueMove(at.s2[1], at.s2[2])
  SURVIVOR3:IssueMove(at.s3[1], at.s3[2])
  QUEEN:IssueMove(at.q_chamber[1], at.q_chamber[2])
  Scene.WaitArrived(NURSE)
  NURSE:IssueFace(at.q_chamber[1], at.q_chamber[2])
  QUEEN:IssueFace(at.nurse[1], at.nurse[2])
  SURVIVOR1:IssueFace(at.q_chamber[1], at.q_chamber[2])
  SURVIVOR2:IssueFace(at.q_chamber[1], at.q_chamber[2])
  SURVIVOR3:IssueFace(at.q_chamber[1], at.q_chamber[2])
  -- They kneel to her where their walks end; the transfers below stand them up.
  NURSE:PlayAnimation("kneel", true)
  SURVIVOR1:PlayAnimation("kneel", true)
  SURVIVOR2:PlayAnimation("kneel", true)
  SURVIVOR3:PlayAnimation("kneel", true)
  Camera.Shot(Enum.Shot.Over, { QUEEN, NURSE })
  Unit.Say(NURSE, "line.hollow-brood.queen-aurelith-you-came-we", { speaker = "speaker.nurse-ardi" })
  Camera.Shot(Enum.Shot.Over, { NURSE, QUEEN })
  Unit.Say(QUEEN, "line.hollow-brood.what-happened-here", { speaker = "speaker.aurelith" })
  Camera.Shot(Enum.Shot.Single, { NURSE })
  Unit.Say(NURSE, "line.hollow-brood.they-drank-from-the-deep", { speaker = "speaker.nurse-ardi" })
  Unit.Say(NURSE, "line.hollow-brood.mother-ashka-drank-first-and", { speaker = "speaker.nurse-ardi" })
  Camera.Shot(Enum.Shot.Single, { SURVIVOR1 })
  Unit.Say(SURVIVOR1, "line.hollow-brood.let-us-fight-beside-you", { speaker = "speaker.hollow-raider" })
  Camera.Shot(Enum.Shot.Single, { QUEEN })
  Unit.Say(QUEEN, "line.hollow-brood.then-come-all-of-you", { speaker = "speaker.aurelith" })
  SURVIVOR1:SetOwner(P1)
  SURVIVOR2:SetOwner(P1)
  SURVIVOR3:SetOwner(P1)
  NURSE:IssueMove(at.nurse_out[1], at.nurse_out[2])
  Objective.Complete("survivors")
  Objective.Begin("ashka")
  Scene.SetCinematic(false)
  Camera.Reset(1.2, at.q_chamber[1], at.q_chamber[2])
end

-- Ashka rises from the pool and turns to them, and does not know them.
function Scenes.ashka()
  Scene.SetCinematic(true)
  Camera.Show("hollow-wide", 1.0)
  Scene.Wait(1.0)
  Camera.Show("ashka", 0)
  if fx.ashka_rises then
    Effect.Play("ashka_rises", fx.ashka_rises, at.pool[1], at.pool[2])
  end
  ASHKA:PlayAnimation("spell")
  QUEEN:IssueFace(at.ashka_meet[1], at.ashka_meet[2])
  if Store.Get("tiv_ok") then
    TIV:IssueFace(at.ashka_meet[1], at.ashka_meet[2])
  end
  Scene.Wait(0.8)
  ASHKA:IssueMove(at.ashka_meet[1], at.ashka_meet[2])
  Scene.WaitArrived(ASHKA)
  ASHKA:IssueFace(Store.Get("qx"), Store.Get("qy"))
  Scene.WaitFacing(ASHKA)
  Camera.Shot(Enum.Shot.Over, { ASHKA, QUEEN })
  Unit.Say(QUEEN, "line.hollow-brood.mother-ashka-it-is-aurelith", { speaker = "speaker.aurelith" })
  Camera.Shot(Enum.Shot.Two, { QUEEN, ASHKA })
  Unit.Say(ASHKA, "line.hollow-brood.so-loud-the-song-is", { speaker = "speaker.mother-ashka" })
  if Store.Get("tiv_ok") then
    Camera.Shot(Enum.Shot.Two, { QUEEN, TIV })
    Unit.Say(TIV, "line.hollow-brood.she-doesn-t-know-you", { seconds = 3, speaker = "speaker.tiv" })
  end
  Camera.Shot(Enum.Shot.Over, { ASHKA, QUEEN })
  Unit.Say(QUEEN, "line.hollow-brood.then-i-will-help-her", { speaker = "speaker.aurelith" })
  if not Store.Get("found") then
    Objective.SetText("line.hollow-brood.put-mother-ashka-to-rest")
  end
  Scene.SetCinematic(false)
  Camera.Reset(1.0)
  -- Days without sleep have hollowed her: she comes at them already starving.
  ASHKA:Damage(1000)
  ASHKA:IssueAttackMove(Store.Get("qx"), Store.Get("qy"))
end

-- Ashka, lucid for a moment as she dies; Aurelith's vow.
function Scenes.closing()
  Scene.SetCinematic(true)
  -- From the side, the Queen standing over her; then the Queen past her, swearing.
  Camera.Show("closing", 0)
  Camera.Pan(Store.Get("ax") + 1.5, Store.Get("ay") + 1.5, 0)
  QUEEN:IssueMove(Store.Get("ax") + 3, Store.Get("ay") + 3)
  Scene.WaitArrived(QUEEN)
  QUEEN:IssueFace(Store.Get("ax"), Store.Get("ay"))
  Scene.WaitFacing(QUEEN)
  if fx.ashka_falls then
    Effect.Play("ashka_falls", fx.ashka_falls, Store.Get("ax"), Store.Get("ay"))
  end
  Talk.Show("speaker.mother-ashka", "unit.ants.reaver-queen", "line.hollow-brood.it-sang-to-us-we", { seconds = 6 })
  Scene.WaitLine()
  Camera.Shot(Enum.Shot.Single, { QUEEN })
  Unit.Say(QUEEN, "line.hollow-brood.no-ant-will-drink-like", { speaker = "speaker.aurelith" })
  Scene.Wait(1.5)
  Camera.FadeOut(2.5)
  Scene.Wait(2.5)
  if Store.Get("found") then
    Objective.Complete("ashka")
  end
  Match.Win(P1)
end

-- The tree frog, clicked ten times: it croaks, hops away and leaves a Heartseed.
function Scenes.frog()
  Unit.Say(FROG, "line.hollow-brood.rrrrribbit", { seconds = 2, speaker = "speaker.tree-frog" })
  FROG:PlayAnimation("attack")
  Scene.Wait(0.6)
  FROG:IssueMove(at.frog_hop[1], at.frog_hop[2])
  HEARTSEED:Activate()
end
