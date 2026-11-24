---
name: canopy-edge-kit
description: How to make a biome's edge kit (cliff kit) as a rock kit (D193) — ZeroSpace's few rocks (a face rock, a flat lip slab, rubble) that the map generator lays itself along every wall's curve; the manifest's rocks and bounds, the concept sheet, Tripo, the rock models, the biome's blocks.kit, and checking on a clean test map. Use before making, remaking or changing any edge kit, cliff wall rock or lip slab.
---

# Edge kits

Read **canopy-assets** (Cliff kits: the piece contract, the rock material) and **canopy-tripo** first. This skill is the method on top of them.

## What the generator needs

A rock kit (D193): the biome's `blocks.kit` names a manifest (`base/landscape/kits/<kit>.json`) that lists **rocks**, not pieces:

```json
{"kit": "my-kit", "rocks": {
  "face":   [{"model": "asset.models.…-face",   "min": [-0.4, 0, -0.33], "max": [0.4, 1.0, 0.33]}],
  "lip":    [{"model": "asset.models.…-slab",   "min": [-0.5, 0, -0.5],  "max": [0.5, 0.17, 0.5]}],
  "rubble": [{"model": "asset.models.…-rubble", "min": […], "max": […]}],
  "faceStep": 1.1, "lipStep": 2.0, "rubbleStep": 2.4, "faceHeight": 4.4, "lipWidth": 3.0
}}
```

The generator (`canopy_scene::generate::kit::rocks_along`) lays them itself along every wall, on the wall's line as one spline smoothed into a curve (never by cells), the layout measured on ZeroSpace's Canyon:
- **Face rocks** about a metre apart, any turn, centres back from the edge so their fronts stand just past it, tops 15 cm under the wall's top; under most of them the same rock again, same setback, its top 1.5–2.8 m lower (it fills the face to the foot); a row more for a two-level drop.
- **Lip slabs** about two metres apart, turned any way, reaching a third of their width out over the face. The shader lays their tops flat on the wall's top and paints the ground over them up to a line that wanders with the lip.
- **Rubble** along the foot.
- **A ramp's side is the same wall, tilted**: the same rocks, slabs and ground line follow the ramp's edge down to its foot. Nothing special to author.

The wall itself stands straight down (a sheet), and its top is the ground as it stood, drawn cell by cell (`generate::ground_tops`). `min`/`max` are each model's bounds in model space (Y up), so the generator can scale and seat it. Several models per role vary the wall.

## The reference: ZeroSpace's few rocks (Jiri, 2026-11-18)

Edge kits follow ZeroSpace, never heaped banks of fitted pieces (Wood Grave's, removed with the pieces kits). ZeroSpace's Canyon builds every cliff from about four meshes (the local study in `target/zs-lab`, `zerospace-cliff-breakdown.png`; memory `zerospace-lab`): one face rock about 4 × 4 × 5 m (a solid block, a steep front of stacked vertical facets, light horizontal layering) copied about once a metre; one flat lip slab about 4 m across and 0.6 m thick laid along the top edge every 2 m; two rubble rocks at the foot. A kit is those rocks; nothing is assembled into wall pieces.

## Steps

1. **Concept sheet** (gpt-image-2, `tools/buildings/concept.sh`): the rocks side by side on a plain light grey background, front-left about 35° down, one light. References: `zerospace-cliff-breakdown.png` (shapes) and the biome's stone look. Name each rock's role and size in the prompt; end with the low-poly clause (canopy-tripo). Three takes; Jiri picks.
2. **Tripo** (canopy-tripo): one generation per rock from its crop of the sheet (one front image, full detail, quads), Retopo: face rock about 2,500 quads, slab 1,500, rubble 600–800. Export GLB.
3. **Rock models**: each GLB through our material fix (`tools/assets/materials.py`: `import_glb`, then `bake_occlusion`), one material, its images 1024² (the terrain's tile arrays take kit textures at that size), written as an asset folder; record its bounds (game frame: Y up) for the manifest. (`tools/assets/rock_models.py` does it in Blender; the Enchanted Forest's kit, `landscape/kits/enchanted-forest-rocks.json`, was made with it.)
4. **Manifest and biome**: write `landscape/kits/<kit>.json` with the rocks and their bounds; the biome's `blocks.kit` `{name, manifest, rock: {albedo, normal, band, tile, roughness}}`.
5. **Cook and check** on a clean test map with every shape a wall meets, nothing painted or sculpted (`base/maps/test/kit-test.utcm`, Kit Test: an L plateau, a two-level mesa, straight, natural, half-cut and fully cut ramps, cut corners, a hill leaning on a plateau, a round plateau and a bay drawn as outlines, a wall over shallow and deep water; switch its biome to the kit's) before any real map: from the RTS camera at game zoom, from above and from the side along a ramp. Look for: no line or band where the plateau meets the slabs, no dent or hole behind a wall or at its ends, ramp edges running down to the foot as one continuous lip, corners closed, face rocks solid to the foot, nothing poking through the plateau or a ramp.
6. **When something looks wrong, look at the mesh first**: `CANOPY_SHOW_MESH=1 canopy shot …` draws the ground's cells and triangles, the walls' tops magenta, lip slabs red, face rocks blue. It tells in one picture which part an artifact is (a dent in the ground, a slab, a rock), which a normal render does not.

## Never

- **Never assemble rocks into wall pieces for the fitter** (13 baked pieces where 4 rocks do), and **never heap loose round boulders into banks** (tried 2026-11-18 with a bought pack's boulders: the fitter's squash, flatten and end-matching crushed them into crumpled slabs, lumpy tops, and a seam line where the tops met the plateau). Loose boulders are scenery: place them along the rims with the Scatter brush.
- **Never take a heaped-bank sheet as the kit reference.** ZeroSpace's face rock + lip slab is the reference.
- **Never treat a ramp's side as a special case** (tried 2026-11-18: no slabs there, rocks shrunk or trimmed at its ends, each fix bred the next artifact). It is the same spline as a cliff, tilted; a wall's end runs out along its tail into the ground.
- **Never fix what shows through the ground by moving rocks.** If something shows where the ground should be, the ground's top is missing there (a dent the sinking left): the tops are built from the grid (`ground_tops`) so that cannot happen; check the mesh view before touching the layout.
- **Never ship lumpy tops.** The top must be flat and level (the lip slabs); the rock shading blends the plateau's ground onto flat, up-facing tops only.
