"""Builds a ground detail set (D133, `canopy_render::details`) from sheets painted flat-lit
from straight above on a transparent background: cuts the sheets' shapes apart, packs them
into one atlas, and derives what the picture does not hold: a height (a slab's bevelled
rim and cracks), the normal map of that height, and the soft shade where a piece meets
the ground.

    /Applications/Blender.app/Contents/Resources/5.2/python/bin/python3.13 \
        tools/terrain/build_details.py tools/terrain/forest_floor_details.json --sheets <folder>

Writes `base/assets/textures/<texture>/{albedo.png,height.png,asset.json}` and
`base/landscape/details/<id>.json`. `--list` prints each sheet's shapes in reading order
(what a piece's `pick` counts) instead; `--preview <png>` also writes the atlas over grey.

The manifest: `id`, `name`, `bases` (true for a set of bases' decals under hall spots, D167), `texture`, `size` (atlas side, pixels), `cells`, `sheets`
(`{file: {join, bands?, grid?}}`: shapes closer than `join` of the sheet's width are one
piece; `bands` cut a sheet into rows with their own `join`; a `grid` `[columns, rows]` makes
one piece of all the shapes in each of its squares: loose groups), `groups` (`{name: {kind, …}}`, kind
`slab`, `thin`, `flat` or `wave` (a flat patch whose painted light is its height: sand
ripples), with the look's corrections: `tone`, `tint`, `saturation`, `contrast`, `opacity`,
`soften`; `flatten` takes the painted light and shade out of a slab's edges, which the sun
gives it in the game; `plain` evens the painted colour out; `form` makes a slab's painted
facets its height; `feather` fades a stain out over that part of its longer side; `sink`
`[degrees, part]` lets the ground drift over that part of the piece from that side; `match`
`{to, value?, saturation?}` sets the piece's mean colour to a ground texture's (`to`: the
texture's asset name under `assets/terrain/`) or an sRGB colour, times `value`, its
saturation scaled, keeping the piece's own variation: so stones sit in the sand) and
`pieces` in drawing order
(`{name, group, sheet, pick, span, long: [min, max], level?, turn?, with?}`; `long` is the
visible longer side in metres, `level` turns a long piece's axis level, `turn` counts
quarter turns, `with` overrides the group's corrections)."""
import argparse
import json
import math
import os

import numpy as np
import OpenImageIO as oiio

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
# The coverage a piece's square keeps outside the piece, so the cook keeps the colour bled
# there (`COVER_FLOOR` in details.wgsl lies above it).
FLOOR = 1.0 / 255.0


def read(path):
    """A sheet as straight sRGB colour and coverage."""
    px = oiio.ImageBuf(path).get_pixels(oiio.FLOAT)
    assert px.shape[2] == 4, path + ': no transparency'
    a = np.clip(px[..., 3], 0.0, 1.0)
    # OpenImageIO hands PNG colour associated (premultiplied).
    rgb = np.where(a[..., None] > 1e-4, px[..., :3] / np.maximum(a, 1e-4)[..., None], 0.0)
    return np.clip(rgb, 0.0, 1.0).astype(np.float32), a.astype(np.float32)


def box(x, r, axis):
    if r < 1:
        return x
    pad = [(0, 0)] * x.ndim
    pad[axis] = (r + 1, r)
    c = np.cumsum(np.pad(x, pad), axis=axis, dtype=np.float64)
    n = x.shape[axis]
    hi = np.take(c, np.arange(2 * r + 1, 2 * r + 1 + n), axis=axis)
    lo = np.take(c, np.arange(0, n), axis=axis)
    return ((hi - lo) / (2 * r + 1)).astype(np.float32)


def blur(x, r):
    """A smooth blur reaching about `r` pixels (two box passes each way)."""
    r = int(round(r / 2))
    for _ in range(2):
        x = box(box(x, r, 0), r, 1)
    return x


def to_linear(c):
    return np.where(c <= 0.04045, c / 12.92, ((c + 0.055) / 1.055) ** 2.4)


def to_srgb(c):
    c = np.clip(c, 0.0, 1.0)
    return np.where(c <= 0.0031308, c * 12.92, 1.055 * c ** (1 / 2.4) - 0.055)


def shapes(alpha, join, bands, grid=None):
    """The sheet's separate shapes as masks' boxes, in reading order: [(labels == i, box)].
    Shapes within `join` of the sheet's width of each other are one; with a `grid` of
    columns and rows, the shapes whose middles lie in one of its squares are one."""
    h, w = alpha.shape
    step = max(1, w // 384)
    sh, sw = h // step, w // step
    small = alpha[:sh * step, :sw * step].reshape(sh, step, sw, step).max((1, 3)) > 0.08
    bands = bands or [{'to': 1.0, 'join': join}]
    labels = np.zeros((sh, sw), np.int32)
    found = []
    top = 0.0
    for band in bands:
        y0, y1 = int(top * sh), int(band['to'] * sh)
        top = band['to']
        part = small[y0:y1]
        grown = part.copy()
        reach = int(round(band.get('join', join) * sw))
        # A square reach is plenty for telling shapes apart.
        for _ in range(reach):
            p = np.pad(grown, 1)
            grown = p[1:-1, 1:-1] | p[:-2, 1:-1] | p[2:, 1:-1] | p[1:-1, :-2] | p[1:-1, 2:]
        seen = np.zeros_like(grown)
        row = []
        for sy, sx in zip(*np.nonzero(grown)):
            if seen[sy, sx]:
                continue
            stack, cells = [(sy, sx)], []
            seen[sy, sx] = True
            while stack:
                y, x = stack.pop()
                cells.append((y, x))
                for ny, nx in ((y - 1, x), (y + 1, x), (y, x - 1), (y, x + 1)):
                    if 0 <= ny < grown.shape[0] and 0 <= nx < sw and grown[ny, nx] and not seen[ny, nx]:
                        seen[ny, nx] = True
                        stack.append((ny, nx))
            ys, xs = np.array(cells).T
            inside = part[ys, xs]
            # Specks are dropped; a loose group's pebbles are small.
            if inside.sum() < (0.00008 if grid else 0.0004) * sh * sw:
                continue
            index = len(found) + len(row) + 1
            labels[y0:y1][ys, xs] = index
            ys, xs = ys[inside], xs[inside]
            row.append((index, (xs.min(), ys.min() + y0, xs.max() + 1, ys.max() + 1 + y0)))
        # Reading order within the band: rows by their middles, then left to right.
        row.sort(key=lambda s: (s[1][1] + s[1][3]) / 2)
        lines, line = [], []
        for s in row:
            mid = (s[1][1] + s[1][3]) / 2
            if line and mid > line_mid + 0.5 * line_height:
                lines.append(line)
                line = []
            if not line:
                line_mid, line_height = mid, s[1][3] - s[1][1]
            line.append(s)
        lines.append(line)
        for line in lines:
            found += sorted(line, key=lambda s: s[1][0])
    if grid:
        cols, rows = grid
        squares, renamed = {}, np.zeros(len(found) + 1, np.int32)
        for index, (x0, y0, x1, y1) in found:
            square = (min(rows - 1, (y0 + y1) * rows // (2 * sh)) * cols
                      + min(cols - 1, (x0 + x1) * cols // (2 * sw)))
            renamed[index] = square + 1
            b = squares.get(square, (sw, sh, 0, 0))
            squares[square] = (min(b[0], x0), min(b[1], y0), max(b[2], x1), max(b[3], y1))
        labels = renamed[labels]
        found = [(square + 1, b) for square, b in sorted(squares.items())]
    out = []
    for index, (x0, y0, x1, y1) in found:
        pad = 3
        x0, y0 = max(0, x0 - pad) * step, max(0, y0 - pad) * step
        x1, y1 = min(w, (x1 + pad) * step), min(h, (y1 + pad) * step)
        # The labels cover whole steps only: a shape reaching the sheet's last few pixels
        # keeps its full box.
        mask = np.zeros((h, w), bool)
        grown = np.repeat(np.repeat(labels == index, step, 0), step, 1)[:h, :w]
        mask[:grown.shape[0], :grown.shape[1]] = grown
        out.append((mask[y0:y1, x0:x1], (x0, y0, x1, y1)))
    return out


def level(img):
    """The picture turned so the shape's long axis runs left to right (premultiplied RGBA)."""
    a = img[..., 3]
    ys, xs = np.nonzero(a > 0.1)
    w = a[ys, xs]
    cx, cy = np.average(xs, weights=w), np.average(ys, weights=w)
    cov = np.cov(np.stack([xs - cx, ys - cy]), aweights=w)
    values, vectors = np.linalg.eigh(cov)
    vx, vy = vectors[:, 1]
    angle = math.atan2(vy, vx)
    c, s = math.cos(angle), math.sin(angle)
    h, wd = a.shape
    nw = int(abs(wd * c) + abs(h * s)) + 2
    nh = int(abs(wd * s) + abs(h * c)) + 2
    oy, ox = np.mgrid[0:nh, 0:nw].astype(np.float32)
    x, y = ox - nw / 2, oy - nh / 2
    sx, sy = c * x - s * y + cx, s * x + c * y + cy
    x0, y0 = np.floor(sx).astype(int), np.floor(sy).astype(int)
    fx, fy = (sx - x0)[..., None], (sy - y0)[..., None]

    def at(yy, xx):
        ok = (yy >= 0) & (yy < h) & (xx >= 0) & (xx < wd)
        return np.where(ok[..., None], img[np.clip(yy, 0, h - 1), np.clip(xx, 0, wd - 1)], 0.0)

    out = (at(y0, x0) * (1 - fx) + at(y0, x0 + 1) * fx) * (1 - fy) \
        + (at(y0 + 1, x0) * (1 - fx) + at(y0 + 1, x0 + 1) * fx) * fy
    ys, xs = np.nonzero(out[..., 3] > 0.02)
    return out[ys.min():ys.max() + 1, xs.min():xs.max() + 1].astype(np.float32)


def resize(img, w, h):
    buf = oiio.ImageBuf(oiio.ImageSpec(img.shape[1], img.shape[0], img.shape[2], oiio.FLOAT))
    buf.set_pixels(oiio.ROI(0, img.shape[1], 0, img.shape[0], 0, 1, 0, img.shape[2]), np.ascontiguousarray(img))
    out = oiio.ImageBufAlgo.resize(buf, roi=oiio.ROI(0, w, 0, h, 0, 1, 0, img.shape[2]))
    return out.get_pixels(oiio.FLOAT)


def write(path, pixels):
    spec = oiio.ImageSpec(pixels.shape[1], pixels.shape[0], pixels.shape[2], oiio.UINT8)
    # As written: colour is not divided by coverage on the way out.
    spec.attribute('oiio:UnassociatedAlpha', 1)
    out = oiio.ImageOutput.create(path)
    out.open(path, spec)
    out.write_image(np.clip(pixels * 255.0 + 0.5, 0, 255).astype(np.uint8))
    out.close()


def bleed(colour, a):
    """`colour` with the nearest colours carried, ever wider, into where `a` is nothing."""
    filled = a > 0.02
    colour = np.where(filled[..., None], colour, 0.0)
    for r in (2, 4, 8, 16, 32, 64, 128):
        if filled.all():
            break
        weight = blur(np.where(filled, a, 0.0), r)
        spread = np.stack([blur(colour[..., c] * np.where(filled, a, 0.0), r) for c in range(3)], -1)
        take = ~filled & (weight > 1e-4)
        colour[take] = (spread / np.maximum(weight, 1e-4)[..., None])[take]
        filled |= take
    return colour


def flatten(rgb, a, lum, reach):
    """A slab's colour without the light and shade painted along its edges (a dark side
    face, a lit lip): there the top's colour is carried outwards instead."""
    solid = a > 0.5
    if solid.sum() < 16:
        return rgb
    near = solid & (blur(solid.astype(np.float32), reach) < 0.97)
    top = np.percentile(lum[solid], 65)
    off = near & ((lum < top * 0.88) | (lum > top * 1.1))
    # Painted cracks are thin and stay; a side face is wide.
    off = blur((blur(off.astype(np.float32), 3) > 0.55).astype(np.float32), 4) > 0.12
    off &= solid | (a > 0.02)
    if not off.any() or off.sum() > 0.8 * solid.sum():
        return rgb
    keep = np.where(off, 0.0, a)
    return np.where(off[..., None], bleed(rgb, keep), rgb)


_MEANS = {}


def mean_colour(to):
    """The linear mean colour of a ground texture (by asset name) or of an sRGB triple."""
    if isinstance(to, list):
        return to_linear(np.array(to, np.float32) / 255.0)
    if to not in _MEANS:
        px = oiio.ImageBuf(os.path.join(ROOT, 'base', 'assets', 'terrain', to, 'albedo.png')).get_pixels(oiio.FLOAT)[..., :3]
        _MEANS[to] = to_linear(px).reshape(-1, 3).mean(0)
    return _MEANS[to]


def piece(rgba, group, width, height):
    """One piece in its square of `width` × `height` pixels: straight linear colour,
    coverage, and height (0–1)."""
    margin = max(6, int(round(group.get('margin', 0.07) * min(width, height))))
    h, w = rgba.shape[:2]
    s = min((width - 2 * margin) / w, (height - 2 * margin) / h)
    nw, nh = max(1, int(w * s)), max(1, int(h * s))
    small = resize(rgba, nw, nh)
    full = np.zeros((height, width, 4), np.float32)
    x0, y0 = (width - nw) // 2, (height - nh) // 2
    full[y0:y0 + nh, x0:x0 + nw] = small
    a = np.clip(full[..., 3], 0.0, 1.0)
    rgb = np.clip(np.where(a[..., None] > 1e-3, full[..., :3] / np.maximum(a, 1e-3)[..., None], 0.0), 0, 1)
    long_px = max(nw, nh)
    kind = group['kind']

    lum = rgb @ np.array([0.299, 0.587, 0.114], np.float32)
    if group.get('flatten', 0.0) > 0.0:
        rgb = flatten(rgb, a, lum, max(4.0, group['flatten'] * long_px))
        lum = rgb @ np.array([0.299, 0.587, 0.114], np.float32)
    painted = lum
    plain = group.get('plain', 0.0)
    if plain > 0.0:
        # The painted light goes (the sun gives it); the broad colour stays.
        wide = max(6.0, 0.12 * long_px)
        cover = np.maximum(blur(a, wide), 1e-3)
        even = np.stack([blur(rgb[..., c] * a, wide) for c in range(3)], -1) / cover[..., None]
        rgb = np.clip(rgb + (even - rgb) * plain, 0.0, 1.0)
    # The ground drifted over one side: the piece's cover and height fall away there.
    buried = np.ones_like(a)
    if group.get('sink'):
        turn, part = group['sink']
        ys, xs = np.nonzero(a > 0.5)
        along = np.cos(np.radians(turn)), np.sin(np.radians(turn))
        gy, gx = np.mgrid[0:height, 0:width].astype(np.float32)
        t = gx * along[0] + gy * along[1]
        lo, hi = (xs * along[0] + ys * along[1]).min(), (xs * along[0] + ys * along[1]).max()
        t = (t - lo) / max(hi - lo, 1.0)
        # A ragged line, from the painting's own broad light.
        t = t + (blur(lum, 0.06 * long_px) - blur(lum, 0.25 * long_px)) * 1.5
        buried = np.clip((t - part * 0.55) / max(part * 0.9, 1e-3), 0.0, 1.0)
        buried = buried * buried * (3.0 - 2.0 * buried)
        a = a * np.clip((t - part * 0.35) / max(part * 0.5, 1e-3), 0.0, 1.0)
    # The look's corrections, in light.
    lin = to_linear(rgb)
    grey = (lin @ np.array([0.2126, 0.7152, 0.0722], np.float32))[..., None]
    lin = grey + (lin - grey) * group.get('saturation', 1.0)
    lin = lin * group.get('tone', 1.0) * np.array(group.get('tint', [1, 1, 1]), np.float32)
    contrast = group.get('contrast', 1.0)
    if contrast != 1.0:
        mean = (lin * a[..., None]).sum((0, 1)) / max(a.sum(), 1e-3)
        lin = mean + (lin - mean) * contrast
    if group.get('match'):
        match = group['match']
        target = mean_colour(match['to']).astype(np.float32)
        grey_t = float(target @ np.array([0.2126, 0.7152, 0.0722], np.float32))
        target = (grey_t + (target - grey_t) * match.get('saturation', 1.0)) * match.get('value', 1.0)
        weight = np.clip(a, 0.0, 1.0)[..., None]
        mean = (lin * weight).sum((0, 1)) / max(float(weight.sum()), 1e-3)
        lin = lin * (target / np.maximum(mean, 1e-4))
    lin = np.clip(lin, 0.0, 1.0)
    if group.get('feather', 0.0) > 0.0:
        # A stain fades out: its colour reaches past its edge, its cover falls off softly.
        lin = bleed(lin, a)
        soft = blur((a > 0.3).astype(np.float32), group['feather'] * long_px)
        soft = np.clip((soft - 0.25) / 0.6, 0.0, 1.0)
        a = soft * soft * (3.0 - 2.0 * soft) * (0.75 + 0.25 * blur(a, 3))
    a = np.clip(a * group.get('opacity', 1.0), 0.0, 1.0) ** group.get('soften', 1.0)
    # Nothing reaches the square's edge: a soft piece never shows its square.
    gy, gx = np.mgrid[0:height, 0:width].astype(np.float32)
    edge = np.minimum(np.minimum(gx, width - 1 - gx), np.minimum(gy, height - 1 - gy))
    window = np.clip(edge / max(2.0, 0.08 * min(width, height)), 0.0, 1.0)
    a = a * window * window * (3.0 - 2.0 * window)

    height_map = np.zeros_like(a)
    if kind in ('slab', 'thin'):
        rim = max(2.0, group.get('rim', 0.05) * long_px)
        inside = blur((a > 0.5).astype(np.float32), rim)
        bevel = np.clip((inside - 0.5) * 2.0, 0.0, 1.0)
        bevel = bevel * bevel * (3.0 - 2.0 * bevel)
        height_map = bevel
        if kind == 'slab':
            # Painted crack lines sink; the top keeps a little of the painting's grain.
            fine, wide = blur(lum, 2), blur(lum, max(6.0, 0.03 * long_px))
            crack = np.clip((wide - fine - 0.025) / 0.07, 0.0, 1.0) * (bevel > 0.85)
            grain = np.clip((fine - wide) * 1.5, -0.08, 0.08)
            form = group.get('form', 0.0)
            if form > 0.0:
                # Painted facets as height: lighter is higher.
                broad = blur(painted, 0.04 * long_px) - blur(painted, 0.3 * long_px)
                grain = grain + np.clip(broad * form, -0.3, 0.3)
            height_map = np.clip(bevel * (1.0 - group.get('cracks', 0.4) * crack) + grain * bevel, 0.0, 1.0)
        height_map = blur(height_map * buried, 2) * (a > 0.02)
    elif kind == 'wave':
        fine, wide = blur(painted, max(2.0, 0.008 * long_px)), blur(painted, 0.08 * long_px)
        crest = np.clip(0.5 + (fine - wide) * group.get('form', 6.0), 0.0, 1.0)
        height_map = blur(crest, 2) * np.clip(a * 1.5, 0.0, 1.0)

    # The shade where the piece meets the ground: black under and beside it.
    shade = group.get('shade', 0.0)
    if shade > 0.0:
        halo = np.clip(blur(a, max(3.0, group.get('shadeReach', 0.05) * long_px)) * 2.0, 0.0, 1.0) * shade * buried
        cover = a + (1.0 - a) * halo
        lin = lin * (a / np.maximum(cover, 1e-4))[..., None]
        a = cover

    # Colour past the edge: the nearest colours, ever wider, so no dark fringe is sampled.
    colour = bleed(lin, a)
    return np.clip(colour, 0.0, 1.0), np.maximum(a, FLOOR), height_map


def pack(pieces, cells):
    """Each piece's first square: tallest first, the first free place in reading order."""
    used = np.zeros((cells, cells), bool)
    order = sorted(range(len(pieces)), key=lambda i: (-pieces[i]['span'][1], -pieces[i]['span'][0], i))
    for i in order:
        w, h = pieces[i]['span']
        spot = next(((x, y) for y in range(cells - h + 1) for x in range(cells - w + 1)
                     if not used[y:y + h, x:x + w].any()), None)
        assert spot, 'the atlas is full at ' + pieces[i]['name']
        used[spot[1]:spot[1] + h, spot[0]:spot[0] + w] = True
        pieces[i]['cell'] = list(spot)
    return int(used.sum())


def main():
    p = argparse.ArgumentParser()
    p.add_argument('manifest')
    p.add_argument('--sheets', required=True)
    p.add_argument('--list', action='store_true')
    p.add_argument('--preview')
    a = p.parse_args()
    with open(a.manifest) as f:
        m = json.load(f)
    cut = {}
    for name, how in m['sheets'].items():
        rgb, alpha = read(os.path.join(a.sheets, name))
        cut[name] = (rgb, alpha, shapes(alpha, how.get('join', 0.004), how.get('bands'), how.get('grid')))
        if a.list:
            for i, (_, (x0, y0, x1, y1)) in enumerate(cut[name][2]):
                print(f'{name} {i}: {x1 - x0}x{y1 - y0} at {x0},{y0}')
    if a.list:
        return

    size, cells = m['size'], m['cells']
    cell = size // cells
    used = pack(m['pieces'], cells)
    albedo = np.zeros((size, size, 4), np.float32)
    relief = np.zeros((size, size, 3), np.float32)
    relief[..., :2] = 0.5
    out = []
    for entry in m['pieces']:
        group = {**m['groups'][entry['group']], **entry.get('with', {})}
        rgb, alpha, found = cut[entry['sheet']]
        mask, (x0, y0, x1, y1) = found[entry['pick']]
        cover = alpha[y0:y1, x0:x1] * mask
        rgba = np.concatenate([rgb[y0:y1, x0:x1] * cover[..., None], cover[..., None]], -1)
        if entry.get('level'):
            rgba = level(rgba)
        if entry.get('turn'):
            rgba = np.ascontiguousarray(np.rot90(rgba, entry['turn']))
        w, h = entry['span'][0] * cell, entry['span'][1] * cell
        colour, cover, height_map = piece(rgba, group, w, h)
        # Visible: the cover over 0.3, or over half its most for a faint stain.
        ys, xs = np.nonzero(cover > min(0.3, 0.5 * float(cover.max())))
        long_px = max(xs.max() - xs.min() + 1, ys.max() - ys.min() + 1)
        # A piece's width in the set is its square's; what is asked for is the visible side.
        widths = [round(v * w / long_px, 2) for v in entry['long']]
        rise = round(entry.get('relief', group.get('relief', 0.0)) * long_px / w, 4)
        # The normal of the height as it will stand: metres up for each metre across.
        gy, gx = np.gradient(height_map)
        lean = rise * w * group.get('normal', 1.0)
        n = np.stack([-gx * lean, -gy * lean, np.ones_like(gx)], -1)
        n /= np.linalg.norm(n, axis=-1, keepdims=True)
        cx, cy = entry['cell'][0] * cell, entry['cell'][1] * cell
        albedo[cy:cy + h, cx:cx + w, :3] = to_srgb(colour)
        albedo[cy:cy + h, cx:cx + w, 3] = cover
        relief[cy:cy + h, cx:cx + w, 0] = n[..., 0] * 0.5 + 0.5
        relief[cy:cy + h, cx:cx + w, 1] = n[..., 1] * 0.5 + 0.5
        relief[cy:cy + h, cx:cx + w, 2] = height_map
        made = {'name': entry['name'], 'group': entry['group'], 'cell': entry['cell']}
        if entry['span'] != [1, 1]:
            made['span'] = entry['span']
        made['size'] = widths
        if rise > 0:
            made['relief'] = rise
        out.append(made)

    folder = os.path.join(ROOT, 'base', 'assets', 'textures', m['texture'])
    os.makedirs(folder, exist_ok=True)
    write(os.path.join(folder, 'albedo.png'), albedo)
    write(os.path.join(folder, 'height.png'), relief)
    with open(os.path.join(folder, 'asset.json'), 'w') as f:
        json.dump({
            'id': 'asset.texture.' + m['texture'], 'name': m['texture'].replace('-', ' '), 'kind': 'texture',
            'tags': ['details', 'imagegen'],
            'resources': [{'role': 'albedo', 'index': 1, 'format': 'png'},
                          {'role': 'height', 'index': 1, 'format': 'png'}],
            'license': 'Original ImageGen (gpt-image-2.5) cut-outs for Under the Canopy, packed by tools/terrain/build_details.py.',
        }, f, indent=2, ensure_ascii=False)
        f.write('\n')
    entry = 'asset.texture.' + m['texture']
    # In the base package's file format (the editor's: two-space pretty JSON).
    with open(os.path.join(ROOT, 'base', 'landscape', 'details', m['id'] + '.json'), 'w') as f:
        made = {'name': m['name']}
        # A set of bases' decals (D167): the editor gives new bases its first piece.
        if m.get('bases'):
            made['bases'] = True
        made.update({'albedo': entry + '/albedo.png', 'relief': entry + '/height.png',
                     'cells': cells, 'pieces': out})
        json.dump(made, f, indent=2, ensure_ascii=False)
        f.write('\n')
    if a.preview:
        shown = to_srgb(to_linear(albedo[..., :3]) * np.clip((albedo[..., 3:] - 0.0098) / 0.99, 0, 1)
                        + 0.021 * (1 - np.clip((albedo[..., 3:] - 0.0098) / 0.99, 0, 1)))
        write(a.preview, np.concatenate([shown, relief], 1))
    print('built', m['id'], len(out), 'pieces,', used, 'of', cells * cells, 'squares')


if __name__ == '__main__':
    main()
