"""A rigged, animated Tripo character made game-ready in Blender:

    /Applications/Blender.app/Contents/MacOS/Blender -b -P tools/units/tripo_unit.py -- <spec.json>

Tripo Studio makes the unit from its A-pose reference (image to 3D, textured, about 10k
faces), rigs it (humanoid, Mixamo skeleton) and retargets preset clips onto it; the export is
one GLB with the skeleton and every clip. Here:
- the unit is scaled to `height` metres, its feet on the ground, facing -Y (glTF +Z); only the
  meshes skinned to the rig are kept and measured (the cook refuses a model that floats);
- the team colour becomes a mask in the base colour's alpha: the concepts' royal-blue plates;
- Tripo's clips are renamed to the game's animation semantics (idle, walk, run, attack, hit,
  death, cast, ...) and the attack clip gets its contact event; every clip but death plays in
  place (tools/units/tripo_in_place.py: their root motion would carry the model off its unit);
- Tripo's materials are made ours (tools/assets/materials.py, D119): metalness only where
  `materials` declares metal, roughness in our range, occlusion baked in the rest pose;
- the asset is written with tools/buildings/kit.py's exporter.

spec.json: {"glb": path, "name": "beetles-bolter", "title": "Bolter", "height": 2.0,
  "out": "base/maps/…/assets/units/<name>"  (optional; base/assets/units/<name> otherwise),
  "clips": {"idle": "idle", "walk": "walk", "attack": "shoot", ...}  (semantic -> Tripo clip),
  "attackEvent": {"name": "hit" | "release", "share": 0.55}, "healthHeight": 2.3,
  "tags": [...], "loops": ["idle", "walk", "run", ...],
  "keepViolet": true  (the ants' violet substance stays out of the team mask; royal blue only),
  "teamMask": {"min": 0.15, "ramp": 0.1}  (stricter team blue: pale blue or lilac stays body colour),
  "ground": true  (lifts clips whose retargeted feet sink, and a death whose body lies under the ground),
  "pin": ["cast"]  (clips that step about in place lose all horizontal root motion),
  "trim": {"attack": [first, last, event], "hook": [...]}  (source frames kept; the event frame for
    attack and cast), "events": {"hook": [{"name": "release", "frame": 74}]}  (any clip's events,
    in source frames; they follow trim and stretch),
  "stretch": {"walk": 1.6}  (plays a clip slower, for heavy units),
  "amplify": {"attack": {"factor": 1.6, "bones": ["Arm", "ForeArm", "Hand"]},
              "run": {"factor": 0.25, "toward": "idle", "bones": ["RightArm", ...]}}  (wider or held motions),
  "equipment": [{"glb": path, "name": "sword", "bone": "RightHand", "socket": "socket_hand_r",
                 "length": 0.8, "grip": 0.13, "tilt": [30, 0], "offset": [0, -0.05, 0],
                 "materials": {"metal": "all"}}]
    (rigid Tripo models held in a hand; see attach()),
  "materials": the declaration of tools/assets/materials.py, for the body (ants: no metal, the
    chitin glossy; beetles: "metal": "auto" or the metal's hues)}"""
import json, math, os, sys

import bpy
import mathutils
import numpy as np

sys.path.insert(0, os.path.join(os.path.dirname(os.path.dirname(os.path.abspath(__file__))), 'buildings'))
import kit  # noqa: E402

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from tripo_in_place import in_place  # noqa: E402

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
SPEC = json.load(open(sys.argv[sys.argv.index('--') + 1]))
NAME = SPEC['name']
# `out`: the asset folder, relative to the repository (a map's own units live in its package).
OUT = os.path.join(ROOT, SPEC['out']) if 'out' in SPEC else os.path.join(ROOT, 'base', 'assets', 'units', NAME)
LOOPS = set(SPEC.get('loops', ['idle', 'walk', 'run', 'carry', 'carry_walk', 'carry_run', 'build', 'chop']))

kit.reset()
kit.import_tripo(SPEC['glb'], **SPEC.get('materials', {}))
scene = bpy.context.scene
rigs = [o for o in scene.objects if o.type == 'ARMATURE']
assert rigs, 'the GLB has no skeleton'
rig = rigs[0]
# Tripo's exports carry a stray icosphere at the origin: anything not skinned to the rig goes,
# so only the body is measured (it once lifted every unit by half its height).
for o in [o for o in scene.objects if o.type == 'MESH' and o.parent is not rig]:
    print('removing stray', o.name)
    bpy.data.objects.remove(o, do_unlink=True)
meshes = [o for o in scene.objects if o.type == 'MESH']

# --- Scale and ground: measure the rest pose, scale the armature root.
scene.frame_set(0)
rig.animation_data_create()
rest_action = rig.animation_data.action
rig.animation_data.action = None
bpy.context.view_layer.update()
pts = [o.matrix_world @ v.co for o in meshes for v in o.data.vertices]
lo = mathutils.Vector([min(p[i] for p in pts) for i in range(3)])
hi = mathutils.Vector([max(p[i] for p in pts) for i in range(3)])
s = SPEC['height'] / (hi.z - lo.z)
top = [o for o in scene.objects if o.parent is None]
for o in top:
    o.location = (o.location - mathutils.Vector(((lo.x + hi.x) / 2, (lo.y + hi.y) / 2, lo.z))) * s
    o.scale = o.scale * s
bpy.context.view_layer.update()
print('height', round((hi.z - lo.z) * s, 2), 'scale', round(s, 4))


# --- Equipment: rigid Tripo models held in a hand, each a mesh under its hand bone.
def attach(item):
    """Imports `item['glb']` (an upright object facing -Y, as Tripo exports it), scales it to
    `length` metres along its long axis and puts its grip (`grip`, a share of its height from
    the bottom) in the palm of `bone`, oriented by the hand (see below), then parents it to the
    bone with a socket there."""
    before = set(scene.objects)
    kit.import_tripo(item['glb'], **item.get('materials', {}))
    new = [o for o in scene.objects if o not in before]
    parts = [o for o in new if o.type == 'MESH']
    for o in parts:
        o.matrix_world = o.matrix_world.copy()
        o.parent = None
    for o in new:
        if o not in parts:
            bpy.data.objects.remove(o, do_unlink=True)
    bpy.ops.object.select_all(action='DESELECT')
    for o in parts:
        o.select_set(True)
    bpy.context.view_layer.objects.active = parts[0]
    if len(parts) > 1:
        bpy.ops.object.join()
    obj = bpy.context.view_layer.objects.active
    bpy.ops.object.transform_apply(location=True, rotation=True, scale=True)
    obj.name = item['name']
    vs = [v.co for v in obj.data.vertices]
    lo_ = mathutils.Vector([min(v[i] for v in vs) for i in range(3)])
    hi_ = mathutils.Vector([max(v[i] for v in vs) for i in range(3)])
    grip = mathutils.Vector(((lo_.x + hi_.x) / 2, (lo_.y + hi_.y) / 2, lo_.z + (hi_.z - lo_.z) * item.get('grip', 0.5)))
    k = item['length'] / (hi_.z - lo_.z)
    for v in obj.data.vertices:
        v.co = (v.co - grip) * k
    bones = [b.name for b in rig.pose.bones]
    bone = next(n for n in bones if n.lower().endswith(item['bone'].lower()))
    fingers = next((n for n in bones if n.lower().endswith(item['bone'].lower() + 'middle1')), None)
    thumb = next((n for n in bones if n.lower().endswith(item['bone'].lower() + 'thumb1')), None)
    # Placed in the rest pose (a T-pose), in the hand's own frame, so it follows the wrist through
    # every clip: gripped in the fist, the top points out of the thumb side, the edge runs along
    # the knuckles (the finger direction), as a hand really holds a sword or a staff.
    rig.animation_data.action = None
    for pb in rig.pose.bones:
        pb.matrix_basis = mathutils.Matrix()
    bpy.context.view_layer.update()
    pos = lambda name: rig.matrix_world @ rig.pose.bones[name].head  # noqa: E731
    palm = pos(bone)
    if fingers:
        palm = (palm + pos(fingers)) / 2
    palm += mathutils.Vector(item.get('offset', (0, 0, 0)))
    if fingers and thumb:
        along = (pos(fingers) - pos(bone)).normalized()
        up = pos(thumb) - pos(bone)
        up = (up - along * up.dot(along)).normalized()
        frame = mathutils.Matrix((along, up.cross(along), up)).transposed().to_4x4()  # model X, Y, Z
    else:
        frame = mathutils.Matrix()
    # `tilt`: degrees about the knuckles (leaning the top towards the fingertips' side), then about
    # the top's own axis (turning the edge).
    tilt = item.get('tilt', (0, 0))
    turn = mathutils.Euler((math.radians(tilt[0]), 0, math.radians(tilt[1])), 'XYZ').to_matrix().to_4x4()
    if item.get('upright'):
        # `upright`: [lean forward, lean outward, turn] degrees: the item stands as it was modelled
        # (top up, front facing the unit's front) in the first frame of the idle clip, then leans by
        # these angles; a staff or a resting blade held upright at the side, whatever the hand's
        # grip axes are. The hand carries it through the other clips from there. `uprightClip`
        # names another semantic to pose it in (a rifle levelled in the attack: lean 90).
        idle = SPEC.get('clips', {}).get(item.get('uprightClip', 'idle'), 'idle')
        act = next((a for a in bpy.data.actions if a.name == idle or idle.lower() in a.name.lower()), None)
        rest_hand = (rig.matrix_world @ rig.pose.bones[bone].matrix).to_3x3()
        rig.animation_data.action = act
        scene.frame_set(int(act.frame_range[0]) if act else 0)
        bpy.context.view_layer.update()
        idle_hand = (rig.matrix_world @ rig.pose.bones[bone].matrix).to_3x3()
        lean = item['upright'] if isinstance(item['upright'], (list, tuple)) else (0, 0, 0)
        want = mathutils.Euler((math.radians(lean[0]), math.radians(lean[1]), math.radians(lean[2])), 'XYZ').to_matrix()
        frame = (rest_hand @ idle_hand.inverted() @ want).to_4x4()
        turn = mathutils.Matrix()
        rig.animation_data.action = None
        for pb in rig.pose.bones:
            pb.matrix_basis = mathutils.Matrix()
        bpy.context.view_layer.update()
    obj.matrix_world = mathutils.Matrix.Translation(palm) @ frame @ turn
    world = obj.matrix_world.copy()
    obj.parent = rig
    obj.parent_type = 'BONE'
    obj.parent_bone = bone
    obj.matrix_world = world
    sock = bpy.data.objects.new(item['socket'], None)
    scene.collection.objects.link(sock)
    sock.parent = rig
    sock.parent_type = 'BONE'
    sock.parent_bone = bone
    sock.matrix_world = world
    rig.animation_data.action = None
    scene.frame_set(0)
    print('equipment', obj.name, 'on', bone, len(obj.data.polygons), 'faces')
    return obj


equipment = [attach(item) for item in SPEC.get('equipment', [])]
meshes += equipment


# --- Team colour: the royal-blue plates into each material's base-colour alpha.
def base_texture(mat):
    bsdf = next((n for n in mat.node_tree.nodes if n.type == 'BSDF_PRINCIPLED'), None)
    link = bsdf.inputs['Base Color'].links if bsdf else []
    node = link[0].from_node if link else None
    while node is not None and node.type != 'TEX_IMAGE':
        node = node.inputs[0].links[0].from_node if node.inputs and node.inputs[0].links else None
    return node


slots = []
for mat in {m for o in meshes for m in o.data.materials if m and m.use_nodes}:
    node = base_texture(mat)
    if node is None:
        continue
    w, h = node.image.size
    px = np.array(node.image.pixels[:], np.float32).reshape(h, w, 4)
    rgb = px[:, :, :3]
    blue = rgb[:, :, 2] - np.maximum(rgb[:, :, 0], rgb[:, :, 1])
    # `teamMask`: {"min": 0.04, "ramp": 0.1}: how far blue must stand above red and green to count;
    # raise "min" when pale blues or lilacs that are not team colour sit beside the royal blue.
    tm = SPEC.get('teamMask', {})
    mask = np.clip((blue - tm.get('min', 0.04)) / tm.get('ramp', 0.1), 0.0, 1.0) * (rgb[:, :, 2] > 0.08)
    if SPEC.get('keepViolet'):  # violet substance (red above green) is not a team plate
        mask *= 1.0 - np.clip((rgb[:, :, 0] - rgb[:, :, 1] - 0.02) / 0.04, 0.0, 1.0)
    if mask.mean() < 0.002:
        continue
    img = bpy.data.images.new(mat.name + '-team', w, h, alpha=True)
    img.pixels[:] = np.concatenate([rgb, mask[..., None]], axis=2).ravel()
    img.alpha_mode = 'CHANNEL_PACKED'
    img.pack()
    node.image = img
    mat.name = 'TC_' + NAME
    mat['teamColorMask'] = 'baseColorAlpha'
    slots.append(mat.name)
    print('team mask', mat.name, round(float(mask.mean()), 3))

# --- Clips: rename Tripo's actions to the semantics, drop the rest.
actions = list(bpy.data.actions)
print('clips in file', [a.name for a in actions])
keep = {}
sources = {}
for semantic, source in SPEC['clips'].items():
    match = [a for a in actions if a.name == source] or [a for a in actions if source.lower() in a.name.lower()]
    if not match:
        print('MISSING clip', semantic, source)
        continue
    sources[semantic] = match[0]
used = set()
for semantic, src in sources.items():
    act = src.copy() if src.name in used or src in keep.values() else src
    used.add(src.name)
    keep[semantic] = act
for semantic, act in keep.items():
    act.name = semantic
    act.use_fake_user = True
for a in actions:
    if a not in keep.values():
        bpy.data.actions.remove(a)
rig.animation_data.action = keep.get('idle')
for t in list(rig.animation_data.nla_tracks):
    rig.animation_data.nla_tracks.remove(t)

def hand_bone():
    names = [b.name for b in rig.pose.bones]
    for key in (SPEC.get('hand', 'RightHand'), 'RightHand', 'righthand', 'Hand_R', 'hand_r'):
        for n in names:
            if key.lower() in n.lower():
                return n
    return None


def trim_to_first_strike(act):
    """Tripo's attack presets are combos several seconds long. Keep the first swing: the hand
    rises to its highest point, then the strike is the lowest point after it (or, for a shot,
    the fastest moment). Returns the strike frame relative to the clip start."""
    bone = hand_bone()
    start, end = (int(f) for f in act.frame_range)
    rig.animation_data.action = act
    z = []
    for f in range(start, end + 1):
        scene.frame_set(f)
        z.append((rig.matrix_world @ rig.pose.bones[bone].head).z if bone else 0.0)
    z = np.array(z)
    n = len(z)
    window = max(8, int(n * 0.6))
    peak = int(np.argmax(z[:window]))
    after = z[peak:]
    strike = peak + int(np.argmin(after[: max(4, int(kit.FPS * 1.2))]))
    cut = min(n - 1, strike + int(kit.FPS * 0.35))
    lead = max(0, peak - int(kit.FPS * 0.45))
    if SPEC.get('trimAttack', True):
        for fc in kit._fcurves(act):
            for i in reversed(range(len(fc.keyframe_points))):
                x = fc.keyframe_points[i].co.x
                if x > start + cut or x < start + lead:
                    fc.keyframe_points.remove(fc.keyframe_points[i])
            for k in fc.keyframe_points:
                k.co.x -= lead
                k.handle_left.x -= lead
                k.handle_right.x -= lead
        act.use_frame_range = True
        act.frame_start, act.frame_end = start, start + cut - lead
    print('attack trimmed', n, '->', cut - lead + 1, 'frames, strike at', strike - lead)
    return strike - lead


def crop(act, a, b):
    """Keep frames a..b of an action (relative to its start), shifted to start at 0."""
    start = int(act.frame_range[0])
    for fc in kit._fcurves(act):
        for i in reversed(range(len(fc.keyframe_points))):
            x = fc.keyframe_points[i].co.x - start
            if x < a or x > b:
                fc.keyframe_points.remove(fc.keyframe_points[i])
        for k in fc.keyframe_points:
            k.co.x -= a
            k.handle_left.x -= a
            k.handle_right.x -= a
    act.use_frame_range = True
    act.frame_start, act.frame_end = start, start + (b - a)


# Explicit trims: {"attack": [first, last, event frame], "cast": [...]} in source frames.
event_frames = {}
trims = {}  # semantic -> first source frame kept
for semantic, (a, b, at) in SPEC.get('trim', {}).items():
    if semantic in keep:
        trims[semantic] = a
        crop(keep[semantic], a, b)
        event_frames[semantic] = at - a
        print('cropped', semantic, a, b, 'event at', at - a)

animations = []
event = SPEC.get('attackEvent', {'name': 'hit', 'share': 0.55})
strike = trim_to_first_strike(keep['attack']) if 'attack' in keep and SPEC.get('trimAttack', True) else event_frames.get('attack')
rig.animation_data.action = keep.get('idle')
for semantic, act in keep.items():
    start, end = act.frame_range
    seconds = (end - start) / kit.FPS
    events = []
    if semantic == 'attack':
        at = strike / kit.FPS if strike is not None else seconds * event['share']
        events = [{'name': event['name'], 'time': round(at, 3)}]
    if semantic == 'cast':
        at = event_frames.get('cast', (end - start) * 0.5)
        events = [{'name': 'cast', 'time': round(at / kit.FPS, 3)}]
    # Any clip's own events, in source frames (before `trim`): a spell clip's release or impact.
    for ev in SPEC.get('events', {}).get(semantic, []):
        at = ev['frame'] - trims.get(semantic, 0)
        events = [e for e in events if e['name'] != ev['name']]
        events.append({'name': ev['name'], 'time': round(max(0, at) / kit.FPS, 3)})
    animations.append({'semantic': semantic, 'clip': semantic, 'loop': semantic in LOOPS, 'events': events})

# Bigger motions: {"attack": {"factor": 1.6, "bones": ["Arm", "ForeArm", "Hand", "Spine"]}} scales each
# listed bone's turn away from its pose at the clip's first frame (a wider wind-up, a deeper chop).
# With "toward": "idle" the turn is measured from that clip's first frame instead, and a factor
# below 1 holds the bones near it: a sword arm kept at its guard while running.
for semantic, amp in SPEC.get('amplify', {}).items():
    act = keep.get(semantic)
    if act is None:
        continue
    names = [pb.name for pb in rig.pose.bones if any(pb.name.split(':')[-1].endswith(b) for b in amp['bones'])]
    curves = {}
    for fc in kit._fcurves(act):
        if fc.data_path.endswith('rotation_quaternion') and '"' in fc.data_path:
            name = fc.data_path.split('"')[1]
            if name in names:
                curves.setdefault(name, [None] * 4)[fc.array_index] = fc
    toward = keep.get(amp.get('toward', ''))
    held = {}  # the other clip's first-frame turn per bone, when the motion is pulled towards it
    if toward is not None:
        for fc in kit._fcurves(toward):
            if fc.data_path.endswith('rotation_quaternion') and '"' in fc.data_path:
                held.setdefault(fc.data_path.split('"')[1], [1, 0, 0, 0])[fc.array_index] = fc.evaluate(toward.frame_range[0])
    for name, fcs in curves.items():
        if None in fcs:
            continue
        n = min(len(fc.keyframe_points) for fc in fcs)
        q0 = mathutils.Quaternion(held[name] if name in held else [fc.keyframe_points[0].co.y for fc in fcs])
        for i in range(n):
            q = mathutils.Quaternion([fc.keyframe_points[i].co.y for fc in fcs])
            delta = q0.inverted() @ q
            axis, angle = delta.to_axis_angle()
            out = q0 @ mathutils.Quaternion(axis, angle * amp['factor'])
            for c, fc in enumerate(fcs):
                k = fc.keyframe_points[i]
                k.co.y = k.handle_left.y = k.handle_right.y = out[c]
    print('amplified', semantic, amp['factor'], sorted(curves))

# Slower clips for heavy units: {"walk": 1.6} plays the walk 1.6 times as long.
for semantic, factor in SPEC.get('stretch', {}).items():
    act = keep.get(semantic)
    if act is None:
        continue
    start = act.frame_range[0]
    for fc in kit._fcurves(act):
        for k in fc.keyframe_points:
            for point in (k.co, k.handle_left, k.handle_right):
                point.x = start + (point.x - start) * factor
    if act.use_frame_range:
        act.frame_end = start + (act.frame_end - start) * factor
    for anim in animations:  # its events move with it
        if anim['semantic'] == semantic:
            for e in anim['events']:
                e['time'] = round(e['time'] * factor, 3)
    print('stretched', semantic, factor)

# Whole turns about the vertical: {"whirl": 1} spins the body once round over the clip (a spin
# attack, a whirlwind), on top of its own motion, and it ends facing where it began, so it loops.
# Text-to-motion spins rarely come back to the front; take a short pose clip and turn it here.
for semantic, turns in SPEC.get('spin', {}).items():
    act = keep.get(semantic)
    if act is None:
        continue
    root = next(b for b in rig.data.bones if b.parent is None)
    up = root.matrix_local.to_3x3().inverted() @ mathutils.Vector((0, 0, 1))
    path = 'pose.bones["%s"].rotation_quaternion' % root.name
    fcs = [None] * 4
    for fc in kit._fcurves(act):
        if fc.data_path == path:
            fcs[fc.array_index] = fc
    if None in fcs:
        continue
    start, end = act.frame_range
    # Close the loop first (as tools/units/loop_clips.py does, which must then skip this clip: it
    # would unwind the turn): every channel eases its end onto its start over the second half.
    for fc in kit._fcurves(act):
        gap = fc.evaluate(end) - fc.evaluate(start)
        for k in fc.keyframe_points:
            share = max(0.0, ((k.co.x - start) / max(1e-6, end - start) - 0.5) * 2)
            for point in (k.co, k.handle_left, k.handle_right):
                point.y -= gap * share
        fc.update()
    frames = sorted({round(k.co.x, 3) for fc in fcs for k in fc.keyframe_points} | set(range(int(start), int(end) + 1)))
    values = {f: mathutils.Quaternion([fc.evaluate(f) for fc in fcs]) for f in frames}
    for fc in fcs:
        fc.keyframe_points.clear()
    for f in frames:
        share = (f - start) / max(1e-6, end - start)
        q = mathutils.Quaternion(up, -2 * math.pi * turns * share) @ values[f]
        for c, fc in enumerate(fcs):
            fc.keyframe_points.insert(f, q[c], options={'FAST'})
    for fc in fcs:
        fc.update()
    print('spun', semantic, turns)

# Tripo's presets carry root motion; the game moves the unit, so every clip plays in place.
in_place(rig, pinned=SPEC.get('pin', ()))


def ground_clips():
    """`"ground": true`: retargeted presets were made for a human's proportions, so a squat body
    sinks its feet into the ground and a broad one lies half under it when it falls. Each clip is
    lifted until its usual lowest point (a fifth of its frames reach lower) stands on the ground,
    never lowered; the death clip, whose body lies down, frame by frame, so nothing passes under the
    ground. Only the root bone's vertical channel moves."""
    root = next(b for b in rig.data.bones if b.parent is None)
    path = 'pose.bones["%s"].location' % root.name
    body = [o for o in meshes if o.parent is rig and not o.parent_bone]
    height = SPEC['height']

    def lowest(f):
        scene.frame_set(f)
        dg = bpy.context.evaluated_depsgraph_get()
        low = 1e9
        for o in body:
            e = o.evaluated_get(dg)
            m = e.to_mesh()
            co = np.empty(len(m.vertices) * 3)
            m.vertices.foreach_get('co', co)
            mw = np.array(o.matrix_world)
            low = min(low, float((co.reshape(-1, 3) @ mw[2, :3] + mw[2, 3]).min()))
            e.to_mesh_clear()
        return low

    for act in keep.values():
        rig.animation_data.action = act
        fcs = [fc for fc in kit._fcurves(act) if fc.data_path == path]
        if not fcs:
            continue
        # The world height one unit of each location channel moves the root by.
        start, end = (int(x) for x in act.frame_range)
        scene.frame_set(start)
        base = (rig.matrix_world @ rig.pose.bones[root.name].head).z
        gains = []
        for fc in fcs:
            rig.pose.bones[root.name].location[fc.array_index] += 0.01
            bpy.context.view_layer.update()
            gains.append(((rig.matrix_world @ rig.pose.bones[root.name].head).z - base) / 0.01)
            rig.pose.bones[root.name].location[fc.array_index] -= 0.01
            bpy.context.view_layer.update()
        i = int(np.argmax(np.abs(gains)))
        fc, gain = fcs[i], gains[i]
        if abs(gain) < 1e-6:
            continue
        frames = list(range(start, end + 1, 2)) + [end]
        lows = {f: lowest(f) for f in frames}
        if act.name == 'death':
            lifts = {f: max(0.0, -lows[f]) for f in frames}
            if max(lifts.values()) < 0.01 * height:
                continue
            for f in range(start, end + 1):
                v = fc.evaluate(f)
                fc.keyframe_points.insert(f, v, options={'FAST'})
            for k in fc.keyframe_points:
                f = k.co.x
                lo = max([g for g in frames if g <= f] or [start])
                hi = min([g for g in frames if g >= f] or [end])
                t = 0 if hi == lo else (f - lo) / (hi - lo)
                lift = lifts[lo] * (1 - t) + lifts[hi] * t
                for point in (k.co, k.handle_left, k.handle_right):
                    point.y += lift / gain
            fc.update()
            print('grounded death frame by frame, up to', round(max(lifts.values()), 3))
        else:
            lift = -float(np.percentile(list(lows.values()), 20))
            if lift < 0.01 * height:
                continue
            for k in fc.keyframe_points:
                for point in (k.co, k.handle_left, k.handle_right):
                    point.y += lift / gain
            fc.update()
            print('grounded', act.name, 'lifted', round(lift, 3))
    rig.animation_data.action = keep.get('idle')


if SPEC.get('ground'):
    ground_clips()

faces = sum(len(o.data.polygons) for o in meshes)
print('faces', faces)
asset = {
    'id': 'asset.models.units.' + NAME, 'name': SPEC['title'], 'kind': 'unit',
    'tags': SPEC.get('tags', []) + ['tripo', 'skinned'], 'race': SPEC.get('race', 'beetles'),
    'resources': [{'role': 'geometry', 'index': 1, 'format': 'glb'},
                  {'role': 'source', 'index': 1, 'format': 'blend'}],
    'transform': {'scale': 1, 'pivot': [0, 0, 0], 'up': 'Y', 'forward': '+Z'},
    'capabilities': {
        'teamColor': {'mode': 'mask', 'slots': slots},
        'animations': animations,
        'groundContact': {'mode': 'pivot'},
    },
    'display': {'scale': SPEC.get('displayScale', 2), 'character': 'base', 'healthHeight': SPEC.get('healthHeight', 2.3)},
    'license': 'Generated with Tripo (image to 3D, auto-rig, preset animations) from an ImageGen (gpt-image-2) '
               'concept for Under the Canopy; prepared by tools/units/tripo_unit.py.',
}
kit.export(OUT, NAME, asset)
print('wrote', OUT, [a['semantic'] for a in animations])
