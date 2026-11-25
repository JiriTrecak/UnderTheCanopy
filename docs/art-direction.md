# Art direction

**Agreed with Jiri, 2026-10-17 and 2026-10-18 (D61):**
- **The look is a hybrid.** Stylized, crisp, saturated Warcraft III: Reforged-style units and buildings stand on a realistic, ZeroSpace-style forest floor at insect scale.
- **The army comes first.** The playable ground is quiet and toned down, the non-playable frame (trunks, roots, ferns, leaves) carries the detail, and the army is the brightest, sharpest thing on screen ([below](#environment-the-forest-floor-at-low-sun)).
- **Target frames**: `art/styles/target-autumn.jpg`, `target-summer.jpg` and `target-frost.jpg` for an army on the ground; `target-frost-amber.jpg`, `target-frost-cliff.jpg` and `target-frost-base.jpg` for a resource, a cliff with its ramp, and a base with buildings under construction. `target-fall-wide-map.jpg` shows a wider view: the main base, an expansion with its own amber, shallow water units wade through and deep water that blocks the edge. All are generated concepts, not renders: they set the look the game aims for.
- **The whole-map target** (Jiri, 2026-11-09, "this is the one. lets work from this one."): `art/styles/target-wood-grave.webp`, a map under a forest frame (drawn for Wood Grave, the biome before the Enchanted Forest), with one giant trunk and its roots, mushrooms, ferns, light through the canopy, and water round the plateaus. The terrain, cliff and ramp work since then (D125 on) aims at it. `target-wood-grave-groves.webp` (Jiri, 2026-11-11: "groves is definitely one to follow… the small islands with shrooms etc. - that is all great") dresses it as a lush forest: mushroom groves on the small islands and corners, saplings, mossy rims, fallen logs. Its ideas count, not its density: generated pictures overdo the detail, and the shipped map stays calmer. `target-wood-grave-close.webp` is the same at play zoom; Jiri called its right half "amazing direction" (2026-11-11): low cliffs of rounded, mossy fieldstone, a raised island with an overgrown stump, clover and ferns, a fallen log with small mushrooms over dark water with lily pads, a mushroom grove on its own island, plain calm soil between.
- **The ground at play zoom** (Jiri, 2026-11-13, "lets put this as vision"): `art/styles/target-ground-lush.webp`, an in-game view of Mushroom Grove's ponds repainted. The playable ground is smooth, calm, warm brown earth with soft large patches and a few grass tufts; everything that isn't playable is vivid and clearly raised (emerald moss cushions, ferns, clover, small white and blue flowers, mossy stone rims, clear teal-green water with lily pads, violet mushrooms), with a crisp lip where it meets the ground. The separation between the two is the point. Its earth is the colour to keep (later takes went too sandy); its leaf shadows on the ground are only a reference, since our own scenery will cast them.
- **Units** are dark fantasy in Warcraft's style: readable and chunky. They look like Jiri's three boards in `art/styles/` (`units-ants.webp`, `units-beetles.webp`, `units-bees.webp`; their backgrounds don't count).
- **Factions**: ants are a biological army, beetles run on steam and contained magic, bees are a holy order with blood rituals.
- **Buildings** are made of the faction's creature and materials. The beetle hall is a colossal armoured beetle turned into a fortress (`art/styles/buildings-beetles.jpg`, with alternatives in `buildings-beetle-hall-variations.jpg`).
- **Huge assets** keep the scale in view everywhere.

Except for these points, everything below the research section is Claude's proposal for how to get there, until Jiri settles each part. Each step comes with side-by-side captures, as for every visual decision (plan).

## What ZeroSpace does

From its 15 Steam store screenshots (Starlance Studios and Ironward, early access since 2026-07-20; art direction by Aaron Kambeitz of Homeworld and Relic, who is reported to be steering it towards a heavier, grimmer, industrial look rather than a glossy sci-fi one).

1. **Light carries the frame.** A low, raking sun throws long, crisp shadows across the play area; the shadows are compositional shapes in their own right. The key light is warm and the shadows are cool and saturated (blue to violet). Highlights roll off; nothing clips.
2. **The ground is photographic in material and quiet in value.** Single grass blades, sand ripples, cracked mud, wet sheen and specks of wildflowers. The detail is high in frequency and low in contrast, so units sit on it as on a calm carpet.
3. **A strict value hierarchy.** The ground is mid to dark and desaturated. Units are a step lighter, with crisp silhouettes and panels of team colour. Emissives and spell effects are the only very bright, very saturated things. Dusk and night maps lean on this.
4. **Every map has a material and a colour key** of two or three hues: desert sand, ice sheet, swamp, volcanic plate, city.
5. **Set dressing comes in clusters** along the edges of lanes: rock shelves, crystal growths, beds of alien plants, debris. The lanes themselves stay clean.
6. **The ground remembers fights**: track marks, scorches, blood, dust trails.
7. **Frame edges fall away into depth**: cliffs drop into darkness and haze, and there is never a hard map edge.
8. **Atmosphere** in play is rain, drifting dust and distant haze. Volumetric shafts appear only in cinematics.

What we don't take: sci-fi hard surfaces, neon, and its budget (its recommended GPU is an RTX 3060 Ti).

## Environment: the forest floor at low sun

**One biome: the Enchanted Forest (D194, 2026-11-19; D170's rule).** The game has one biome and one feel, `enchanted-forest` (`base/landscape/biomes/enchanted-forest.json`): an ancient forest of moss, roots and glowing plants at bug scale, a cyan night by default, its rock kit along every wall. Every map stands on it; a map varies only by its hour, weather and what its author places, never by a look of its own. Wood Grave, Frozen Dream's winter, Underleaf, Charred, the forest-floor trial and the kit bench were learnings and are deleted; the sections below that describe them are history.

**The army comes first (Jiri, 2026-10-18).** ZeroSpace reads because its backdrops are clean and toned down against the army, and the same rule holds here:
- **Playable ground** is a calm, smooth, almost uniform realistic surface. It has low contrast, a slightly muted colour and only soft, large-scale variation: just enough detail to sell the illusion of a real surface. It never carries busy texture or scattered objects.
- **Non-playable areas**, such as trunks, roots, ferns and the map border, carry the rich detail, and are still a little darker and less saturated than the units.
- **Units and buildings** are by far the most saturated, sharpest and highest-contrast things on screen.
- **No noise anywhere (Jiri, 2026-10-18).** Surfaces are clean: no grain, speckle, dust-like pixels or sparkle. Detail lives in medium-scale forms (bark grooves, roots, leaf veins, pebble shapes), not in high-frequency texture. Frost is a soft, smooth coat on upward-facing surfaces, never thousands of crystals. For the engine this means:
  - texture detail filtered and capped by mip level;
  - no high-frequency glints or sparkle in materials;
  - anti-aliasing and post effects tuned so nothing shimmers in motion.

  `art/styles/target-frost-cliff.jpg` shows the level.

The rest of this section serves that rule.

- **Light.** Late-afternoon sun, low and warm (amber), with cool teal-blue shadows. The canopy breaks the sun into patches that drift slowly (a light pattern multiplied into the sun term). The tone mapper gets a shoulder instead of today's clip (D31).
- **Ground.** Moss, compacted soil, leaf litter and needle dust as soft, muted materials: height-blended layers and gentle detail normals, never dense grass geometry. Litter, pebbles and twigs belong to the non-playable areas.
- **Biomes swap only ground, frame and light (tested 2026-10-18; exploration, settled by D170's one biome).** The same frame, with the same beetle base, amber and workers, was re-dressed in five biomes. In every one, the base and the amber stayed the clear focus: `art/styles/target-frost-base.jpg` and `target-biome-light-forest.jpg`, `-dark-forest.jpg`, `-corrupted.jpg`, `-fall.jpg`. A biome is therefore three things over shared units, buildings and resources:
  - a calm ground material;
  - a frame set (vegetation and the colossal trunk);
  - lighting with a colour grade.

  Frame props can be shared across biomes through tinting and the frost coat. Corrupted magic stays magenta-violet, never blue, so blue players keep reading.

  | Biome | Ground | Frame | Light |
  |---|---|---|---|
  | Light forest | fresh light-green moss, pale sandy patches | young ferns, clover, anemones, pale bark | warm, soft, high sun |
  | Dark forest | dark green-grey moss and soil | black-green ferns, near-black trunk, faint teal fungi | one cool pool of light on the play area, the rest dark |
  | Corrupted | grey-violet ash with faint glowing purple veins | twisted black-purple roots, withered ferns, magenta-glowing fungi and motes | dim violet with a cold rim |
  | Fall | cool grey-brown compacted soil, faint litter | gold, copper and rust leaf litter, orange mushrooms, acorns | low golden sun |
  | Frost | pale grey-blue frost | frosted ferns, oak leaves, mushrooms, trunk | cold, clear, low sun |

- **Colour reserved for meaning.** Amber is the resource and glows, so the ground never uses saturated orange-yellow. Team colours belong to units and buildings only.
- **Ground memory.** Trails through moss, scorches, ichor splatter, crushed litter.
- **Edges.** The map's border becomes the giant world (Scale, point 1).

## Scale: the world is enormous

Ranked by effect for the cost:
1. **Giants on the border.** Trunks, roots and fern fronds rise out of frame at the map's edges; their tops are never seen. Nothing is generated beyond the map's edge (the RTS camera only): the frame's own scenery carries the border.
2. **Landmarks inside the map**, one to three per map. Each is a forest-floor object used as terrain:

   | Object | Plays as |
   |---|---|
   | acorn cap | plateau |
   | fallen leaf | ramp |
   | mushroom ring | choke |
   | root | cliff |
   | puddle | lake |
   | empty snail shell | ruin |

   Partly there already: `mega-oak-trunk`, `mega-mushroom`, `mega-fallen-log`, `canopy-ancient-tree`.
3. **Canopy shadows.** Large leaf shadows drift across the field, the role cloud shadows play elsewhere.
4. **Air.** Pollen and dust in the light, a drifting seed, a falling leaf crossing the screen. These are cheap particles.
5. **Overhanging foreground.** Out-of-focus fronds at the top edge of the frame, never over play. Riskiest; try last.
6. **Macro optics.** A very faint defocus at the frame's edges at most. A strong tilt-shift reads as a toy miniature, which fights the grim tone.

Giant objects are scenery and never hide a unit; the scenery cutaway already opens around units.

### What big means: the forest-floor giants (2026-10-22, proposal)

Jiri: "sell the scale … it must feel alive, yet the playable area must be clean."

**Our size.** An ant warrior is about 3 m long in the game and 5 mm in life, so one game metre is about 1.7 mm of forest floor: the world is some 600 times larger than we know it. Taken literally, an acorn would be 15 m, a fern 300 m, a tree trunk 600 m across. The set uses true scale for small things and compresses the giants, so they still fit the camera:

| Object | In life | True scale | We build | Reads as | Where |
|---|---|---|---|---|---|
| dew drop | 3 mm | 2 m | 1–2.4 m | a glass orb | frame rim, on leaves |
| moss cushion | 1 cm plants | 6 m | 7 m mound | a hill of tiny pines | frame rim, playable edge |
| pebble | 1–2 cm | 6–12 m | 9–10 m | a boulder field | cliff feet, frame rim |
| pine needle | 4 cm × 1 mm | 24 m × 0.6 m | 14–18 m beams | fallen beams | frame litter |
| twig | 5 mm across | 3 m across | 18 m | a fallen log | frame rim, a line across play |
| acorn, hazelnut, beech nut | 2–2.5 cm | 12–15 m | 8–9 m | a boulder, a hut | landmark, frame rim |
| acorn cup | 2 cm | 12 m | 8 m | a bowl, a plateau | landmark |
| chestnut burr, pine cone | 6–8 cm | 36–48 m | 14–18 m | a spiked hill, a ruin | frame |
| button mushrooms | 2 cm | 12 m | 6 m | a cluster of pavilions | playable edge |
| bolete, ink cap, morel | 8–15 cm | 50–90 m | 14–26 m | towers | frame |
| parasol mushroom | 30 cm | 180 m | 70 m | a tower that leaves the frame | frame giants |
| clover, wood sorrel | 10 cm | 60 m | 12–14 m | trees | frame |
| grass clump | 15 cm | 90 m | 24 m | a reed forest | frame |
| fern | 50 cm | 300 m | 30–46 m | a vaulted roof, a palm | frame giants |
| fallen leaf | 8–12 cm | 50–70 m | 22–28 m | a sheet to walk across | frame; one as a landmark ramp |
| snail shell, beetle husk | 2–2.5 cm | 12–15 m | 13–16 m | a ruin | landmark, camp site |
| feather | 15 cm | 90 m | 56 m | a fallen wing | frame, once per map |
| fallen branch | 3 cm across | 18 m across | 64 m long | a ridge | frame, or a wall that splits a map |
| tree trunk, root | 1 m, 10 cm | 600 m, 60 m | 70–100 m, 40 m | mountains, cliffs | frame corners |

**How big feels.**
- **Things we know.** An acorn, a leaf, a feather: everyone knows their real size, so one of them beside the army sets the scale at once. One familiar object near the army is worth ten strange ones.
- **The same thing at several sizes.** Button mushrooms at 6 m by the army, ink caps at 20 m at the rim, a parasol at 70 m in the frame: the eye reads the repeat as depth.
- **Tops leave the screen.** Giants rise out of the frame; their caps, crowns and trunks are never seen whole from the RTS camera (the canopy ceiling, D64).
- **Overhang.** Mushroom caps and fern fronds roof the edges. Units pass under them (the cutaway opens them), never inside them.
- **Air and light.** Canopy shade drifting across the field, spores, a falling leaf, a seed: things moving slowly because they are huge.
- **A calm centre.** Scale comes from the contrast between the busy, towering frame and the quiet ground the army stands on (D61). The playable area stays clean.

**Layers.**
1. **Ground cover** (terrain and decals): moss, compacted soil, leaf crumbs; flat, low contrast, no props on playable ground.
2. **Small** (frame rim): pebbles, needles, dew drops, moss cushions, button mushrooms, berries, seeds; low, scattered in clusters along the edge of play.
3. **Mid** (rim and frame): ferns, fiddleheads, clover and sorrel trees, bolete and ink-cap towers, acorns, nuts, cones, twigs, fallen leaves.
4. **Giants** (deep frame): parasols, fern crowns, a fallen branch ridge, the feather, the trunks with their roots.
5. **Sky**: canopy light and shade, falling leaves, drifting spores, never over play.

**Playable area.** Only flat or low pieces (fallen leaves, twigs, needles, pebbles, moss) and at most one or two landmarks (an acorn cup, a snail shell, a beetle husk, a big acorn), each with a clean blocker; nothing busy, no foliage, no glow. Everything taller sits in the frame and leans out of play, never in.

**Mission moods** (story.md):
- *The Hollow Brood* (dusk, a forest going wrong): glowing bonnet mushrooms (blue-violet gills), withered mushrooms, dissolving ink caps, dry bracken, snail shells and a beetle husk as ruins, dark trunks.
- *Founding* (a lush morning glade): fern crowns and fronds, fiddleheads, wood sorrel and clover trees, moss cushions, boletes and parasols, fresh beech leaves, dew drops, bilberries.
- *The Glass Road* (a cool afternoon): the silver beech trunk, pine cones and needles, acorns and cups, twigs and the branch ridge, the feather, pebbles.

The pieces, their sizes and where each belongs are listed in [the giants set](#the-giants-set).

#### The giants set

43 placeable pieces, `scenery.giants-<name>` among the generic doodads (`base/scenery/doodads/`), models `asset.models.environment.giants-<name>`. Each Tripo piece started as a gpt-image-2 concept (the object alone, light grey, front-left 35° down), became a model through Tripo's image to 3D, and was made game-ready by `tools/props/import_tripo.py` from `tools/props/giants.json` (size, triangle budget, toning, laying flat, a glow, sway). Pine needles and dew drops are built in Blender by `tools/props/build_floor_bits.py`. `tools/props/giants_scenery.py` writes the scenery files with blockers measured from each model: a mushroom or plant blocks only at its foot, so units walk under caps and fronds; tall pieces carry `canopy`, so the cutaway opens them around units. Sizes are as built (a placement may scale 0.7–1.3).

| Layer | Piece (`giants-…`) | Size (m) | Frame | Rim | Play |
|---|---|---|---|---|---|
| Giants | `beech-trunk` | 72 across, 103 tall | corners, 1–2 per map | | |
| | `parasol` | 50 cap, 70 tall | north and east sides, 2–4 per map | | |
| | `branch` | 64 long | a ridge, 1 per map | | could split a map |
| | `feather` | 56 long | once per map | | |
| | `root` | 40 long | beside trunks | | |
| | `fern-crown` | 46 across, 31 tall | 1 per 40 m of frame | | |
| | `shelf-fungus` | 14 wide, 32 tall | against trunks | | |
| Mid | `porcini`, `inkcap`, `morel`, `mycena` | 14–26 tall | deep frame, clusters of 2–3 | | |
| | `fern-frond`, `harts-tongue`, `grass` | 16–30 | deep frame and rim | | |
| | `chestnut-burr`, `pine-cone` | 14–18 | deep frame | | |
| | `bark-slab`, `withered` | 10–16 | deep frame | rim | |
| | `clover`, `sorrel`, `fiddleheads` | 12–14 tall | | rim, every 10–15 m | |
| Seeds and litter | `acorn`, `hazelnut`, `beechnut`, `acorn-cup` | 7–9 | | rim, in twos and threes | `acorn`, `acorn-cup`: a landmark |
| | `maple-seed`, `twig`, `bracken` | 16–24 long, low | | rim | `twig` as a line |
| | `leaf-oak`, `leaf-beech`, `leaf-maple` | 22–28 across, flat | | rim | one as a landmark |
| | `pine-needles-a`, `-b` | 14–18 long, 0.6 thick | | rim, scattered | at the edge only |
| Ground cover | `moss`, `pebbles`, `mossy-stone`, `buttons`, `puffballs`, `bilberries` | 4–12 | | rim, every 6–10 m | `pebbles` sparingly |
| | `dew-drop`, `dew-drops` | 1–4, glassy | | rim, on leaves | |
| Ruins | `snail-shell`, `beetle-husk` | 13–16 | | | a landmark or camp site |

Glow: only `mycena` (blue-violet gills and rims, for the Hollow); everything else is unlit. The colours are toned down for the frame (0.64–0.88 value, 0.7–0.85 saturation), so the army stays the brightest thing on screen.

**Showcase: Forest Giants** (a map built through the editor's MCP, since deleted). An ant colony and its army in a clean clearing, the forest floor around it in the layers above: species grow in clusters of two to six, litter (leaves, needles, twigs) lies under everything, height grows with the distance from the clearing, steeper on the far (north) side than on the near one. What it taught:
- **The camera never leaves the playable area**, so the frame must lie inside it (as closed ground, or dressed ground the giants' blockers close), and from the RTS camera only its first 30–60 m show, plus whatever is tall enough to lean into view from further out.
- **Clusters, not a mix.** A random mix of species along the rim reads as a collection on display; a few species in groups, over a litter carpet, reads as a forest floor.
- **Giants' shadows cross the play area.** A 70 m parasol's cap throws a 100 m disc of shade over a base at a low sun, and the sun moves with the hour. It sells the scale and keeps the ground calm, but it darkens play: whether the canopy ceiling (D64, shadows above 75 m) should come down to about 40 m for mushrooms and ferns is Jiri's call.
- **Closed blocks bring the biome's own frame scatter**, so the map keeps its frame open ground to show the giants alone; a biome lists the giants in its `blocks.scatter` to dress real maps with them.

## Units: the three boards

Jiri's boards set the look: `art/styles/units-ants.webp`, `units-beetles.webp` and `units-bees.webp`. Their bright grass backgrounds are not part of it. They are heroic Warcraft with dark undertones rather than grimdark: glossy chitin and big black eyes stay, and the darkness lives in the materials and rituals (bone, contained magic, blood).

**Shared rules, read from all three boards:**
- **Warcraft proportions.** Big heads, oversized weapons, shields and shoulders, short sturdy legs. Two or three large shapes per silhouette, so a unit reads from directly above at normal zoom.
- **One oversized prop per unit tells its role**: a shield, a bow, a hammer, a net, a censer, a cannon.
- **Heroes** are about 1.5× a soldier, with a unique crown shape: horns, a halo, a vine-wrapped boulder.
- **Siege and beasts** are big creatures carrying the weapon (a pod-carrier, a mortar beetle, a reliquary grub).
- **HD materials on simple forms.** Glossy chitin, carved bone, brass, cloth and leaves, with clear edge highlights and no noisy surface detail.

**The factions:**

| | Ants: biological army | Beetles: steam and contained magic | Bees: holy order, blood rituals |
|---|---|---|---|
| Body | glossy rust-orange chitin, ivory mandible tusks | black chitin, squat and armoured | black and gold striped, fur collars, amber wings |
| Materials | everything grown: leaf cloaks and hoods, bark-rimmed leaf shields, bone and thorn blades, silk nets and spools, seed pods, gourds | brass pipes, rivets and gauges; stone-and-brass hammers; tower shields with steel bosses; cannons | ivory plate, gold filigree, bee-skull masks, tabards and banners with a sigil |
| Magic | sap, nectar, silk, roots | green-yellow glowing canisters, steam exhaust | blood in glass reliquaries, red censer smoke, halos, blood circles under casters |
| Board's red, which becomes team colour | maple-leaf cloaks, hoods and shields | elytra plates and shield faces | tabards, banners, capes and shield faces |
| Units in the roster today | warrior (bone axe), thornblade (paired blades), archer (hooded), queensguard (leaf tower shield and spear), winglancer (flying lance), silkwarden (net and spool), nectarist (gourds and seed-head staff), bombardier (back-mounted pod), settler (carried crate), rootbreaker (vine-wrapped boulder club) | horn guard (hammer and tower shield), stone slinger (the board's gunner), worker (wrench), hornbreaker (horned hero, great hammer) | none: bees are a new race |

**What the boards leave open:**
- **Team colour is red on every board.** In the game the red zones become the team colour mask, and faction identity has to come from everything that isn't red. Checked in every player colour, white and dark included (AGENTS.md).
- **Clashes to test.**
  - Ant chitin against orange and red players: darkening the chitin towards burnt umber is the likely fix.
  - The beetles' green glow against a green player.
  - The bees' gold against a yellow player.
- **Value over the new ground.** The boards are saturated and bright, which works: the ZeroSpace-style ground is darker and muted, so units become the brightest thing on screen apart from spells.
- **Bees need game design first.** A new race is gameplay (roster, buildings, abilities). Its art waits for that discussion; the board fixes only how it looks.
- **Buildings** are made of the faction's creature and materials. The beetles' are settled (`art/styles/buildings-beetles.jpg`): the hall is a colossal armoured beetle turned into a fortress, and the rest of the set shares its royal-blue plates, black chitin, brass, riveted steel bases and green glowing tanks. Ants and bees get the same treatment: grown mounds and leaf roofs for ants, ivory-and-gold chapels and hives for bees.
- **Clean models.** Models are crisp, with big calm surfaces; detail clusters at one or two focal points per building, not everywhere. Every building function gets its own silhouette (too many domes read alike), and hall tiers change shape, not only size.
- **Neutrals** keep the corrupted forest (rot, fungus, spore light; the roster already has a corrupted root and a rotwood ancient), drawn with the same proportions.

The bright cartoon image `art/styles/forest-settlement.png` is no longer the target.

## Models: budgets, materials and kits (2026-11-07)

**Agreed direction** (Jiri, 2026-11-07, after the [Reforged benchmark](#the-reforged-benchmark)): "having the smaller tri count means that our models will come out chunkier … our models when we generate them need to have bit less detail re: shapes, which will make them crispier"; kits are "super important". The numbers below are proposed from the benchmark; Jiri may adjust them.

- **Fewer triangles, bigger forms.** Reforged's chunky look is big flat facets with the small detail baked into normal and ORM maps, not geometry. Concepts and Tripo inputs carry less shape detail: a bold silhouette, large planes and bevelled facets, no small separate parts; grain, cracks, scales and rivets are painted (skill canopy-tripo, the low-poly clause).
- **The full material set everywhere**: colour, normal, ORM; matte roughness, metalness only on metal, emissive only where something glows (skill canopy-assets, Materials).
- **Environment in kits**: families of pieces sharing one texture set, snapping to the 4-cell block grid, with variants where repetition shows and hand-made LODs (skill canopy-assets, Environment kits; engine support D118).
- **Proportions from Reforged are divided by 2.3**: its props are sized for a unit about 2.3× taller than ours.

**Triangle budgets** (LOD 0), with the Reforged models they were set against:

| Class | Ours | Reforged |
|---|---|---|
| Rock, small prop, plant, spire | 1k | rocks median 750 (261–3,281, 64 models), props 965 (288), plants 733 (26), stalagmites about 1k (8) |
| Large rock, wall or kit piece | 2–3k | modular mine rock walls 2.7k (17 m tall), fissures 3.3k; structures median 1.3k |
| Landmark frame piece | 4–6k | no equal: the giants fill far more of the screen than any doodad |
| Equipment | 1k | part of the unit's mesh |
| Worker | 4k | peasant 6.8k, peon 8.7k |
| Unit | 5k | footman 11.3k, grunt 13.0k, ghoul 9.2k, archer 14.3k |
| Large unit, siege, mount | 8k | tauren 14.0k, knight 26.8k with its horse |
| Hero | 10k | Demon Hunter 11.3k, Blademaster 13.7k, Paladin 16.3k |
| Farm, supply, small building | 4k | moon well 3.1k, farm 4.8k, troll burrow 6.1k |
| Tower | 6k | watch tower 9.3k, guard tower 12.9k, ancient protector 13.3k |
| Production or tech building | 8k | altar of kings 6.7k, ancient of war 6.9k, blacksmith 8.6k, graveyard 8.8k, crypt 15.9k, barracks 16.5k and 16.6k |
| Main hall (each tier) | 10k | town hall 3.9k, tree of life 8.7k, necropolis 11.6k, great hall 16.3k |

- **The environment comes down to Reforged's level.** Our giants are 5–16k and the campaign props 0.2–12k today; the budgets in `tools/props/*.json` now follow the table and take effect when a piece is next made.
- **Units and buildings stay at about half of Reforged's.** About 400 units draw at once on a base M1 (Reforged's 12k a soldier would be 5M triangles), and chunky inputs need fewer. Today the ants' great nest, soldier burrow and brood mound are about 20k, the beetles' carapace hall, bastion and shell forge 8.5–9.4k, the ants' soldiers about 4.3k.
- **Texel density**, measured against unit height: Reforged's environment matches our campaign props and is 2–3× our giants'. Its buildings have about 600 texels per unit height (mostly one 2048² set on a 4–17 m building); ours 65–210 with one 2048² set on a building up to 20 m, which is larger against our units (the shell forge, with several sets, about 400).

**Settled (Jiri, 2026-11-07, D119):** the budgets as above, units and buildings at about half of Reforged's; halls and large buildings take a second, shared detail texture set; existing models are not regenerated until their race is reworked; Tripo's material maps are fixed in our import step (Tripo has no material controls); kits are made as one sheet, and additions take the kit's own references.

### The Reforged benchmark

A local lab measures Warcraft III: Reforged's models: `target/wc3-lab/` in the main checkout, git-ignored. Blizzard's art never leaves it: never commit, ship, cook into `target/cooked`, upload or publish any of it; only numbers and lessons come into the repository. The same lab holds the effect study (skill canopy-effect-design, `reference/lab.md`).
- **What is there**: a reader of the game's model format and its storage listing (`tools/mdx.py`, `mdx2asset.py`, `casc-list.txt`; files come out through the old repository's `casc-extract`); `wc3-models.json` and `.tsv` with each of about 600 environment models' triangles, LODs, size, texel density, materials and texture statistics; `tools/wc3_summary.py` prints the tables; `tools/glbstats.py` measures our GLBs the same way. Units and buildings were measured on 2026-11-07 with the same reader into a scratchpad.
- **Environment pieces are cheap**: rocks median 750 triangles, stalagmites about 1k, props about 1k, plants about 730. Cliffs are 12–20-triangle textured tileset meshes; the chunky cliffs are rock doodads.
- **Every material has the full HD set**: colour (BC1), normal (BC5), ORM (BC3) at 1024–2048²; occlusion mean 216/255, roughness 180/255 (matte), metalness real only on metal (about 50–140/255) and near 0 on rock; about one material in seven has an emissive map.
- **Kits**: over 200 families sharing a texture set (rails straight, curve and broken; modular rock walls; portcullis walls at 0° and 45° with end caps; sewer pipes); median one variant, the largest twenty or more; about 60 textures shared across families. 243 environment models ship four hand-made LODs (about 100, 99, 85 and 59 %); units and buildings ship one.
- **Units and buildings**: soldiers 9–14k triangles on 1024² sets, heroes 11–16k on 2048², buildings 3–17k, most on one 2048² material (table above).
- **Scale**: the footman is 4.7 m at Warcraft's scale (5/128 m a unit) and 11.3k triangles; against the ground, its props are sized for a unit about 2.3× taller than ours.

## Icons

Every icon in the game (portraits, abilities, research, items, resources, commands, stats) reads at a glance at HUD size and shows exactly what it does (2026-10-20, Jiri: "clean icons that exactly represent what is happening, with the right amount of detail", D79; replaces D67's effect-heavy family). The models are Warcraft III's icons (one painted object in close-up) and StarCraft II's (plain backgrounds, one shared look for commands).

**The HUD's size sets the rules.** At 1080p the command card shows an icon at 46 px, a group's unit cards at about 34 px, the hero bar at 58 px, status badges at 22 px; HiDPI doubles them. Every icon is designed to read at 32 px.

**Shared by every icon:**
- **One subject showing one idea:** the object, body part or effect that does it, in close-up (Storm Bolt is the hammer). Never the caster's whole body, a battle scene or a crowd of small figures; no scenery or ground.
- **A big silhouette**, about 70 % of the frame, readable as a black shape alone. Chunky forms; no filigree, thin strands or sparkle.
- **One warm key light** from the upper left; the subject's lit side is the brightest thing in the icon, a thin rim separates it.
- **Two or three colours.** Effects only where the effect is the subject, as one bold shape.
- **A caster's abilities differ in silhouette and dominant colour**, not only in subject.
- **The bottom-right corner stays calm** for the hotkey; no text, runes or painted frame.

**Painted transparent, composed by the tool.** Icons are painted with a real alpha channel (GPT Image 2.5 Sunburst); glows are part of the icon and semi-transparent. The background comes from a small library in `tools/icons/icons.py` (`BACKGROUNDS`), one per type and nearly invisible on purpose, so changing it for every command is one edit and a recompose. Each icon folder keeps the painted foreground as `source.png` (a working file) and its choices in `generation.json`.

| Type | Subject | Background | Mark the tool adds |
|---|---|---|---|
| Active ability (and autocast, toggles) | the acting object, diagonal; a glow of its energy colour close around it | near-black violet | — |
| Passive and aura | a still, frontal, symmetric emblem; the top-left corner kept calm | near-black neutral | none in the image: the HUD draws a white pulse mark in the cell's top-left corner |
| Research | one improved part as a still life | near-black steel (beetles), umber (ants) | 1–3 gold diamonds top-left for the level |
| Command and stat | one near-monochrome steel symbol, the same look for all | near-black slate | — |
| Unit, machine and hero portrait | the head about half the frame, three-quarter view, its one signature feature; a warm (hero: golden) glow behind the head | near-black warm | — |
| Building | the whole building simplified to its two or three biggest features | near-black warm | — |
| Item | the object, diagonal, a faint glow of its own colour | near-black | — |
| Resource | the resource with a thin dark outline | none: a cut-out for the resource ribbon | — |

**Passives are marked by the HUD, not the icon** (Jiri): a passive is drawn at full brightness like a ready command, with one white pulse mark (a dot inside two rings, `asset.interface.hud.passive-mark`, drawn by `icons.py mark`) in its top-left corner and no hotkey. One colour and no frame, so the HUD can later dim it for an aura that is switched off.

**Upgrade lines get better, not different.** Each level of a research line is the same object in the same pose and size, painted from the previous level's chosen image; only its materials improve (beetles: plain iron → polished steel and brass → royal-blue enamel with a violet substance-glass core; ants: plain chitin → hardened with gold and amber → royal with violet substance veins). The gold diamonds say the level.

**Energy colours** say what an ability does: violet substance and mana, orange fire, forge and impact, warm gold healing, auras and royalty, steel-white armour and blocking, white steam. Substance is a liquid and never green.

**Factions.** Icons are not team-coloured. Ants: glossy sand-and-bronze chitin, ivory mandibles, royal-blue silk and plates, gold trim, amber resin, violet liquid substance. Beetles: glossy black chitin, dark riveted steel, brass, royal-blue plates, violet substance only inside glass, orange furnace fire, white steam. Neutral creatures: their own natural materials; corrupted ones show rot and magenta-violet spore light.

**Making one** follows the `canopy-icons` skill, which holds these rules, the pipeline and the lessons from Jiri's votes. A spec in `tools/icons/specs/` gives each icon its folder, type, faction, concept reference and one subject line; `icons.py requests` writes the requests for `tools/buildings/concept.sh` (two candidates each), `icons.py candidates` lays them out composed over their backgrounds, `icons.py pick` installs the chosen one (256 × 256 PNG; the cooker makes BC7 mips), `icons.py recompose` rebuilds after a background change.

**Review.** `tools/icons/review.py` collects every icon the game uses with what uses it, and `tools/icons/review.html` shows them at 46 and 22 px and enlarged, with a yay or nay (repaint) vote and a comment per icon kept in the published page's database. A repainted icon asks for a new vote. Check each batch in the game too, with `just shot --play`.

## References

| For | Reference | What to take |
|---|---|---|
| Whole frame | `art/styles/target-*.jpg` | the look itself |
| Environment | ZeroSpace | a quiet, realistic play ground with detail in the frame |
| Units | Jiri's boards in `art/styles/units-*.webp` | the look itself |
| Buildings | `art/styles/buildings-*.jpg` | the beetle set and hall |
| Units and buildings | Warcraft III: Reforged | chunky, clean, readable models seen in game; budgets, materials and kits from [the benchmark](#the-reforged-benchmark) |

## Budget

The target is unchanged: 60 FPS on a base M1 with about 400 units (plan). Most of this look is lighting, grading, terrain materials and placement, which are cheap. Not planned: ray tracing, volumetrics in play, or dense geometry grass everywhere.

## Order of work

*History: the fall biome and its pieces are gone (D170, D194); this is how the look was first approached.*

**The next goal is one scene rendered in the game (Jiri, 2026-10-18):** `art/styles/target-biome-fall.jpg`, the beetle base by the amber pit in the fall biome. Faction concepts wait until it renders. Cliffs are left out of this scene.

### What the scene is made of, and what the engine has

| Layer | Engine system | Today | Needed |
|---|---|---|---|
| Calm soil of the clearing | biome `terrain.soil` layer, tiled | layer exists; `woodland-soil` is busier than the target | a calmer soil material; a script that packs ground textures, since nothing in the repository packs `data.bin` |
| Leaf litter towards the edges | biome `terrain.grass` layer (`autumn-leaf-litter`), driven by the map's `grass.grid` and by `groundCover` around props, height-blended with breakup noise | works | a painted band along the clearing's edge |
| Fallen leaves, acorns, mushrooms, ferns | statics from `scenery.json` (instanced, GPU culled, foliage cutout, wind on ferns) | pieces exist: `autumn-leaf-litter`, `canopy-acorns`, `canopy-mushrooms-*`, `pl-fern-*` | dense placement: the editor's prop brush places at most one prop per 3.5 cells, so the first pass uses a script that writes `scenery.json`; later a scatter by mask, per-instance tint and statics LOD |
| Colossal trunk at the corner | a static: `scenery.mega-oak-trunk` (Tripo) | exists | placement and scale |
| Amber pit | the amber deposit model | exists, in the old style | a crater version, later |
| Beetle hall, tower, brood den, workers | live models | only the old beetle buildings | the hall from `buildings-beetles.jpg` through Tripo and Blender; the old buildings stand in until then |
| Warm low sun, long shadows | biome `light` (`sunHeight`, `sunTint`, `sunDirection`) and `--hour` | exists | values |
| Filmic finish, warm grade | biome `grade` (`highlightShoulder`, contrast, saturation, tints, vignette) | a single shoulder knee; every biome uses 0 (clip) | values first; a proper filmic curve if the knee isn't enough |
| Frame darker than the clearing | nothing darkens outside `playable` today | screen vignette only | a playable-area mask in `scene_out` (new, small) |

**Sources (Jiri, 2026-10-18):**
- **Textures** are generated with gpt-image from reference images; its transparent output covers leaf decals and cutout sprites.
- **3D** is made with Tripo and Blender.
- **The beetle main hall** is a new model.
- **Vegetation** is decoration only (D62): nothing is felled, so frame props never need damage states or harvesting.

### Steps

1. **Data-only first render (no engine code).** A small flat test map (256 cells) in the fall biome:
   - soil in the middle and a painted litter band;
   - a script that places the leaf, acorn, mushroom and fern pieces densely around the clearing, with the trunk at the corner;
   - the old beetle buildings as stand-ins;
   - biome light and grade tuned towards the target.

   Shot next to the target at the same framing. This shows how far data alone gets and turns the rest into a measured gap list.
2. **Ground materials.** A packing script and a calm soil and litter pair that match the target.
3. **Engine.** The playable-area darkening, a filmic shoulder if needed, then per-instance tint, statics LOD and scatter by mask, as the gap list asks.
4. **Art.** The frame props at the target's quality, the beetle hall model and the amber crater.
5. **Again side by side, and on the base M1 Medium preset**, until Jiri calls it.

### The canopy (2026-10-18, D64)

*History: the third-person view, the forest beyond the map, the dust in the beams and the falling leaves are gone since the game keeps the RTS camera only; what the RTS view shows stays.*

The same forest serves two cameras. From the RTS view it is a calm frame around a lit clearing; the canopy shows only as its moving shade and a whisper of light in the air. From the third-person view (J) it is a cathedral: giant oak and beech columns rising into a backlit ceiling, autumn saplings at ant height swaying in the wind, steep beams falling from the canopy's gaps, dust glinting in them, leaves spiralling down, and the distant forest soft with depth of field.

What the scene uses for it:
- **Giants:** Tripo trunks and bare limbs (oak, beech), dressed with leaf-spray cards by `tools/props/build_tree.py`. They dissolve above 75 m at RTS pitches and cast no crown shadow on the playable ground.
- **Saplings:** a Tripo sapling with the same cards, 20 m tall, in the frame away from the clearing's rim.
- **Leaf sprays:** gpt-image cut-outs of autumn oak, maple and beech twigs.
- **Light:** `atmosphere.shaftElevation` 72° for beams from above, `overheadStrength` 0.08 for the RTS view, thin mist.

## Open questions

- **Human leftovers as landmarks** (a lost button, a nail, a coin)? They show scale instantly but are a lore choice.
- **Default skirmish light**: late afternoon (recommended) or midday?
- **How dark is the deep forest**: near night with glowing fungi, or daylight like the others?
- **Ant chitin**: keep the board's rust orange, or darken it so orange and red players stay distinct?
- **Bees**: when does their game design start?
