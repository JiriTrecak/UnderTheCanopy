"""Packs a generated ground image into the renderer's terrain tiles: a seamless 1024² albedo
tile (sRGB RGB, roughness in alpha) and a normal tile (tangent-space RGB, height in alpha),
each a gzip of raw RGBA (canopy-assets skill, terrain-material).

Runs on Blender's bundled Python, which has numpy and OpenImageIO:

    "$(ls /Applications/Blender.app/Contents/Resources/*/python/bin/python3* | head -1)" \
        tools/terrain/pack_ground.py <image> <asset name> \
        [--roughness 0.92] [--normal 2.5] [--blur 2] [--saturation 1] [--value 1] [--wrap blend|mend]
        [--flatten 0] [--level 0]
        [--broad 0 --broad-size 48 --broad-shade 0] [--specks 0] [--mottle 0 --mottle-cells 4] [--tags autumn] [--title "…"]

writes `base/assets/terrain/<asset name>/` (albedo.png, data.bin, source.png, asset.json) and
`base/assets/terrain/<asset name>-normal/` (data.bin, asset.json), ids
`asset.terrain.<asset name>` and `asset.terrain.<asset name>-normal`."""
import argparse, gzip, json, os, shutil
import numpy as np
import OpenImageIO as oiio

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
SIZE = 1024


def read_rgb(path):
    buf = oiio.ImageBuf(path)
    spec = buf.spec()
    if (spec.width, spec.height) != (SIZE, SIZE):
        buf = oiio.ImageBufAlgo.resize(buf, roi=oiio.ROI(0, SIZE, 0, SIZE, 0, 1, 0, spec.nchannels))
    pixels = buf.get_pixels(oiio.FLOAT)  # sRGB-encoded values in 0..1
    return np.ascontiguousarray(pixels[:, :, :3], dtype=np.float32)


def seamless(img):
    """Cross-fades the image with a copy rolled by half a tile, so the edges wrap."""
    rolled = np.roll(np.roll(img, SIZE // 2, axis=0), SIZE // 2, axis=1)
    u = (np.arange(SIZE) + 0.5) / SIZE
    edge = np.minimum(u, 1.0 - u)  # 0 at the border, 0.5 in the middle
    w = np.clip((edge - 0.06) / 0.16, 0.0, 1.0)
    w = w * w * (3 - 2 * w)
    mask = np.minimum(w[:, None], w[None, :])[:, :, None]
    return img * mask + rolled * (1.0 - mask)


def mend(img, band=96, smooth=24):
    """For an image that already nearly wraps (gpt-image's tileable textures): the broad
    difference across each edge is spread over a band either side of it, so the edges
    meet without the doubled picture `seamless` leaves where ripples or plates cross."""
    for axis in (1, 0):
        first = np.take(img, [0], axis=axis)
        last = np.take(img, [SIZE - 1], axis=axis)
        # Only the broad part of the step: fine grain may differ as it does anywhere.
        step = blur(last - first, smooth)
        u = np.arange(SIZE, dtype=np.float32)
        ramp = np.clip(1.0 - np.minimum(u, SIZE - 1 - u) / band, 0.0, 1.0)
        ramp = ramp * ramp * (3 - 2 * ramp)
        sign = np.where(u < SIZE / 2, 0.5, -0.5).astype(np.float32)
        shape = [1, 1, 1]
        shape[axis] = SIZE
        img = img + step * (ramp * sign).reshape(shape)
    return np.clip(img, 0.0, 1.0)


def mottling(cells, seed):
    """Soft value noise that tiles: two octaves on lattices of `cells` and twice as many
    squares a side, smoothstepped between their points, about -1 to 1."""
    rng = np.random.default_rng(seed)
    out = np.zeros((SIZE, SIZE), np.float32)
    for octave, weight in ((cells, 0.65), (cells * 2, 0.35)):
        lattice = rng.random((octave, octave)).astype(np.float32)
        u = (np.arange(SIZE, dtype=np.float32) + 0.5) / SIZE * octave
        i0 = np.floor(u).astype(int)
        f = u - i0
        f = f * f * (3 - 2 * f)
        i0 %= octave
        i1 = (i0 + 1) % octave
        rows = lattice[i0][:, i0] * (1 - f)[None, :] + lattice[i0][:, i1] * f[None, :]
        rows1 = lattice[i1][:, i0] * (1 - f)[None, :] + lattice[i1][:, i1] * f[None, :]
        out += weight * (rows * (1 - f)[:, None] + rows1 * f[:, None])
    return (out - 0.5) * 2.0


def level(img, reach):
    """Evens out the light along whole rows and columns (gpt-image darkens a band along an
    edge, which tiles into a grid of grooves): each row's and column's mean colour, smoothed
    over `reach` texels, is moved to the image's mean."""
    mean = img.mean((0, 1))
    for axis in (1, 0):
        profile = img.mean(axis=axis, keepdims=True)
        profile = blur(profile, reach)
        img = img - (profile - mean)
    return np.clip(img, 0.0, 1.0)


def blur(a, radius):
    """Wrapping box blur, three passes (close to a Gaussian)."""
    if radius <= 0:
        return a
    for _ in range(3):
        for axis in (0, 1):
            acc = np.zeros_like(a)
            for d in range(-radius, radius + 1):
                acc += np.roll(a, d, axis=axis)
            a = acc / (2 * radius + 1)
    return a


def to_linear(c):
    return np.where(c <= 0.04045, c / 12.92, ((c + 0.055) / 1.055) ** 2.4)


def pack(rgba):
    return gzip.compress(np.clip(rgba * 255.0 + 0.5, 0, 255).astype(np.uint8).tobytes(), 9)


def write_png(path, rgb):
    data = np.clip(rgb * 255.0 + 0.5, 0, 255).astype(np.uint8)
    out = oiio.ImageOutput.create(path)
    out.open(path, oiio.ImageSpec(SIZE, SIZE, 3, oiio.UINT8))
    out.write_image(data)
    out.close()


def asset_json(path, asset_id, name, tags, files, license_):
    with open(path, 'w') as f:
        json.dump({
            'id': asset_id, 'name': name, 'kind': 'terrain-material', 'tags': tags,
            'resources': [{'role': r, 'index': 1, 'format': fmt} for r, fmt in files],
            'license': license_,
        }, f, indent=2, ensure_ascii=False)
        f.write('\n')


def main():
    p = argparse.ArgumentParser()
    p.add_argument('image')
    p.add_argument('name')
    p.add_argument('--roughness', type=float, default=0.92)
    p.add_argument('--normal', type=float, default=2.5, help='normal strength')
    p.add_argument('--blur', type=int, default=2, help='height blur radius, texels')
    p.add_argument('--saturation', type=float, default=1.0, help='scales the colour around its grey')
    p.add_argument('--value', type=float, default=1.0, help='scales the brightness (sRGB)')
    p.add_argument('--wrap', choices=['blend', 'mend'], default='blend',
                   help='blend: cross-fade with the image rolled half a tile; mend: for images that nearly wrap, '
                        'spread the edge step over a band (no doubled picture)')
    p.add_argument('--flatten', type=float, default=0.0,
                   help='0-1: takes out that share of the broadest light and shade (a darker rim, large blotches), '
                        'which shows as a grid when tiled')
    p.add_argument('--level', type=int, default=0,
                   help='texels: evens out the mean light of rows and columns smoothed over that reach '
                        '(an edge band gpt-image darkened); 0 leaves it')
    p.add_argument('--broad', type=float, default=0.0,
                   help='how strongly a broad relief (low lumps and shelves, from the picture\'s own broad light '
                        'before --flatten) leans the normal and lifts the height; 0 leaves it')
    p.add_argument('--broad-size', type=int, default=48,
                   help='texels: about how wide the broad relief\'s forms are')
    p.add_argument('--broad-shade', type=float, default=0.0,
                   help='0-1: how much darker the broad relief\'s hollows are in the albedo')
    p.add_argument('--specks', type=float, default=0.0,
                   help='lifts the fine light grain (a crust\'s lit lumps) by that much, the fine dark grain by '
                        'half as much; below 0 evens the fine grain out instead; 0 leaves it')
    p.add_argument('--mottle', type=float, default=0.0,
                   help='0-1: a broad, soft value mottling laid over the albedo (that share up and down)')
    p.add_argument('--mottle-cells', type=int, default=4,
                   help='how many of its broadest patches span the tile')
    p.add_argument('--tags', default='autumn')
    p.add_argument('--title', default=None)
    a = p.parse_args()

    albedo = (mend if a.wrap == 'mend' else seamless)(read_rgb(a.image))
    if a.level > 0:
        albedo = level(albedo, a.level)
    # The broad relief: the painting's own light at the forms' scale (a band-pass of its
    # luminance), before --flatten takes the broadest light out; unit spread.
    relief = None
    if a.broad > 0:
        lum0 = albedo @ np.array([0.2126, 0.7152, 0.0722], dtype=np.float32)
        r = max(1, a.broad_size // 2)
        relief = blur(lum0, r) - blur(lum0, r * 4)
        relief = relief / max(1e-6, float(relief.std()))
    if a.flatten > 0:
        broad = blur(albedo, SIZE // 16)
        albedo = np.clip(albedo - (broad - albedo.mean((0, 1))) * a.flatten, 0.0, 1.0)
    grey = albedo @ np.array([0.2126, 0.7152, 0.0722], dtype=np.float32)
    albedo = np.clip((grey[..., None] + (albedo - grey[..., None]) * a.saturation) * a.value, 0.0, 1.0)
    if a.mottle > 0:
        albedo = np.clip(albedo * (1.0 + mottling(a.mottle_cells, 7)[..., None] * a.mottle), 0.0, 1.0)
    if a.specks != 0:
        fine_l = albedo @ np.array([0.2126, 0.7152, 0.0722], dtype=np.float32)
        hp = fine_l - blur(fine_l, 2)
        lift = np.where(hp > 0, hp, hp * 0.5) * a.specks
        albedo = np.clip(albedo + lift[..., None], 0.0, 1.0)
    if relief is not None and a.broad_shade > 0:
        albedo = np.clip(albedo * (1.0 + np.clip(relief, -2.5, 2.5)[..., None] * 0.08 * a.broad_shade), 0.0, 1.0)
    lum = to_linear(albedo) @ np.array([0.2126, 0.7152, 0.0722], dtype=np.float32)
    height = blur(lum, a.blur)
    height = (height - height.min()) / max(1e-6, height.max() - height.min())
    dx = (np.roll(height, -1, axis=1) - np.roll(height, 1, axis=1)) * a.normal
    dz = (np.roll(height, -1, axis=0) - np.roll(height, 1, axis=0)) * a.normal
    if relief is not None:
        # The broad forms' slope, times --broad (about their lean in tenths at 1).
        k = a.broad * a.broad_size / 16.0
        dx = dx + (np.roll(relief, -1, axis=1) - np.roll(relief, 1, axis=1)) * k / a.broad_size
        dz = dz + (np.roll(relief, -1, axis=0) - np.roll(relief, 1, axis=0)) * k / a.broad_size
        broad_h = (relief - relief.min()) / max(1e-6, relief.max() - relief.min())
        height = np.clip(height * 0.5 + broad_h * 0.5, 0.0, 1.0)
    n = np.stack([-dx, -dz, np.ones_like(height)], axis=-1)
    n /= np.linalg.norm(n, axis=-1, keepdims=True)

    tags = ['lookdev', 'imagegen'] + [t for t in a.tags.split(',') if t]
    title = a.title or a.name.replace('-', ' ')
    license_ = 'Original ImageGen terrain texture for Under the Canopy (gpt-image-2), made seamless and packed by tools/terrain/pack_ground.py.'
    base = os.path.join(ROOT, 'base', 'assets', 'terrain')
    adir, ndir = os.path.join(base, a.name), os.path.join(base, a.name + '-normal')
    for d in (adir, ndir):
        os.makedirs(d, exist_ok=True)

    rough = np.full((SIZE, SIZE, 1), a.roughness, dtype=np.float32)
    with open(os.path.join(adir, 'data.bin'), 'wb') as f:
        f.write(pack(np.concatenate([albedo, rough], axis=-1)))
    write_png(os.path.join(adir, 'albedo.png'), albedo)
    shutil.copyfile(a.image, os.path.join(adir, 'source.png'))
    asset_json(os.path.join(adir, 'asset.json'), 'asset.terrain.' + a.name, title + ' · albedo/roughness',
               tags, [('albedo', 'png'), ('data', 'bin'), ('source', 'png')], license_)

    with open(os.path.join(ndir, 'data.bin'), 'wb') as f:
        f.write(pack(np.concatenate([n * 0.5 + 0.5, height[:, :, None]], axis=-1)))
    asset_json(os.path.join(ndir, 'asset.json'), 'asset.terrain.' + a.name + '-normal', title + ' · normal/height',
               tags, [('data', 'bin')], license_)
    print('packed', adir, ndir)


if __name__ == '__main__':
    main()
