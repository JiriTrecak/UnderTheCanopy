"""Makes a ground layer's edge sheet (a biome layer's `edges`, Warcraft III's corner tiles):
16 tiles four by four, tile `m` for the corner mask `m` (NW 1, NE 2, SW 4, SE 8, as the
terrain reads a texture cell's corners: x then z), the layer's coverage in alpha.
Packed as a terrain-material (`data.bin`, a gzip of raw 1024² RGBA) the terrain reads
from its albedo tiles.

Runs on Blender's bundled Python, which has numpy and OpenImageIO:

    PY="$(ls /Applications/Blender.app/Contents/Resources/*/python/bin/python3* | head -1)"
    "$PY" tools/terrain/edge_sheet.py puffs <asset name> [--seed 1] [--puffs 2] [--size 0.4]
    "$PY" tools/terrain/edge_sheet.py sheet <image> <asset name>   # 4 × 4 tiles in any order

`puffs` draws the outline as a row of round puffs (a cushion's scalloped lip): each tile's
shape is the bilinear field of its corners at one half, shrunk a little, with a round lobe
around every puff centre near it; the centres repeat with the tile, so neighbouring tiles
meet. `sheet` takes painted tiles
in any order and files each by the corners its coverage holds (alpha, else luminance).
Writes `base/assets/terrain/<asset name>/` (data.bin, albedo.png: the coverage, so the cooker files it with the colour tiles, asset.json)."""
import argparse, gzip, json, os
import numpy as np
import OpenImageIO as oiio

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
SIZE = 1024
TILE = SIZE // 4


def corners_of(cover):
    """The corner mask a tile's coverage holds (NW 1, NE 2, SW 4, SE 8)."""
    k = max(4, TILE // 12)
    spots = [cover[:k, :k], cover[:k, -k:], cover[-k:, :k], cover[-k:, -k:]]
    return sum(1 << i for i, s in enumerate(spots) if s.mean() > 0.5)


def from_sheet(path):
    buf = oiio.ImageBuf(path)
    spec = buf.spec()
    if (spec.width, spec.height) != (SIZE, SIZE):
        buf = oiio.ImageBufAlgo.resize(buf, roi=oiio.ROI(0, SIZE, 0, SIZE, 0, 1, 0, spec.nchannels))
    px = buf.get_pixels(oiio.FLOAT)
    cover = px[..., 3] if px.shape[2] >= 4 else px[..., :3].mean(-1)
    out = np.zeros((SIZE, SIZE), np.float32)
    seen = set()
    for r in range(4):
        for c in range(4):
            t = cover[r * TILE:(r + 1) * TILE, c * TILE:(c + 1) * TILE]
            m = corners_of(t)
            if m in seen:
                continue
            seen.add(m)
            out[(m // 4) * TILE:(m // 4 + 1) * TILE, (m % 4) * TILE:(m % 4 + 1) * TILE] = t
    # Masks 0 (none) and 15 (full) are never read: the terrain knows them.
    missing = sorted(set(range(1, 15)) - seen)
    if missing:
        raise SystemExit(f'no tile for corner masks {missing}')
    return out


def joined(cover, body):
    """The coverage without islands: only what joins the body or the tile's border (a
    piece at the border may go on in the next tile)."""
    solid = cover > 0.5
    keep = solid & body
    keep[0, :] |= solid[0, :]
    keep[-1, :] |= solid[-1, :]
    keep[:, 0] |= solid[:, 0]
    keep[:, -1] |= solid[:, -1]
    while True:
        grown = keep.copy()
        grown[1:] |= keep[:-1]
        grown[:-1] |= keep[1:]
        grown[:, 1:] |= keep[:, :-1]
        grown[:, :-1] |= keep[:, 1:]
        grown &= solid
        if (grown == keep).all():
            break
        keep = grown
    # Keep the soft rim of what stays: dilate once into the anti-aliased edge.
    near = keep.copy()
    near[1:] |= keep[:-1]
    near[:-1] |= keep[1:]
    near[:, 1:] |= keep[:, :-1]
    near[:, :-1] |= keep[:, 1:]
    return np.where(near, cover, 0.0)


def puffs(seed, count, size, amount, pull=1.1):
    """Coverage from round puffs along the outline: the corners' field shrunk a little, and
    a lobe of moss around every puff centre close to it. The puffs sit on a jittered grid
    that repeats with the tile, and the outline is the field itself, so neighbouring tiles
    meet. Distances are in tiles; across a straight edge the field is the distance."""
    rng = np.random.default_rng(seed)
    u = (np.arange(TILE) + 0.5) / TILE
    x, z = np.meshgrid(u, u)
    cells = (np.arange(count) + 0.5) / count
    cx, cz = np.meshgrid(cells, cells)
    jitter = (rng.random((2, count, count)) - 0.5) * (0.7 / count)
    centres = np.stack([(cx + jitter[0]).ravel(), (cz + jitter[1]).ravel()], 1)
    radii = size * (0.8 + 0.4 * rng.random(count * count))
    lobe = np.full((TILE, TILE), -1.0, np.float32)
    for (px, pz), r in zip(centres, radii):
        for ox in (-1, 0, 1):
            for oz in (-1, 0, 1):
                d = np.hypot(x - px - ox, z - pz - oz)
                lobe = np.maximum(lobe, np.sqrt(np.clip(r * r - d * d, 0.0, None)) - (d > r))
    sheet = np.zeros((SIZE, SIZE), np.float32)
    for m in range(16):
        nw, ne, sw, se = (float((m >> i) & 1) for i in range(4))
        f = nw * (1 - x) * (1 - z) + ne * x * (1 - z) + sw * (1 - x) * z + se * x * z
        if m in (0, 15):
            t = np.full((TILE, TILE), float(m == 15), np.float32)
        else:
            # The body sits `amount` of a puff inside the outline. A lobe shrinks by `pull`
            # with the distance from the outline: at 1 or more every lobe stays joined to
            # the body (no islands), and a puff on the outline bulges half its radius.
            inset = amount * size
            body = f - 0.5 - inset
            puff = lobe - pull * np.maximum(0.5 - f, 0.0)
            # A smooth union, so lobes swell out of the body instead of meeting it in a notch.
            k = 0.25 * size
            h = np.clip(0.5 + 0.5 * (puff - body) / k, 0.0, 1.0)
            score = body + (puff - body) * h + k * h * (1.0 - h)
            t = joined(np.clip(score / 0.006 + 0.5, 0.0, 1.0), body > 0)
            t = 1.0 - joined(1.0 - t, f - 0.5 < -size)  # and without pinholes
        sheet[(m // 4) * TILE:(m // 4 + 1) * TILE, (m % 4) * TILE:(m % 4 + 1) * TILE] = t
    return sheet


def main():
    p = argparse.ArgumentParser()
    sub = p.add_subparsers(dest='mode', required=True)
    a1 = sub.add_parser('puffs')
    a1.add_argument('name')
    a1.add_argument('--seed', type=int, default=1)
    a1.add_argument('--puffs', type=int, default=2, help='puffs per tile side')
    a1.add_argument('--size', type=float, default=0.4, help='a puff\'s radius, share of the tile')
    a1.add_argument('--amount', type=float, default=0.35, help='how far inside the outline the body sits, in puff radii')
    a1.add_argument('--pull', type=float, default=1.1, help='how fast a puff shrinks away from the outline (1 or more: no islands)')
    a2 = sub.add_parser('sheet')
    a2.add_argument('image')
    a2.add_argument('name')
    for a in (a1, a2):
        a.add_argument('--title', default=None)
        a.add_argument('--license', default='Original edge sheet for Under the Canopy, made by tools/terrain/edge_sheet.py.')
    a = p.parse_args()

    cover = puffs(a.seed, a.puffs, a.size, a.amount, a.pull) if a.mode == 'puffs' else from_sheet(a.image)
    rgba = np.zeros((SIZE, SIZE, 4), np.uint8)
    rgba[..., 3] = np.clip(cover * 255.0 + 0.5, 0, 255).astype(np.uint8)
    rgba[..., :3] = rgba[..., 3:4]
    adir = os.path.join(ROOT, 'base', 'assets', 'terrain', a.name)
    os.makedirs(adir, exist_ok=True)
    with open(os.path.join(adir, 'data.bin'), 'wb') as f:
        f.write(gzip.compress(rgba.tobytes(), 9))
    out = oiio.ImageOutput.create(os.path.join(adir, 'albedo.png'))
    out.open(os.path.join(adir, 'albedo.png'), oiio.ImageSpec(SIZE, SIZE, 3, oiio.UINT8))
    out.write_image(np.ascontiguousarray(rgba[..., :3]))
    out.close()
    title = a.title or a.name.replace('-', ' ').capitalize()
    with open(os.path.join(adir, 'asset.json'), 'w') as f:
        json.dump({
            'id': 'asset.terrain.' + a.name, 'name': title + ' · edge sheet', 'kind': 'terrain-material',
            'tags': ['edges'],
            'resources': [{'role': 'data', 'index': 1, 'format': 'bin'},
                          {'role': 'albedo', 'index': 1, 'format': 'png'}],
            'license': a.license,
        }, f, indent=2, ensure_ascii=False)
        f.write('\n')
    print('wrote', adir)


if __name__ == '__main__':
    main()
