"""Packs a generated wall image (D125: one wall from its top, the image's top, to its foot,
its bottom) into the renderer's tiles as `pack_ground.py` packs a ground: a 1024² albedo
tile (sRGB RGB, roughness in alpha) and a normal tile (tangent-space RGB, height in alpha).
Unlike a ground it is made seamless only left to right, and nothing wraps top to bottom.

Runs on Blender's bundled Python, which has numpy and OpenImageIO:

    "$(ls /Applications/Blender.app/Contents/Resources/*/python/bin/python3* | head -1)" \\
        tools/terrain/pack_wall.py <image> <asset name> \\
        [--roughness 0.85] [--normal 4] [--blur 2] [--saturation 1] [--value 1] [--title "…"]

writes `base/assets/terrain/<asset name>/` and `<asset name>-normal/` as `pack_ground.py`
does, ids `asset.terrain.<asset name>` and `asset.terrain.<asset name>-normal`."""
import argparse, os, shutil, sys
import numpy as np

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from pack_ground import ROOT, SIZE, asset_json, pack, read_rgb, to_linear, write_png  # noqa: E402


def seamless_across(img):
    """Cross-fades the image with a copy rolled by half its width, so its sides wrap."""
    rolled = np.roll(img, SIZE // 2, axis=1)
    u = (np.arange(SIZE) + 0.5) / SIZE
    edge = np.minimum(u, 1.0 - u)
    w = np.clip((edge - 0.06) / 0.16, 0.0, 1.0)
    w = (w * w * (3 - 2 * w))[None, :, None]
    return img * w + rolled * (1.0 - w)


def blur(a, radius):
    """Box blur, three passes: wrapping across, clamped down."""
    if radius <= 0:
        return a
    for _ in range(3):
        acc = np.zeros_like(a)
        for d in range(-radius, radius + 1):
            acc += np.roll(a, d, axis=1)
        a = acc / (2 * radius + 1)
        padded = np.pad(a, ((radius, radius), (0, 0)), mode='edge')
        a = sum(padded[radius + d:radius + d + SIZE] for d in range(-radius, radius + 1)) / (2 * radius + 1)
    return a


def main():
    p = argparse.ArgumentParser()
    p.add_argument('image')
    p.add_argument('name')
    p.add_argument('--roughness', type=float, default=0.85)
    p.add_argument('--normal', type=float, default=4.0, help='normal strength')
    p.add_argument('--blur', type=int, default=2, help='height blur radius, texels')
    p.add_argument('--saturation', type=float, default=1.0)
    p.add_argument('--value', type=float, default=1.0)
    p.add_argument('--title', default=None)
    a = p.parse_args()

    albedo = seamless_across(read_rgb(a.image))
    grey = albedo @ np.array([0.2126, 0.7152, 0.0722], dtype=np.float32)
    albedo = np.clip((grey[..., None] + (albedo - grey[..., None]) * a.saturation) * a.value, 0.0, 1.0)
    lum = to_linear(albedo) @ np.array([0.2126, 0.7152, 0.0722], dtype=np.float32)
    height = blur(lum, a.blur)
    height = (height - height.min()) / max(1e-6, height.max() - height.min())
    dx = (np.roll(height, -1, axis=1) - np.roll(height, 1, axis=1)) * a.normal
    below = np.vstack([height[1:], height[-1:]])
    above = np.vstack([height[:1], height[:-1]])
    dz = (below - above) * a.normal
    n = np.stack([-dx, -dz, np.ones_like(height)], axis=-1)
    n /= np.linalg.norm(n, axis=-1, keepdims=True)

    title = a.title or a.name.replace('-', ' ')
    tags = ['lookdev', 'imagegen', 'wall']
    license_ = 'Original ImageGen wall texture for Under the Canopy (gpt-image-2), made seamless across and packed by tools/terrain/pack_wall.py.'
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
