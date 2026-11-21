# The story

Agreed with Jiri, 2026-10-21 (the arc is his; the twelve steps and the first three missions are proposals to play and revise). Names must be as memorable as Arthas or Sylvanas: short, singular, their sound fitting the character, and able to survive the fall. The campaign system is [campaign](campaign.md).

## The forest and the substance

The forest runs on **substance**: a living, liquid light that wells up from the roots, glowing blue to violet. It gives power to everything that touches it, and it has a mind of its own. It is patient.

- **The beetles** never let it into their bodies. They keep it in glass, coil it in machines and live by their engines. They are the forest's engineers, and they think the other races fools.
- **The bees** are a holy order. They take substance only through ritual, which changes their bodies slowly, deliberately, under rule. They are the only ones who understand what it is.
- **The ants** take it raw, and have for generations. Their broods are addicted; their bodies mutate, every generation further: the Bursters, the Honeypots, the Reaver Queens are what substance makes of ants.

## The trilogy

1. **The ants: the fall.** A young queen sees what substance has done to the other broods and sets out to master it, so that no ant has to mutate again. She learns the beetles' glass and the bees' rites, takes what they will not give, and finally walks into **the Wellspring**, the great source beneath the forest, to command it. She believes she has succeeded. The substance has waited for exactly this: it takes her, and through her the whole forest.
2. **The beetles: the ruin.** The forest after the fall: corruption everywhere, the beetles' machines failing or turning, their engineers fighting to survive in a world gone wrong, and asking whether they can keep using substance at all.
3. **The bees: the cure.** The order that understood substance all along: finding how to cleanse it, fighting the corrupted Queen, and ending the corruption.

The ants' art stays bio-magic (living light, blossoms, never corruption) until the fall: the first time the player sees corruption's look is the twist. The Reaver Queen, the ants' mutated ultimate, foreshadows what the Queen becomes.

## Characters

- **Queen Aurelith**, the young queen, the protagonist (hero: `unit.ants.queen`). Her name means "golden stone", which is what amber is: the colony's treasure. Compassionate, fierce, certain. Her goal is good; her pride is her flaw. After the fall she is *Aurelith of the Wellspring*.
- **Oleander**, the Royal Alchemist (hero: `unit.ants.royal-alchemist`), named for the flower that is beautiful and poisonous. He distils substance in his own body and knows more than he says: the Queen's guide and enabler.
- **General Korrath**, the army-ant marshal (hero: `unit.ants.marshal`). Served the Queen's mother. Loyal, sceptical, the one who sees what is happening. He survives her, to appear later.
- **Tiv**, a young scout of Aurelith's guard (a Raider): the player's eyes in the first mission.
- **Mother Ashka**, the matron of the Hollow Brood, mutated beyond recognition.
- **Coilkeeper Vosk**, the beetle savant who keeps the condenser on the Glass Road (hero: `unit.beetles.coilkeeper`).

## The ant campaign: twelve missions

| Step | Kind | Title | What happens |
|---|---|---|---|
| 1 | Chapter | Prologue | |
| 2 | Story | The Broods | The colony, the young queen, what substance does to the broods |
| 3 | Mission | **The Hollow Brood** | Aurelith goes to a neighbouring brood that has gone silent and finds it twisted and feral |
| 4 | Story | What the Hollow Sang | Ashka's last words; Aurelith's vow; Oleander's letter |
| 5 | Mission | **Founding** | A new colony in a quiet glade, under feral attack; Oleander joins |
| 6 | Chapter | Act I: The Glass | |
| 6a | Story | The Keepers of Glass | The glade takes root; Oleander's beetle vial, light that does not stain the glass; Aurelith marches east to her mother's general |
| 7 | Mission | **The Glass Road** | The beetles hold substance without changing; Aurelith is refused and takes a condenser; Korrath joins |
| 8 | Cinematic | The Condenser Hums | (later) Oleander wakes the condenser; for a moment, something answers |
| 9 | Mission | The Engine Yards | The beetles come for their machine |
| 10 | Mission | The Pressure Vaults | Into the beetle works for the rest of the secret |
| 11 | Chapter | Act II: The Order | |
| 12 | Mission | The Waxen Cloister | The bees' cloister refuses her the rites |
| 13 | Mission | Pilgrims' Way | She follows the pilgrims to learn the rite |
| 14 | Mission | Ash and Honey | Korrath's doubts; the bees strike back |
| 15 | Chapter | Act III: The Wellspring | |
| 16 | Mission | Roots of the World | The way down to the Wellspring |
| 17 | Mission | The Long Dark | Through the deep roots |
| 18 | Mission | The Wellspring | She walks into the source |
| 19 | Cinematic | The Forest Turns | (later) The corruption |

The campaign holds this whole outline (D110): steps 1–8, then the early access line, then steps 9–19 as **drafts**, each outlined from its line above (`outlines/<step id>.json`). Releases ship up to the line. Designing a mission now starts in its outline in the editor (Outline and Read-through), agreed with Jiri before its map is built.

## How the missions are built

Warcraft III's campaign maps are full of small things beside the main road, and these missions follow them: crates at the start with a potion inside; villagers' side quests with an item at the end; creep camps guarding treasure; a single creep hidden in the trees; a gap in a tree line opening onto a secret glade; a silly secret for the curious (Jimmy the Seal); merchants and healing springs. Every map has:

- **a clear main road** the player can always follow, and the objective on it;
- **side places** off the road, each worth the detour: a camp with a drop, a side quest, a merchant, a spring;
- **one or two secrets**, hidden by the shape of the map (a gap in the trees, a ledge, a tunnel behind rubble), with a good reward;
- **one easter egg**;
- **story beats in place**: short letterboxed scenes where the story happens, and lines when the player finds things.

The forest's "corrupted" creatures (the Rotwood Court) stay out of the ant missions: corruption is first seen at the fall.

## Mission 1: The Hollow Brood

Prologue · Mission One. Dusk deepening to blue night; a quiet, beautiful forest that slowly goes wrong. Playable about 288 × 288. The Queen's level is capped at 3.

- **The player**: Queen Aurelith (level 1), Tiv, four Raiders, two Needlers. No base, no building: a hero's journey.
- **The road**: from the south-west, along a stream, up onto a mossy terrace, down its far side, and down into **the Hollow**, a sunken basin in the north-east where the stricken brood's nest still glows.
- **Opening scene**: fade in on Aurelith and her escort already running along the root path. Tiv runs up to meet them: the Hollow's watch-lights went dark three nights ago, and its scouts never came back. Aurelith: "Then we go and ask them why." The camera follows the column as they set off.

Along the way, in order:

1. **The start**: two amber caches by the road (a Resin Salve, a Moon Dew).
2. **A mushroom circle on the road** (Caplings, a Puffcap): the first, easy fight.
3. **The ford**: dew sprites (Puddle Wisps, Dew Sprites) by the water; Moon Dew.
4. **The dead sentry**: a Hollow ant lying by the road, mutated. Aurelith stops: "This was one of Ashka's. Look at its shell." A short scene.
5. **Side quest: the Lost Patrol.** Tiv: his brother's patrol went north-west and never came back. A webbed hollow (Hungry Weblings: Weblings, a Spitter) holds them cocooned. Freeing them: two Raiders join, and the patrol leader gives a Scout's Whistle.
6. **The sick pool**: feral ants (twisted Raiders, a Burster) drinking from a still pool of over-bright substance among withered plants. Aurelith: "It shouldn't glow like that."
7. **The terrace**: thornback foragers (Thorn Slingers) among berry bushes; off the terrace's east edge, a hornets' paper nest (Hornet Raiders: Hornet Guards, Needle Wasps, a Nest Mother): optional and hard at this level; a Thornband.
8. **The survivors**: in a chamber east of the road, behind a collapsed tunnel mouth (rubble to break), survivors of the Hollow: two Raiders and a Needler, who join after a short scene. A mother tells Aurelith what happened: "They drank from the deep pool. Then they stopped sleeping."
9. **Secret: the Moonlit Hollow.** A gap in the tree line north of the terrace, easy to miss, opens onto a tiny moonlit glade with an old shrine and a sleeping Willow Wisp; the shrine holds a **Broodkeeper's Lantern** (an aura that heals allies around the hero).
10. **Easter egg**: a tree frog alone on a lily pad in the stream. Click it ten times: it croaks, hops away, and leaves a Heartseed.
11. **The Hollow**: the way down a single ramp; feral warriors among the pools; the nest, still lit; and **Mother Ashka**, the brood's matron, mutated into a hulking glowing thing (a Reaver Queen). On sight, a scene: Ashka rises from the pool and turns to them, and does not know them.
12. **Closing scene**: Ashka, lucid for a moment as she dies: "It sang to us… we drank… and it gave and gave." Aurelith kneels beside her: "No ant will drink like this again. I swear it." Fade out.

- **Objectives**: reach the Hollow; find the survivors; put Mother Ashka to rest. Optional: find Tiv's lost patrol.
- **Lose**: Aurelith dies.
- **AI**: the feral brood (enemy, Passive: camps that wake when approached; Ashka and her guard in the nest); the survivors (ally, dormant until found, then handed to the player); the forest's creeps (neutral camps).
- **Tech**: none (no base).

**Rebuilt** (2026-11-20, Jiri: "a very guided experience... a road the player needs to take, wood railings, lights around the road, everything very pretty"): a new map on the Enchanted Forest (D194) by night, its layout from the mission's tabletop sketch (`outlines/hollow-brood.json`), not the old map. `base/campaigns/vanguard.utcc/missions/hollow-brood.utcm` (384, playable 320), authored through the editor's MCP by `tools/maps/hollow_brood.py`: terrain (outlines, ramps, the stream), dressing (groves traced from the closed ground, edge clumps, banks, set pieces, the road kit), then the units, camps, regions, cameras and the script, written from `tools/maps/hollow_brood.lua` with the scenes' marks filled in. The script's text and voiced lines are unchanged.
- **The road**: the colony's lantern road follows a stream upstream from the waystation by the lily pool (south-west) to its source, the Hollow (north-east). Railings line it, lantern posts light it (`scenery.road.*`, made for it from concept sheets through Tripo). They burn warm to the ford, gutter past it (`lantern-post-dim`), and at the Hollow's arch at the foot of the climb and on the rim they are out (`arch-dark`, `lantern-post-dark`) and the railing is broken: the watch-lights that went dark.
- **Along it**: the caches, the mushroom glade under a great red toadstool, the junction to the old webs and the burrow (north-west, no lights), the ford with its stepping stones, the dead sentry on the east bank, the sap spring and the beetle wreck down a spur, the falls where the Hollow's water drops 6 m out of a cleft into the sick pool, the straight ramp up beside the falls onto the rim (15 m), the slingers at its top, the hornets' ledge, the picket where the Hollow opens below, the survivors' chamber behind rubble off the rim's east side, the one way down at its north-east end. The Moonlit Hollow is a ledge cut into the rock past the rim's end, behind ferns. The Hollow (9 m) holds the deep pool, violet pools, cocoons and the brood's dead nest (`scenery.hollow-nest`, the ants' great nest model bled pale).
- **For the camera**: trees taller than the camera's view down onto the ground north of them are cut down or swapped for bushes (`camera_safe`), and tall pieces are kept off the scenes' marks.
- **Proved**: the mission check finds nothing; autoplay wins on seeds 1–4 in 7:32–7:41 with every objective, the caches, frog, webs, burrow, wreck, survivors and the lantern, 12–13 units left. The footbridge of the road kit is not placed: its deck does not yet join the banks for the pathfinder (a hero stood stuck on it), so the ford stays a ford.

## Mission 2: Founding

Prologue · Mission Two. Morning in a lush glade: flowers, ferns, mushroom rings, a clear stream; hope. Playable about 320 × 320. Cap 4.

- **The player**: Aurelith and the survivors (workers and warriors) found the colony in the glade: a Nest from the start, build up.
- **The feral brood**: its main burrows on a ridge in the north-east beyond a stream, reached up a ramp; a smaller den in the north-west across a ravine, reached over a narrow root bridge. Their waves (Raiders, later Bursters) come from those burrows and stop with them.
- **Opening scene**: fade in on the column arriving in the glade; Aurelith plants her standard on a mossy rise: "Here. We start again, and we start clean."
- **Middle scene**: after the second wave, **Oleander** arrives along the west road with two porters: he has studied substance his whole life, and knows of beetles who keep it in glass without being changed. He joins.

Around the glade:

1. **Amber**: two sites in the glade; a third north-east, guarded by Rootbound Guardians (Rootlings, Old Root); a fourth west by the bog pond, guarded by bog toads (Young Toads, Tree Frogs, a Tadpole Spirit).
2. **The substance spring** at the glade's east edge: a Substance Siphon on it (optional objective). Oleander comments on it when he arrives.
3. **A healing spring** in a fern hollow south of the glade.
4. **The travelling merchant**, a pill-bug trader with a cart at the south-east crossroads, selling potions and a Mossweave Wraps.
5. **A mushroom circle** near the glade: early experience.
6. **The hornets' cliff**: a paper nest on a ledge above the stream (hard), dropping a Warcaller's Standard.
7. **Secret: behind the waterfall.** Where the stream drops into the ravine, a ledge leads behind the falling water to a hidden cache: Quickstep Spurs and a Restoration Draught.
8. **Easter egg**: an Alate asleep in a flower at the glade's edge. Click it and it sneezes pollen over everyone nearby.

- **Objectives**: build the colony (a Brood Mound, a Soldier Burrow); destroy the feral burrows (both). Optional: the substance spring.
- **Lose**: the Nest falls, or Aurelith dies with no Royal Chamber standing to revive her.
- **AI**: the feral brood (enemy, Waves trained at their burrows, the first after three minutes, growing); creeps (neutral camps).
- **Tech**: Nest, Worker, Brood Mound, Soldier Burrow, Raider, Needler, Chitin Works, Mandibles I, Carapace I, Royal Chamber, Substance Siphon.

**Rebuilt** (2026-11-20, Jiri: "make that map larger and add more substance to it … Side content is always welcome … go ham with how it feels … just make it epic"; `base/campaigns/vanguard.utcc/missions/founding.utcm`, authored by `tools/maps/founding.py` through the editor's MCP, the script `tools/maps/founding.lua` with its marks filled in from the map): a new 480-cell map (416 playable) in the Enchanted Forest under a dramatic morning (`atmosphere.enchanted-forest-morning`), the story, script, objectives, text keys and every voiced line kept.
- **The glade** in the south-middle (lands, level 3): the column arrives up the south road, Aurelith plants her standard (`scenery.founding.standard`) on a mossy rise, giant dandelions and daisies in flower beds round the edge; two mouths open north down into the stream valley. Nectar at the Nest and a second base in the glade.
- **The stream valley** (level 2) across the middle: a clear stream from the east edge with soft banks, the east ford, a pool with a toadstool island and a sandbar crossing, and the falls where it drops 6 m into the ravine running west. A shelf beside the falls holds the hidden cache.
- **North of the stream:** the feral ridge (level 5, two burrows and two spires, up two ramps), the hornets' plateau (a dead end, their paper nest), the north meadow between them with Nectar, a feral outpost, violet sporelings at its Substance, forest stands breaking it up.
- **The west:** across the ravine, the den sunk round its glowing substance pool (one burrow and a spire, a base once cleared), reached over the root bridge from the west woods; Oleander's road, his stills where he meets the Queen; the mushroom circle.
- **The south-west:** the fern gully (level 2): the bog with its pond, toads and Nectar, the stragglers' hollow by an empty snail shell; the sap spring's hollow by the south road.
- **The south-east:** the crossroads and the Peddler, the Rootbound pocket with Nectar, the stag's clearing (a Hollow Stag guarding an Ancient Heartwood), the dew-spring nook behind rubble with dew sprites.
- **Substance:** the spring at the glade's door and six more deposits (bog, Rootbound, meadow, den, ridge, stag's clearing).
- **Effects** (`tools/effects/founding.py`): sunbeams and pollen over the glade, butterflies, the raw spring, spray at the falls; the standard planted, the Alate's sneeze, the siphon drawing.
- **Proof:** the mission check is clean (28 routes, the scenes dry-run); autoplay wins seeds 1–4 in 19:30–25:30.

## Mission 3: The Glass Road

Act I · Mission Three. Night, eerie and still; engineered beetle roads, lantern posts, glass tanks glowing violet; the forest bent to order. Playable about 352 × 352. Cap 5.

- **The player**: Aurelith and Oleander at a forward camp in a wooded south-west corner, with a few workers; **General Korrath** joins in the opening scene.
- **The Glass Road**: a worn road from the west edge across the middle of the map and up to the north-east, with two beetle outposts (Hornwatch towers, Shieldbearers) along it and lantern posts the whole way. At its end, on a high plateau, the beetle station behind its timber palisade, with the **condenser**.
- **Opening scene**: Korrath waits at the camp; he served Aurelith's mother. She tells him what she means to do. Korrath: "Your mother would have called it madness." Aurelith: "My mother is not here." He kneels.
- **Middle scene**: when Aurelith first reaches the station's gate, Coilkeeper Vosk refuses her from the wall: "Glass is not for those who drink." The beetles' waves start.

Off the road:

1. **The caravans**: beetle supply carts trundle along the road every few minutes, guarded by a pair of Bolters; ambushing one spills amber crates (optional: ambush three).
2. **The toll house**: an abandoned beetle toll house where a travelling merchant has set up shop (a beetle trader this time).
3. **The bog pond** south of the road: bog toads guarding a Restoration Draught.
4. **The briar thicket** east: the Briar Covenant (Briar Hulks, Bloom Witches, Seedcasters) around an old amber site: a fine expansion once cleared.
5. **The sacred grove**: in the far south-east, the Hollow Stag (level 9) and its Barkguards and Willow Wisps guard a ring of old trees. Far too strong at first, a goal for late in the mission: a **Royal Crest**.
6. **Secret: the old tunnel.** Behind rubble at the camp's north edge, an old ant tunnel runs under the causeway and comes up behind the station's west wall: a way in that the beetles have forgotten. Korrath finds the rubble if Aurelith walks past it: "That's ant work. Old ant work."
7. **Easter egg**: a beetle engineer asleep under a cart by the toll house, snoring; wake him and he grumbles and gives a Moon Dew.

- **Win**: break into the station and bring Aurelith to the condenser. **Closing scene**: the condenser in her hands, humming; Oleander: "Now we can learn what it is." A violet light rises in the glass. Fade out.
- **Objectives**: speak with the beetles; take the condenser. Optional: ambush three caravans; reclaim the briar amber; the Hollow Stag's crest.
- **Lose**: Aurelith dies with no Royal Chamber to revive her, or the camp's Nest falls.
- **AI**: the beetles (enemy, Waves from the War Lodge: Shieldbearers and Bolters, later Breachers; nothing the player breaks is rebuilt, since Jiri found rebuilt towers too aggressive for the third mission, 2026-10-24); caravans (enemy, scripted along the road); creeps (neutral camps).
- **Tech**: adds the Great Nest, Deep Gallery, Fungus Garden, Burster, Major, Honeypot.

**Rebuilt** (2026-11-20, Jiri: "Night, eerie, amazing map, larger, with beetles actually defending well. Props whatever you want"; `base/campaigns/vanguard.utcc/missions/glass-road.utcm`, authored by `tools/maps/glass_road.py` through the editor's MCP, the script `tools/maps/glass_road.lua` with its marks filled in from the map): a new 544-cell map (480 playable) in the Enchanted Forest by night (hour 22, `atmosphere.enchanted-forest-night`), the story, script, objectives, text keys and every voiced line kept.
- **The road** runs from the camp (south-west) east past the west outpost and the toll house, over the river on a stone causeway of two arches, to the east outpost at the main ramp's foot, up the terrace, across the forecourt (its own guards and two Arc Towers) to the gate in the plateau's straight south face. Lamp pylons with violet beacons line the way; caravans of two carts and two guards run it.
- **The station** (north-east plateau): the Great Bastion, the War Lodge just inside the gate, the Engine Yard and the Alembic, glass distilleries and coil towers humming round the condenser; Hornwatch towers either side of the gate and an Arc Tower inside. Its garrison (two Shieldbearers, two Bolters, a Warden, Vosk) holds its posts, and each building retrains its own fallen defenders until it is broken. Waves start 90 seconds after the gate falls, every five minutes, growing every fifth. Eased on 2026-11-21 at Jiri's word ("You can make it easier"): the Juggernauts (station and east outpost), the inner Shieldbearer and Bolter and two inner Arc Towers went.
- **Off the road**: the surveyor's glade behind a gap in the ferns (the secret), an old shrine with the Moonwell Chalice, the hornets' ledge, the meadow and its pond, the sap spring, the bog with its toads, the briar amber, the graveyard of broken glass down in the river valley, the Hollow Stag on its knoll by the lake; bases at the camp, the west field, the meadow, the east field and the briar.
- **The old tunnel**: rubble at the camp's north-west edge; the far mound comes up in a hollow west of the station with a side ramp onto the terrace, a back way round the outposts but not into the station.
- **Props and effects**: `scenery.glass-road.*` (causeway arch, distillery, lamp pylon, coil tower, cart wreck, toll house; `tools/props/glass_road_props.json`), and from `tools/effects/glass_road.py` the glass hum, arc crackle, substance and river mist, beacons and the condenser's glow, with the scenes' tunnel opening, cart spill, gate break and the condenser waking.
- **Lighting and dressing** (2026-11-21, D199): the map's own night, `atmosphere.glass-road-night` (a silver moon from the west, indigo shade, mist only in the river valley and over the lake, the teal graded towards moon-blue). Light tells whose ground it is: amber lanterns round the ants' camp, its mouth and the toll house; violet glass along the road, at both outposts and the gate, the pylons all lit with their beacons, the graveyard's tanks and the station's machines humming, the condenser held back for the closing. Cold glows off the road: braziers at the shrine, the surveyor's dead lantern in the glade, amber under the briar, fireflies over flowers at every side place, glowing caps on the road's edges, wisps and glowing lilies on the lake, the bog and the sap pool. Dressed after: water plants on every shore, rubble on the cliff lips, boulders and ferns at their feet, giant blossoms and caps on the forest's edge behind the lanes; nothing on the road, no new blocker (autoplay seeds 1 and 5 play exactly as before). The biome's night ambience already fits; the map adds no sound.
- **Proof**: the mission check is clean (15 routes, the scenes dry-run); autoplay wins seeds 1–8 in 33–52 minutes (the rubble, both outposts with the Queen held back from the east one, the engineer, the briar, the parley; then the War Lodge with the Queen at home, the Alembic and the Great Bastion with her waiting on the terrace, and the condenser while the army breaks the Engine Yard clear of her way). It was near the hour until the skirmish AI stopped stalling on expansions whose hall spot lies beyond the fruit: it now walks a worker to see the hall spot too (2026-11-21). The briar camp stands clear of its expansion's hall spot, and the parley opens on `gate-rise`, up the ramp at the shut gate.
