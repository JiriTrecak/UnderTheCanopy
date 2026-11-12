"""The Nectar cargo: a chunk of fruit a worker carries home in its mandibles, one per fruit kind.

    /Applications/Blender.app/Contents/MacOS/Blender -b -P tools/props/nectar_cargo.py

Each chunk is a wedge bitten out of the fruit (a segment of a sphere: skin on its round back,
two flat cut faces of flesh with a few seeds pressed into them), plain colours without textures
like the other cargo (`base/assets/cargo/*`), a few hundred triangles, about 0.55 m long, its
middle on the origin. Writes `base/assets/cargo/nectar-<fruit>/` (geometry.glb, asset.json)."""
import json, math, os

import bmesh
import bpy
import mathutils

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))

# Linear base colours and roughness per part; `drupelets` puts a cluster of round drupelets on
# the skin (the blackberry), `skin_roughness` is the skin's shine.
FRUITS = {
    'physalis': {'title': 'Physalis', 'skin': (0.82, 0.36, 0.025), 'flesh': (0.95, 0.58, 0.07),
                 'seed': (0.86, 0.74, 0.46), 'skin_roughness': 0.32, 'drupelets': False},
    'blackberry': {'title': 'Blackberry', 'skin': (0.035, 0.012, 0.05), 'flesh': (0.92, 0.55, 0.06),
                   'seed': (0.82, 0.62, 0.22), 'skin_roughness': 0.3, 'drupelets': True},
    'blueberry': {'title': 'Blueberry', 'skin': (0.07, 0.11, 0.42), 'flesh': (0.78, 0.66, 0.16),
                  'seed': (0.32, 0.15, 0.05), 'skin_roughness': 0.62, 'drupelets': False},
}

RADIUS = 0.3          # the fruit the wedge comes from, metres
WEDGE = math.radians(110)
LONG, LAT = 7, 8      # segments across the wedge and from pole to pole


def material(name, colour, roughness):
    m = bpy.data.materials.new(name)
    m.use_nodes = True
    b = m.node_tree.nodes['Principled BSDF']
    b.inputs['Base Color'].default_value = (*colour, 1.0)
    b.inputs['Roughness'].default_value = roughness
    b.inputs['Metallic'].default_value = 0.0
    return m


def wedge(bm, skin_index, flesh_index):
    """A segment of a sphere round the X axis: longitude -WEDGE/2..WEDGE/2 about X (0 = +Z),
    latitude pole to pole along X. Returns the two cut faces' points for seeds."""
    rings = []
    for i in range(LONG + 1):
        a = -WEDGE / 2 + WEDGE * i / LONG
        ring = []
        for j in range(LAT + 1):
            t = math.pi * j / LAT
            x = -math.cos(t) * RADIUS * 0.95
            r = math.sin(t) * RADIUS
            ring.append(bm.verts.new((x, r * math.sin(a), r * math.cos(a))))
        rings.append(ring)
    axis = [rings[0][j] for j in range(LAT + 1)]
    # Pole vertices are shared by every ring: merge them afterwards.
    for i in range(LONG):
        for j in range(LAT):
            f = bm.faces.new((rings[i][j], rings[i][j + 1], rings[i + 1][j + 1], rings[i + 1][j]))
            f.material_index = skin_index
    # The cut faces run from the skin's edge to the axis (the line between the poles).
    centre = [bm.verts.new((-math.cos(math.pi * j / LAT) * RADIUS * 0.95, 0, 0)) for j in range(1, LAT)]
    line = [rings[0][0]] + centre + [rings[0][LAT]]
    for side, ring in ((0, rings[0]), (1, rings[LONG])):
        for j in range(LAT):
            a, b = ring[j], ring[j + 1]
            c, d = line[j + 1], line[j]
            quad = (a, d, c, b) if side == 0 else (a, b, c, d)
            verts = [v for k, v in enumerate(quad) if v not in quad[:k]]
            if len(set(verts)) >= 3:
                f = bm.faces.new(verts)
                f.material_index = flesh_index
    bmesh.ops.remove_doubles(bm, verts=bm.verts, dist=1e-5)
    bmesh.ops.recalc_face_normals(bm, faces=bm.faces)
    return [(-WEDGE / 2), (WEDGE / 2)]


def lump(bm, centre, radius, index, squash=1.0, segments=(6, 4)):
    """A low round lump (a seed, a drupelet)."""
    res = bmesh.ops.create_uvsphere(bm, u_segments=segments[0], v_segments=segments[1], radius=radius)
    m = mathutils.Matrix.Translation(centre) @ mathutils.Matrix.Diagonal((1.0, 1.0, squash, 1.0))
    bmesh.ops.transform(bm, matrix=m, verts=res['verts'])
    for f in {f for v in res['verts'] for f in v.link_faces}:
        f.material_index = index
    return res['verts']


def build(fruit, spec):
    bpy.ops.wm.read_factory_settings(use_empty=True)
    mesh = bpy.data.meshes.new('Carried nectar ' + fruit)
    obj = bpy.data.objects.new('Carried nectar ' + fruit, mesh)
    bpy.context.scene.collection.objects.link(obj)
    for name, colour, rough in (('skin', spec['skin'], spec['skin_roughness']),
                                ('flesh', spec['flesh'], 0.35), ('seed', spec['seed'], 0.55)):
        mesh.materials.append(material(f'Cargo nectar {fruit} {name}', colour, rough))
    bm = bmesh.new()
    wedge(bm, 0, 1)
    # Seeds on both cut faces: points a share of the way from the axis to the skin.
    for side in (-1, 1):
        a = side * WEDGE / 2
        n = mathutils.Vector((0, math.cos(a), -math.sin(a))) * side  # outward normal of the cut face
        for k, (u, s) in enumerate(((-0.45, 0.5), (0.0, 0.62), (0.4, 0.45), (-0.1, 0.3))):
            r = RADIUS * s
            p = mathutils.Vector((u * RADIUS, r * math.sin(a), r * math.cos(a))) + n * 0.004
            lump(bm, p, 0.036, 2, squash=0.7)
    if spec['drupelets']:
        for i in range(3):
            for j in range(3):
                a = -WEDGE / 2 * 0.72 + WEDGE * 0.72 * i / 2
                t = math.radians(50 + 40 * j)
                d = RADIUS * 0.93
                p = (-math.cos(t) * d, math.sin(t) * d * math.sin(a), math.sin(t) * d * math.cos(a))
                lump(bm, p, 0.085, 0)
    bm.to_mesh(mesh)
    bm.free()
    # Carried tilted a little, a cut face towards the sky, its middle on the origin.
    obj.rotation_euler = (math.radians(-72), math.radians(10), 0)
    bpy.context.view_layer.objects.active = obj
    obj.select_set(True)
    bpy.ops.object.transform_apply(location=False, rotation=True, scale=False)
    co = [v.co for v in mesh.vertices]
    lo = mathutils.Vector([min(c[i] for c in co) for i in range(3)])
    hi = mathutils.Vector([max(c[i] for c in co) for i in range(3)])
    mid = (lo + hi) / 2
    mesh.transform(mathutils.Matrix.Translation((-mid.x, -mid.y, -mid.z)))
    for p in mesh.polygons:
        p.use_smooth = p.material_index != 1
    folder = os.path.join(ROOT, 'base', 'assets', 'cargo', 'nectar-' + fruit)
    os.makedirs(folder, exist_ok=True)
    bpy.ops.export_scene.gltf(filepath=os.path.join(folder, 'geometry.glb'), export_format='GLB',
                              export_yup=True, export_apply=True)
    tris = sum(len(p.vertices) - 2 for p in mesh.polygons)
    asset = {
        'id': 'asset.models.cargo.nectar-' + fruit, 'name': 'Carried nectar, ' + spec['title'].lower(),
        'kind': 'prop', 'tags': ['cargo', 'nectar', fruit],
        'resources': [{'role': 'geometry', 'index': 1, 'format': 'glb'}],
        'transform': {'scale': 1, 'pivot': [0, 0, 0], 'up': 'Y', 'forward': '+Z'},
        'display': {'scale': 1},
        'license': 'Original artwork for Under the Canopy: made by tools/props/nectar_cargo.py.',
    }
    with open(os.path.join(folder, 'asset.json'), 'w') as f:
        json.dump(asset, f, indent=2)
        f.write('\n')
    print('built nectar-' + fruit, tris, 'triangles, size', [round(v, 2) for v in (hi - lo)])


for fruit, spec in FRUITS.items():
    build(fruit, spec)
