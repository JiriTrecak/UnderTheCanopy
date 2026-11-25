"""Builds the water drops (D227): sessile drops shaped by surface tension against gravity,
a sphere-like bead when small, a flat-topped puddle when large, each pinned to the ground
at its contact angle. Their one material (`drop`) is the renderer's drop: the scene seen
through it as through a lens (capabilities.materials, blend `drop`).

    /Applications/Blender.app/Contents/MacOS/Blender -b -P tools/props/build_drops.py

The profile is the Young-Laplace equation of a sessile drop, from its apex (curvature 1)
down to where its surface meets the ground at the contact angle, in arc length s:
    dx/ds = cos(phi), dz/ds = sin(phi), dphi/ds = 2 + bond * z - sin(phi) / x
(z measured down from the apex; `bond` is gravity against surface tension, the Bond number:
0 a spherical cap, large a puddle). It is revolved round the vertical axis and closed by a
flat base, then scaled to its width. Writes base/assets/mega/models/<name>/ and its generic
doodad file (`doodad_path`)."""
import json, math, os, sys

import bpy
import bmesh

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import doodad_path

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
ASSETS = os.path.join(ROOT, 'base', 'assets', 'mega', 'models')

# name, title, Bond number, contact angle (degrees), width (m), rings, segments
DROPS = [
    ('dew-bead', 'Dew bead', 0.25, 150, 1.6, 24, 40),
    ('dew-drop', 'Dew drop', 1.2, 115, 3.0, 22, 44),
    ('water-drop', 'Great water drop', 9.0, 100, 9.0, 26, 56),
]
# What shows through is tinted a little cold; the rim glows a faint cyan at night.
TINT = (0.86, 0.96, 1.0, 1.0)
GLOW = (0.08, 0.4, 0.5)


def profile(bond, contact, rings):
    """Points (x, z) from the apex down to the contact line, z down, apex curvature 1."""
    target = math.radians(contact)
    ds = 1e-3
    x, z, phi, s = 1e-6, 0.0, 0.0, 0.0
    points = [(0.0, 0.0, 0.0)]
    while phi < target and s < 50:
        # Runge-Kutta 4 on (x, z, phi)
        def f(x, z, phi):
            curve = 2.0 + bond * z - (math.sin(phi) / x if x > 1e-5 else 1.0)
            return math.cos(phi), math.sin(phi), curve
        k1 = f(x, z, phi)
        k2 = f(x + ds / 2 * k1[0], z + ds / 2 * k1[1], phi + ds / 2 * k1[2])
        k3 = f(x + ds / 2 * k2[0], z + ds / 2 * k2[1], phi + ds / 2 * k2[2])
        k4 = f(x + ds * k3[0], z + ds * k3[1], phi + ds * k3[2])
        x += ds / 6 * (k1[0] + 2 * k2[0] + 2 * k3[0] + k4[0])
        z += ds / 6 * (k1[1] + 2 * k2[1] + 2 * k3[1] + k4[1])
        phi += ds / 6 * (k1[2] + 2 * k2[2] + 2 * k3[2] + k4[2])
        s += ds
        points.append((x, z, phi))
    # Resample evenly in the turning angle, so the curved rim gets the rings, not the
    # flat top of a puddle.
    out = []
    for k in range(rings + 1):
        want = target * k / rings
        p = next((q for q in points if q[2] >= want), points[-1])
        out.append((p[0], p[1]))
    return out


def build(name, title, bond, contact, width, rings, segments):
    prof = profile(bond, contact, rings)
    widest = max(p[0] for p in prof)
    base = prof[-1][1]
    scale = width / (2 * widest)
    bm = bmesh.new()
    uv_layer = bm.loops.layers.uv.new('UVMap')
    rows = []
    for i, (r, z) in enumerate(prof):
        height = (base - z) * scale
        if i == 0:
            rows.append([bm.verts.new((0.0, 0.0, height))])
            continue
        rows.append([bm.verts.new((r * scale * math.cos(a), r * scale * math.sin(a), height))
                     for a in (2 * math.pi * j / segments for j in range(segments))])
    def uv(v):
        return (0.5 + v.co.x / width, 0.5 + v.co.y / width)
    for i in range(1, len(rows)):
        for j in range(segments):
            j2 = (j + 1) % segments
            if i == 1:
                face = bm.faces.new((rows[0][0], rows[1][j], rows[1][j2]))
            else:
                face = bm.faces.new((rows[i - 1][j], rows[i][j], rows[i][j2], rows[i - 1][j2]))
            for loop in face.loops:
                loop[uv_layer].uv = uv(loop.vert)
    # the flat base where it sits on the ground
    centre = bm.verts.new((0.0, 0.0, 0.0))
    last = rows[-1]
    for j in range(segments):
        face = bm.faces.new((centre, last[(j + 1) % segments], last[j]))
        for loop in face.loops:
            loop[uv_layer].uv = uv(loop.vert)
    bmesh.ops.recalc_face_normals(bm, faces=bm.faces)
    mesh = bpy.data.meshes.new(name)
    bm.to_mesh(mesh)
    bm.free()
    for poly in mesh.polygons:
        poly.use_smooth = True
    obj = bpy.data.objects.new(name, mesh)
    bpy.context.scene.collection.objects.link(obj)
    mat = bpy.data.materials.get('drop') or bpy.data.materials.new('drop')
    mat.use_nodes = True
    bsdf = mat.node_tree.nodes['Principled BSDF']
    bsdf.inputs['Base Color'].default_value = TINT
    bsdf.inputs['Roughness'].default_value = 0.05
    bsdf.inputs['Emission Color'].default_value = (*GLOW, 1.0)
    bsdf.inputs['Emission Strength'].default_value = 1.0
    mesh.materials.append(mat)
    folder = os.path.join(ASSETS, name)
    os.makedirs(folder, exist_ok=True)
    for o in bpy.context.scene.objects:
        o.select_set(o == obj)
    bpy.context.view_layer.objects.active = obj
    bpy.ops.export_scene.gltf(filepath=os.path.join(folder, 'geometry.glb'), use_selection=True,
                              export_format='GLB', export_yup=True, export_apply=True)
    bpy.data.objects.remove(obj)
    height = (base - prof[0][1]) * scale
    asset = {
        'id': f'asset.models.mega.{name}', 'name': title, 'kind': 'prop',
        'tags': ['megapiece', 'enchanted-forest', 'water', 'drop'],
        'resources': [{'role': 'geometry', 'index': 1, 'format': 'glb'}],
        'transform': {'scale': 1, 'pivot': [0, 0, 0], 'up': 'Y', 'forward': '+Z'},
        'capabilities': {'groundContact': {'mode': 'pivot'},
                         'materials': [{'material': 'drop', 'blend': 'drop'}]},
        'license': 'Original artwork for Under the Canopy (tools/props/build_drops.py).',
    }
    with open(os.path.join(folder, 'asset.json'), 'w') as f:
        json.dump(asset, f, indent=2)
        f.write('\n')
    scenery = {'id': f'scenery.mega.{name}', 'name': title, 'category': 'water', 'type': 'ground',
               'model': asset['id']}
    if width >= 6:
        scenery['blocker'] = {'width': round(width * 0.8, 2), 'depth': round(width * 0.8, 2),
                              'shape': 'ellipse'}
    file = doodad_path.path(ROOT, scenery['id'])
    os.makedirs(os.path.dirname(file), exist_ok=True)
    with open(file, 'w') as f:
        json.dump(scenery, f, indent=2)
        f.write('\n')
    print(f'built {name}: {width:.1f} m wide, {height:.2f} m tall, contact {contact} deg, bond {bond}')


bpy.ops.wm.read_factory_settings(use_empty=True)
for d in DROPS:
    build(*d)
