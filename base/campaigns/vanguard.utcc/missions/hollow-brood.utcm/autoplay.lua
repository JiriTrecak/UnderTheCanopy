-- The Hollow Brood, played by its plan (docs/campaign.md "Autoplay"): the Queen's column
-- takes the caches and the side places worth the detour (the Moonlit Hollow's lantern
-- too), frees the lost patrol, breaks through to the survivors and puts Mother Ashka to
-- rest. Scenes play out; the plan waits.

hero{"queen",
  learn = {"living-light", "cocoon", "one-body"},
  heal = "living-light", heal_below = 0.55,
  shield = "cocoon", shield_below = 0.4,
  potions = {"item.resin-salve", "item.trailkeeper-flask"}, potion_below = 0.35,
}

-- The frog on the lily pool's bank: ten clicks, a croak, and a Heartseed left behind.
go(80, 318)
click("frog", 10)
wait(3)
pickup()

-- The caches beside the road.
go(88, 292)
attack("cache.salve")
pickup()
go(84, 278)
attack("cache.dew")
pickup()

-- The mushroom glade, then the junction and the lost patrol in the old webs.
go(94, 262)
go(106, 232)
go(76, 176)
wait_objective("patrol", 60)
pickup()

-- The old burrow beyond the webs, and its flask.
go(62, 120)
attack("cache.burrow")
pickup()

-- Back to the road, over the ford, past the dead sentry.
go(106, 232)
go(138, 208)
go(152, 200)

-- The sap spring and the beetle wreck's crate down the spur; rest at the spring.
go(172, 220)
go(222, 258)
attack("crate.husk")
pickup()
go(172, 220)
wait(20)

-- The falls and the sick pool, the climb onto the rim and the slingers at its top.
go(176, 178)
go(190, 160)
go(214, 150)
go(232, 156)

-- Along the rim to the picket, then through the rubble to the survivors.
go(280, 162)
go(305, 130)
go(326, 130)
attack("rubble")
wait_objective("survivors", 60)
go(330, 128)
wait(25)

-- The Moonlit Hollow, past the rim's end: the Queen alone for the shrine's lantern.
go(300, 78)
go(288, 46, "hero")
pickup("lantern")
go(300, 78)

-- Down into the Hollow, and Mother Ashka.
go(276, 88)
go(262, 96)
wait_objective("ashka", 240)
