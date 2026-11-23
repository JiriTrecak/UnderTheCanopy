"""Defense of the Forest's lane catapult (the siege creep of every fourth wave) from Tripo, made
game-ready and animated in Blender:

    /Applications/Blender.app/Contents/MacOS/Blender -b -P tools/units/lanes_catapult.py -- \\
        <lanes-catapult-body.glb> <lanes-catapult-arm.glb> <lanes-catapult-nut.glb> [--check <png prefix>]

The concept is art/styles/lanes-catapult.png (gpt-image-2, 2026-11-23): a squat twig-and-plank
catapult on four log-slice wheels with an oak-leaf bumper, a royal-blue deck and side plates,
and one bent twig arm ending in an acorn-cap bucket that holds a hazelnut. Three Tripo
image-to-3D models of its references (art/styles/lanes-catapult-tripo-{body,arm,nut}.png),
each Retopo'd: the body without its arm (2,659 quads), the arm (528), the nut (543). It is a
rigid machine animated by nodes (like the buildings' moving parts, D65), never skinned:
- `chassis` (frame, deck, posts, crossbar, leaves) pivots at the axle height under the middle;
  its four wheels are split from it by where their UV islands lie and turn on their hubs;
- the `arm` hinges on the crossbar; the `nut` rides in its bucket, vanishes at the throw and
  is back once the arm has come down again (reloaded);
- the royal-blue deck and plates (and the hub caps) become the team mask (base colour alpha);
- sockets: `socket_projectile` in the bucket (rides the arm), `socket_deck` on the deck;
- clips: `idle` (the rest pose held), `walk` (also `run`: the wheels roll two turns a loop, the
  frame rocks a little and the arm sways; `nominalSpeed` matches the roll to the ground),
  `attack` (the arm cranks back, whips over the top and throws at `release`, then comes back
  down and is reloaded), `hit`, `death` (a front wheel comes off, the frame drops onto that
  corner, the arm snaps forward, `break` as it gives way);
- a second model, `geometry_2.glb`, is the hazelnut alone, flown by the projectile effect.

Blender is Z-up in metres; the unit faces -Y (glTF +Z, the asset transform's forward).
`--check <prefix>` also renders the rest pose and the clips' key frames from the game angle
and the side into `<prefix>-*.png` for review."""
import math, os, sys

import bmesh
import bpy
import mathutils
import numpy as np

sys.path.insert(0, os.path.join(os.path.dirname(os.path.dirname(os.path.abspath(__file__))), 'buildings'))
import kit  # noqa: E402

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
ARGS = sys.argv[sys.argv.index('--') + 1:]
BODY, ARM, NUT = ARGS[:3]
CHECK = ARGS[ARGS.index('--check') + 1] if '--check' in ARGS else None
NAME = 'lanes-catapult'
OUT = os.path.join(ROOT, 'base', 'maps', 'skirmish', 'defense-of-the-forest.utcm', 'assets', 'units', NAME)
V = mathutils.Vector

LEN = 2.6          # body length (m, front leaves to rear wheels) at display scale 1
ARM_LEN = 0.66     # the arm's length, share of LEN
NUT_SHARE = 0.26   # the nut's diameter, share of the arm's length
REST = math.radians(38)  # the arm leans back this far from upright at rest
PIVOT_SHARE = 0.11  # where the arm hinges on the crossbar, share of its length from its foot
WALK = 30          # walk loop, frames: the wheels turn twice
TURNS = 2

# --- The body: normalised, the wheels split off.
kit.reset()
kit.import_tripo(BODY)


def flatten():
    for o in list(bpy.context.scene.objects):
        if o.type != 'MESH':
            for c in o.children:
                m = c.matrix_world.copy()
                c.parent = None
                c.matrix_world = m
    for o in [o for o in bpy.context.scene.objects if o.type != 'MESH']:
        bpy.data.objects.remove(o, do_unlink=True)


def bake(o):
    o.data.transform(o.matrix_world)
    o.matrix_world = mathutils.Matrix.Identity(4)
    return o


def verts(o):
    return np.array([v.co[:] for v in o.data.vertices])


flatten()
chassis = bake([o for o in bpy.context.scene.objects if o.type == 'MESH'][0])
chassis.name = chassis.data.name = 'chassis'
p = verts(chassis)
lo, hi = p.min(0), p.max(0)
k = LEN / (hi[1] - lo[1])
chassis.data.transform(mathutils.Matrix.Scale(k, 4) @ mathutils.Matrix.Translation(
    (-(lo[0] + hi[0]) / 2, -(lo[1] + hi[1]) / 2, -lo[2])))
for f in chassis.data.polygons:
    f.use_smooth = True
p = verts(chassis)
W = p[:, 0].max()
print('body %.2f x %.2f x %.2f m' % (2 * W, LEN, p[:, 2].max()))

# Wheels: the outer disc faces stand beyond the side plates; their hubs from those.
outer = p[np.abs(p[:, 0]) > W - 0.04 * LEN]
wheels = {}
for side, sx in (('l', -1), ('r', 1)):
    for end, sy in (('f', -1), ('b', 1)):
        q = outer[(np.sign(outer[:, 0]) == sx) & (np.sign(outer[:, 1]) == sy)]
        cy, cz = (q[:, 1].min() + q[:, 1].max()) / 2, (q[:, 2].min() + q[:, 2].max()) / 2
        r = max(q[:, 1].max() - q[:, 1].min(), q[:, 2].max() - q[:, 2].min()) / 2
        wheels['wheel_' + side + end] = (sx, cy, cz, r)
R = float(np.mean([w[3] for w in wheels.values()]))
HUB = float(np.mean([w[2] for w in wheels.values()]))
print('wheel radius %.3f, hub height %.3f' % (R, HUB))

# Each connected island of faces (Tripo's UV islands) belongs to a wheel when nearly all of it
# lies inside that wheel's disc, outboard of the side plates.
INNER = W - 0.115 * LEN
names = list(wheels)
bm = bmesh.new()
bm.from_mesh(chassis.data)
label = bm.faces.layers.int.new('wheel')
seen = set()
for f in bm.faces:
    if f.index in seen:
        continue
    stack, comp = [f], []
    seen.add(f.index)
    while stack:
        g = stack.pop()
        comp.append(g)
        for e in g.edges:
            for h in e.link_faces:
                if h.index not in seen:
                    seen.add(h.index)
                    stack.append(h)
    co = np.array([v.co[:] for g in comp for v in g.verts])
    for i, name in enumerate(names):
        sx, cy, cz, r = wheels[name]
        inside = (co[:, 0] * sx > INNER) & (np.hypot(co[:, 1] - cy, co[:, 2] - cz) <= r * 1.06)
        if inside.mean() > 0.97:
            for g in comp:
                g[label] = i + 1
            break
bm.to_mesh(chassis.data)
bm.free()


def split(obj, number, name):
    """Moves the faces whose `wheel` label is `number` into a new object `name`."""
    new = obj.copy()
    new.data = obj.data.copy()
    new.name = new.data.name = name
    bpy.context.scene.collection.objects.link(new)
    for o, keep in ((new, True), (obj, False)):
        bm_ = bmesh.new()
        bm_.from_mesh(o.data)
        lay = bm_.faces.layers.int['wheel']
        gone = [f for f in bm_.faces if (f[lay] == number) != keep]
        bmesh.ops.delete(bm_, geom=gone, context='FACES')
        bm_.to_mesh(o.data)
        bm_.free()
    print(name, len(new.data.polygons), 'faces')
    return new


wheel_objs = {name: split(chassis, i + 1, name) for i, name in enumerate(names)}
for o in [chassis, *wheel_objs.values()]:
    o.data.attributes.remove(o.data.attributes['wheel'])

BODY_MAT = chassis.data.materials[0]

# --- The arm and the nut.
before = set(bpy.data.objects)
kit.import_tripo(ARM)
flatten()
arm = bake([o for o in bpy.data.objects if o not in before and o.type == 'MESH'][0])
arm.name = arm.data.name = 'arm'
before = set(bpy.data.objects)
kit.import_tripo(NUT, glossy='all')
flatten()
nut = bake([o for o in bpy.data.objects if o not in before and o.type == 'MESH'][0])
nut.name = nut.data.name = 'nut'
for o in (arm, nut):
    for f in o.data.polygons:
        f.use_smooth = True

# The arm in its own frame: foot to bucket along +Z, the bucket's mouth to -Y (forward when
# upright, up-and-forward when leaning back).
a = verts(arm)
z0, z1 = a[:, 2].min(), a[:, 2].max()
foot = a[a[:, 2] < z0 + 0.08 * (z1 - z0)].mean(0)
cup = a[a[:, 2] > z0 + 0.72 * (z1 - z0)]
cup_c = (cup.min(0) + cup.max(0)) / 2
shaft = V(cup_c - foot).normalized()
mouth = V(cup_c - cup.mean(0))
mouth = (mouth - shaft * mouth.dot(shaft)).normalized()
side = shaft.cross(mouth)
# Columns are the arm's axes in the old frame; the new frame wants shaft = Z, mouth = -Y.
old = mathutils.Matrix((side, -mouth, shaft)).transposed()  # columns: x, y, z of new frame
turn = old.inverted().to_4x4()
s = ARM_LEN * LEN / (z1 - z0)
arm.data.transform(mathutils.Matrix.Scale(s, 4) @ turn @ mathutils.Matrix.Translation(-V(foot)))
a = verts(arm)
arm_h = a[:, 2].max() - a[:, 2].min()
cup = a[a[:, 2] > a[:, 2].min() + 0.72 * arm_h]
CUP = V((cup.min(0) + cup.max(0)) / 2)
CUP_W = float(min(cup.max(0)[0] - cup.min(0)[0], cup.max(0)[1] - cup.min(0)[1]))
print('arm %.2f m, bucket %.2f m wide at' % (arm_h, CUP_W), [round(c, 2) for c in CUP])

# The nut: its diameter a share of the arm's length, seated in the bucket's mouth.
n = verts(nut)
nc = (n.min(0) + n.max(0)) / 2
nd = float((n.max(0) - n.min(0)).max())
NUT_D = NUT_SHARE * arm_h
nut.data.transform(mathutils.Matrix.Scale(NUT_D / nd, 4) @ mathutils.Matrix.Translation(-V(nc)))
SEAT = CUP + V((0, -0.22 * NUT_D, 0.04 * NUT_D))  # in the arm's frame, nestled in the mouth

# --- Nodes: chassis at the axle height, wheels on their hubs, arm on the crossbar.
c = verts(chassis)
# The crossbar: the highest wood across the middle, between the posts.
mid = c[(np.abs(c[:, 0]) < 0.25 * LEN) & (np.abs(c[:, 1]) < 0.15 * LEN)]
top = mid[mid[:, 2] > mid[:, 2].max() - 0.06 * LEN]
BAR = V((0.0, float(top[:, 1].mean()), float(top[:, 2].max() - 0.045 * LEN)))
print('crossbar pivot', [round(x, 2) for x in BAR])


def node(obj, pivot, parent=None, rest=(0, 0, 0)):
    """The node's origin at `pivot` (world, at rest), mesh unmoved; Euler XYZ for clips."""
    obj.data.transform(mathutils.Matrix.Translation(-pivot))
    obj.rotation_mode = 'XYZ'
    if parent is None:
        obj.location = pivot
    else:
        obj.parent = parent
        obj.matrix_parent_inverse = mathutils.Matrix.Identity(4)
        obj.location = pivot - parent.location
    obj.rotation_euler = rest
    return obj


CHASSIS = V((0.0, 0.0, HUB))
node(chassis, CHASSIS)
for name, w in wheel_objs.items():
    wv = verts(w)
    hub = V((float((wv[:, 0].min() + wv[:, 0].max()) / 2), wheels[name][1], wheels[name][2]))
    node(w, hub, chassis)
# The arm's mesh is in its own frame with the foot at 0: move the hinge to the origin.
arm.data.transform(mathutils.Matrix.Translation((0, 0, -PIVOT_SHARE * arm_h)))
SEAT = SEAT - V((0, 0, PIVOT_SHARE * arm_h))
arm.rotation_mode = 'XYZ'
arm.parent = chassis
arm.matrix_parent_inverse = mathutils.Matrix.Identity(4)
arm.location = BAR - CHASSIS
arm.rotation_euler = (-REST, 0, 0)  # the bucket leans back (+Y)
nut.rotation_mode = 'XYZ'
nut.parent = arm
nut.matrix_parent_inverse = mathutils.Matrix.Identity(4)
nut.location = SEAT

# --- Team colour: the royal-blue deck and plates into the body atlas's alpha.
def texture_of(mat, socket='Base Color'):
    bsdf = mat.node_tree.nodes['Principled BSDF']
    link = bsdf.inputs[socket].links
    node_ = link[0].from_node if link else None
    while node_ is not None and node_.type != 'TEX_IMAGE':
        node_ = node_.inputs[0].links[0].from_node if node_.inputs and node_.inputs[0].links else None
    return node_


tex = texture_of(BODY_MAT)
TW, TH = tex.image.size
px = np.array(tex.image.pixels[:], np.float32).reshape(TH, TW, 4)
rgb = px[:, :, :3]
blue = rgb[:, :, 2] - np.maximum(rgb[:, :, 0], rgb[:, :, 1])
royal = rgb[:, :, 0] <= rgb[:, :, 1] + 0.03
mask = np.clip((blue - 0.04) / 0.1, 0.0, 1.0) * (rgb[:, :, 2] > 0.08) * royal
team = bpy.data.images.new(NAME + '-team', TW, TH, alpha=True)
team.pixels[:] = np.concatenate([rgb, mask[..., None]], axis=2).ravel()
team.alpha_mode = 'CHANNEL_PACKED'
team.pack()
tex.image = team
BODY_MAT.name = 'TC_' + NAME
BODY_MAT['teamColorMask'] = 'baseColorAlpha'
print('team mask mean', round(float(mask.mean()), 4))
# A unit needs no 2048 atlas.
for mat, size in ((BODY_MAT, 1024), (arm.data.materials[0], 512), (nut.data.materials[0], 512)):
    for nd_ in mat.node_tree.nodes:
        if nd_.type == 'TEX_IMAGE' and nd_.image and nd_.image.size[0] > size:
            nd_.image.scale(size, size)
            nd_.image.pack()

# --- Sockets.
proj = kit.socket('socket_projectile', (0, 0, 0))
proj.parent = arm
proj.matrix_parent_inverse = mathutils.Matrix.Identity(4)
proj.location = SEAT
deck = kit.socket('socket_deck', (0, 0, 0))
deck.parent = chassis
deck.matrix_parent_inverse = mathutils.Matrix.Identity(4)
deck.location = (0, -0.1 * LEN, 0.32 * LEN - HUB)

objs = [chassis, arm, nut, *wheel_objs.values()]
tris = sum(sum(len(p_.vertices) - 2 for p_ in o.data.polygons) for o in objs)
print('triangles', tris)


# --- Clips: one action per clip, every channel of every moving node keyed.
def key(obj, name, path, index, keys, interpolation):
    action = bpy.data.actions.get(name) or bpy.data.actions.new(name)
    ad = obj.animation_data_create()
    ad.action = action
    rest = getattr(obj, path)[index]
    for fr, value in keys:
        getattr(obj, path)[index] = value
        obj.keyframe_insert(data_path=path, index=index, frame=fr)
    getattr(obj, path)[index] = rest
    for fc in kit._fcurves(action):
        if fc.data_path == path and fc.array_index == index:
            for kp in fc.keyframe_points:
                kp.interpolation = interpolation
    ad.action = None


CHANNELS = [('location', 0), ('location', 1), ('location', 2),
            ('rotation_euler', 0), ('rotation_euler', 1), ('rotation_euler', 2)]
MOVING = objs
SCALED = [nut]


def clip(name, length, motion, linear=()):
    """`motion[(obj, path, index)] = [(frame, offset), ...]` from the rest value (scale keys are
    absolute); channels in `linear` interpolate linearly."""
    for obj in MOVING:
        chans = CHANNELS + ([('scale', 0), ('scale', 1), ('scale', 2)] if obj in SCALED else [])
        for path, index in chans:
            rest = getattr(obj, path)[index]
            keys = motion.get((obj, path, index))
            if path == 'scale':
                keys = keys or [(0, 1.0), (length, 1.0)]
                vals = keys
            else:
                keys = keys or [(0, 0.0), (length, 0.0)]
                vals = [(fr, rest + d) for fr, d in keys]
            interp = 'LINEAR' if (obj, path, index) in linear else 'BEZIER'
            if path == 'scale' and (obj, path, index) in motion:
                interp = 'CONSTANT'
            key(obj, name, path, index, vals, interp)
    for obj in MOVING:
        track = obj.animation_data.nla_tracks.new()
        track.name = name
        track.strips.new(name, 0, bpy.data.actions[name])


wheel_list = list(wheel_objs.values())

# idle: the rest pose held still (D65: a machine at rest is still).
clip('idle', 2, {})

# walk (1 s loop): the wheels roll TURNS turns, the frame rocks a little on the bumps and the
# arm sways behind it.
ROLL = TURNS * 2 * math.pi
NOMINAL = ROLL * R / (WALK / kit.FPS)
motion, lin = {}, set()
for w in wheel_list:
    motion[(w, 'rotation_euler', 0)] = [(0, 0.0), (WALK, ROLL)]
    lin.add((w, 'rotation_euler', 0))
motion[(chassis, 'rotation_euler', 0)] = [(fr, 0.018 * math.sin(4 * math.pi * fr / WALK)) for fr in range(0, WALK + 1, 3)]
motion[(chassis, 'rotation_euler', 1)] = [(fr, 0.012 * math.sin(2 * math.pi * fr / WALK + 0.7)) for fr in range(0, WALK + 1, 3)]
motion[(chassis, 'location', 2)] = [(fr, 0.008 * LEN * 0.5 * (1 - math.cos(4 * math.pi * fr / WALK))) for fr in range(0, WALK + 1, 3)]
motion[(arm, 'rotation_euler', 0)] = [(fr, 0.05 * math.sin(4 * math.pi * fr / WALK - 1.1)) for fr in range(0, WALK + 1, 3)]
for ch in ((chassis, 'rotation_euler', 0), (chassis, 'rotation_euler', 1), (chassis, 'location', 2), (arm, 'rotation_euler', 0)):
    lin.add(ch)
clip('walk', WALK, motion, lin)

# attack (2 s; the game stretches the wind-up onto [0, release] and the recovery onto the
# rest): the arm cranks back and down (the frame squats at the rear), whips forward over the
# top, throws at `release` as it slams into its stop, rebounds, and comes back down to rest;
# the nut is gone from the throw and back in the bucket once it is down (reloaded).
ATTACK, FIRE = 60, 24
BACK = math.radians(30)          # cranked back beyond rest
STOP = REST + math.radians(30)   # the forward stop: 30 degrees past upright
motion = {
    (arm, 'rotation_euler', 0): [(0, 0), (6, -0.25 * BACK), (17, -BACK), (19, -BACK * 0.97),
                                 (FIRE, STOP), (FIRE + 3, STOP - 0.18), (FIRE + 6, STOP - 0.05),
                                 (FIRE + 9, STOP - 0.1), (46, 0.02), (52, 0), (ATTACK, 0)],
    (chassis, 'rotation_euler', 0): [(0, 0), (17, 0.045), (FIRE - 1, 0.045), (FIRE + 2, -0.07), (FIRE + 6, 0.03),
                                     (FIRE + 11, -0.01), (FIRE + 16, 0), (ATTACK, 0)],
    (chassis, 'location', 2): [(0, 0), (17, -0.012 * LEN), (FIRE, -0.012 * LEN), (FIRE + 3, 0.02 * LEN),
                               (FIRE + 8, -0.006 * LEN), (FIRE + 14, 0), (ATTACK, 0)],
    (chassis, 'location', 1): [(0, 0), (FIRE, 0), (FIRE + 3, 0.025 * LEN), (FIRE + 12, 0.01 * LEN), (ATTACK, 0)],
}
for ax in range(3):
    motion[(nut, 'scale', ax)] = [(0, 1.0), (FIRE, 0.001), (48, 1.0), (ATTACK, 1.0)]
clip('attack', ATTACK, motion)

# hit (0.4 s): the frame jolts and the arm wobbles.
HIT = 12
motion = {
    (chassis, 'rotation_euler', 1): [(0, 0), (3, 0.05), (7, -0.02), (HIT, 0)],
    (chassis, 'rotation_euler', 0): [(0, 0), (3, -0.03), (HIT, 0)],
    (arm, 'rotation_euler', 0): [(0, 0), (3, 0.12), (7, -0.05), (HIT, 0)],
}
clip('hit', HIT, motion)

# death (1.5 s, held): the front left wheel pops off and falls flat, the frame drops onto
# that corner and lists over, the arm snaps forward and sideways across the deck (`break`).
DEATH, BREAK = 45, 6
fl = wheel_objs['wheel_lf']
drop = HUB - 0.5 * R
# The loose wheel lies flat beside the frame, whose space drops and lists towards it.
LAND = -HUB + 0.2 * R + drop * 0.55 + 0.19 * (W + 0.22 * LEN)
motion = {
    (fl, 'location', 0): [(0, 0), (BREAK, -0.02 * LEN), (14, -0.16 * LEN), (22, -0.22 * LEN), (DEATH, -0.22 * LEN)],
    (fl, 'location', 2): [(0, 0), (BREAK, 0.03 * LEN), (14, 0.0), (20, LAND), (24, LAND + 0.1 * R), (28, LAND), (DEATH, LAND)],
    (fl, 'rotation_euler', 1): [(0, 0), (BREAK, 0.2), (18, 1.2), (22, 1.5), (26, 1.45), (DEATH, 1.48)],
    (fl, 'rotation_euler', 0): [(0, 0), (22, 2.0), (DEATH, 2.2)],
    (chassis, 'location', 2): [(0, 0), (BREAK, 0.03 * LEN), (16, -drop * 0.55), (20, -drop * 0.45), (24, -drop * 0.55), (DEATH, -drop * 0.55)],
    (chassis, 'rotation_euler', 1): [(0, 0), (BREAK, -0.03), (16, -0.2), (20, -0.16), (24, -0.19), (DEATH, -0.19)],
    (chassis, 'rotation_euler', 0): [(0, 0), (BREAK, 0.04), (16, -0.13), (20, -0.1), (24, -0.12), (DEATH, -0.12)],
    (arm, 'rotation_euler', 0): [(0, 0), (BREAK, -0.15), (12, REST * 0.3), (22, REST + 0.95), (26, REST + 0.85), (30, REST + 0.92), (DEATH, REST + 0.9)],
    (arm, 'rotation_euler', 1): [(0, 0), (BREAK, 0), (22, 0.55), (DEATH, 0.6)],
    (arm, 'location', 2): [(0, 0), (12, 0), (22, -0.06 * LEN), (DEATH, -0.06 * LEN)],
}
clip('death', DEATH, motion)

asset = {
    'id': 'asset.models.units.' + NAME, 'name': 'Catapult', 'kind': 'unit',
    'tags': ['machine', 'siege', 'tripo', 'animated', 'team-mask', 'defense-of-the-forest'],
    'resources': [{'role': 'geometry', 'index': 1, 'format': 'glb'},
                  {'role': 'geometry', 'index': 2, 'format': 'glb'},
                  {'role': 'source', 'index': 1, 'format': 'blend'}],
    'transform': {'scale': 1, 'pivot': [0, 0, 0], 'up': 'Y', 'forward': '+Z'},
    'capabilities': {
        'teamColor': {'mode': 'mask', 'slots': [BODY_MAT.name]},
        'animations': [
            {'semantic': 'idle', 'clip': 'idle', 'loop': True, 'events': []},
            {'semantic': 'walk', 'clip': 'walk', 'loop': True, 'events': [], 'nominalSpeed': round(NOMINAL, 3)},
            {'semantic': 'run', 'clip': 'walk', 'loop': True, 'events': [], 'nominalSpeed': round(NOMINAL, 3)},
            # Event times are seconds into the clip.
            {'semantic': 'attack', 'clip': 'attack', 'loop': False,
             'events': [{'name': 'release', 'time': round(FIRE / kit.FPS, 3)}]},
            {'semantic': 'hit', 'clip': 'hit', 'loop': False, 'events': []},
            {'semantic': 'death', 'clip': 'death', 'loop': False,
             'events': [{'name': 'break', 'time': round(BREAK / kit.FPS, 3)}]},
        ],
        'groundContact': {'mode': 'pivot'},
    },
    'display': {'scale': 1, 'character': 'base', 'healthHeight': round(0.62 * LEN + 0.3, 1)},
    'license': 'Generated with Tripo (image to 3D, retopology) from ImageGen (gpt-image-2) references '
               '(art/styles/lanes-catapult*.png) for Under the Canopy; split, animated and given the '
               'hazelnut shot (geometry_2) by tools/units/lanes_catapult.py.',
}
print('walk nominal speed %.3f m/s' % NOMINAL)
kit.export(OUT, NAME, asset)
blend1 = os.path.join(OUT, 'source.blend1')
if os.path.exists(blend1):
    os.remove(blend1)


def render_checks(prefix):
    """The rest pose and key frames of each clip, from the game angle and the side."""
    sc = bpy.context.scene
    sc.render.engine = 'BLENDER_EEVEE_NEXT' if 'BLENDER_EEVEE_NEXT' in [e.identifier for e in bpy.types.RenderSettings.bl_rna.properties['engine'].enum_items] else 'BLENDER_EEVEE'
    sc.render.resolution_x = sc.render.resolution_y = 640
    world = bpy.data.worlds.new('w') if sc.world is None else sc.world
    sc.world = world
    world.use_nodes = True
    world.node_tree.nodes['Background'].inputs[0].default_value = (0.0094, 0.0094, 0.0116, 1)  # zinc #18181b
    sun = bpy.data.objects.new('sun', bpy.data.lights.new('sun', 'SUN'))
    sun.data.energy = 3.5
    sun.rotation_euler = (math.radians(40), 0, math.radians(-35))
    sc.collection.objects.link(sun)
    fill = bpy.data.objects.new('fill', bpy.data.lights.new('fill', 'SUN'))
    fill.data.energy = 1.0
    fill.rotation_euler = (math.radians(70), 0, math.radians(150))
    sc.collection.objects.link(fill)
    ground = bpy.data.meshes.new('ground')
    gb = bmesh.new()
    bmesh.ops.create_grid(gb, x_segments=1, y_segments=1, size=LEN * 2.5)
    gb.to_mesh(ground)
    gm = bpy.data.materials.new('ground')
    gm.use_nodes = True
    gm.node_tree.nodes['Principled BSDF'].inputs['Base Color'].default_value = (0.021, 0.021, 0.024, 1)  # #27272a
    ground.materials.append(gm)
    sc.collection.objects.link(bpy.data.objects.new('ground', ground))
    cam = bpy.data.objects.new('cam', bpy.data.cameras.new('cam'))
    cam.data.type = 'ORTHO'
    cam.data.ortho_scale = LEN * 1.9
    sc.collection.objects.link(cam)
    sc.camera = cam
    target = V((0, 0, 0.3 * LEN))
    views = {'game': (math.radians(56), math.radians(-30)), 'side': (math.radians(8), math.radians(-90))}
    shots = [('rest', 'idle', 0), ('walk', 'walk', 8), ('crank', 'attack', 17), ('release', 'attack', FIRE),
             ('rebound', 'attack', FIRE + 3), ('reload', 'attack', 50), ('death', 'death', DEATH)]
    for label, clip_name, frame in shots:
        for o in MOVING:
            for t in o.animation_data.nla_tracks:
                t.mute = t.name != clip_name
        sc.frame_set(frame)
        for view, (pitch, yaw) in views.items():
            d = 10 * LEN
            cam.location = target + V((math.cos(pitch) * math.sin(yaw) * d * -1, -math.cos(pitch) * math.cos(yaw) * d, math.sin(pitch) * d))
            cam.rotation_euler = (target - cam.location).to_track_quat('-Z', 'Y').to_euler()
            sc.render.filepath = '%s-%s-%s.png' % (prefix, label, view)
            bpy.ops.render.render(write_still=True)


if CHECK:
    render_checks(CHECK)

# --- The shot (geometry_2): the hazelnut alone, centred, at the size it has in the bucket
# (metres at a definition modelScale of 1).
kit.reset()
before = set(bpy.data.objects)
kit.import_tripo(NUT, glossy='all')
flatten()
shot = bake([o for o in bpy.data.objects if o not in before and o.type == 'MESH'][0])
shot.name = shot.data.name = 'hazelnut'
n = verts(shot)
nc = (n.min(0) + n.max(0)) / 2
shot.data.transform(mathutils.Matrix.Scale(NUT_D / float((n.max(0) - n.min(0)).max()), 4) @ mathutils.Matrix.Translation(-V(nc)))
for f in shot.data.polygons:
    f.use_smooth = True
for nd_ in shot.data.materials[0].node_tree.nodes:
    if nd_.type == 'TEX_IMAGE' and nd_.image and nd_.image.size[0] > 512:
        nd_.image.scale(512, 512)
        nd_.image.pack()
kit.materials.bake_occlusion()
bpy.ops.export_scene.gltf(
    filepath=os.path.join(OUT, 'geometry_2.glb'), export_format='GLB', export_yup=True, export_apply=True,
    export_image_format='AUTO', export_extras=True, export_animations=False)
print('shot triangles', sum(len(p_.vertices) - 2 for p_ in shot.data.polygons), 'diameter %.2f m' % NUT_D)
print('wrote', OUT)
