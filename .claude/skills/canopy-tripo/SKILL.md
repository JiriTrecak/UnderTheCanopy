---
name: canopy-tripo
description: How to drive Tripo Studio for Under the Canopy without asking Jiri for anything — Claude in Chrome on his signed-in account, uploading reference images, inputs with less shape detail (the low-poly clause), the generation settings that keep a model true to its concept (one front image, full detail, quads), Retopo down to each class's triangle budget, segmenting, exporting GLBs through Chrome's downloads, credits and timings. Use for every Tripo model: units, heroes, equipment, buildings, props and map pieces.
---

# Tripo

Every model in the game starts in Tripo from an approved concept (skill **canopy-buildings** for buildings, **canopy-units** for units, heroes and their equipment). This is how to run it end to end yourself. Jiri does not upload, click or export anything: never ask him to.

## The browser

Use **Claude in Chrome** (`mcp__claude-in-chrome__*`, skill anthropic-skills:chrome-browser): Jiri's Chrome is signed in to Tripo. Load `tabs_context_mcp`, `navigate`, `computer`, `find`, `file_upload`, `javascript_tool` and `tabs_close_mcp` in one ToolSearch, open your own tab and close it at the end. The built-in browser pane can't upload or download files; don't use it for Tripo.

- The workspace is `https://studio.tripo3d.ai/workspace/generate` (the old `www.tripo3d.ai/workspace/...` answers 404). Each model gets its own URL ending in its task id.
- The credit balance is in the header. Image to 3D costs 35, Retopo 40, Segment 40. Generation takes 2–3 minutes and the asset list shows a countdown; Retopo takes about 30 seconds. Several generations can run at once.
- Keep `javascript_tool` calls short: a call that awaits longer than about 45 seconds times out. Wait with `computer` `wait` (10 s at most per call) and check the asset list.
- Never patch the page's `URL.createObjectURL` or `HTMLAnchorElement.prototype.click` (the old `tools/buildings/tripo_export.js` did): it silently swallows Chrome's downloads.

## Uploading images

Convert the reference to PNG first (`dwebp -quiet in.webp -o out.png`), into the scratchpad. Then:
1. In the left panel (Model → HD Model), the first of the four input icons is **single image**; the second is multiview (Front, Left, Right, Back).
2. `find` "image file upload input" gives the hidden `<input type=file>`'s ref; `file_upload` with the PNG's absolute path fills it (under 10 MB per call). Never click the input: it opens a native picker you can't drive.
3. To replace an image, click the bin icon on its thumbnail first, then `find` the input again (refs change).

## Inputs with less shape detail

Agreed direction (Jiri, 2026-11-07, from the Reforged study in docs/art-direction.md): fewer triangles make our models chunkier and crisper, so the images Tripo starts from carry less shape detail. Reforged's chunky look is big flat facets with the small detail in the normal and ORM maps, not dense geometry.
- **Silhouette first.** Two or three big masses, then a few medium forms. Nothing that only reads up close.
- **Big planes and facets.** Stone as a handful of large flat faces with broad bevelled edges; chitin and armour as wide smooth plates; wood as a few bold planks.
- **Detail painted, not sculpted.** Grain, cracks, scales, rivets, stitching and veins live in the colour and normal map. At Retopo, Tripo bakes the full-detail relief into the normal map, so a low count keeps it while the forms are big.
- **No small separate parts**: no thin strands, spikes, fringes, chains, ropes, holes or lattices. They melt at the budget (and stall a Quad generation). Fold them into the body, make them equipment, or leave them out.

End every concept and Tripo reference prompt with the low-poly clause (buildings and units add their own after it):

> MADE FOR A LOW-POLY GAME MODEL: a few big, simple, chunky forms and a bold silhouette; large flat planes and broad bevelled facets; no small separate parts, no thin strands, spikes, fringes, chains, holes or lattice; fine detail such as grain, cracks, scales and rivets only painted on the surface, never sculpted.

## Settings that keep the concept

Learned on the ants' Soldier and Door-head (2026-10-29), whose first takes Jiri called horrible:
- **One front image, single-image mode.** Don't feed painted side or back views: a painted side invents its own body (a long neck, a thin torso), and Tripo trusts it over the front. Tripo infers the depth from the front well.
- **Generate at full detail**, then reduce. Geometry & Texture: Topology **Quad**, Polycount at the top of the slider (drag it right; about 45,000), Texture on, 2K, Remove Lighting and PBR on, H3.1 Best Quality. Asking for a game budget at generation (1,800 quads) cuts the spikes, mandibles and armour volume away.
- Click **Generate** through its ref (`find` "Generate button at bottom of left panel"): a coordinate click right after an upload, or while the settings panel is open, is often swallowed. Confirm a new "Generating…" tile appears top left of the asset list.
- The settings are saved between generations; open Geometry & Texture and check Quad and the polycount before every Generate anyway.
- Typing in the polycount box works (triple-click, type, Tab); the slider drag is the reliable way to the maximum.
- **Porous or lattice shapes** (a nest cast, coral, bone with many holes): a Quad generation stalls for 15 minutes and fails (credits come back), with or without Ultra Mesh Quality. Generate with Topology **Triangle** instead (about 50,000, done in 2–3 minutes), then Retopo it to quads. Smart Mesh overshoots on such shapes: 4,800 asked gave 6,325 quads, so ask about three quarters of the target.

## Retopo to the budget

Triangle budgets: agreed 2026-11-07 from the Reforged study (D119; docs/art-direction.md, Models). They replace 2026-10-27's unit 5k, hero 10k, building 10k, props 5k. A quad is two triangles; Retopo lands about 10 % over the count asked (2,000 gave 2,239 quads, 4.5k triangles).

| Class | Triangles | Retopo quads |
|---|---|---|
| Rock, small prop, plant, spire | 1k | 500 (Retopo's minimum) |
| Large rock, wall or kit piece | 2–3k | 1,000–1,400 |
| Landmark frame piece (a giant trunk, a parasol, a fern crown) | 4–6k | 1,800–2,700 |
| Equipment (a sword, a shield, a carried load) | 1k | 500 |
| Worker | 4k | 1,800 |
| Unit | 5k | 2,000 |
| Large unit, siege, mount | 8k | 3,600 |
| Hero | 10k | 4,500 |
| Farm, supply, small building | 4k | 1,800 |
| Tower | 6k | 2,700 |
| Production or tech building | 8k | 3,600 |
| Main hall (each tier) | 10k | 4,500 |

1. Open the full-detail model, then **Retopo** in the left toolbar (`/workspace/retopology/<id>`).
2. Quad, Smart Mesh on, Polygon Count (500–10,000; it resets to 10,000, so set it from the table every time). Retopology costs 40.
3. The result replaces the model in its asset tile (and is selected); the viewport's top right shows Topology, Faces (quads) and Vertices. Check the faces against the budget, then the shape against the full-detail model.
4. **Crisp, not melted.** At the budget the big forms hold their edges and the small ones have gone flat into the normal map. If a form melted or the model reads lumpy, simplify the concept (above) instead of raising the count. A smooth curved surface at a low count can bake rectangular facets into the normal map (the nest cast's leaf crown): look at it lit from the side, and fix the normals as `tools/buildings/nest_cast.py` does or add about 20 % to the count.

Never decimate a unit, hero or building in Blender: it wrecks the quads. Other static pieces through `tools/props/import_tripo.py` are Retopo'd here first; its `triangles` only trims an overshoot. A kit's hand-made LODs (skill canopy-assets, Environment kits) and static rock (below) are the places Blender reduces a mesh.

## Static rock: no Retopo, reduce in the import

Rock that must stay crisp (cliff masses, spikes, shards, slabs, kit rock; D136) skips Retopo: Smart Mesh rounds broken planes into clay and its baked normal map shades the facets soft. Budgets are unchanged (the table above).
1. Generate as above (Quad, polycount at the top, Ultra Mesh Quality off: 35 credits). The concept carries the crispness: big flat broken planes, hard chipped edges, no "boulder", no "rounded".
2. Export the full-detail model (about 90k triangles) and import it with `tools/props/import_tripo.py`, the item carrying:
   - `"triangles"`: the budget; `"weld": true` (also closes the few holes and slits left in deep cracks, so the piece is one closed body);
   - `"sharp": 32`: edges steeper than 32° shade hard, so facets read as broken planes;
   - `"detail": true`: the full-detail surface is baked onto the reduced one as a normal map, with crevice and rim masks for the palette;
   - `"palette"`: the stone's colour from one shared palette instead of Tripo's own (`mean`, `dark`, `light`, `contrast`, `strength`, and with `detail` the masks `top`, `cracks`, `rims`), so every piece of a stone matches the others and the scene needs no tint. Its optional `strata` (`spacing`, `value`, `relief`, `tilt`, `wave`, `broken`) bakes fine bedding into the normal map and the base colour: banding belongs there, never in geometry;
   - `"texture": 2048` for a mass over 12 m (1024 otherwise, 512 for shards and small slabs);
   - `"sink": {"metres": 1.0}` and `"root": 1.5`: the origin stands 1 m above the foot and the lowest band is drawn down 1.5 m more, so a piece placed at ground level is sunk a metre into it with body to spare on sloping ground. Flat slabs sink a few centimetres.
3. Check the piece on the zinc stage lit from the side and in the game under the map's light; adjust the palette there, never with a scenery tint.
`tools/props/charred_rock_masses.json` is a full example; `tools/assets/stone.py` holds the bake and the palette for other import scripts.

## Segment (buildings, kits)

On the finished model (a building, or a kit generated from one sheet: skill canopy-assets, Environment kits), **Segment** in the left toolbar (`/workspace/segmentation/<id>`): Balanced (8–15 parts, 40 credits), then Save. Units don't need it.

## Rig and animate (units)

Rig the retopologised model, not the full-detail one.
1. **Rig** in the left toolbar (`/workspace/rigging/<id>`): Humanoid with the Mixamo skeleton for a biped (a creature: Other), **Auto Rig** (20 credits, about 20 seconds). The skeleton shows over the model when it's done.
2. **Animate** (the toolbar entry below Rig, `/workspace/animate/<id>`), tab Preset. For each clip: click the search box, type the preset's name, click its card (it plays and gets a tick). Wait about 6 seconds between cards. A humanoid unit takes `idle`, `walk`, `run`, its attack (`slash` for a blade, `box_01` for a punch or shield bash, `shoot` for a ranged unit), `hit_to_body_01`, `fall` (death) and `cast_a_spell`. The search for `run` also finds `run_upstairs`: `run` is the second card. The clock icon beside the search lists the picked presets.
3. Export (below) with **Number of Animations** opened and **Select All** ticked (it starts at 0, which exports a bare skeleton). Leave "Animation stay in Place" off: `tools/units/tripo_unit.py` takes the root motion out itself. The GLB's clips are named `<preset>.001`.

## Export

1. Select the model in the asset list, then **Export** at the bottom of the viewport (`find` "Export button in bottom toolbar" gives its ref; its position moves between pages).
2. In the dialog: Format **GLB** (it remembers the last format; FBX is the default the first time), texture 2K, then the yellow **Export**.
3. Chrome downloads it to `~/Downloads` under Tripo's own title ("fantasy armored demon 3d model.glb"; typing a file name into the dialog doesn't stick). Wait for the newest `*.glb` there, then move it straight into the scratchpad under your own name:
   ```bash
   until f=$(ls -t ~/Downloads | head -1); [[ $f == *.glb ]]; do sleep 3; done
   mv ~/Downloads/"$f" <scratchpad>/models/<race>-<name>.glb
   ```
   Leave nothing of yours in Downloads, and never commit a raw export.
4. Click both Export buttons with `computer` (a ref or coordinates), never from `javascript_tool`: a scripted click converts the model but Chrome drops the download, and after that the tab may block further downloads (open a fresh tab). Exports now arrive as `tripo_convert_<id>.glb`. When another agent exports at the same time, check a file is yours (its size and triangle count) before moving it.

**Several small pieces from one generation** (plants, ground-cover clumps, mushroom sets): paint them as one sheet, a row of separate objects well apart, generate once and Retopo to the sum of their budgets; `import_tripo.py`'s `"pick"` then keeps one piece per item by where it lies in the sheet (`tools/props/wood_grave.json`).

## After export: the import step fixes the materials

Tripo offers only PBR on or off, and its maps don't follow our material ranges: metalness on things that aren't metal, roughness anywhere from glossy to chalky, no occlusion map. Keep PBR on (its roughness variation is worth keeping) and leave the rest to the import step (D119): every import path (`tools/props/import_tripo.py`, the building scripts through `kit.import_tripo`, `tools/units/tripo_unit.py`) runs `tools/assets/materials.py`, which zeroes metalness outside declared metal, remaps roughness into our range keeping its variation, and bakes an occlusion map when the script exports. What the piece is made of goes in its spec as the material declaration (`metal`, `glossy`; skill canopy-assets, Materials): decide it from the concept when you export, since only the declaration knows that a dark plate is steel and not chitin.

## Check before showing Jiri

- Look at the model in Tripo from the front, the side and from above at the game angle (drag the viewport), next to the agreed concept. The concept is the bar: if the silhouette, proportions or signature drifted, find which input caused it before generating again, and don't show it as a result.
- If the input image itself drifted from the concept (a turnaround painted thinner or taller than the sheet), repaint the input first; Tripo reproduces its input faithfully.
- One Tripo account is shared between sessions: touch only your own models.
