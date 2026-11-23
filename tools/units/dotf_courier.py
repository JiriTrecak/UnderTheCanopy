"""Defense of the Forest's courier, a satchel moth, from Tripo, made game-ready and animated:

    /Applications/Blender.app/Contents/MacOS/Blender -b -P tools/units/dotf_courier.py -- \\
        <courier-moth-segmented.glb>

The concept is `courier-moth-2` (the old repository's .asset-work/concepts/buildings/
dotf-courier/, approved 2026-11-22): a round cream moth with four broad wings, a royal-blue
scarf and a leather satchel slung under it. Tripo's image-to-3D of its front-left reference
(`courier-moth-tripo-2`), Retopo'd to the unit budget (2,000 quads) and segmented (Balanced),
so each wing is its own part. Like the Steamwing it is rigid and animated by nodes, not skinned:
- the body (head, abdomen, scarf, antennae, satchel and straps) and four wings, each wing hinged
  at its root and beating about the body's long axis, the hind pair a little behind the fore;
- the royal-blue scarf and wing marks become the team mask (base colour alpha); the dark eyes
  stay;
- the lowest point (the satchel) at z 0 under the pivot; the game lifts flyers to their
  `flightHeight` and drops the corpse to the floor;
- clips: `idle` (hovering, a soft bob), `walk` (also `run`: flying forward, nose down, a quicker
  beat), `hit`, `death` (the wings fold up, it tumbles and lies on its side)."""
import math, os, sys

import bpy
import mathutils
import numpy as np

sys.path.insert(0, os.path.join(os.path.dirname(os.path.dirname(os.path.abspath(__file__))), 'buildings'))
import kit  # noqa: E402

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
SOURCE = sys.argv[sys.argv.index('--') + 1:][0]
NAME = 'lanes-courier'
OUT = os.path.join(ROOT, 'base', 'maps', 'skirmish', 'defense-of-the-forest.utcm', 'assets', 'units', NAME)
SPAN = 1.5  # metres wingtip to wingtip; display.scale 2 shows it at 3 m
DISPLAY_SCALE = 2.0

kit.reset()
kit.import_tripo(SOURCE, metal='none')
for o in list(bpy.context.scene.objects):
    if o.type != 'MESH':
        for c in o.children:
            m = c.matrix_world.copy()
            c.parent = None
            c.matrix_world = m
for o in [o for o in bpy.context.scene.objects if o.type != 'MESH']:
    bpy.data.objects.remove(o, do_unlink=True)
parts = [o for o in bpy.context.scene.objects if o.type == 'MESH']
for o in parts:
    o.data.transform(o.matrix_world)
    o.matrix_world = mathutils.Matrix.Identity(4)


def bounds(objs):
    vs = np.array([v.co[:] for o in objs for v in o.data.vertices])
    return mathutils.Vector(vs.min(0)), mathutils.Vector(vs.max(0))


# Normalise: centred, lowest point at z 0, SPAN across.
lo, hi = bounds(parts)
scale = SPAN / (hi.x - lo.x)
fit = mathutils.Matrix.Scale(scale, 4) @ mathutils.Matrix.Translation((-(lo.x + hi.x) / 2, -(lo.y + hi.y) / 2, -lo.z))
for o in parts:
    o.data.transform(fit)
    for p in o.data.polygons:
        p.use_smooth = True
# Wings by shape: the big parts reaching out past the body's sides.
body_half = 0.3 * SPAN / 2
wing_parts = []
for o in parts:
    a, b = bounds([o])
    if max(abs(a.x), abs(b.x)) > SPAN / 2 * 0.8 and min(abs(a.x), abs(b.x)) > body_half * 0.4 and len(o.data.polygons) > 100:
        wing_parts.append(o)
assert len(wing_parts) == 4, [o.name for o in wing_parts]
body_parts = [o for o in parts if o not in wing_parts]
MAT = parts[0].data.materials[0]


def texture_of(mat):
    bsdf = mat.node_tree.nodes['Principled BSDF']
    link = bsdf.inputs['Base Color'].links
    node = link[0].from_node if link else None
    while node is not None and node.type != 'TEX_IMAGE':
        node = node.inputs[0].links[0].from_node if node.inputs and node.inputs[0].links else None
    return node


# --- Team colour: the royal-blue scarf and wing marks (the dark navy eyes are too dark).
node = texture_of(MAT)
W, H = node.image.size
px = np.array(node.image.pixels[:], np.float32).reshape(H, W, 4)
rgb = px[:, :, :3]
blue = rgb[:, :, 2] - np.maximum(rgb[:, :, 0], rgb[:, :, 1])
mask = np.clip((blue - 0.05) / 0.1, 0.0, 1.0) * np.clip((rgb[:, :, 2] - 0.18) / 0.08, 0.0, 1.0)
print('team mask mean', round(float(mask.mean()), 4))
team = bpy.data.images.new(NAME + '-team', W, H, alpha=True)
# Tripo's cream is near white and burns out under the game's sun: toned to the concept's value.
shown = rgb * (0.72 + 0.28 * mask[..., None])
team.pixels[:] = np.concatenate([shown, mask[..., None]], axis=2).ravel()
team.alpha_mode = 'CHANNEL_PACKED'
team.pack()
node.image = team
MAT.name = 'TC_' + NAME
MAT['teamColorMask'] = 'baseColorAlpha'


def join(objs, name):
    bpy.ops.object.select_all(action='DESELECT')
    for o in objs:
        o.select_set(True)
    bpy.context.view_layer.objects.active = objs[0]
    bpy.ops.object.join()
    out = bpy.context.view_layer.objects.active
    out.name = out.data.name = name
    return out


body = join(body_parts, 'body')
blo, bhi = bounds([body])
PIVOT = mathutils.Vector((0.0, (blo.y + bhi.y) / 2, (blo.z + bhi.z) / 2))
body.data.transform(mathutils.Matrix.Translation(-PIVOT))
body.rotation_mode = 'XYZ'
body.location = PIVOT
REST = body.location.copy()

wings = {}  # (side, 'fore'|'hind') -> (object, sign)
by_side = {'r': [], 'l': []}
for o in wing_parts:
    a, b = bounds([o])
    by_side['r' if a.x + b.x > 0 else 'l'].append(o)
for key, objs in by_side.items():
    objs.sort(key=lambda o: -bounds([o])[1].z)  # the fore wing rides higher
    for pair, o in zip(('fore', 'hind'), objs):
        name = f'wing-{pair}-{"right" if key == "r" else "left"}'
        o.name = o.data.name = name
        vs = np.array([v.co[:] for v in o.data.vertices])
        reach = np.abs(vs[:, 0])
        inner = vs[reach < reach.min() + 0.06 * SPAN]
        hinge = mathutils.Vector(inner.mean(0))
        o.data.transform(mathutils.Matrix.Translation(-hinge))
        o.rotation_mode = 'XYZ'
        o.parent = body
        o.matrix_parent_inverse = mathutils.Matrix.Identity(4)
        o.location = hinge - PIVOT
        wings[(key, pair)] = (o, 1.0 if key == 'r' else -1.0)
        print(name, 'hinge', [round(v, 3) for v in hinge])


# --- Clips: sampled every frame, one action per clip with a slot per node (as the Steamwing).
def keyclip(obj, name, frames, pose):
    action = bpy.data.actions.get(name) or bpy.data.actions.new(name)
    ad = obj.animation_data_create()
    ad.action = action
    for f in frames:
        for (path, index), value in pose(f).items():
            getattr(obj, path)[index] = value
            obj.keyframe_insert(data_path=path, index=index, frame=f)
    for fc in kit._fcurves(action):
        for kp in fc.keyframe_points:
            kp.interpolation = 'LINEAR'
    track = ad.nla_tracks.new()
    track.name = name
    track.strips.new(name, int(frames[0]), action)
    ad.action = None


U = SPAN / 1.5


def body_pose(dz=0.0, dy=0.0, pitch=0.0, roll=0.0):
    return {('location', 0): REST.x, ('location', 1): REST.y + dy * U, ('location', 2): REST.z + dz * U,
            ('rotation_euler', 0): pitch, ('rotation_euler', 1): roll, ('rotation_euler', 2): 0.0}


def wing_pose(sign, beat=0.0, sweep=0.0):
    """`beat` > 0 raises the tip (about the long axis); `sweep` > 0 folds it back."""
    return {('rotation_euler', 0): 0.0, ('rotation_euler', 1): -sign * beat, ('rotation_euler', 2): sign * sweep}


def stroke(phase):
    """One beat: a quick downstroke, a slower recovery."""
    return math.sin(2 * math.pi * phase + 0.35 * math.sin(2 * math.pi * phase))


LAG = {'fore': 0.0, 'hind': 0.12}  # the hind pair follows the fore pair
AMP = {'fore': 0.6, 'hind': 0.45}


def animate(name, frames, body_at, beat_at, sweep_at=lambda f, pair: 0.0):
    keyclip(body, name, frames, body_at)
    for (key, pair), (o, sign) in wings.items():
        keyclip(o, name, frames, lambda f, s=sign, p=pair: wing_pose(s, beat_at(f, p), sweep_at(f, p)))


# idle: hovering, two lazy beats a loop, the body bobbing against them.
FI = 30
animate('idle', range(0, FI + 1),
        lambda f: body_pose(dz=-0.04 * math.sin(4 * math.pi * f / FI + 0.7), pitch=0.04 * math.sin(2 * math.pi * f / FI)),
        lambda f, p: AMP[p] * stroke(2 * f / FI - LAG[p]))
# walk (and run): flying forward, nose down, three quick beats a loop.
FW = 24
animate('walk', range(0, FW + 1),
        lambda f: body_pose(dz=-0.03 * math.sin(6 * math.pi * f / FW + 0.7), pitch=0.18 + 0.03 * math.sin(6 * math.pi * f / FW)),
        lambda f, p: AMP[p] * 1.15 * stroke(3 * f / FW - LAG[p]))
# hit: a flinch and a wobble, the wings flare up.
FH = 12
animate('hit', range(0, FH + 1),
        lambda f: body_pose(dz=-0.08 * math.sin(math.pi * f / FH), roll=0.3 * math.sin(math.pi * f / FH),
                            pitch=-0.12 * math.sin(math.pi * f / FH)),
        lambda f, p: 0.5 * math.sin(math.pi * f / FH))


def ease(t):
    t = min(max(t, 0.0), 1.0)
    return t * t * (3 - 2 * t)


# death: a last flutter, the wings fold up over the back, it tips onto its side and lies still.
FD = 45
ROLL_D, FOLD_D = 1.15, 1.05


def crashed_lift():
    rot = mathutils.Euler((0.0, ROLL_D, 0.0), 'XYZ').to_matrix().to_4x4()
    mb = mathutils.Matrix.Translation(REST) @ rot
    zs = [(mb @ v.co).z for v in body.data.vertices]
    for (key, pair), (o, sign) in wings.items():
        mw = mb @ mathutils.Matrix.Translation(o.location) @ mathutils.Euler((0.0, -sign * FOLD_D, 0.0), 'XYZ').to_matrix().to_4x4()
        zs += [(mw @ v.co).z for v in o.data.vertices]
    return -min(zs) / U - 0.03


LIFT = crashed_lift()


def death_body(f):
    if f <= 8:
        k = math.sin(math.pi * f / 16)
        return body_pose(dz=0.05 * k, pitch=-0.1 * k)
    t = ease((f - 8) / 18)
    pose = body_pose(dz=LIFT * t, roll=ROLL_D * t, pitch=-0.1 * (1 - t))
    if f > 26:
        b = math.exp(-(f - 26) / 4.0) * math.sin(math.pi * min(1.0, (f - 26) / 8.0))
        pose[('location', 2)] += 0.04 * U * b
    return pose


animate('death', range(0, FD + 1), death_body,
        lambda f, p: 0.5 * math.sin(math.pi * f / 8) if f <= 8 else FOLD_D * ease((f - 8) / 14))

body.location = REST
body.rotation_euler = (0, 0, 0)
for o, _ in wings.values():
    o.rotation_euler = (0, 0, 0)

meshes = [o for o in bpy.data.objects if o.type == 'MESH']
tris = sum(sum(len(p.vertices) - 2 for p in o.data.polygons) for o in meshes)
lo, hi = bounds([body])
height = hi.z - lo.z
print('triangles', tris, 'body length', round(hi.y - lo.y, 2), 'height', round(height, 2))

asset = {
    'id': 'asset.models.units.' + NAME, 'name': 'Courier Moth', 'kind': 'unit',
    'tags': ['tripo', 'flyer', 'animated', 'team-mask', 'defense-of-the-forest'],
    'resources': [{'role': 'geometry', 'index': 1, 'format': 'glb'},
                  {'role': 'source', 'index': 1, 'format': 'blend'}],
    'transform': {'scale': 1, 'pivot': [0, 0, 0], 'up': 'Y', 'forward': '+Z'},
    'capabilities': {
        'teamColor': {'mode': 'mask', 'slots': [MAT.name]},
        'animations': [
            {'semantic': 'idle', 'clip': 'idle', 'loop': True, 'events': []},
            {'semantic': 'walk', 'clip': 'walk', 'loop': True, 'events': []},
            {'semantic': 'run', 'clip': 'walk', 'loop': True, 'events': []},
            {'semantic': 'hit', 'clip': 'hit', 'loop': False, 'events': []},
            {'semantic': 'death', 'clip': 'death', 'loop': False, 'events': []},
        ],
        'groundContact': {'mode': 'pivot'},
    },
    'display': {'scale': DISPLAY_SCALE, 'character': 'base', 'healthHeight': round((height + 0.3) * DISPLAY_SCALE, 1)},
    'license': 'Generated with Tripo (image to 3D, Retopo, segmentation) from an ImageGen (gpt-image-2) concept for '
               'Under the Canopy; prepared and animated by tools/units/dotf_courier.py.',
}
kit.export(OUT, NAME, asset)
