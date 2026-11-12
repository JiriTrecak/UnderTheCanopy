"""Mends what reducing a full-detail Tripo model leaves behind, in Blender: `import_tripo.py`'s
`close_holes` calls it, and run alone it repairs a piece already built.

- `project`: faces given the UV mapping of the surface beside them. `close_holes` once gave
  each corner of a filled hole the UV of whatever face touched that corner, so a fill between
  UV islands (a narrow slit between pebbles in a heap of rubble) spanned the texture between
  them: a sliver with no area on the model covered a third of the texture, and every bake
  after it (the detail normal map, the crevices and rims the palette grades by, the
  occlusion) wrote that sliver's values over the stones there, which shaded as black and
  white shards.
- `drop_chips`: loose bits of a few triangles (a pebble or a clover leaf reduced to a card or
  a tetrahedron) go.
- `relax_spikes`: corners sharper than a tetrahedron's (their angles add up to less than
  180°: a leaf or a tuft reduced to a needle) sink to the ring round them.

Repairing a piece whose raw export is gone, from its `source.blend`:

    /Applications/Blender.app/Contents/MacOS/Blender -b -P tools/props/mend.py -- <piece folder>...

Where faces stretched (UV density over 20 × the median, more than a texel), it gives them the
mapping beside them and repairs the texels their old UVs lay over: the detail normal map turns
flat there (its relief is lost with the raw export), and the base colour takes back the light
the corrupted grade took (each stretched face's grade was one constant over its UV triangle;
its gain is found against the texels round it). It drops chips, relaxes spikes, bakes the
occlusion again on the mended model, saves `source.blend` and writes `geometry.glb` as the
importer does."""
import os, sys

import bmesh
import bpy
import numpy as np

sys.path.insert(0, os.path.join(os.path.dirname(os.path.dirname(os.path.abspath(__file__))), 'assets'))
import materials  # noqa: E402

LUMA = np.array([0.2126, 0.7152, 0.0722], np.float32)


def _uv_area(face, uv):
    pts = [l[uv].uv for l in face.loops]
    return sum(abs((pts[k] - pts[0]).cross(pts[k + 1] - pts[0])) / 2 for k in range(1, len(pts) - 1))


def stretched(bm, uv, texel):
    """Faces whose UV area is far beyond their size on the model (20 × the median density)
    and more than a texel (`texel`: one texel's area in UV)."""
    rows = [(f, _uv_area(f, uv), f.calc_area()) for f in bm.faces]
    density = np.array([a / max(s, 1e-12) for _, a, s in rows])
    median = float(np.median(density[density > 0])) if (density > 0).any() else 0.0
    return [f for (f, a, _), d in zip(rows, density) if d > 20 * median and a > texel]


def project(bm, uv, faces):
    """Gives each of `faces` the UV mapping of the face beside it (sharing an edge, or else a
    corner; the largest), extended across it, so it continues that face's texture and covers
    only as much of the texture as its size asks. Faces with no such neighbour take one
    mended before them."""
    todo = set(faces)
    while todo:
        done = []
        for f in todo:
            near = {o for e in f.edges for o in e.link_faces} - todo - {f}
            if not near:
                near = {o for v in f.verts for o in v.link_faces} - todo - {f}
            near = [o for o in near if o.calc_area() > 1e-12]
            if not near:
                continue
            g = max(near, key=lambda o: o.calc_area())
            p0, p1, p2 = (l.vert.co for l in g.loops[:3])
            u0, u1, u2 = (l[uv].uv.copy() for l in g.loops[:3])
            e = np.array([p1 - p0, p2 - p0], np.float64).T
            for loop in f.loops:
                s, t = np.linalg.lstsq(e, np.array(loop.vert.co - p0, np.float64), rcond=None)[0]
                loop[uv].uv = u0 + (u1 - u0) * float(s) + (u2 - u0) * float(t)
            done.append(f)
        if not done:
            # Stretched faces with nothing else beside them: one point of the texture.
            for f in todo:
                c = f.loops[0][uv].uv.copy()
                for loop in f.loops:
                    loop[uv].uv = c
            break
        todo -= set(done)


def drop_chips(bm, triangles=24, share=0.12):
    """Removes loose parts of fewer than `triangles` triangles and under `share` of the
    piece's largest size; returns how many went."""
    co = np.array([v.co[:] for v in bm.verts])
    size = float((co.max(axis=0) - co.min(axis=0)).max())
    seen, drop, chips = set(), [], 0
    for start in bm.faces:
        if start in seen:
            continue
        part, front = [], [start]
        seen.add(start)
        while front:
            f = front.pop()
            part.append(f)
            for v in f.verts:
                for o in v.link_faces:
                    if o not in seen:
                        seen.add(o)
                        front.append(o)
        pts = np.array([v.co[:] for f in part for v in f.verts])
        if len(part) < triangles and float((pts.max(axis=0) - pts.min(axis=0)).max()) < share * size:
            drop.extend(part)
            chips += 1
    if drop:
        bmesh.ops.delete(bm, geom=drop, context='FACES')
    return chips


def relax_spikes(bm, rounds=4):
    """Moves every vertex whose corner angles add up to less than 180° (a needle: a leaf or a
    tuft reduced to a spike) to the middle of the ring round it, until none is left; returns
    how many moved."""
    moved = set()
    for _ in range(rounds):
        spikes = [v for v in bm.verts if not v.is_boundary and v.link_faces
                  and sum(l.calc_angle() for l in v.link_loops) < np.pi]
        if not spikes:
            break
        for v in spikes:
            ring = [e.other_vert(v).co for e in v.link_edges]
            v.co = sum(ring, v.co * 0) / len(ring)
            moved.add(v)
    bm.normal_update()
    return len(moved)


def _mend_colour(px, masks, cover):
    """Takes the corrupted grade back out of the base colour. Texels are grouped by which
    stretched faces' UV triangles (`masks`) lie over them; each group's grade was one constant
    gain per channel. The gains are those that make the colour continuous across the groups'
    borders (the median ratio of neighbouring stone texels, both covered by the model), solved
    together in log space with the untouched texels fixed, each clamped to 0.4-2.5."""
    h, w = cover.shape
    # One label per set of faces over a texel: 0 none, -1 off the model.
    sets, label = np.unique(np.stack(masks, axis=-1).reshape(h * w, -1), axis=0, return_inverse=True)
    label = label.reshape(h, w)
    label = np.where(sets[label].any(axis=-1), label + 1, 0)
    label[~cover] = -1
    cells = [c for c in np.unique(label) if c > 0]
    if not cells:
        return
    index = {c: i for i, c in enumerate(cells)}
    log = np.log(np.maximum(px[..., :3], 1.0 / 255))
    pairs = {}
    for dy, dx in ((0, 1), (1, 0), (0, 2), (2, 0)):
        a, b = label[:h - dy, :w - dx], label[dy:, dx:]
        la, lb = log[:h - dy, :w - dx], log[dy:, dx:]
        keep = (a >= 0) & (b >= 0) & (a != b)
        for ca, cb, d in zip(a[keep], b[keep], (lb - la)[keep]):
            pairs.setdefault((int(ca), int(cb)), []).append(d)
    rows, rhs, weights = [], [], []
    for (ca, cb), ds in pairs.items():
        # Corrected colour continuous: log a + g(a) = log b + g(b).
        row = np.zeros(len(cells))
        if ca:
            row[index[ca]] += 1
        if cb:
            row[index[cb]] -= 1
        rows.append(row)
        rhs.append(np.median(np.array(ds), axis=0))
        weights.append(np.sqrt(len(ds)))
    # A faint pull to no change, so a group with no neighbours stays as it is.
    rows += list(np.eye(len(cells)))
    rhs += [np.zeros(3)] * len(cells)
    weights += [0.1] * len(cells)
    wt = np.array(weights)[:, None]
    gain = np.linalg.lstsq(np.array(rows) * wt, np.array(rhs) * wt, rcond=None)[0]
    gain = np.exp(np.clip(gain, np.log(0.4), np.log(2.5)))
    field = np.ones((h, w, 3), np.float32)
    for c, g in zip(cells, gain):
        field[label == c] = g
    # The seams' padding takes the gain of the stone it pads.
    known = cover.copy()
    for _ in range(8):
        for axis, step in ((0, 1), (0, -1), (1, 1), (1, -1)):
            near, near_known = np.roll(field, step, axis), np.roll(known, step, axis)
            take = ~known & near_known
            field[take], known[take] = near[take], True
    px[..., :3] = np.clip(px[..., :3] * field, 0.0, 1.0)


def _image(mat, socket):
    return materials._trace(materials._bsdf(mat).inputs[socket])[0].image


def mend_piece(folder):
    name = os.path.basename(folder)
    bpy.ops.wm.open_mainfile(filepath=os.path.join(folder, 'source.blend'))
    obj = next(o for o in bpy.data.objects if o.type == 'MESH')
    mat = obj.data.materials[0]
    colour, normal, orm = _image(mat, 'Base Color'), _image(mat, 'Normal'), _image(mat, 'Roughness')
    w, h = colour.size
    bm = bmesh.new()
    bm.from_mesh(obj.data)
    uv = bm.loops.layers.uv.active
    bad = stretched(bm, uv, 1.0 / (w * h))
    # The texels under each stretched face's UV triangle, which its bakes wrote.
    masks = [materials.coverage(np.array([[l[uv].uv[:] for l in f.loops[:3]]], np.float32), w, h, grow=0)
             for f in bad]
    taken = materials.box_blur(np.any(masks, axis=0).astype(np.float32), 1) > 0 if masks else np.zeros((h, w), bool)
    project(bm, uv, bad)
    chips = drop_chips(bm)
    spikes = relax_spikes(bm)
    if not bad and not chips and not spikes:
        print('mend: %s is whole' % name)
        bm.free()
        return
    bm.to_mesh(obj.data)
    bm.free()
    cover = materials.coverage(materials._triangles(obj, [mat]), w, h, grow=0)
    print('mend: %s  %d stretched faces over %.0f%% of its texels, %d chips, %d spikes' % (
        name, len(bad), 100 * float((taken & cover).sum()) / max(int(cover.sum()), 1), chips, spikes))
    if bad:
        px = materials.read(colour)
        _mend_colour(px, masks, cover)
        materials.write(colour, px)
        colour.pack()
        nw, nh = normal.size
        flat = materials.resample(taken[..., None].astype(np.float32), nw, nh)[..., 0] > 0
        npx = materials.read(normal)
        npx[flat, 0:3] = (0.5, 0.5, 1.0)
        materials.write(normal, npx)
        normal.pack()
    # The occlusion again, on the mended model, as the importer bakes it.
    orm['canopyJpeg'] = True
    orm[materials.PENDING] = '{}'
    materials.bake_occlusion()
    bpy.ops.wm.save_as_mainfile(filepath=os.path.join(folder, 'source.blend'))
    if os.path.exists(os.path.join(folder, 'source.blend1')):
        os.remove(os.path.join(folder, 'source.blend1'))
    bpy.ops.export_scene.gltf(filepath=os.path.join(folder, 'geometry.glb'), export_format='GLB',
                              export_yup=True, export_apply=True, export_image_format='JPEG',
                              export_jpeg_quality=90)


if __name__ == '__main__':
    for path in sys.argv[sys.argv.index('--') + 1:]:
        mend_piece(os.path.abspath(path))
