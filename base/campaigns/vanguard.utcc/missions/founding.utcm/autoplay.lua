-- Founding, played by its plan (docs/campaign.md "Autoplay"): the colony is the skirmish
-- AI's, held to the mission's tech. The plan takes the Queen's column west and down into the
-- fern gully to the Hollow's stragglers, wakes the sleeping Alate on the way home, takes the
-- army over the sandbar and up onto the hornets' plateau for their hoard, then against the
-- ridge burrows and, once they are broken, over the root bridge into the den.

hero{"queen"}
economy(true)

-- The stragglers, at once: out along the west road, past the mushroom circle, down into the
-- gully and through the bog to their snail shell. They join, and everyone comes home past
-- the sleeping Alate: three clicks and it sneezes.
go(176, 334)
go(150, 360)
go(128, 376)
go(108, 408)
go(80, 430)
go(62, 436)
wait_objective("strays", 30)
go(128, 376)
go(160, 332)
go(198, 300)
click("alate-sleeper", 3)
go(246, 346)

-- The hornets' hoard: down the west mouth, over the sandbar and the island, up the north
-- ramp and onto their plateau, once the army has grown.
wait_clock(8)
mass(10, 120)
go(214, 240)
go(271, 226)
go(286, 190)
go(290, 160)
go(282, 96)
go(236, 86)
wait_objective("hoard", 90)
pickup()
go(290, 150)

-- The ridge burrows, then home and over the root bridge into the den.
wait_clock(12)
push(330, 150)
wait_clock(14)
push()
go(352, 128)
attack("burrow.ne.1")
attack("burrow.ne.2")
go(330, 150)
go(124, 300)
go(110, 250)
go(106, 150)
attack("burrow.nw")
wait_objective("burrows")
