"""Packs a generated rock image into the renderer's terrain tiles as `pack_ground.py` packs a
ground (a 1024² albedo tile, sRGB RGB with roughness in alpha, and a normal tile, tangent-space
RGB with height in alpha), seamless both ways without ghosting horizontal bands.

`pack_ground.py` cross-fades with a copy rolled by half a tile, which doubles horizontal strata
near the edges. Here each axis is made to wrap by overlap instead: the last `--overlap` share of
the image fades into its first rows (columns) and is cut off, so the tile's last row continues
straight into its first, and the result is resampled back to 1024². A strata texture is meant to
be mapped by world height (the cliff kit's rock, D125 Charred), about 3 m per repeat.

Runs on Blender's bundled Python, which has numpy and OpenImageIO:

    "$(ls /Applications/Blender.app/Contents/Resources/*/python/bin/python3* | head -1)" \\
        tools/terrain/pack_strata.py <image> <asset name> \\
        [--roughness 0.85] [--normal 3] [--blur 2] [--saturation 1] [--value 1] [--overlap 0.12] \\
        [--tags charred] [--title "…"]

writes `base/assets/terrain/<asset name>/` and `<asset name>-normal/` as `pack_ground.py`
does, ids `asset.terrain.<asset name>` and `asset.terrain.<asset name>-normal`."""
import argparse, os, shutil, sys
import numpy as np
import OpenImageIO as oiio

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from pack_ground import ROOT, SIZE, asset_json, blur, pack, to_linear, write_png  # noqa: E402


def read_full(path):
    buf = oiio.ImageBuf(path)
    return np.ascontiguousarray(buf.get_pixels(oiio.FLOAT)[:, :, :3], dtype=np.float32)


def wrap_axis(img, share, axis):
    """Fades the last `share` of the axis into its start and drops it: index n-k-1 is followed
    by the original n-k, which is what the faded start now begins with."""
    n = img.shape[axis]
    k = max(2, int(n * share))
    img = np.moveaxis(img, axis, 0)
    w = (np.arange(k, dtype=np.float32) + 0.5) / k
    w = (w * w * (3 - 2 * w))[:, None, None]  # 0 at the seam (all tail), 1 into the image
    head = img[:k] * w + img[n - k:] * (1.0 - w)
    out = np.concatenate([head, img[k:n - k]], axis=0)
    return np.moveaxis(out, 0, axis)


def resize(img):
    h, w, c = img.shape
    buf = oiio.ImageBuf(oiio.ImageSpec(w, h, c, oiio.FLOAT))
    buf.set_pixels(oiio.ROI(0, w, 0, h, 0, 1, 0, c), img)
    out = oiio.ImageBufAlgo.resize(buf, roi=oiio.ROI(0, SIZE, 0, SIZE, 0, 1, 0, c))
    return np.ascontiguousarray(out.get_pixels(oiio.FLOAT), dtype=np.float32)


def main():
    p = argparse.ArgumentParser()
    p.add_argument('image')
    p.add_argument('name')
    p.add_argument('--roughness', type=float, default=0.85)
    p.add_argument('--normal', type=float, default=3.0, help='normal strength')
    p.add_argument('--blur', type=int, default=2, help='height blur radius, texels')
    p.add_argument('--saturation', type=float, default=1.0)
    p.add_argument('--value', type=float, default=1.0)
    p.add_argument('--overlap', type=float, default=0.12, help='share of each axis faded into the seam')
    p.add_argument('--tags', default='charred')
    p.add_argument('--title', default=None)
    a = p.parse_args()

    img = read_full(a.image)
    img = wrap_axis(wrap_axis(img, a.overlap, 0), a.overlap, 1)
    albedo = np.clip(resize(img), 0.0, 1.0)
    grey = albedo @ np.array([0.2126, 0.7152, 0.0722], dtype=np.float32)
    albedo = np.clip((grey[..., None] + (albedo - grey[..., None]) * a.saturation) * a.value, 0.0, 1.0)
    lum = to_linear(albedo) @ np.array([0.2126, 0.7152, 0.0722], dtype=np.float32)
    height = blur(lum, a.blur)
    height = (height - height.min()) / max(1e-6, height.max() - height.min())
    dx = (np.roll(height, -1, axis=1) - np.roll(height, 1, axis=1)) * a.normal
    dz = (np.roll(height, -1, axis=0) - np.roll(height, 1, axis=0)) * a.normal
    n = np.stack([-dx, -dz, np.ones_like(height)], axis=-1)
    n /= np.linalg.norm(n, axis=-1, keepdims=True)

    title = a.title or a.name.replace('-', ' ')
    tags = ['imagegen'] + [t for t in a.tags.split(',') if t]
    license_ = 'Original ImageGen rock texture for Under the Canopy (gpt-image-2), made seamless and packed by tools/terrain/pack_strata.py.'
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
