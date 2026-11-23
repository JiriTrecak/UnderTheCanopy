"""Defense of the Forest's buildings from Tripo, made game-ready in Blender:

    /Applications/Blender.app/Contents/MacOS/Blender -b -P tools/buildings/dotf_buildings.py -- \\
        <model.glb> <west|east> <tower|barracks|fort>

The West's are the ant colony's sand-clay architecture, the East's the beetle clan's armoured
chitin and steel (concepts in the old repository's .asset-work/concepts/buildings/dotf-towers/
and dotf-bases/, approved 2026-11-22: the towers `ant-guard-tower-a-1` and
`beetle-guard-tower-c-2`; the barracks `ant-barracks-a-2` and `beetle-barracks-a-1`, the forts
`ant-fort-a-2` and `beetle-fort-b-1`, with the ants' amber taken out). Each is one Tripo
image-to-3D model Retopo'd to its budget (tower 2,700 quads, barracks 3,600, fort 4,500). Here:
- normalised: footprint centred, ground at 0, WIDTH across (built at twice the footprint and
  shown at half scale, as the race towers are since D183);
- the atlas's royal-blue texels become the team mask in its alpha;
- a tower's `socket_crown`: where its gunner stands and its shots leave, on the crown's top
  centre (its height is printed, for the definition's garrison height).
They are static: nothing moves or glows at rest (D65)."""
import os, sys

import bpy
import mathutils
import numpy as np

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import kit  # noqa: E402

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
ARGS = sys.argv[sys.argv.index('--') + 1:]
SOURCE, SIDE, KIND = ARGS[0], ARGS[1], ARGS[2]
NAME = f'lanes-{SIDE}-' + {'tower': 'guard-tower', 'barracks': 'barracks', 'fort': 'fort'}[KIND]
TITLE = SIDE.title() + ' ' + {'tower': 'Guard Tower', 'barracks': 'Barracks', 'fort': 'Fort'}[KIND]
RACE = {'west': 'ants', 'east': 'beetles'}[SIDE]
OUT = os.path.join(ROOT, 'base', 'maps', 'skirmish', 'defense-of-the-forest.utcm', 'assets', 'buildings', NAME)
# Its footprint (tower 4 cells, barracks 8, fort 10), built at twice and shown at half
# (display.scale 0.5).
WIDTH = {'tower': 8.0, 'barracks': 16.0, 'fort': 20.0}[KIND]
# Where a tower's gunner stands, as a share of the height: the ants' parapet, the beetles' dome.
CROWN = {'west': 0.62, 'east': 0.86}[SIDE]
CLAY = {'west': 0.78, 'east': 1.0}[SIDE]

kit.reset()
# Sand clay and chitin are not metal; the beetles' brass and dark steel are.
kit.import_tripo(SOURCE, metal='auto' if SIDE == 'east' else 'none')
for o in list(bpy.context.scene.objects):
    if o.type != 'MESH':
        for c in o.children:
            m = c.matrix_world.copy()
            c.parent = None
            c.matrix_world = m
for o in [o for o in bpy.context.scene.objects if o.type != 'MESH']:
    bpy.data.objects.remove(o, do_unlink=True)
parts = [o for o in bpy.context.scene.objects if o.type == 'MESH']
pts = [o.matrix_world @ v.co for o in parts for v in o.data.vertices]
lo = mathutils.Vector([min(p[i] for p in pts) for i in range(3)])
hi = mathutils.Vector([max(p[i] for p in pts) for i in range(3)])
scale = WIDTH / max(hi.x - lo.x, hi.y - lo.y)
shift = mathutils.Matrix.Scale(scale, 4) @ mathutils.Matrix.Translation(
    (-(lo.x + hi.x) / 2, -(lo.y + hi.y) / 2, -lo.z))
for o in parts:
    o.data.transform(shift @ o.matrix_world)
    o.matrix_world = mathutils.Matrix.Identity(4)
    for p in o.data.polygons:
        p.use_smooth = True
    o.name = o.data.name = NAME
height = (hi.z - lo.z) * scale
tris = sum(sum(len(p.vertices) - 2 for p in o.data.polygons) for o in parts)
print('height', round(height, 2), 'triangles', tris)


def texture_of(mat):
    bsdf = mat.node_tree.nodes['Principled BSDF']
    link = bsdf.inputs['Base Color'].links
    node = link[0].from_node if link else None
    while node is not None and node.type != 'TEX_IMAGE':
        node = node.inputs[0].links[0].from_node if node.inputs and node.inputs[0].links else None
    return node


# --- Team colour: the royal-blue plates, banners and enamel of the shared atlas.
slots = []
for mat in {s.material for o in parts for s in o.material_slots if s.material}:
    node = texture_of(mat)
    if node is None:
        continue
    w, h = node.image.size
    px = np.array(node.image.pixels[:], dtype=np.float32).reshape(h, w, 4)
    rgb = px[:, :, :3]
    blue = rgb[:, :, 2] - np.maximum(rgb[:, :, 0], rgb[:, :, 1])
    # Royal blue, not the violet of substance glass (violet's red outweighs its green).
    violet = np.clip((rgb[:, :, 0] - rgb[:, :, 1] - 0.02) / 0.06, 0.0, 1.0)
    mask = np.clip((blue - 0.04) / 0.1, 0.0, 1.0) * (rgb[:, :, 2] > 0.08) * (1.0 - violet)
    print(mat.name, 'team mask mean', round(float(mask.mean()), 3))
    if mask.mean() < 0.002:
        continue
    team = bpy.data.images.new(NAME + '-team', w, h, alpha=True)
    # The ants' sand clay comes out of Tripo near white and burns out under the game's sun:
    # toned to the concepts' ochre.
    shown = rgb.copy()
    if SIDE == 'west':
        # No amber (Jiri, 2026-11-22): saturated orange texels (a tower's resin tip) become the
        # clay around them, keeping their shading.
        hi_, lo_ = rgb.max(2), rgb.min(2)
        sat = (hi_ - lo_) / np.maximum(hi_, 1e-4)
        warm = (rgb[:, :, 0] >= rgb[:, :, 1]) & (rgb[:, :, 1] >= rgb[:, :, 2])
        clay = warm & (sat > 0.2) & (sat < 0.5) & (hi_ > 0.3)
        if clay.any():
            ref = np.median(rgb[clay], axis=0)
            amber = np.clip((sat - 0.58) / 0.12, 0.0, 1.0) * warm
            lum = rgb @ np.array([0.2126, 0.7152, 0.0722], np.float32)
            tone = ref[None, None, :] * (lum / max(float(ref @ np.array([0.2126, 0.7152, 0.0722])), 1e-4))[..., None]
            shown = shown * (1 - amber[..., None]) + np.clip(tone, 0, 1) * amber[..., None]
            print('amber share', round(float(amber.mean()), 4))
    shown = shown * (CLAY + (1.0 - CLAY) * mask[..., None])
    team.pixels[:] = np.concatenate([shown, mask[..., None]], axis=2).ravel()
    team.alpha_mode = 'CHANNEL_PACKED'
    team.pack()
    node.image = team
    mat.name = 'TC_' + NAME + ('' if not slots else f'-{len(slots)}')
    mat['teamColorMask'] = 'baseColorAlpha'
    slots.append(mat.name)

if KIND == 'tower':
    kit.socket('socket_crown', (0.0, 0.0, height * CROWN))
    print('garrison height at display scale', round(height * CROWN * 0.5, 2))

asset = {
    'id': 'asset.models.buildings.' + NAME, 'name': TITLE, 'kind': 'building',
    'tags': [RACE, 'tripo', 'team-mask', KIND, 'defense-of-the-forest'], 'race': RACE,
    'resources': [{'role': 'geometry', 'index': 1, 'format': 'glb'},
                  {'role': 'source', 'index': 1, 'format': 'blend'}],
    'transform': {'scale': 1, 'pivot': [0, 0, 0], 'up': 'Y', 'forward': '+Z'},
    'capabilities': {
        'teamColor': {'mode': 'mask', 'slots': slots},
        'blocker': {'shape': 'box', 'size': [WIDTH, WIDTH], 'offset': [0, 0]},
        'vegetationClearance': WIDTH / 2,
        'groundContact': {'mode': 'pivot'},
    },
    'display': {'scale': 0.5, 'healthHeight': round((height + 0.6) * 0.5, 2)},
    'shading': 'building',
    'license': 'Generated with Tripo (image to 3D, Retopo) from an ImageGen (gpt-image-2) concept '
               'for Under the Canopy; made game-ready by tools/buildings/dotf_buildings.py.',
}
kit.export(OUT, NAME, asset)
