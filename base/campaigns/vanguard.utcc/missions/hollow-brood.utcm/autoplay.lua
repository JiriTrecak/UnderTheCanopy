-- The Hollow Brood, played by its plan (docs/campaign.md "Autoplay"): the Queen's column
-- takes the caches and the side places worth the detour (the Moonlit Hollow's lantern
-- too), frees the lost patrol, breaks through to the survivors and puts Mother Ashka to
-- rest. Scenes play out; the plan waits.

Hero{"queen",
  learn = {"living-light", "cocoon", "one-body"},
  heal = "living-light", heal_below = 0.55,
  shield = "cocoon", shield_below = 0.4,
  potions = {"item.resin-salve", "item.trailkeeper-flask"}, potion_below = 0.35,
}

-- The frog on the lily pool's bank: ten clicks, a croak, and a Heartseed left behind.
Go(80, 318)
Click("frog", 10)
Wait(3)
Pickup()

-- The caches beside the road.
Go(88, 292)
Attack("cache.salve")
Pickup()
Go(84, 278)
Attack("cache.dew")
Pickup()

-- The mushroom glade, then the junction and the lost patrol in the old webs.
Go(94, 262)
Go(106, 232)
Go(76, 176)
WaitObjective("patrol", 60)
Pickup()

-- The old burrow beyond the webs, and its flask.
Go(62, 120)
Attack("cache.burrow")
Pickup()

-- Back to the road, over the ford, past the dead sentry.
Go(106, 232)
Go(138, 208)
Go(152, 200)

-- The sap spring and the beetle wreck's crate down the spur; rest at the spring.
Go(172, 220)
Go(222, 258)
Attack("crate.husk")
Pickup()
Go(172, 220)
Wait(20)

-- The falls and the sick pool, the climb onto the rim and the slingers at its top.
Go(176, 178)
Go(190, 160)
Go(214, 150)
Go(232, 156)

-- Along the rim to the picket, then through the rubble to the survivors.
Go(280, 162)
Go(305, 130)
Go(326, 130)
Attack("rubble")
WaitObjective("survivors", 60)
Go(330, 128)
Wait(25)

-- The Moonlit Hollow, past the rim's end: the Queen alone for the shrine's lantern.
Go(300, 78)
Go(288, 46, "hero")
Pickup("lantern")
Go(300, 78)

-- Down into the Hollow, and Mother Ashka.
Go(276, 88)
Go(262, 96)
WaitObjective("ashka", 240)
