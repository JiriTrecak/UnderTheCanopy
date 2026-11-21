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

Hero{"queen"}
Economy(true)

-- 1. The old tunnel, behind the rubble north-west of the camp.
WaitClock(1)
Go(92, 398)
Attack("tunnel.rubble")

-- 2. The road's west outpost, the engineer, the east outpost, the briar amber.
WaitClock(9)
Mass(18, 4 * 60)
Go(140, 340)
Attack("outpost.west.arc")
Attack("outpost.west.tower.0")
Attack("outpost.west.tower.1")
Go(222, 360)
if WaitUntil(function() return IsAlive("engineer") ~= nil end, 60) then
  Click("engineer", 3)
end
Mass(20, 3 * 60)
Go(300, 332)
Keep("queen", 300, 334)
Go(352, 322)
Attack("outpost.east.arc")
Attack("outpost.east.tower.0")
Attack("outpost.east.tower.1")
Keep("queen")
Go(440, 306)
WaitObjective("briar", 90)

-- 3. The gate: the Queen before it with the army; the forecourt's towers first.
Mass(30, 5 * 60)
Go(400, 270)
Attack("forecourt.arc.0")
Attack("forecourt.arc.1")
Go(439, 222, "walk")
WaitObjective("speak", 60)

-- 4. The Queen goes home while the army breaks in: her fall would lose it all. The gate,
--    then straight for the War Lodge (its garrison stops coming back), the Bastion.
Keep("queen", 112, 420)
Mass(36, 4 * 60)
Go(400, 270)
Go(439, 226)
Attack("station.gate")
Attack("station.gate.1")
Attack("station.lodge")
while IsAlive("station.lodge") ~= false do
  Mass(30, 2 * 60)
  Go(439, 226)
  Go(452, 176)
  Attack("station.lodge")
end
-- The lodge trained the waves: with it broken the road is quiet, and she waits on the terrace.
Keep("queen", 412, 236)
-- Inside, the army walks through the yard to each building in turn, reinforcements
-- following behind a standing push.
Push(430, 100, 20)
while IsAlive("station.alembic") ~= false do
  Go(450, 150)
  Go(430, 100)
  Attack("station.alembic")
end
Push(456, 100, 20)
while IsAlive("station.bastion") ~= false do
  Go(450, 140)
  Go(452, 100)
  Attack("station.bastion")
end
Push()
Go(470, 100)

-- 5. The condenser: the Queen comes back while the army breaks the Engine Yard east of it,
--    clear of her way in.
Keep("queen", 430, 86)
Push(476, 100, 6)
while GetObjective("condenser") ~= "completed" do
  Attack("station.yard")
  Wait(15)
end
