"""Writes the placeable scenery for a set of pieces `import_tripo.py` built: one
`<sceneryOut>/<group>/<name>.json` per item of the spec (Wood Grave's dressing, D161, by
default: `base/scenery/wood-grave/`; the megapieces' `tools/props/megapieces.json` writes
`base/scenery/mega/`).

    python3 tools/props/wood_grave_scenery.py [<spec.json>]

An item's `scenery` may also give its `id` (the item's `id` names the model), and the piece's
`light` and `effects` as scenery files hold them (skill canopy-assets).

Each item's `scenery` says `group` (the folder: mushrooms, landmarks, logs, cover, plants),
`label` (the editor's name), and how it blocks, measured from the model in its own metres:
- `foot`: an ellipse over what stands in the lowest `FOOT` of its height (a mushroom's stem,
  a plant's stalks), so units pass under caps and fronds;
- `body`: an ellipse over the whole footprint, shrunk by `share` (the stump's mass);
- `length`: a rectangle along the piece's long axis over what lies in its lowest half (a
  log), shrunk across by `share`;
- `trunk`: an ellipse over the trunk's cross-section at `at` metres up (a giant tree whose
  roots reach onto playable ground: only the trunk blocks, the low roots are walked over),
  spanning the middle 90 % of what stands there so a buttress or root does not widen it;
- none: ground cover, flowers and reeds are walked through.
`type` is `prop` unless given (`ground` for a log that may lie across water)."""
import json, math, os, struct

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
SPEC = os.path.join(ROOT, 'tools', 'props', 'wood_grave.json')
FOOT = 0.12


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


def cross_section(points, share):
    """An ellipse over the middle 90 % of the points' x and z, shrunk by `share`."""
    xs = sorted(p[0] for p in points)
    zs = sorted(p[2] for p in points)
    lo, hi = len(xs) // 20, len(xs) - 1 - len(xs) // 20
    w, d = (xs[hi] - xs[lo]) * share, (zs[hi] - zs[lo]) * share
    return {'width': round(w, 2), 'depth': round(d, 2), 'shape': 'ellipse',
            'x': round((xs[hi] + xs[lo]) / 2, 2), 'z': round((zs[hi] + zs[lo]) / 2, 2)}


def along(points, share):
    """A rectangle over the points' footprint, turned to their long axis (yaw in radians, as
    `crates/sim/src/terrain/blockers.rs` reads it: the width runs along (cos, -sin) in x, z)."""
    n = len(points)
    mx = sum(p[0] for p in points) / n
    mz = sum(p[2] for p in points) / n
    sxx = sum((p[0] - mx) ** 2 for p in points)
    szz = sum((p[2] - mz) ** 2 for p in points)
    sxz = sum((p[0] - mx) * (p[2] - mz) for p in points)
    angle = 0.5 * math.atan2(2 * sxz, sxx - szz)
    dx, dz = math.cos(angle), math.sin(angle)
    u = [(p[0] - mx) * dx + (p[2] - mz) * dz for p in points]
    v = [-(p[0] - mx) * dz + (p[2] - mz) * dx for p in points]
    cu, cv = (max(u) + min(u)) / 2, (max(v) + min(v)) / 2
    return {'width': round(max(u) - min(u), 2), 'depth': round(max((max(v) - min(v)) * share, 0.6), 2),
            'x': round(mx + cu * dx - cv * dz, 2), 'z': round(mz + cu * dz + cv * dx, 2),
            'yaw': round(math.atan2(-dz, dx), 4)}


def main():
    import sys
    spec = json.load(open(sys.argv[1] if len(sys.argv) > 1 else SPEC))
    out_assets = os.path.join(ROOT, spec['out'])
    out = os.path.join(ROOT, spec.get('sceneryOut', 'base/scenery/wood-grave'))
    for item in spec['items']:
        scenery = item['scenery']
        name = item['name']
        glb = os.path.join(out_assets, name, 'geometry.glb')
        if not os.path.exists(glb):
            print('missing', name)
            continue
        piece = {'id': scenery.get('id', 'scenery.' + name), 'name': scenery['label'],
                 'category': scenery.get('category', 'foliage'), 'type': scenery.get('type', 'prop'),
                 'model': item.get('id', 'asset.models.environment.' + name)}
        mode, share = scenery.get('blocker'), scenery.get('share', 1.0)
        if mode:
            pts = positions(glb)
            top = max(p[1] for p in pts)
            if mode == 'foot':
                piece['blockers'] = [ellipse([p for p in pts if p[1] <= top * FOOT], share)]
            elif mode == 'body':
                piece['blockers'] = [ellipse(pts, share)]
            elif mode == 'length':
                piece['blockers'] = [along([p for p in pts if p[1] <= top * 0.5], share)]
            elif mode == 'trunk':
                at = scenery['at']
                piece['blockers'] = [cross_section([p for p in pts if abs(p[1] - at) < 1.5], share)]
        for key in ('light', 'effects'):
            if key in scenery:
                piece[key] = scenery[key]
        folder = os.path.join(out, scenery.get('group', ''))
        os.makedirs(folder, exist_ok=True)
        with open(os.path.join(folder, name.removeprefix('wood-grave-') + '.json'), 'w') as f:
            json.dump(piece, f, indent=2, ensure_ascii=False)
            f.write('\n')
        print('wrote', name, piece.get('blockers', ''))


main()
