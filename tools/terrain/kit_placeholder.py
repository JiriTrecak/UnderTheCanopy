"""Placeholder cliff kit (the Charred brief's piece contract) until the rock artist's pieces
land: irregular procedural rock pieces as GLBs and a sandstone strata texture, so the
engine's placement can be built and tested on every outline.

Runs on Blender's bundled Python (numpy and OpenImageIO):

    "$(ls /Applications/Blender.app/Contents/Resources/*/python/bin/python3* | head -1)" \\
        tools/terrain/kit_placeholder.py

writes `base/assets/environment/kit-placeholder/<piece>/` (ids
`asset.models.environment.kit-placeholder-<piece>`) and
`base/assets/terrain/rock-strata-placeholder` (+ `-normal`).

Contract: origin on the cells' edge at the wall's top, +X along the wall, +Z out over the
drop. The top is flat at y = 0 back to z = −2; the lip rounds over from z ≈ −0.3 (chipped
here and there); the face falls to y = −3 or −6 and 0.3 m further, in stepped strata
ledges with lumps out to z ≤ 0.6 below y = −0.8 and cracks. Within 0.6 m of either end
every piece of a family fades to one shared end profile, so neighbours join. Corners:
`outer` rounds from +X to −Z about (−3, −3) with arms of 3 m, `inner` is a sharp L from
+X to +Z. Baked occlusion in COLOR_0's red."""
import json, math, os, struct, sys
import numpy as np

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from pack_ground import ROOT, SIZE, asset_json, pack, write_png  # noqa: E402

LEVEL = 3.0
MODELS = os.path.join(ROOT, 'base', 'assets', 'environment', 'kit-placeholder')


def smooth(e0, e1, x):
    t = np.clip((x - e0) / (e1 - e0), 0.0, 1.0)
    return t * t * (3 - 2 * t)


class Noise:
    """Smooth 1D and 2D value noise from a seed."""

    def __init__(self, seed):
        self.rng = np.random.default_rng(seed)
        self.table = self.rng.random(4096)

    def at(self, x, y=0.0, k=0):
        x = np.asarray(x, dtype=np.float64)
        y = np.asarray(y, dtype=np.float64)
        ix, iy = np.floor(x).astype(np.int64), np.floor(y).astype(np.int64)
        fx, fy = x - ix, y - iy
        h = lambda a, b: self.table[(a * 73856093 ^ b * 19349663 ^ k * 83492791) % 4096]
        ux, uy = fx * fx * (3 - 2 * fx), fy * fy * (3 - 2 * fy)
        top = h(ix, iy) + (h(ix + 1, iy) - h(ix, iy)) * ux
        bot = h(ix, iy + 1) + (h(ix + 1, iy + 1) - h(ix, iy + 1)) * ux
        return top + (bot - top) * uy


def end_profile(y, levels):
    """The face's offset at a family's ends (shared by every piece of it): a few ledges."""
    drop = levels * LEVEL
    t = -y / drop
    z = 0.05 + 0.25 * smooth(0.15, 0.4, t) + 0.12 * np.sin(t * math.pi * levels * 2.2)
    return np.where(y > -0.8, np.minimum(z, 0.0), z)


def face_offset(x, y, length, levels, noise):
    """How far the face stands out at (x along the piece, y down it): strata ledges whose
    thickness wanders along the piece, lumps, cracks; faded to the end profile."""
    drop = levels * LEVEL
    # Strata: ledges at irregular heights, each layer standing out by its own amount.
    edges = [0.0]
    while edges[-1] > -drop - 0.3:
        edges.append(edges[-1] - (0.45 + 0.8 * noise.rng.random()))
    z = np.zeros_like(y)
    for i in range(len(edges) - 1):
        inside = smooth(edges[i + 1] - 0.04, edges[i + 1] + 0.06, y) * (1 - smooth(edges[i] - 0.06, edges[i] + 0.04, y))
        out = (noise.rng.random() - 0.35) * 0.35 + 0.18 * (noise.at(x / 1.3, i * 3.1, 1) - 0.5)
        z += inside * out
    # Big lumps lower down, and a general outward slump towards the foot.
    for _ in range(3):
        cx, cy = noise.rng.random() * length, -drop * (0.35 + 0.6 * noise.rng.random())
        r = 0.7 + 0.9 * noise.rng.random()
        z += (0.15 + 0.3 * noise.rng.random()) * np.exp(-(((x - cx) / r) ** 2 + ((y - cy) / (r * 1.2)) ** 2))
    z += 0.18 * smooth(0.3, 1.0, -y / drop)
    # Cracks: narrow vertical notches.
    for _ in range(2 + levels):
        cx = noise.rng.random() * length
        top, bottom = -0.2 - noise.rng.random() * drop * 0.5, -drop * (0.4 + 0.6 * noise.rng.random())
        z -= 0.3 * np.exp(-((x - cx) / 0.1) ** 2) * smooth(bottom, bottom + 0.4, y) * (1 - smooth(top - 0.4, top, y))
    z += 0.1 * (noise.at(x / 0.45, y / 0.45, 2) - 0.5)
    # The contract: nothing out past the edge above −0.8 m, nothing past 0.6 m below.
    z = np.where(y > -0.8, np.minimum(z, -0.02 * smooth(-0.8, -0.3, y)), np.minimum(z, 0.6))
    w = smooth(0.0, 0.6, np.minimum(x, length - x))
    return end_profile(y, levels) * (1 - w) + z * w


def chips(x, length, noise):
    """How deep the lip is broken along the piece (0 at the ends)."""
    n = noise.at(x / 0.7, 0.0, 5)
    spikes = smooth(0.55, 0.85, n) * (0.15 + 0.3 * noise.at(x / 0.3, 1.0, 6))
    return spikes * smooth(0.0, 0.6, np.minimum(x, length - x))


def section(levels):
    """The cross-section from the back of the top to the foot, as (z, y, kind) with kind 0
    top, 1 lip, 2 face."""
    out = [(z, 0.0, 0) for z in np.linspace(-2.0, -0.45, 6)]
    for a in np.linspace(0.0, math.pi / 2, 6):
        out.append((-0.3 + 0.3 * math.sin(a), -0.35 * (1 - math.cos(a)), 1))
    drop = levels * LEVEL + 0.3
    rows = int(drop / 0.16)
    for y in np.linspace(-0.5, -drop, rows):
        out.append((0.0, y, 2))
    return out


def sweep(points, normals, arc, length, levels, seed):
    """The rock along a path: `points` (x, z) with outward `normals`, `arc` the distance
    along it (0…length) for the noise. Returns positions, occlusion, triangles."""
    noise = Noise(seed)
    sec = section(levels)
    cols, rows = len(points), len(sec)
    x = np.repeat(arc[None, :], rows, axis=0)
    zs = np.array([s[0] for s in sec])[:, None].repeat(cols, 1)
    ys = np.array([s[1] for s in sec])[:, None].repeat(cols, 1)
    kind = np.array([s[2] for s in sec])[:, None].repeat(cols, 1)
    offset = face_offset(x, ys, length, levels, noise)
    zs = zs + np.where(kind == 2, offset, np.where(kind == 1, np.minimum(offset, 0.0) * 0.5, 0.0))
    # The broken lip: chips drop the lip and bite back into the top.
    c = chips(x, length, noise)
    near = smooth(-0.9, -0.1, zs) * (kind < 2) + (kind == 2) * (1 - smooth(-1.2, -0.4, ys))
    ys = ys - c * near * 1.4
    zs = zs - c * smooth(-0.6, 0.0, zs) * (kind < 2) * 0.8
    P = np.asarray(points)[None, :, :] + np.asarray(normals)[None, :, :] * zs[:, :, None]
    pos = np.stack([P[:, :, 0], ys, P[:, :, 1]], axis=-1)
    # Occlusion: dark in cracks and recesses, under ledges, towards the foot.
    recess = np.clip(-(offset - end_profile(ys, levels)) * 2.0, 0.0, 1.0) * (kind == 2)
    under = np.clip((np.roll(offset, 1, axis=0) - offset) * 6.0, 0.0, 1.0) * (kind == 2)
    occ = np.clip(1.0 - 0.45 * recess - 0.35 * under - 0.25 * smooth(0.5, 1.0, -ys / (levels * LEVEL)), 0.25, 1.0)
    tris = []
    for r in range(rows - 1):
        for col in range(cols - 1):
            i, j = r * cols + col, (r + 1) * cols + col
            tris += [i, j, i + 1, i + 1, j, j + 1]
    return pos.reshape(-1, 3), occ.reshape(-1), np.array(tris, dtype=np.uint32)


def straight(length, levels, seed):
    xs = np.linspace(0.0, length, int(round(length / 0.2)) + 1)
    pts = np.stack([xs, np.zeros_like(xs)], -1)
    nrm = np.tile([0.0, 1.0], (len(xs), 1))
    return sweep(pts, nrm, xs, length, levels, seed)


def outer(levels, seed):
    """A convex corner: from (−3, 0) running +X round to (0, −3) running −Z, its arms
    3 m, rounded all the way (the rock's own top reaches 2 m back, so the plateau's
    ground covers the rest of the quarter circle)."""
    th = np.linspace(math.pi / 2, 0.0, 25)
    nrm = np.stack([np.cos(th), np.sin(th)], -1)
    pts = np.array([-3.0, -3.0]) + nrm * 3.0
    arc = (math.pi / 2 - th) * 3.0
    return sweep(pts, nrm, arc, float(arc[-1]), levels, seed)


def inner(levels, seed):
    """A concave corner: (−2, 0) to the origin running +X, then on to (0, 2) running +Z."""
    u = np.linspace(0.0, 4.0, 21)
    pts, nrm = [], []
    mitre = np.array([-1.0, 1.0])
    for v in u:
        if v <= 2.0:
            pts.append([v - 2.0, 0.0])
            w = v / 2.0
            nrm.append(np.array([0.0, 1.0]) * (1 - w) + mitre * w)
        else:
            pts.append([0.0, v - 2.0])
            w = (v - 2.0) / 2.0
            nrm.append(mitre * (1 - w) + np.array([-1.0, 0.0]) * w)
    return sweep(np.array(pts), np.array(nrm), u, 4.0, levels, seed)


def normals(pos, tris):
    n = np.zeros_like(pos)
    t = tris.reshape(-1, 3)
    f = np.cross(pos[t[:, 1]] - pos[t[:, 0]], pos[t[:, 2]] - pos[t[:, 0]])
    for k in range(3):
        np.add.at(n, t[:, k], f)
    length = np.linalg.norm(n, axis=1, keepdims=True)
    return n / np.maximum(length, 1e-9)


def glb(path, pos, occ, tris):
    pos = pos.astype(np.float32)
    nrm = normals(pos.astype(np.float64), tris).astype(np.float32)
    col = np.stack([occ, occ, occ, np.ones_like(occ)], -1).astype(np.float32)
    blobs = [pos.tobytes(), nrm.tobytes(), col.tobytes(), tris.astype(np.uint32).tobytes()]
    views, offset = [], 0
    for b in blobs:
        views.append({'buffer': 0, 'byteOffset': offset, 'byteLength': len(b)})
        offset += (len(b) + 3) // 4 * 4
    binary = b''.join(b + b'\0' * ((4 - len(b) % 4) % 4) for b in blobs)
    n = len(pos)
    doc = {
        'asset': {'version': '2.0', 'generator': 'tools/terrain/kit_placeholder.py'},
        'scene': 0, 'scenes': [{'nodes': [0]}], 'nodes': [{'mesh': 0, 'name': 'rock'}],
        'meshes': [{'primitives': [{'attributes': {'POSITION': 0, 'NORMAL': 1, 'COLOR_0': 2}, 'indices': 3, 'material': 0}]}],
        'materials': [{'name': 'Rock', 'pbrMetallicRoughness': {'baseColorFactor': [0.7, 0.42, 0.3, 1.0], 'metallicFactor': 0.0, 'roughnessFactor': 0.85}}],
        'buffers': [{'byteLength': len(binary)}],
        'bufferViews': views,
        'accessors': [
            {'bufferView': 0, 'componentType': 5126, 'count': n, 'type': 'VEC3', 'min': pos.min(0).tolist(), 'max': pos.max(0).tolist()},
            {'bufferView': 1, 'componentType': 5126, 'count': n, 'type': 'VEC3'},
            {'bufferView': 2, 'componentType': 5126, 'count': n, 'type': 'VEC4'},
            {'bufferView': 3, 'componentType': 5125, 'count': len(tris), 'type': 'SCALAR'},
        ],
    }
    js = json.dumps(doc, separators=(',', ':')).encode()
    js += b' ' * ((4 - len(js) % 4) % 4)
    with open(path, 'wb') as f:
        f.write(struct.pack('<III', 0x46546C67, 2, 12 + 8 + len(js) + 8 + len(binary)))
        f.write(struct.pack('<II', len(js), 0x4E4F534A) + js)
        f.write(struct.pack('<II', len(binary), 0x004E4942) + binary)


def model(name, title, mesh):
    folder = os.path.join(MODELS, name)
    os.makedirs(folder, exist_ok=True)
    glb(os.path.join(folder, 'geometry.glb'), *mesh)
    with open(os.path.join(folder, 'asset.json'), 'w') as f:
        json.dump({
            'id': 'asset.models.environment.kit-placeholder-' + name,
            'name': 'Placeholder cliff kit · ' + title,
            'kind': 'prop',
            'tags': ['placeholder', 'cliff-kit'],
            'resources': [{'role': 'geometry', 'index': 1, 'format': 'glb'}],
            'transform': {'scale': 1, 'pivot': [0, 0, 0], 'up': 'Y', 'forward': '+Z'},
            'license': 'Procedural placeholder for Under the Canopy (tools/terrain/kit_placeholder.py).',
        }, f, indent=2, ensure_ascii=False)
        f.write('\n')
    print(name, len(mesh[2]) // 3, 'triangles')


def strata():
    """A sandstone strata tile, 6 m high and 6 m across, wrapping both ways: layers of
    their own thickness and colour with wavy, streaked boundaries."""
    rng = np.random.default_rng(31)
    y = (np.arange(SIZE) + 0.5) / SIZE
    x = (np.arange(SIZE) + 0.5) / SIZE
    X, Y = np.meshgrid(x, y)
    wave = sum(a * np.sin(2 * math.pi * (k * X + p)) for k, a, p in [(1, 0.006, 0.1), (3, 0.004, 0.7), (7, 0.002, 0.3)])
    yy = (Y + wave) % 1.0
    # Red sandstone: rust, brick, pale buff and dark chocolate layers (display values).
    palette = np.array([[0.62, 0.33, 0.20], [0.71, 0.42, 0.26], [0.50, 0.25, 0.15],
                        [0.80, 0.58, 0.40], [0.40, 0.20, 0.13], [0.66, 0.37, 0.22]])
    edges = np.cumsum(rng.uniform(0.025, 0.12, 40))
    edges = edges[edges < 1.0]
    edges = np.append(edges / edges[-1], [])
    colour = np.zeros((SIZE, SIZE, 3))
    height = np.zeros((SIZE, SIZE))
    lo = 0.0
    for i, hi in enumerate(edges):
        inside = (yy >= lo) & (yy < hi)
        c = palette[rng.integers(len(palette))] * rng.uniform(0.92, 1.08)
        colour[inside] = c
        # Each layer bulges a little: harder layers stand out.
        t = np.clip((yy - lo) / max(hi - lo, 1e-6), 0, 1)
        height[inside] = (rng.uniform(0.3, 1.0) * np.sin(math.pi * t) ** 0.5)[inside]
        lo = hi
    # Fine streaks along the layers and a grain, periodic across.
    streak = sum(a * np.sin(2 * math.pi * (k * yy * 6 + p)) * (0.6 + 0.4 * np.sin(2 * math.pi * (m * X + p)))
                 for k, a, p, m in [(13, 0.05, 0.2, 2), (29, 0.03, 0.5, 5), (57, 0.02, 0.9, 3)])
    grain = rng.random((SIZE, SIZE)) * 0.06 - 0.03
    colour = np.clip(colour * (1 + streak[..., None] + grain[..., None]), 0, 1)
    height = height + streak * 2 + grain
    height = (height - height.min()) / (height.max() - height.min())
    dx = (np.roll(height, -1, 1) - np.roll(height, 1, 1)) * 3.0
    dz = (np.roll(height, -1, 0) - np.roll(height, 1, 0)) * 3.0
    n = np.stack([-dx, -dz, np.ones_like(height)], -1)
    n /= np.linalg.norm(n, axis=-1, keepdims=True)
    srgb = colour.astype(np.float32)  # the palette is in display values
    base = os.path.join(ROOT, 'base', 'assets', 'terrain')
    name = 'rock-strata-placeholder'
    adir, ndir = os.path.join(base, name), os.path.join(base, name + '-normal')
    for d in (adir, ndir):
        os.makedirs(d, exist_ok=True)
    rough = np.full((SIZE, SIZE, 1), 0.85, dtype=np.float32)
    with open(os.path.join(adir, 'data.bin'), 'wb') as f:
        f.write(pack(np.concatenate([srgb, rough], -1)))
    write_png(os.path.join(adir, 'albedo.png'), srgb)
    license_ = 'Procedural placeholder for Under the Canopy (tools/terrain/kit_placeholder.py).'
    tags = ['placeholder', 'cliff-kit']
    asset_json(os.path.join(adir, 'asset.json'), 'asset.terrain.' + name, 'Placeholder rock strata · albedo/roughness',
               tags, [('albedo', 'png'), ('data', 'bin')], license_)
    with open(os.path.join(ndir, 'data.bin'), 'wb') as f:
        f.write(pack(np.concatenate([n * 0.5 + 0.5, height[:, :, None]], -1).astype(np.float32)))
    asset_json(os.path.join(ndir, 'asset.json'), 'asset.terrain.' + name + '-normal', 'Placeholder rock strata · normal/height',
               tags, [('data', 'bin')], license_)


def main():
    for levels in (1, 2):
        for i, length in enumerate([4.0, 4.0, 4.0, 3.0, 5.0]):
            v = 'abcde'[i]
            model(f'straight-{levels}{v}', f'straight {levels} level, {length:g} m ({v})',
                  straight(length, levels, seed=100 * levels + i))
        model(f'outer-{levels}', f'outer corner {levels} level', outer(levels, seed=500 + levels))
        model(f'inner-{levels}', f'inner corner {levels} level', inner(levels, seed=700 + levels))
    strata()


if __name__ == '__main__':
    main()
