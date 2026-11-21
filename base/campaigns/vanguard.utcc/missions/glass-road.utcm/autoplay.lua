-- The Glass Road, played by its plan (docs/campaign.md "Autoplay"): the camp is the
-- skirmish AI's, held to the mission's tech. The plan
-- 1. breaks the rubble at the camp's north-west edge (the old tunnel's secret);
-- 2. takes the west outpost on the road, wakes the engineer by the toll house, crosses the
--    causeway, takes the east outpost at the main ramp's foot and clears the briar;
-- 3. brings the Queen to the gate with thirty at her back (Vosk's parley);
-- 4. sends the Queen home while the army breaks the forecourt, the gate and the station,
--    the War Lodge first so its garrison stops coming back, the Alembic by the
--    condenser, then the Great Bastion (the Engine Yard is left standing), the Queen
--    coming up to the terrace once the lodge is down;
-- 5. brings her to the condenser.

hero{"queen"}
economy(true)

-- 1. The old tunnel, behind the rubble north-west of the camp.
wait_clock(1)
go(92, 398)
attack("tunnel.rubble")

-- 2. The road's west outpost, the engineer, the east outpost, the briar amber.
wait_clock(9)
mass(18, 4 * 60)
go(140, 340)
attack("outpost.west.arc")
attack("outpost.west.tower.0")
attack("outpost.west.tower.1")
go(222, 360)
if wait_until(function() return alive("engineer") ~= nil end, 60) then
  click("engineer", 3)
end
mass(20, 3 * 60)
go(300, 332)
keep("queen", 300, 334)
go(352, 322)
attack("outpost.east.arc")
attack("outpost.east.tower.0")
attack("outpost.east.tower.1")
keep("queen")
go(440, 306)
wait_objective("briar", 90)

-- 3. The gate: the Queen before it with the army; the forecourt's towers first.
mass(30, 5 * 60)
go(400, 270)
attack("forecourt.arc.0")
attack("forecourt.arc.1")
go(439, 222, "walk")
wait_objective("speak", 60)

-- 4. The Queen goes home while the army breaks in: her fall would lose it all. The gate,
--    then straight for the War Lodge (its garrison stops coming back), the Bastion.
keep("queen", 112, 420)
mass(36, 4 * 60)
go(400, 270)
go(439, 226)
attack("station.gate")
attack("station.gate.1")
attack("station.lodge")
while alive("station.lodge") ~= false do
  mass(30, 2 * 60)
  go(439, 226)
  go(452, 176)
  attack("station.lodge")
end
-- The lodge trained the waves: with it broken the road is quiet, and she waits on the terrace.
keep("queen", 412, 236)
-- Inside, the army walks through the yard to each building in turn, reinforcements
-- following behind a standing push.
push(430, 100, 20)
while alive("station.alembic") ~= false do
  go(450, 150)
  go(430, 100)
  attack("station.alembic")
end
push(456, 100, 20)
while alive("station.bastion") ~= false do
  go(450, 140)
  go(452, 100)
  attack("station.bastion")
end
push()
go(470, 100)

-- 5. The condenser: the Queen comes back while the army breaks the Engine Yard east of it,
--    clear of her way in.
keep("queen", 430, 86)
push(476, 100, 6)
while objective("condenser") ~= "completed" do
  attack("station.yard")
  wait(15)
end
