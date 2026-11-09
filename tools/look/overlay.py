"""Lays a render against a reference picture so a view can be matched to it: camera
framing, shapes, colour and light. Writes one sheet:

    render            | reference          | 50/50 blend
    difference (heat) | reference outlines | render outlines
                        over the render      over the reference

and prints colour and brightness per region (a 3 × 3 grid) for both, with the difference,
so a look can be steered by numbers as well as by eye.

Runs on Blender's bundled Python (numpy and OpenImageIO):

    PY="$(ls /Applications/Blender.app/Contents/Resources/*/python/bin/python3* | head -1)"
    "$PY" tools/look/overlay.py --ref <reference image> --render <render png> --out <sheet png>

or renders the view first (from the repository root, the release build and the cook ready):

    "$PY" tools/look/overlay.py --ref <reference> --out <sheet> \\
        --shot "--map canyon-bench --camera 116,124,0.515,0 --pitch 76 --fov 22 --hour 16.5"

The render is scaled and centre-cropped to the reference's aspect, so only the camera's
framing decides what lines up."""
import argparse, os, shlex, subprocess, sys, tempfile
import numpy as np
import OpenImageIO as oiio

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))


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


def resize(img, w, h):
    buf = oiio.ImageBuf(oiio.ImageSpec(img.shape[1], img.shape[0], 3, oiio.FLOAT))
    buf.set_pixels(oiio.ROI(), img)
    out = oiio.ImageBufAlgo.resize(buf, roi=oiio.ROI(0, w, 0, h, 0, 1, 0, 3))
    return out.get_pixels(oiio.FLOAT)[:, :, :3]


def fit(img, w, h):
    """Scales `img` to cover w × h and crops the middle."""
    ih, iw = img.shape[:2]
    s = max(w / iw, h / ih)
    sw, sh = max(w, round(iw * s)), max(h, round(ih * s))
    big = resize(img, sw, sh)
    x0, y0 = (sw - w) // 2, (sh - h) // 2
    return big[y0:y0 + h, x0:x0 + w]


def luma(img):
    return img @ np.array([0.2126, 0.7152, 0.0722], dtype=np.float32)


def edges(img):
    """Sobel magnitude of the luminance, normalised, slightly blurred."""
    l = luma(img)
    gx = np.zeros_like(l)
    gy = np.zeros_like(l)
    gx[1:-1, 1:-1] = (l[:-2, 2:] + 2 * l[1:-1, 2:] + l[2:, 2:]) - (l[:-2, :-2] + 2 * l[1:-1, :-2] + l[2:, :-2])
    gy[1:-1, 1:-1] = (l[2:, :-2] + 2 * l[2:, 1:-1] + l[2:, 2:]) - (l[:-2, :-2] + 2 * l[:-2, 1:-1] + l[:-2, 2:])
    m = np.hypot(gx, gy)
    m = m / max(1e-6, np.percentile(m, 99))
    return np.clip(m, 0, 1)


def over(base, mask, colour, strength=0.9):
    m = (mask * strength)[:, :, None]
    return base * (1 - m) + np.array(colour, dtype=np.float32) * m


def heat(diff):
    """Difference as a heat map: black → red → yellow → white."""
    d = np.clip(diff * 3.0, 0, 1)
    return np.stack([np.clip(d * 3, 0, 1), np.clip(d * 3 - 1, 0, 1), np.clip(d * 3 - 2, 0, 1)], axis=-1)


def regions(img, n=3):
    h, w = img.shape[:2]
    out = []
    for r in range(n):
        row = []
        for c in range(n):
            cell = img[r * h // n:(r + 1) * h // n, c * w // n:(c + 1) * w // n]
            row.append(cell.reshape(-1, 3).mean(axis=0))
        out.append(row)
    return out


def hexa(rgb):
    return "#%02x%02x%02x" % tuple(int(np.clip(v, 0, 1) * 255 + 0.5) for v in rgb)


def main():
    p = argparse.ArgumentParser()
    p.add_argument("--ref", required=True)
    p.add_argument("--render")
    p.add_argument("--shot", help="canopy shot arguments to render the view first")
    p.add_argument("--out", required=True)
    p.add_argument("--width", type=int, default=900, help="width of each panel")
    a = p.parse_args()

    ref = read(a.ref)
    render_path = a.render
    if a.shot:
        render_path = os.path.join(tempfile.mkdtemp(), "render.png")
        h = round(a.width * ref.shape[0] / ref.shape[1]) * 2
        cmd = [os.path.join(ROOT, "target/release/canopy"), "shot", "--data", ROOT,
               *shlex.split(a.shot), "--size", f"{a.width * 2}x{h}", "--out", render_path]
        if subprocess.run(cmd).returncode != 0:
            sys.exit("the shot failed")
    if not render_path:
        sys.exit("give --render or --shot")
    w = a.width
    h = round(w * ref.shape[0] / ref.shape[1])
    ref = fit(ref, w, h)
    ren = fit(read(render_path), w, h)

    blend = 0.5 * ref + 0.5 * ren
    diff = np.abs(luma(ref) - luma(ren))
    ref_edges = edges(ref)
    ren_edges = edges(ren)
    panels = [
        ren, ref, blend,
        heat(diff),
        over(ren * 0.75, ref_edges, (0.2, 1.0, 1.0)),
        over(ref * 0.75, ren_edges, (1.0, 0.3, 1.0)),
    ]
    gap = 4
    sheet = np.full((2 * h + gap, 3 * w + 2 * gap, 3), 0.09, dtype=np.float32)
    for k, panel in enumerate(panels):
        r, c = divmod(k, 3)
        sheet[r * (h + gap):r * (h + gap) + h, c * (w + gap):c * (w + gap) + w] = np.clip(panel, 0, 1)

    out = oiio.ImageOutput.create(a.out)
    out.open(a.out, oiio.ImageSpec(sheet.shape[1], sheet.shape[0], 3, oiio.UINT8))
    out.write_image((sheet * 255 + 0.5).astype(np.uint8))
    out.close()

    print(f"sheet: {a.out}")
    print(f"mean   render {hexa(ren.reshape(-1, 3).mean(0))}  reference {hexa(ref.reshape(-1, 3).mean(0))}"
          f"  luminance diff {float(diff.mean()):.3f}")
    rr, fr = regions(ren), regions(ref)
    print("regions (render / reference, rows top to bottom):")
    for r in range(3):
        print("  " + "   ".join(f"{hexa(rr[r][c])}/{hexa(fr[r][c])}" for c in range(3)))
    print(f"outline agreement {float((np.minimum(ref_edges, ren_edges)).sum() / max(1e-6, ref_edges.sum())):.2f}"
          " (share of the reference's outlines the render also has)")


if __name__ == "__main__":
    main()
