"""One stone for a set of pieces: the shared palette and the full-detail bake used by the import
paths for static rock (tools/props/import_tripo.py, the cliff kit's build). Runs in Blender.

- `palette_image` regrades a base colour to a palette shared by a set, so masses and kit pieces
  come out as the same stone: {"mean", "dark", "light"} display colours, "contrast", "strength",
  "top" (gain on what faces up), and with a detail bake "cracks" (0-1) and "rims" (a gain).
- `bake_detail` bakes a full-detail model onto its reduced copy: the relief as a tangent normal
  map, and per texel the crevices and convex broken rims the palette colours.
- `texel_up` gives per texel how far the surface faces up.
- A palette's "moss" keeps the moss and clover the texture painted (its green, saturated
  texels) in a colour of its own instead of turning it to stone: {"color", "dark", "light"}
  display colours, "hue" ([from, to] degrees), "saturation" (the least that counts),
  "amount" (the share of it kept, the faintest dropped first), "up" (how much of it a
  sideways face keeps) and "contrast" (`moss_over`).
- A palette's "strata" lays fine bedding over the piece (`strata_field`): beds a little lighter
  or darker in the colour and in shallow relief in the normal map, so a rock's strata are
  banding on its big forms and never geometry."""
import math
import zlib

import bpy
import numpy as np

import materials


def to_linear(c):
    return np.where(c <= 0.04045, c / 12.92, ((np.maximum(c, 0.0) + 0.055) / 1.055) ** 2.4)


def to_display(c):
    return np.where(c <= 0.0031308, c * 12.92, 1.055 * np.maximum(c, 1e-8) ** (1 / 2.4) - 0.055)


def hex_linear(text):
    return to_linear(np.array([int(text[i:i + 2], 16) / 255 for i in (1, 3, 5)], np.float32))


LUMA = np.array([0.2126, 0.7152, 0.0722], np.float32)


def texel_up(obj, w, h):
    """Per texel of the mesh's UV layout: how far the surface there faces up (the normal's
    Z, 0 where no triangle covers it), and the covered texels."""
    me = obj.data
    me.calc_loop_triangles()
    uv = np.array([d.uv[:] for d in me.uv_layers.active.data], np.float32) * np.array([w, h], np.float32) - 0.5
    nz = np.array([v.normal.z for v in me.vertices], np.float32)
    up = np.zeros((h, w), np.float32)
    cover = np.zeros((h, w), bool)
    for t in me.loop_triangles:
        a, b, c = (uv[i] for i in t.loops)
        x0, x1 = int(max(math.floor(min(a[0], b[0], c[0])), 0)), int(min(math.ceil(max(a[0], b[0], c[0])), w - 1))
        y0, y1 = int(max(math.floor(min(a[1], b[1], c[1])), 0)), int(min(math.ceil(max(a[1], b[1], c[1])), h - 1))
        den = (b[1] - c[1]) * (a[0] - c[0]) + (c[0] - b[0]) * (a[1] - c[1])
        if x1 < x0 or y1 < y0 or abs(den) < 1e-9:
            continue
        xs, ys = np.meshgrid(np.arange(x0, x1 + 1, dtype=np.float32), np.arange(y0, y1 + 1, dtype=np.float32))
        u = ((b[1] - c[1]) * (xs - c[0]) + (c[0] - b[0]) * (ys - c[1])) / den
        v = ((c[1] - a[1]) * (xs - c[0]) + (a[0] - c[0]) * (ys - c[1])) / den
        inside = (u >= -0.02) & (v >= -0.02) & (u + v <= 1.02)
        n = nz[t.vertices[0]] * u + nz[t.vertices[1]] * v + nz[t.vertices[2]] * (1 - u - v)
        up[y0:y1 + 1, x0:x1 + 1][inside] = n[inside]
        cover[y0:y1 + 1, x0:x1 + 1] |= inside
    # Spread over the seams' padding, so filtering at an island's edge finds the same value.
    spread, known = up.copy(), cover.copy()
    for _ in range(6):
        for axis, step in ((0, 1), (0, -1), (1, 1), (1, -1)):
            near, near_known = np.roll(spread, step, axis), np.roll(known, step, axis)
            take = ~known & near_known
            spread[take], known[take] = near[take], True
    return spread, cover


def _spread(values, known, rounds=6):
    """Fills the seams' padding from the covered texels beside it."""
    values, known = values.copy(), known.copy()
    for _ in range(rounds):
        for axis, step in ((0, 1), (0, -1), (1, 1), (1, -1)):
            near, near_known = np.roll(values, step, axis), np.roll(known, step, axis)
            take = ~known & near_known
            values[take], known[take] = near[take], True
    return values


def texel_surface(obj, w, h):
    """Per texel of the mesh's UV layout: the surface's position, its shading normal and its
    tangent and bitangent (the directions U and V run in on the surface), in the object's own
    space, and the covered texels."""
    me = obj.data
    me.calc_loop_triangles()
    uv = np.array([d.uv[:] for d in me.uv_layers.active.data], np.float32) * np.array([w, h], np.float32) - 0.5
    co = np.array([v.co[:] for v in me.vertices], np.float32)
    corner = np.array([n.vector[:] for n in me.corner_normals], np.float32)
    out = np.zeros((h, w, 12), np.float32)
    cover = np.zeros((h, w), bool)
    for t in me.loop_triangles:
        a, b, c = (uv[i] for i in t.loops)
        pa, pb, pc = (co[i] for i in t.vertices)
        na, nb, nc = (corner[i] for i in t.loops)
        x0, x1 = int(max(math.floor(min(a[0], b[0], c[0])), 0)), int(min(math.ceil(max(a[0], b[0], c[0])), w - 1))
        y0, y1 = int(max(math.floor(min(a[1], b[1], c[1])), 0)), int(min(math.ceil(max(a[1], b[1], c[1])), h - 1))
        den = (b[1] - c[1]) * (a[0] - c[0]) + (c[0] - b[0]) * (a[1] - c[1])
        du1, dv1, du2, dv2 = b[0] - a[0], b[1] - a[1], c[0] - a[0], c[1] - a[1]
        det = du1 * dv2 - du2 * dv1
        if x1 < x0 or y1 < y0 or abs(den) < 1e-9 or abs(det) < 1e-9:
            continue
        tangent = ((pb - pa) * dv2 - (pc - pa) * dv1) / det
        bitangent = ((pc - pa) * du1 - (pb - pa) * du2) / det
        xs, ys = np.meshgrid(np.arange(x0, x1 + 1, dtype=np.float32), np.arange(y0, y1 + 1, dtype=np.float32))
        u = ((b[1] - c[1]) * (xs - c[0]) + (c[0] - b[0]) * (ys - c[1])) / den
        v = ((c[1] - a[1]) * (xs - c[0]) + (a[0] - c[0]) * (ys - c[1])) / den
        inside = (u >= -0.02) & (v >= -0.02) & (u + v <= 1.02)
        u, v = u[:, :, None], v[:, :, None]
        part = out[y0:y1 + 1, x0:x1 + 1]
        part[inside, 0:3] = (u * pa + v * pb + (1 - u - v) * pc)[inside]
        part[inside, 3:6] = (u * na + v * nb + (1 - u - v) * nc)[inside]
        part[inside, 6:9] = tangent
        part[inside, 9:12] = bitangent
        cover[y0:y1 + 1, x0:x1 + 1] |= inside
    out = _spread(out, cover)
    return out[:, :, 0:3], out[:, :, 3:6], out[:, :, 6:9], out[:, :, 9:12], cover


_STRATA = {}


def strata_field(obj, w, h, strata, seed=0):
    """A stone's bedding over a piece, per texel of its UV layout: `tone`, what the beds add to
    the log of the colour's value, and `slope`, how their relief rises along the texture's U
    and V on the surface (metres per metre).

    The beds lie `spacing` ([least, most] metres) apart on planes tilted `tilt` degrees and
    bent by `wave` metres, so they never run ruler-straight. Each is a little lighter or
    darker (`value`, a share) and stands a little proud of or behind its neighbours (`relief`,
    metres), with a dark groove in two joints of three and finer laminae inside. They fade in and
    out over the piece (`broken`, 0-1) and on what faces straight up."""
    key = (obj.name, w, h)
    if key in _STRATA:
        return _STRATA[key]
    rng = np.random.RandomState(seed & 0x7fffffff)
    pos, normal, tangent, bitangent, cover = texel_surface(obj, w, h)
    if not cover.any():
        cover[:] = True
    normal = normal / np.maximum(np.linalg.norm(normal, axis=2, keepdims=True), 1e-6)
    area = sum(p.area for p in obj.data.polygons)
    texel = math.sqrt(area / max(int(cover.sum()), 1))
    least, most = strata.get('spacing', [0.15, 0.4])
    edge = max(0.03, 1.5 * texel)

    # The bed coordinate: height across the tilted bedding, bent by a few long waves.
    tilt, turn = math.radians(strata.get('tilt', 4.0)), rng.uniform(0, 2 * math.pi)
    axis = np.array([math.sin(tilt) * math.cos(turn), math.sin(tilt) * math.sin(turn), math.cos(tilt)], np.float32)
    s = pos @ axis
    grad = np.broadcast_to(axis, pos.shape).copy()
    wave = strata.get('wave', 0.08)
    for amount, lo, hi in ((wave, 2.5, 6.0), (wave, 2.5, 6.0), (wave * 0.6, 1.2, 2.5), (wave * 0.25, 0.5, 1.0)):
        k = rng.normal(size=3)
        k[2] *= 0.35
        k = (k / np.linalg.norm(k) * 2 * math.pi / rng.uniform(lo, hi)).astype(np.float32)
        phase = pos @ k + rng.uniform(0, 2 * math.pi)
        s = s + amount * np.sin(phase)
        grad += (amount * np.cos(phase))[:, :, None] * k

    # Where the beds show: patches a few metres across, and little on what faces straight up.
    show = np.zeros(s.shape, np.float32)
    for _ in range(3):
        k = rng.normal(size=3)
        k = (k / np.linalg.norm(k) * 2 * math.pi / rng.uniform(3.0, 7.0)).astype(np.float32)
        show += np.sin(pos @ k + rng.uniform(0, 2 * math.pi))
    show = np.clip(0.5 + show / 2.2, 0.0, 1.0)
    show = 1.0 - strata.get('broken', 0.6) * show * show * (3 - 2 * show)
    show = show * (1.0 - 0.75 * np.clip((normal[:, :, 2] - 0.9) / 0.08, 0.0, 1.0))

    # One profile across the beds, every 2 mm: each bed's tone and height, grooves in the joints.
    low, high = float(s[cover].min()) - 0.5, float(s[cover].max()) + 0.5
    step = 0.002
    grid = np.arange(low, high, step, dtype=np.float32)
    tone, height = np.zeros_like(grid), np.zeros_like(grid)
    at, grooves = low, []
    while at < high:
        to = at + rng.uniform(least, most)
        inside = (grid >= at) & (grid < to)
        tone[inside] = rng.uniform(0.45, 1.0) * rng.choice((-1.0, 1.0))
        height[inside] = rng.uniform(0.0, 1.0)
        if rng.uniform() < 0.65:
            grooves.append(to)
        fine = at
        while fine < to:
            end = fine + rng.uniform(0.05, 0.1)
            tone[(grid >= fine) & (grid < min(end, to))] += rng.uniform(-0.4, 0.4)
            fine = end
        at = to
    for g in grooves:
        dent = np.exp(-((grid - g) / (edge * 0.8)) ** 2)
        tone -= 1.6 * dent
        height -= dent
    reach = int(math.ceil(edge * 2 / step))
    kernel = np.exp(-(np.arange(-reach, reach + 1) * step / (edge * 0.6)) ** 2)
    kernel /= kernel.sum()
    tone = np.convolve(tone, kernel, mode='same') * strata.get('value', 0.065)
    height = np.convolve(height, kernel, mode='same') * strata.get('relief', 0.02)
    rise = np.gradient(height, step)

    tone_at = np.interp(s, grid, tone).astype(np.float32) * show
    surface = grad * (np.interp(s, grid, rise).astype(np.float32) * show)[:, :, None]
    surface = surface - normal * np.sum(surface * normal, axis=2, keepdims=True)
    t = tangent - normal * np.sum(tangent * normal, axis=2, keepdims=True)
    t = t / np.maximum(np.linalg.norm(t, axis=2, keepdims=True), 1e-6)
    b = np.cross(normal, t)
    b = b * np.where(np.sum(b * bitangent, axis=2, keepdims=True) < 0, -1.0, 1.0)
    slope = np.stack([np.sum(surface * t, axis=2), np.sum(surface * b, axis=2)], axis=2)
    _STRATA[key] = (tone_at, slope)
    return _STRATA[key]


def strata_relief(obj, strata, seed=0):
    """Adds the beds' relief to the piece's tangent normal map (the one `bake_detail` made)."""
    node = materials._trace(materials._bsdf(obj.data.materials[0]).inputs['Normal'])[0]
    if node is None or node.image is None:
        return
    img = node.image
    w, h = img.size
    slope = strata_field(obj, w, h, strata, seed)[1]
    px = np.array(img.pixels[:], dtype=np.float32).reshape(h, w, 4)
    n = px[:, :, :3] * 2.0 - 1.0
    n[:, :, 0:2] -= slope * np.maximum(n[:, :, 2:3], 0.2)
    n /= np.maximum(np.linalg.norm(n, axis=2, keepdims=True), 1e-6)
    px[:, :, :3] = n * 0.5 + 0.5
    img.pixels[:] = px.ravel()


def name_seed(name):
    """A piece's own seed from its name, the same on every run."""
    return zlib.crc32(name.encode())


def bake_detail(obj, high, px, detail):
    """Bakes the full-detail model `high` onto the reduced `obj`: its relief into a tangent
    normal map (wired in place of Tripo's, which `high` still carries into the bake), and
    returns per texel its crevices (1 open, towards 0 in cracks and concave creases) and its
    rims (1 on its sharpest convex edges, 0 elsewhere)."""
    detail = detail if isinstance(detail, dict) else {}
    materials._cycles(int(detail.get('samples', 24)))
    scene, layer = bpy.context.scene, bpy.context.view_layer
    size = float(max(obj.dimensions))
    reach = detail.get('reach', 0.02) * size
    mat = obj.data.materials[0]
    nt = mat.node_tree
    bsdf = materials._bsdf(mat)
    base = materials._trace(bsdf.inputs['Base Color'])[0]
    node = nt.nodes.new('ShaderNodeTexImage')
    if base is not None and base.inputs['Vector'].links:
        nt.links.new(base.inputs['Vector'].links[0].from_socket, node.inputs['Vector'])
    nt.nodes.active = node
    bpy.ops.object.select_all(action='DESELECT')
    high.select_set(True)
    obj.select_set(True)
    layer.objects.active = obj
    margin = max(4, px // 64)

    crevice = bpy.data.images.new('detail-crevice', px, px, alpha=False, float_buffer=True)
    crevice.colorspace_settings.name = 'Non-Color'
    node.image = crevice
    scene.world.light_settings.distance = detail.get('crevice', 0.025) * size
    bpy.ops.object.bake(type='AO', use_selected_to_active=True, cage_extrusion=reach, max_ray_distance=reach * 2,
                        margin=margin, margin_type='EXTEND', target='IMAGE_TEXTURES')
    open_ = np.clip(np.array(crevice.pixels[:], dtype=np.float32).reshape(px, px, 4)[:, :, 0], 0.0, 1.0)

    # Edges: Cycles' pointiness of the full-detail surface (0.5 flat, above it convex).
    edge = bpy.data.materials.new('detail-edges')
    edge.use_nodes = True
    edge.node_tree.nodes.clear()
    geometry, emit, out = (edge.node_tree.nodes.new(t) for t in ('ShaderNodeNewGeometry', 'ShaderNodeEmission', 'ShaderNodeOutputMaterial'))
    edge.node_tree.links.new(geometry.outputs['Pointiness'], emit.inputs['Color'])
    edge.node_tree.links.new(emit.outputs['Emission'], out.inputs['Surface'])
    own = list(high.data.materials)
    for i in range(len(own)):
        high.data.materials[i] = edge
    bpy.ops.object.bake(type='EMIT', use_selected_to_active=True, cage_extrusion=reach, max_ray_distance=reach * 2,
                        margin=margin, margin_type='EXTEND', target='IMAGE_TEXTURES')
    for i, m in enumerate(own):
        high.data.materials[i] = m
    bpy.data.materials.remove(edge)
    point = np.array(crevice.pixels[:], dtype=np.float32).reshape(px, px, 4)[:, :, 0] - 0.5
    bpy.data.images.remove(crevice)
    lo, hi = np.percentile(point, [1.5, 98.5])
    rims = np.clip(point / max(hi, 1e-5), 0.0, 1.0)
    open_ = open_ * (1.0 - 0.6 * np.clip(point / min(lo, -1e-5), 0.0, 1.0))

    normal = bpy.data.images.new('detail-normal', px, px, alpha=False)
    normal.colorspace_settings.name = 'Non-Color'
    node.image = normal
    bpy.ops.object.bake(type='NORMAL', normal_space='TANGENT', use_selected_to_active=True, cage_extrusion=reach,
                        max_ray_distance=reach * 2, margin=margin, margin_type='EXTEND', target='IMAGE_TEXTURES')
    old = [l.from_node for l in bsdf.inputs['Normal'].links]
    for link in list(bsdf.inputs['Normal'].links):
        nt.links.remove(link)
    bump = nt.nodes.new('ShaderNodeNormalMap')
    nt.links.new(node.outputs['Color'], bump.inputs['Color'])
    nt.links.new(bump.outputs['Normal'], bsdf.inputs['Normal'])
    for n in old:
        feeds = [l.from_node for i in n.inputs for l in i.links]
        nt.nodes.remove(n)
        for f in feeds:
            if f.type == 'TEX_IMAGE' and not any(o.links for o in f.outputs):
                nt.nodes.remove(f)
    bpy.data.objects.remove(high, do_unlink=True)
    return open_, rims


def palette_image(obj, img, palette, detail=None, seed=0):
    """Regrades a base colour to the set's shared palette (see the module's notes). `seed`
    places the palette's strata, so every piece has its own beds."""
    w, h = img.size
    px = np.array(img.pixels[:], dtype=np.float32).reshape(h, w, 4)
    rgb = to_linear(px[:, :, :3])
    up, cover = texel_up(obj, w, h)
    if not cover.any():
        cover[:] = True
    mean = hex_linear(palette['mean'])
    mean_luma = float(mean @ LUMA)
    own = rgb * (mean / rgb[cover].mean(axis=0))
    luma = rgb @ LUMA
    rel = np.log(np.maximum(luma / luma[cover].mean(), 1e-4)) * palette.get('contrast', 1.0)
    top = np.clip((up - 0.55) / 0.35, 0.0, 1.0)
    top = top * top * (3 - 2 * top)
    rel = rel + top * math.log(palette.get('top', 1.0))
    if detail is not None:
        ys, xs = (np.arange(h) * detail[0].shape[0] // h), (np.arange(w) * detail[0].shape[1] // w)
        crevice, rims = (d[ys][:, xs] for d in detail)
        rel = rel + np.log(np.maximum(1.0 - palette.get('cracks', 0.0) * (1.0 - crevice), 0.05))
        rel = rel + rims * math.log(palette.get('rims', 1.0))
    if palette.get('strata'):
        rel = rel + strata_field(obj, w, h, palette['strata'], seed)[0]
    lo, hi = np.percentile(rel[cover], [3, 97])
    lean = np.where(rel < 0, -np.clip(rel / min(lo, -1e-4), 0.0, 1.0), np.clip(rel / max(hi, 1e-4), 0.0, 1.0))
    hue = [c / float(c @ LUMA) for c in (hex_linear(palette.get('dark', palette['mean'])), mean,
                                         hex_linear(palette.get('light', palette['mean'])))]
    darker, lighter = np.clip(-lean, 0.0, 1.0)[:, :, None], np.clip(lean, 0.0, 1.0)[:, :, None]
    chroma = hue[1] * (1 - darker - lighter) + hue[0] * darker + hue[2] * lighter
    graded = chroma * (mean_luma * np.exp(rel))[:, :, None]
    share = palette.get('strength', 1.0)
    out = own * (1 - share) * np.exp(top * math.log(palette.get('top', 1.0)))[:, :, None] + graded * share
    out *= mean / out[cover].mean(axis=0)
    if palette.get('moss'):
        out = moss_over(out, px[:, :, :3], cover, up, palette['moss'], seed)
    px[:, :, :3] = np.clip(to_display(out), 0.0, 1.0)
    img.pixels[:] = px.ravel()


def moss_mask(display, cover, up, moss, seed=0):
    """Where the texture painted moss or clover (green, saturated texels of the source colour),
    as a weight 0-1: only what is clearly green (`saturation`, the hue band `hue` in degrees),
    thinned by `amount` (0-1: a share of the green kept, the faintest first) and kept to what
    faces up and the gaps (`up`, 0-1: how much a texel facing sideways keeps)."""
    r, g, b = display[..., 0], display[..., 1], display[..., 2]
    hi, lo = np.maximum(np.maximum(r, g), b), np.minimum(np.minimum(r, g), b)
    sat = (hi - lo) / np.maximum(hi, 1e-4)
    d = np.maximum(hi - lo, 1e-4)
    hue = np.where(hi == r, ((g - b) / d) % 6, np.where(hi == g, (b - r) / d + 2, (r - g) / d + 4)) * 60
    h0, h1 = moss.get('hue', [55, 165])
    green = np.clip((hue - (h0 - 12)) / 12, 0, 1) * np.clip(((h1 + 12) - hue) / 12, 0, 1)
    s0 = moss.get('saturation', 0.22)
    weight = green * np.clip((sat - s0) / 0.15, 0, 1)
    facing = np.clip((up + 0.2) / 0.8, 0, 1)
    weight *= moss.get('up', 0.5) + (1 - moss.get('up', 0.5)) * facing
    amount = moss.get('amount', 1.0)
    if amount < 1.0 and (weight[cover] > 0.05).any():
        # Keep the strongest share of the moss: a threshold at that quantile, eased over 0.2.
        cut = float(np.quantile(weight[cover & (weight > 0.05)], 1.0 - amount))
        weight = np.clip((weight - cut) / 0.2, 0, 1) * (weight > 0.05)
    return weight * cover


def moss_over(out, display, cover, up, moss, seed=0):
    """Lays the moss (`moss_mask`) back over a regraded stone in the moss's own colour (`color`,
    `dark`, `light`: display colours, the texture's own light and dark kept round `color` by
    `contrast`), so a mossy stone keeps its moss, darker and quieter than Tripo paints it."""
    weight = moss_mask(display, cover, up, moss, seed)
    if not (weight > 0.01).any():
        return out
    lin = to_linear(display)
    luma = lin @ LUMA
    sel = weight > 0.5
    ref = float(np.median(luma[sel])) if sel.any() else float(luma[cover].mean())
    rel = np.log(np.maximum(luma / max(ref, 1e-4), 1e-3)) * moss.get('contrast', 0.8)
    rel = np.clip(rel, -1.2, 0.8)
    colour = hex_linear(moss['color'])
    dark, light = (hex_linear(moss.get(k, moss['color'])) for k in ('dark', 'light'))
    lean = np.clip(rel / 0.6, -1, 1)[..., None]
    chroma = np.where(lean < 0, colour + (dark / max(float(dark @ LUMA), 1e-4) * float(colour @ LUMA) - colour) * -lean,
                      colour + (light / max(float(light @ LUMA), 1e-4) * float(colour @ LUMA) - colour) * lean)
    graded = chroma * np.exp(rel)[..., None]
    w = weight[..., None]
    return out * (1 - w) + graded * w
