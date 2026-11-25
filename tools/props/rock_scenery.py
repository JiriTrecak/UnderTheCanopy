"""Writes the placeable scenery for the generic loose rocks (tools/props/doodad_rocks.json):
one generic doodad file (`doodad_path`) per model `rock-<name>` in
`base/assets/models/doodads/`.

    python3 tools/props/rock_scenery.py

The rocks are the cliff kit's stone (D161), placed by hand or by a scatter brush: big round
boulders, sharp rocks (spires, a split boulder, a standing slab, a leaning wedge), medium
stones and rubble. Their asset tags say which (`boulder`, `sharp`, `stone`, `rubble`, and
`large`, `medium`, `small`), for a brush to pick by.

Blockers are measured from each model's geometry, in its own metres, as
tools/props/giants_scenery.py measures them: an ellipse over what stands above the ground
(the rocks are sunk, D136, so their buried roots do not count), shrunk by a share."""
import json, os, struct

import doodad_path

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
ASSETS = os.path.join(ROOT, 'base', 'assets', 'models', 'doodads')

# name: (display name, blocker share of the footprint above ground)
PIECES = {
    'boulder-a': ('Mossy boulder, broad', 0.85),
    'boulder-b': ('Mossy boulder, dome', 0.85),
    'boulder-c': ('Mossy boulder, tall crown', 0.85),
    'boulder-d': ('Mossy boulder, twin lobes', 0.85),
    'spire-a': ('Stone spire', 0.7),
    'spire-b': ('Stone spire, twin points', 0.75),
    'spire-c': ('Stone shards', 0.75),
    'split': ('Split boulder', 0.85),
    'slab': ('Standing slab', 0.8),
    'wedge': ('Leaning wedge', 0.75),
    'stone-a': ('Mossy stone, low', 0.85),
    'stone-b': ('Stone, ridged', 0.85),
    'stone-c': ('Mossy stone, upright', 0.85),
    'stone-d': ('Stones, leaning pair', 0.85),
    'stone-e': ('Stone, cracked block', 0.85),
    'stone-f': ('Stone, sloped face', 0.85),
    'rubble-a': ('Rubble heap', 0.75),
    'rubble-b': ('Rubble, sharp', 0.75),
    'rubble-c': ('Pebbles', 0.75),
    'rubble-d': ('Rubble, mixed', 0.75),
    'rubble-e': ('Rubble, long', 0.75),
}


def positions(path):
    """Every vertex of a GLB, in glTF axes (Y up), with node translations and scales."""
    data = open(path, 'rb').read()
    n = struct.unpack('<I', data[12:16])[0]
    gltf = json.loads(data[20:20 + n])
    bin_at = 20 + n + 8
    out = []
    for node in gltf.get('nodes', []):
        if 'mesh' not in node:
            continue
        t = node.get('translation', [0, 0, 0])
        s = node.get('scale', [1, 1, 1])
        for prim in gltf['meshes'][node['mesh']]['primitives']:
            acc = gltf['accessors'][prim['attributes']['POSITION']]
            view = gltf['bufferViews'][acc['bufferView']]
            start = bin_at + view.get('byteOffset', 0) + acc.get('byteOffset', 0)
            stride = view.get('byteStride', 12)
            for i in range(acc['count']):
                x, y, z = struct.unpack_from('<fff', data, start + i * stride)
                out.append((x * s[0] + t[0], y * s[1] + t[1], z * s[2] + t[2]))
    return out


def ellipse(points, share):
    xs = [p[0] for p in points]
    zs = [p[2] for p in points]
    w, d = (max(xs) - min(xs)) * share, (max(zs) - min(zs)) * share
    return {'width': round(max(w, 0.6), 2), 'depth': round(max(d, 0.6), 2), 'shape': 'ellipse',
            'x': round((max(xs) + min(xs)) / 2, 2), 'z': round((max(zs) + min(zs)) / 2, 2)}


def main():
    for name, (label, share) in PIECES.items():
        model = 'rock-' + name
        glb = os.path.join(ASSETS, model, 'geometry.glb')
        if not os.path.exists(glb):
            print('missing', model)
            continue
        above = [p for p in positions(glb) if p[1] >= 0.0]
        piece = {'id': 'scenery.doodads.' + model, 'name': label, 'category': 'landmark', 'type': 'prop',
                 'model': 'asset.models.doodads.' + model, 'blockers': [ellipse(above, share)]}
        with open(doodad_path.path(ROOT, piece['id']), 'w') as f:
            json.dump(piece, f, indent=2, ensure_ascii=False)
            f.write('\n')
        print('wrote', model, piece['blockers'][0])


main()
