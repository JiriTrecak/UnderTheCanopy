"""Tripo rocks as a rock kit's models (canopy-edge-kit): each imported with our material
fix (tools/assets/materials.py), joined, its images 1024² (the terrain's tile arrays),
occlusion baked, written as an asset folder; prints each model's bounds for the manifest.
Blender -b -P tools/assets/rock_models.py -- <rocks folder> <assets folder> <id prefix> <kit (ids: asset.models.<kit>.…)> <title> name=role ..."""
import bpy, sys, os, json
REPO = os.path.abspath(os.path.join(os.path.dirname(__file__), '../..'))
sys.path.insert(0, os.path.join(REPO, 'tools/assets'))
import materials

argv = sys.argv[sys.argv.index('--') + 1:]
src, dst, prefix, kit, title = argv[0], argv[1], argv[2], argv[3], argv[4]
out = {}
for pair in argv[5:]:
    name, role = pair.split('=')
    bpy.ops.wm.read_factory_settings(use_empty=True)
    new = materials.import_glb(f'{src}/{name}.glb')
    meshes = [o for o in new if o.type == 'MESH']
    bpy.ops.object.select_all(action='DESELECT')
    for o in meshes: o.select_set(True)
    bpy.context.view_layer.objects.active = meshes[0]
    if len(meshes) > 1: bpy.ops.object.join()
    obj = bpy.context.view_layer.objects.active
    bpy.ops.object.parent_clear(type='CLEAR_KEEP_TRANSFORM')
    bpy.ops.object.transform_apply(location=True, rotation=True, scale=True)
    for img in bpy.data.images:
        if img.size[0] > 1024 or img.size[1] > 1024 or img.size[0] != img.size[1]:
            img.scale(1024, 1024)
    materials.bake_occlusion()
    folder = f'{dst}/{prefix}-{name}'
    os.makedirs(folder, exist_ok=True)
    bpy.ops.object.select_all(action='DESELECT'); obj.select_set(True)
    materials.export_glb(f'{folder}/geometry.glb')
    # bounds in the game's frame (glTF: x, z up -> y, -y -> z)
    co = [obj.matrix_world @ v.co for v in obj.data.vertices]
    mn = [min(c.x for c in co), min(c.z for c in co), min(-c.y for c in co)]
    mx = [max(c.x for c in co), max(c.z for c in co), max(-c.y for c in co)]
    aid = f'asset.models.{kit}.{prefix}-{name}'
    json.dump({'id': aid, 'name': f'{title} {role} rock ({name})', 'kind': 'prop', 'tags': [kit, 'rock-kit'],
               'resources': [{'role': 'geometry', 'index': 1, 'format': 'glb'}],
               'transform': {'scale': 1, 'pivot': [0, 0, 0], 'up': 'Y', 'forward': '+Z'},
               'license': 'Generated with Tripo (image to 3D) from a gpt-image-2 concept for Under the Canopy.'},
              open(f'{folder}/asset.json', 'w'), indent=2)
    out.setdefault(role, []).append({'model': aid, 'min': [round(v, 4) for v in mn], 'max': [round(v, 4) for v in mx]})
    print('rock', name, role, 'tris', sum(len(p.vertices) - 2 for p in obj.data.polygons), 'size', [round(b - a, 2) for a, b in zip(mn, mx)])
print('ROCKS ' + json.dumps(out))
