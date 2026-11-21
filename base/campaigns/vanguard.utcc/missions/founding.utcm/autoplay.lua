-- Founding, played by its plan (docs/campaign.md "Autoplay"): the colony is the skirmish
-- AI's, held to the mission's tech. The plan takes the Queen's column west and down into the
-- fern gully to the Hollow's stragglers, wakes the sleeping Alate on the way home, takes the
-- army over the sandbar and up onto the hornets' plateau for their hoard, then against the
-- ridge burrows and, once they are broken, over the root bridge into the den.

Hero{"queen"}
Economy(true)

-- The stragglers, at once: out along the west road, past the mushroom circle, down into the
-- gully and through the bog to their snail shell. They join, and everyone comes home past
-- the sleeping Alate: three clicks and it sneezes.
Go(176, 334)
Go(150, 360)
Go(128, 376)
Go(108, 408)
Go(80, 430)
Go(62, 436)
WaitObjective("strays", 30)
Go(128, 376)
Go(160, 332)
Go(198, 300)
Click("alate-sleeper", 3)
Go(246, 346)

-- The hornets' hoard: down the west mouth, over the sandbar and the island, up the north
-- ramp and onto their plateau, once the army has grown.
WaitClock(8)
Mass(10, 120)
Go(214, 240)
Go(271, 226)
Go(286, 190)
Go(290, 160)
Go(282, 96)
Go(236, 86)
WaitObjective("hoard", 90)
Pickup()
Go(290, 150)

-- The ridge burrows, then home and over the root bridge into the den.
WaitClock(12)
Push(330, 150)
WaitClock(14)
Push()
Go(352, 128)
Attack("burrow.ne.1")
Attack("burrow.ne.2")
Go(330, 150)
Go(124, 300)
Go(110, 250)
Go(106, 150)
Attack("burrow.nw")
WaitObjective("burrows")
