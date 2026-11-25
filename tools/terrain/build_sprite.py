"""Cuts one shape out of a cut-out sheet (a transparent gpt-image sheet, or one on white)
as its own small texture asset (a single sprite): straight alpha, colour bled into the
transparent texels.

    "$(ls /Applications/Blender.app/Contents/Resources/*/python/bin/python3* | head -1)" \\
        tools/terrain/build_sprite.py <asset name> <sheet.png> <shape index> [--size 256]
        [--tone 1] [--saturation 1]

Shapes are numbered as `leaves_of` finds them (row by row of their labels); `--list`
prints each shape's mean colour and size to pick one. Writes
base/assets/textures/<asset name>/ (image.png, asset.json), id asset.texture.<name>."""
import argparse, json, os, sys
import numpy as np
import OpenImageIO as oiio

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))


def leaves_of(path, min_pixels=900):
    """The separate shapes of a sheet on white, or of a transparent sheet: premultiplied
    RGBA crops, one per connected shape."""
    pixels = oiio.ImageBuf(path).get_pixels(oiio.FLOAT)
    rgb = pixels[:, :, :3]
    if pixels.shape[2] == 4 and pixels[:, :, 3].min() < 0.5:
        # OpenImageIO reads PNG alpha associated; the crops below premultiply again.
        alpha = pixels[:, :, 3]
        rgb = rgb / np.maximum(alpha, 1e-4)[..., None]
    else:
        # Faint grey shadows on the sheet stay out: only clearly coloured pixels count.
        alpha = np.clip(((1.0 - rgb).max(axis=2) - 0.13) / 0.1, 0.0, 1.0)
    solid = alpha > 0.5
    # Connected shapes by repeated min-label propagation on a half-size mask.
    small = solid[::2, ::2]
    h, w = small.shape
    big = h * w + 1
    labels = np.where(small, np.arange(h * w).reshape(h, w), big)
    for _ in range(4000):
        prev = labels
        p = np.pad(labels, 1, constant_values=big)
        n = np.minimum.reduce([p[1:-1, 1:-1], p[:-2, 1:-1], p[2:, 1:-1], p[1:-1, :-2], p[1:-1, 2:]])
        labels = np.where(small, n, big)
        if np.array_equal(labels, prev):
            break
    out = []
    for label in np.unique(labels[small]):
        ys, xs = np.nonzero(labels == label)
        if len(ys) * 4 < min_pixels:
            continue
        y0, y1 = max(0, ys.min() * 2 - 4), min(rgb.shape[0], ys.max() * 2 + 6)
        x0, x1 = max(0, xs.min() * 2 - 4), min(rgb.shape[1], xs.max() * 2 + 6)
        mask = np.zeros(rgb.shape[:2], bool)
        grown = np.repeat(np.repeat(labels == label, 2, 0), 2, 1)[:rgb.shape[0], :rgb.shape[1]]
        mask[y0:y1, x0:x1] = grown[y0:y1, x0:x1]
        a = alpha[y0:y1, x0:x1] * mask[y0:y1, x0:x1]
        out.append(np.concatenate([rgb[y0:y1, x0:x1] * a[..., None], a[..., None]], -1).astype(np.float32))
    return out


def main():
    p = argparse.ArgumentParser()
    p.add_argument('name')
    p.add_argument('sheet')
    p.add_argument('index', type=int, nargs='?', default=0)
    p.add_argument('--size', type=int, default=256)
    p.add_argument('--tone', type=float, default=1.0)
    p.add_argument('--saturation', type=float, default=1.0)
    p.add_argument('--list', action='store_true')
    a = p.parse_args()
    shapes = leaves_of(a.sheet)
    if a.list:
        for i, s in enumerate(shapes):
            al = s[..., 3:4]
            mean = (s[..., :3].sum(axis=(0, 1)) / max(1e-4, al.sum())).round(2)
            print(i, s.shape[:2], mean)
        return
    shape = shapes[a.index]
    alpha = shape[..., 3:4]
    rgb = shape[..., :3] / np.maximum(alpha, 1e-4)
    grey = rgb.mean(axis=2, keepdims=True)
    rgb = np.clip((grey + (rgb - grey) * a.saturation) * a.tone, 0, 1)
    solid = alpha[..., 0] > 0.5
    fill, weight = np.where(solid[..., None], rgb, 0.0), solid.astype(np.float32)
    for _ in range(16):
        acc, wacc = np.zeros_like(fill), np.zeros_like(weight)
        for dy, dx in ((0, 1), (0, -1), (1, 0), (-1, 0)):
            acc += np.roll(np.roll(fill, dy, 0), dx, 1)
            wacc += np.roll(np.roll(weight, dy, 0), dx, 1)
        grow = (weight == 0) & (wacc > 0)
        fill[grow] = acc[grow] / wacc[grow][:, None]
        weight[grow] = 1.0
    rgb = np.where(solid[..., None], rgb, fill)
    h, w = alpha.shape[:2]
    side = max(h, w)
    canvas = np.zeros((side, side, 4), np.float32)
    y0, x0 = (side - h) // 2, (side - w) // 2
    canvas[y0:y0 + h, x0:x0 + w] = np.concatenate([rgb, alpha], -1)
    buf = oiio.ImageBuf(oiio.ImageSpec(side, side, 4, oiio.FLOAT))
    buf.set_pixels(oiio.ROI(0, side, 0, side, 0, 1, 0, 4), canvas)
    small = oiio.ImageBufAlgo.resize(buf, roi=oiio.ROI(0, a.size, 0, a.size, 0, 1, 0, 4)).get_pixels(oiio.FLOAT)
    folder = os.path.join(ROOT, 'base', 'assets', 'textures', a.name)
    os.makedirs(folder, exist_ok=True)
    path = os.path.join(folder, 'image.png')
    out = oiio.ImageOutput.create(path)
    out.open(path, oiio.ImageSpec(a.size, a.size, 4, oiio.UINT8))
    out.write_image(np.clip(small * 255 + 0.5, 0, 255).astype(np.uint8))
    out.close()
    with open(os.path.join(folder, 'asset.json'), 'w') as f:
        json.dump({
            'id': 'asset.texture.' + a.name, 'name': a.name.replace('-', ' '), 'kind': 'texture',
            'tags': ['sprite', 'imagegen'],
            'resources': [{'role': 'image', 'index': 1, 'format': 'png'}],
            'license': 'Original ImageGen (gpt-image-2.5) cut-out for Under the Canopy, cut by tools/terrain/build_sprite.py.',
        }, f, indent=2, ensure_ascii=False)
        f.write('\n')
    print('built', a.name)


if __name__ == '__main__':
    main()
