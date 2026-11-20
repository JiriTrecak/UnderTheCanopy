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
-- they branch only on variables set before they play.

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
  return mission.in_region("queen", region) or mission.in_region("tiv", region)
end

local function all_dead(ids)
  for i = 1, #ids do
    if mission.alive(ids[i]) then
      return false
    end
  end
  return true
end

-- A line outside the scenes, once, when nobody else is speaking. True once said.
local function line(flag, unit, text, name)
  if mission.get(flag) then
    return true
  end
  if mission.dialogue_busy() or not mission.alive(unit) then
    return false
  end
  mission.set(flag, true)
  mission.speak(unit, text, nil, name)
  return true
end

-- What a scene may branch on, fixed as it starts.
local function play(name)
  mission.set("tiv_ok", mission.alive("tiv"))
  local x, y = mission.position("queen")
  mission.set("qx", x)
  mission.set("qy", y)
  mission.play(name)
end

-- A shot on a unit where it stands now: a saved camera's angle, panned onto it (a walk in a
-- scene ends short when the army stands in its way).
local function column(p)
  local x, y = p[1], p[2]
  mission.move("queen", x, y)
  mission.move("raider.1", x - 5, y + 3)
  mission.move("raider.2", x - 2, y + 7)
  mission.move("raider.3", x - 9, y + 6)
  mission.move("raider.4", x - 6, y + 10)
  mission.move("needler.1", x - 12, y + 10)
  mission.move("needler.2", x - 9, y + 14)
end

function on_start()
  mission.fade_out(0)
  play("opening")
end

function on_tick()
  if not mission.alive("queen") then
    mission.lose()
    return
  end
  if mission.playing() then
    return
  end
  if not mission.get("opened") then
    return
  end

  -- A Reaver Queen starves without prey (Ravenous); the deep pool feeds Ashka until the
  -- Queen comes for her.
  if not mission.get("ashka_seen") and mission.tick() % 200 == 0 and mission.alive("ashka") then
    mission.recover("ashka")
  end

  -- The end: Mother Ashka falls.
  if mission.get("ashka_seen") then
    if mission.alive("ashka") then
      local x, y = mission.position("ashka")
      mission.set("ax", x)
      mission.set("ay", y)
    elseif not mission.get("closing") then
      mission.set("closing", true)
      play("closing")
      return
    end
  elseif not mission.alive("ashka") and not mission.get("closing") then
    -- Killed before she was ever seen up close.
    local x, y = mission.position("queen")
    mission.set("ax", x)
    mission.set("ay", y)
    mission.set("closing", true)
    play("closing")
    return
  end

  -- 1. The caches by the road.
  if not mission.get("caches") and mission.tick() > (mission.get("opened_at") or 0) + 40 then
    line("caches", "tiv", "line.hollow-brood.hollow-caches-my-queen-their", "speaker.tiv")
  end

  -- 2. The mushroom circle.
  if not mission.get("mushrooms") and mission.get("caches") and mission.in_region("queen", "mushrooms") then
    line("mushrooms", "tiv", "line.hollow-brood.caplings-they-sleep-in-rings", "speaker.tiv")
  end

  -- 4. The dead sentry: one of the Hollow's watch staggers out of the ferns and falls.
  if not mission.get("sentry_seen") and mission.in_region("queen", "sentry") then
    mission.set("sentry_seen", true)
    play("sentry")
    return
  end

  -- 5. The lost patrol.
  if not mission.get("patrol_told") and (near("junction") or near("webs")) then
    if line("patrol_line", "tiv", "line.hollow-brood.my-queen-my-brother-kesh", "speaker.tiv")
        or not mission.alive("tiv") then
      mission.set("patrol_told", true)
      mission.begin_objective("patrol")
    end
  end
  if not mission.get("patrol_woken") and all_dead({ "webs.0", "webs.1", "webs.spitter.0" }) then
    mission.set("patrol_woken", true)
    mission.ai_wake(4)
    if not mission.give_item("queen", "item.scout-whistle") then
      mission.spawn("whistle")
    end
    return
  end
  if mission.get("patrol_woken") and not mission.get("patrol_freed") then
    mission.set("patrol_freed", true)
    play("patrol")
    return
  end

  -- 6. The sick pool.
  if not mission.get("sick") and near("sick") then
    if line("sick", "queen", "line.hollow-brood.it-shouldn-t-glow-like", "speaker.aurelith") then
      mission.set("sick_at", mission.tick())
    end
  end
  if mission.get("sick_at") and not mission.get("sick2") and mission.tick() > mission.get("sick_at") + 140 then
    line("sick2", "tiv", "line.hollow-brood.those-are-hollow-ants-drinking", "speaker.tiv")
  end

  -- Places along the way.
  if not mission.get("spring") and near("spring") then
    line("spring", "tiv", "line.hollow-brood.a-sap-spring-rest-here", "speaker.tiv")
  end
  if not mission.get("husk") and near("husk") then
    line("husk", "queen", "line.hollow-brood.a-beetle-s-husk-and", "speaker.aurelith")
  end
  if not mission.get("hornets") and near("hornets") then
    line("hornets", "tiv", "line.hollow-brood.hornets-unless-you-want-the", "speaker.tiv")
  end
  -- 9. Secret: the Moonlit Hollow.
  if not mission.get("glade") and mission.in_region("queen", "glade") then
    line("glade", "queen", "line.hollow-brood.an-old-broodkeepers-shrine-and", "speaker.aurelith")
  end

  -- 8. The rim: the Hollow comes into view once its picket is down, or the rubble breaks.
  if not mission.get("rim") then
    if (near("rim") and all_dead({ "feral.rim.1", "feral.rim.2" })) or not mission.alive("rubble") then
      mission.set("rim", true)
      play("rim")
      return
    end
  elseif not mission.get("found") and not mission.alive("rubble") then
    if not mission.get("survivors_woken") then
      mission.set("survivors_woken", true)
      mission.ai_wake(3)
      return
    end
    mission.set("found", true)
    play("survivors")
    return
  end

  -- 11. Mother Ashka, once the way down is clear.
  if not mission.get("ashka_seen") and mission.alive("ashka") then
    if (near("hollow") and all_dead({ "feral.gate.1", "feral.gate.2", "feral.gate.3" })) or near("nest") then
      mission.set("ashka_seen", true)
      local x, y = mission.position("ashka")
      mission.set("ax", x)
      mission.set("ay", y)
      play("ashka")
      return
    end
  end

  -- 10. The easter egg: the frog on the lily pool, clicked ten times.
  if not mission.get("frog") and mission.alive("frog") and mission.clicks("frog") >= 10 then
    mission.set("frog", true)
    play("frog")
  end
end

-- The opening: fade in on the column already running along the root path; Tiv runs up.
function scenes.opening()
  mission.cinematic(true)
  mission.camera_to("open-road", 0)
  column(at.walk1)
  mission.fade_in(2.5)
  mission.camera_to("open-follow", 6)
  mission.wait(1.5)
  mission.move("tiv", at.tiv_meet[1], at.tiv_meet[2])
  mission.wait_arrived("queen")
  mission.wait_arrived("tiv")
  mission.face("queen", at.tiv_meet[1], at.tiv_meet[2])
  mission.face("tiv", at.walk1[1], at.walk1[2])
  mission.wait_facing()
  mission.shot("over", "queen", "tiv")
  mission.speak("tiv", "line.hollow-brood.my-queen-the-hollow-s", nil, "speaker.tiv")
  mission.speak("tiv", "line.hollow-brood.we-sent-scouts-not-one", nil, "speaker.tiv")
  mission.shot("over", "tiv", "queen")
  mission.speak("queen", "line.hollow-brood.mother-ashka-would-never-let", nil, "speaker.aurelith")
  mission.shot("single", "queen")
  mission.animate("queen", "spell")
  mission.speak("queen", "line.hollow-brood.then-we-go-and-ask", nil, "speaker.aurelith")
  mission.camera_to("open-wide", 3)
  column(at.walk2)
  mission.move("tiv", at.tiv_lead[1], at.tiv_lead[2])
  mission.wait(2.5)
  mission.begin_objective("reach")
  mission.set("opened", true)
  mission.set("opened_at", mission.tick())
  mission.cinematic(false)
  mission.camera_reset(1.5, at.walk2[1], at.walk2[2])
end

-- One of the Hollow's watch staggers out of the ferns towards them and falls.
function scenes.sentry()
  mission.cinematic(true)
  mission.camera_to("sentry", 1.2)
  mission.move("queen", at.sentry_q[1], at.sentry_q[2])
  if mission.get("tiv_ok") then
    mission.move("tiv", at.sentry_t[1], at.sentry_t[2])
  end
  mission.spawn("sentry")
  mission.move("sentry", at.sentry_fall[1], at.sentry_fall[2])
  mission.wait_arrived("queen")
  mission.face("queen", at.sentry_fall[1], at.sentry_fall[2])
  mission.wait_arrived("sentry")
  if mission.get("tiv_ok") then
    mission.wait_arrived("tiv")
    mission.face("tiv", at.sentry_fall[1], at.sentry_fall[2])
  end
  if fx.sentry_falls then
    mission.effect_at("sentry_falls", fx.sentry_falls, at.sentry_fall[1], at.sentry_fall[2])
  end
  mission.damage("sentry", 5000)
  mission.shot("single", "queen")
  mission.speak("queen", "line.hollow-brood.this-was-one-of-ashka", nil, "speaker.aurelith")
  if mission.get("tiv_ok") then
    mission.shot("over", "queen", "tiv")
    mission.speak("tiv", "line.hollow-brood.split-open-as-if-something", nil, "speaker.tiv")
    mission.shot("over", "tiv", "queen")
  end
  mission.speak("queen", "line.hollow-brood.stay-close-whatever-did-this", nil, "speaker.aurelith")
  mission.cinematic(false)
  mission.camera_reset(1.2)
end

-- The Queen comes to the webs' mouth; Tiv runs to his brother; Kesh turns from one to the other.
function scenes.patrol()
  mission.cinematic(true)
  mission.camera_to("webs", 1.0)
  mission.move("queen", at.webs_q[1], at.webs_q[2])
  mission.face("patrol.kesh", at.webs_q[1], at.webs_q[2])
  mission.face("patrol.2", at.webs_q[1], at.webs_q[2])
  mission.wait(0.8)
  if mission.get("tiv_ok") then
    mission.move("tiv", at.webs_t[1], at.webs_t[2])
    mission.face("patrol.kesh", at.webs_t[1], at.webs_t[2])
    mission.shot("single", "patrol.kesh")
    mission.speak("patrol.kesh", "line.hollow-brood.tiv-tiv-i-knew-you", nil, "speaker.kesh")
    mission.wait_arrived("tiv")
    mission.face("tiv", at.kesh[1], at.kesh[2])
    mission.shot("over", "patrol.kesh", "tiv")
    mission.speak("tiv", "line.hollow-brood.hold-still-brother-these-webs", nil, "speaker.tiv")
    mission.face("patrol.kesh", at.webs_q[1], at.webs_q[2])
  else
    mission.shot("single", "patrol.kesh")
    mission.speak("patrol.kesh", "line.hollow-brood.light-the-queen-s-light", nil, "speaker.kesh")
  end
  mission.shot("single", "patrol.kesh")
  mission.speak("patrol.kesh", "line.hollow-brood.we-tracked-the-hollow-s", nil, "speaker.kesh")
  mission.face("queen", at.kesh[1], at.kesh[2])
  mission.speak("patrol.kesh", "line.hollow-brood.take-my-whistle-it-has", nil, "speaker.kesh")
  mission.shot("single", "queen")
  mission.speak("queen", "line.hollow-brood.then-walk-home-with-us", nil, "speaker.aurelith")
  mission.transfer("patrol.kesh", "player.1")
  mission.transfer("patrol.2", "player.1")
  if mission.get("patrol_told") then
    mission.complete_objective("patrol")
  end
  mission.cinematic(false)
  mission.camera_reset(1.2)
end

function scenes.rim()
  mission.cinematic(true)
  mission.camera_to("rim-wide", 1.5)
  mission.move("queen", at.rim_q[1], at.rim_q[2])
  if mission.get("tiv_ok") then
    mission.move("tiv", at.rim_t[1], at.rim_t[2])
  end
  mission.wait(1.0)
  mission.speak("queen", "line.hollow-brood.the-hollow-its-nest-still", nil, "speaker.aurelith")
  mission.face("queen", at.hollow_c[1], at.hollow_c[2])
  mission.shot("single", "queen")
  mission.speak("queen", "line.hollow-brood.but-nothing-down-there-moves", nil, "speaker.aurelith")
  if mission.get("tiv_ok") then
    mission.face("tiv", at.chamber[1], at.chamber[2]) -- towards the fallen tunnel
    mission.shot("single", "tiv")
    mission.speak("tiv", "line.hollow-brood.listen-digging-my-queen-behind", nil, "speaker.tiv")
    mission.shot("single", "queen")
  else
    mission.speak("queen", "line.hollow-brood.listen-someone-is-digging-behind", nil, "speaker.aurelith")
  end
  mission.speak("queen", "line.hollow-brood.survivors-break-through-to-them", nil, "speaker.aurelith")
  mission.complete_objective("reach")
  mission.begin_objective("survivors")
  mission.cinematic(false)
  mission.camera_reset(1.2, at.rim_q[1], at.rim_q[2])
end

function scenes.survivors()
  mission.cinematic(true)
  mission.camera_to("chamber", 1.0)
  mission.move("nurse", at.nurse[1], at.nurse[2])
  mission.move("survivor.1", at.s1[1], at.s1[2])
  mission.move("survivor.2", at.s2[1], at.s2[2])
  mission.move("survivor.3", at.s3[1], at.s3[2])
  mission.move("queen", at.q_chamber[1], at.q_chamber[2])
  mission.wait_arrived("nurse")
  mission.face("nurse", at.q_chamber[1], at.q_chamber[2])
  mission.face("queen", at.nurse[1], at.nurse[2])
  mission.face("survivor.1", at.q_chamber[1], at.q_chamber[2])
  mission.face("survivor.2", at.q_chamber[1], at.q_chamber[2])
  mission.face("survivor.3", at.q_chamber[1], at.q_chamber[2])
  -- They kneel to her where their walks end; the transfers below stand them up.
  mission.animate("nurse", "kneel", true)
  mission.animate("survivor.1", "kneel", true)
  mission.animate("survivor.2", "kneel", true)
  mission.animate("survivor.3", "kneel", true)
  mission.shot("over", "queen", "nurse")
  mission.speak("nurse", "line.hollow-brood.queen-aurelith-you-came-we", nil, "speaker.nurse-ardi")
  mission.shot("over", "nurse", "queen")
  mission.speak("queen", "line.hollow-brood.what-happened-here", nil, "speaker.aurelith")
  mission.shot("single", "nurse")
  mission.speak("nurse", "line.hollow-brood.they-drank-from-the-deep", nil, "speaker.nurse-ardi")
  mission.speak("nurse", "line.hollow-brood.mother-ashka-drank-first-and", nil, "speaker.nurse-ardi")
  mission.shot("single", "survivor.1")
  mission.speak("survivor.1", "line.hollow-brood.let-us-fight-beside-you", nil, "speaker.hollow-raider")
  mission.shot("single", "queen")
  mission.speak("queen", "line.hollow-brood.then-come-all-of-you", nil, "speaker.aurelith")
  mission.transfer("survivor.1", "player.1")
  mission.transfer("survivor.2", "player.1")
  mission.transfer("survivor.3", "player.1")
  mission.move("nurse", at.nurse_out[1], at.nurse_out[2])
  mission.complete_objective("survivors")
  mission.begin_objective("ashka")
  mission.cinematic(false)
  mission.camera_reset(1.2, at.q_chamber[1], at.q_chamber[2])
end

-- Ashka rises from the pool and turns to them, and does not know them.
function scenes.ashka()
  mission.cinematic(true)
  mission.camera_to("hollow-wide", 1.0)
  mission.wait(1.0)
  mission.camera_to("ashka", 0)
  if fx.ashka_rises then
    mission.effect_at("ashka_rises", fx.ashka_rises, at.pool[1], at.pool[2])
  end
  mission.animate("ashka", "spell")
  mission.face("queen", at.ashka_meet[1], at.ashka_meet[2])
  if mission.get("tiv_ok") then
    mission.face("tiv", at.ashka_meet[1], at.ashka_meet[2])
  end
  mission.wait(0.8)
  mission.move("ashka", at.ashka_meet[1], at.ashka_meet[2])
  mission.wait_arrived("ashka")
  mission.face("ashka", mission.get("qx"), mission.get("qy"))
  mission.wait_facing("ashka")
  mission.shot("over", "ashka", "queen")
  mission.speak("queen", "line.hollow-brood.mother-ashka-it-is-aurelith", nil, "speaker.aurelith")
  mission.shot("two", "queen", "ashka")
  mission.speak("ashka", "line.hollow-brood.so-loud-the-song-is", nil, "speaker.mother-ashka")
  if mission.get("tiv_ok") then
    mission.shot("two", "queen", "tiv")
    mission.speak("tiv", "line.hollow-brood.she-doesn-t-know-you", 3, "speaker.tiv")
  end
  mission.shot("over", "ashka", "queen")
  mission.speak("queen", "line.hollow-brood.then-i-will-help-her", nil, "speaker.aurelith")
  if not mission.get("found") then
    mission.objective("line.hollow-brood.put-mother-ashka-to-rest")
  end
  mission.cinematic(false)
  mission.camera_reset(1.0)
  -- Days without sleep have hollowed her: she comes at them already starving.
  mission.damage("ashka", 1000)
  mission.attack_move("ashka", mission.get("qx"), mission.get("qy"))
end

-- Ashka, lucid for a moment as she dies; Aurelith's vow.
function scenes.closing()
  mission.cinematic(true)
  -- From the side, the Queen standing over her; then the Queen past her, swearing.
  mission.camera_to("closing", 0)
  mission.camera_pan(mission.get("ax") + 1.5, mission.get("ay") + 1.5, 0)
  mission.move("queen", mission.get("ax") + 3, mission.get("ay") + 3)
  mission.wait_arrived("queen")
  mission.face("queen", mission.get("ax"), mission.get("ay"))
  mission.wait_facing("queen")
  if fx.ashka_falls then
    mission.effect_at("ashka_falls", fx.ashka_falls, mission.get("ax"), mission.get("ay"))
  end
  mission.say("speaker.mother-ashka", "unit.ants.reaver-queen", "line.hollow-brood.it-sang-to-us-we", 6)
  mission.wait_line()
  mission.shot("single", "queen")
  mission.speak("queen", "line.hollow-brood.no-ant-will-drink-like", nil, "speaker.aurelith")
  mission.wait(1.5)
  mission.fade_out(2.5)
  mission.wait(2.5)
  if mission.get("found") then
    mission.complete_objective("ashka")
  end
  mission.win()
end

-- The tree frog, clicked ten times: it croaks, hops away and leaves a Heartseed.
function scenes.frog()
  mission.speak("frog", "line.hollow-brood.rrrrribbit", 2, "speaker.tree-frog")
  mission.animate("frog", "attack")
  mission.wait(0.6)
  mission.move("frog", at.frog_hop[1], at.frog_hop[2])
  mission.spawn("heartseed")
end
