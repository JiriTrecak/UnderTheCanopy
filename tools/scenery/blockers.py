"""Gives pieces of scenery a blocker sized from their model: the footprint of the model's
geometry within `--band` metres of its lowest point (a tree's trunk and roots, a stone's
whole body), as an ellipse in the model's own metres. The simulation closes the cells under
it, scaled and turned with each placement (`crates/sim/src/terrain/blockers.rs`).

    python3 tools/scenery/blockers.py [--band 1.5] [--shrink 0.9] [--force] <scenery json>...

Pieces that already have a blocker are left alone unless `--force`."""
import argparse, glob, json, os, struct

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))


def models():
    out = {}
    for f in glob.glob(os.path.join(ROOT, 'base', 'assets', '**', 'asset.json'), recursive=True):
        try:
            out[json.load(open(f))['id']] = os.path.dirname(f)
        except (ValueError, KeyError):
            pass
    return out


def positions(glb):
    b = open(glb, 'rb').read()
    n = struct.unpack('<I', b[12:16])[0]
    j = json.loads(b[20:20 + n])
    off = 20 + n
    size = struct.unpack('<I', b[off:off + 4])[0]
    data = b[off + 8:off + 8 + size]
    pts = []
    for mesh in j['meshes']:
        for prim in mesh['primitives']:
            a = j['accessors'][prim['attributes']['POSITION']]
            v = j['bufferViews'][a['bufferView']]
            o = v.get('byteOffset', 0) + a.get('byteOffset', 0)
            stride = v.get('byteStride', 12)
            for i in range(a['count']):
                pts.append(struct.unpack_from('<fff', data, o + i * stride))
    return pts


def footprint(glb, band):
    pts = positions(glb)
    y0 = min(p[1] for p in pts)
    low = [p for p in pts if p[1] < y0 + band]
    xs = sorted(p[0] for p in low)
    zs = sorted(p[2] for p in low)
    at = lambda l, f: l[int(f * (len(l) - 1))]
    return at(xs, 0.04), at(xs, 0.96), at(zs, 0.04), at(zs, 0.96)


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument('--band', type=float, default=1.5)
    ap.add_argument('--shrink', type=float, default=0.9)
    ap.add_argument('--force', action='store_true')
    ap.add_argument('files', nargs='+')
    a = ap.parse_args()
    index = models()
    for f in a.files:
        d = json.load(open(f))
        if (d.get('blocker') or d.get('blockers')) and not a.force:
            continue
        folder = index.get(d.get('model'))
        if not folder or not os.path.exists(os.path.join(folder, 'geometry.glb')):
            print('skip (no model)', f)
            continue
        x0, x1, z0, z1 = footprint(os.path.join(folder, 'geometry.glb'), a.band)
        blocker = {'width': round((x1 - x0) * a.shrink, 2), 'depth': round((z1 - z0) * a.shrink, 2),
                   'shape': 'ellipse'}
        cx, cz = round((x0 + x1) / 2, 2), round((z0 + z1) / 2, 2)
        if abs(cx) >= 0.05:
            blocker['x'] = cx
        if abs(cz) >= 0.05:
            blocker['z'] = cz
        d.pop('blockers', None)
        d['blocker'] = blocker
        open(f, 'w').write(json.dumps(d, indent=2, ensure_ascii=False) + '\n')
        print(os.path.relpath(f, ROOT), blocker)


if __name__ == '__main__':
    main()
