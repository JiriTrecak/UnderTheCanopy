"""Measures named patches of a render against the same kind of patch in a reference picture:
lit sand against lit sand, rock in shade against rock in shade, whatever the two frame. The
patches are hand-picked boxes per picture, chosen by what they show, so the two pictures need
not line up (a layout still changing, a different camera).

    PY="$(ls /Applications/Blender.app/Contents/Resources/*/python/bin/python3* | head -1)"
    "$PY" tools/look/patches.py tools/look/charred-patches.json --view a \\
        --refs <folder of the references> --render <render png> [--sheet <png>]

The patch file names, per view, the reference's file (looked up in `--refs`; references stay
outside the repository), the patches and the pairs whose ratio matters (shade against lit):

    {"a": {"reference": "target-a.webp",
           "patches": {"lit sand": {"ref": [x0, y0, x1, y1], "render": [x0, y0, x1, y1]}},
           "pairs": [["shaded sand", "lit sand"]]}}

Boxes are fractions of each picture (x0, y0, x1, y1). A patch without a `render` box (or
without a `ref` box) is printed for the one picture only.

Per patch it prints both colours (sRGB), their hue (degrees), saturation and value (percent),
the render's value as a share of the reference's, the differences in hue and saturation and
the CIELAB ΔE. Per pair it prints the first patch's brightness as a share of the second's, in
display values (what the eye compares) and in linear light (what the light rig sets), for
both pictures. `--sheet` writes both pictures with the boxes drawn and numbered, to check
what each box covers."""
import argparse, colorsys, json, os, sys
import numpy as np
import OpenImageIO as oiio


def read(path):
    buf = oiio.ImageBuf(path)
    if buf.has_error:
        sys.exit(f"cannot read {path}: {buf.geterror()}")
    px = buf.get_pixels(oiio.FLOAT)
    if px.ndim == 2:
        px = px[:, :, None]
    if px.shape[2] == 1:
        px = np.repeat(px, 3, axis=2)
    return np.ascontiguousarray(px[:, :, :3], dtype=np.float32)


def linear(c):
    c = np.asarray(c, dtype=np.float64)
    return np.where(c <= 0.04045, c / 12.92, ((c + 0.055) / 1.055) ** 2.4)


def lab(rgb):
    m = np.array([[0.4124564, 0.3575761, 0.1804375],
                  [0.2126729, 0.7151522, 0.0721750],
                  [0.0193339, 0.1191920, 0.9503041]])
    xyz = m @ linear(rgb) / np.array([0.95047, 1.0, 1.08883])
    f = np.where(xyz > 0.008856, np.cbrt(xyz), 7.787 * xyz + 16 / 116)
    return np.array([116 * f[1] - 16, 500 * (f[0] - f[1]), 200 * (f[1] - f[2])])


def luminance(rgb):
    return float(linear(rgb) @ np.array([0.2126, 0.7152, 0.0722]))


def patch(img, box):
    """The patch's colour: the mean of its pixels (sRGB values, as the eye averages them)."""
    h, w = img.shape[:2]
    x0, y0, x1, y1 = box
    cell = img[int(y0 * h):max(int(y1 * h), int(y0 * h) + 1), int(x0 * w):max(int(x1 * w), int(x0 * w) + 1)]
    return cell.reshape(-1, 3).mean(axis=0).astype(np.float64)


def hexa(rgb):
    return "#%02x%02x%02x" % tuple(int(np.clip(v, 0, 1) * 255 + 0.5) for v in rgb)


def hsv(rgb):
    h, s, v = colorsys.rgb_to_hsv(*[float(np.clip(c, 0, 1)) for c in rgb])
    return h * 360, s * 100, v * 100


def describe(rgb):
    if rgb is None:
        return f"{'':7} {'':>4} {'':>3} {'':>3}"
    h, s, v = hsv(rgb)
    return f"{hexa(rgb)} {h:4.0f} {s:3.0f} {v:3.0f}"


# Digits as 3 × 5 bitmaps (rows top to bottom): Blender's OpenImageIO draws no text.
GLYPHS = {
    "0": ["111", "101", "101", "101", "111"], "1": ["010", "110", "010", "010", "111"],
    "2": ["111", "001", "111", "100", "111"], "3": ["111", "001", "111", "001", "111"],
    "4": ["101", "101", "111", "001", "001"], "5": ["111", "100", "111", "001", "111"],
    "6": ["111", "100", "111", "101", "111"], "7": ["111", "001", "010", "010", "010"],
    "8": ["111", "101", "111", "101", "111"], "9": ["111", "101", "111", "001", "111"],
}


def number(img, x, y, text, scale=3):
    """Writes `text` (digits) at x, y: white on a black plate."""
    w = (len(text) * 4 + 1) * scale
    img[y:y + 7 * scale, x:x + w] = 0.0
    for k, ch in enumerate(text):
        for r, row in enumerate(GLYPHS[ch]):
            for c, bit in enumerate(row):
                if bit == "1":
                    x0, y0 = x + (k * 4 + 1 + c) * scale, y + (1 + r) * scale
                    img[y0:y0 + scale, x0:x0 + scale] = 1.0


def sheet(path, pictures, width=900):
    """The pictures side by side, their boxes drawn and numbered."""
    panels = []
    for img, boxes in pictures:
        h = round(width * img.shape[0] / img.shape[1])
        buf = oiio.ImageBuf(oiio.ImageSpec(img.shape[1], img.shape[0], 3, oiio.FLOAT))
        buf.set_pixels(oiio.ROI(), img)
        buf = oiio.ImageBufAlgo.resize(buf, roi=oiio.ROI(0, width, 0, h, 0, 1, 0, 3))
        px = np.clip(buf.get_pixels(oiio.FLOAT)[:, :, :3], 0, 1).copy()
        for k, box in boxes:
            if box is None:
                continue
            x0, y0, x1, y1 = int(box[0] * width), int(box[1] * h), int(box[2] * width), int(box[3] * h)
            x1, y1 = min(max(x1, x0 + 2), width), min(max(y1, y0 + 2), h)
            for (a0, b0, a1, b1), v in (((x0 - 1, y0 - 1, x1 + 1, y1 + 1), 0.0), ((x0, y0, x1, y1), 1.0)):
                a0, b0, a1, b1 = max(a0, 0), max(b0, 0), min(a1, width), min(b1, h)
                px[b0:b1, a0] = v
                px[b0:b1, a1 - 1] = v
                px[b0, a0:a1] = v
                px[b1 - 1, a0:a1] = v
            number(px, min(x1 + 2, width - 30), min(max(y0, 0), h - 22), str(k))
        panels.append(px)
    gap = 4
    height = max(p.shape[0] for p in panels)
    out = np.full((height, len(panels) * width + (len(panels) - 1) * gap, 3), 0.09, dtype=np.float32)
    for k, p in enumerate(panels):
        out[:p.shape[0], k * (width + gap):k * (width + gap) + width] = p
    file = oiio.ImageOutput.create(path)
    file.open(path, oiio.ImageSpec(out.shape[1], out.shape[0], 3, oiio.UINT8))
    file.write_image((out * 255 + 0.5).astype(np.uint8))
    file.close()


def main():
    p = argparse.ArgumentParser()
    p.add_argument("patches")
    p.add_argument("--view", required=True)
    p.add_argument("--refs", required=True, help="the folder holding the reference pictures")
    p.add_argument("--render")
    p.add_argument("--sheet")
    a = p.parse_args()

    with open(a.patches) as f:
        view = json.load(f)[a.view]
    ref = read(os.path.join(a.refs, view["reference"]))
    ren = read(a.render) if a.render else None
    names = list(view["patches"])
    colours = {}
    for name in names:
        boxes = view["patches"][name]
        colours[name] = (
            patch(ref, boxes["ref"]) if "ref" in boxes else None,
            patch(ren, boxes["render"]) if ren is not None and "render" in boxes else None,
        )

    print(f"view {a.view}: {view['reference']}" + (f" against {a.render}" if a.render else ""))
    print(f"{'':2} {'patch':24} {'ref':7} {'hue':>4} {'sat':>3} {'val':>3}   "
          f"{'render':7} {'hue':>4} {'sat':>3} {'val':>3}   {'value':>6} {'hue':>5} {'sat':>5} {'dE':>5}")
    worst = []
    for k, name in enumerate(names, 1):
        r, o = colours[name]
        line = f"{k:2} {name:24} {describe(r)}   {describe(o)}"
        if r is not None and o is not None:
            (rh, rs, rv), (oh, os_, ov) = hsv(r), hsv(o)
            dh = (oh - rh + 180) % 360 - 180
            de = float(np.linalg.norm(lab(o) - lab(r)))
            worst.append(de)
            line += f"   {ov / max(rv, 1e-3) * 100:5.0f}% {dh:+5.0f} {os_ - rs:+5.0f} {de:5.1f}"
        print(line)
    if worst:
        print(f"mean dE {np.mean(worst):.1f}, worst {np.max(worst):.1f}")
    pairs = view.get("pairs", [])
    if pairs:
        print("pairs (the first as a share of the second: display value, then linear luminance):")
    for dark, light in pairs:
        cells = []
        for which in (0, 1):
            d, l = colours[dark][which], colours[light][which]
            if d is None or l is None:
                cells.append("")
                continue
            cells.append(f"{hsv(d)[2] / max(hsv(l)[2], 1e-3) * 100:3.0f}% {luminance(d) / max(luminance(l), 1e-6) * 100:3.0f}%")
        print(f"   {dark + ' / ' + light:44} reference {cells[0]:10}  render {cells[1]}")

    if a.sheet:
        pictures = [(ref, [(k, view["patches"][n].get("ref")) for k, n in enumerate(names, 1)])]
        if ren is not None:
            pictures.append((ren, [(k, view["patches"][n].get("render")) for k, n in enumerate(names, 1)]))
        sheet(a.sheet, pictures)
        print(f"sheet: {a.sheet}")


if __name__ == "__main__":
    main()
