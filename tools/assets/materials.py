"""Tripo's PBR maps made ours (D119), in Blender: every Tripo import path calls it.

Tripo Studio offers only a PBR on/off switch, and its maps don't follow our material ranges
(skill canopy-assets, Materials): metalness on things that aren't metal (a 9 m acorn 0.42,
fieldstones 0.16), roughness anywhere from glossy to chalky, and no occlusion map. So each
imported Tripo material gets one ORM image (glTF's occlusion in R, roughness in G, metalness
in B, one texture for both glTF slots):
- **metalness** is 0 everywhere but where the piece declares metal, and there it is
  `metalness` (default 1: metal is metal in PBR);
- **roughness** is remapped per class (matte, glossy, metal) to a target mean and range,
  keeping Tripo's own variation: `out = mean + (r − r̄)·k`, `k = min(1, range / (p98 − p2))`,
  clipped to the range (`r̄` and the percentiles over the texels the model uses);
- **occlusion** is baked in Cycles on the finished model, when the script exports it, at
  `scale` of the texture's size, rays out to `distance` × the model's largest dimension.

Used by:
- `import_glb(path, spec)` in place of `bpy.ops.import_scene.gltf`: imports, fixes metalness and
  roughness while Tripo's segment names are still there, and marks the occlusion as pending;
- `bake_occlusion()` before the export (`tools/buildings/kit.py`'s `export`,
  `tools/props/import_tripo.py`): bakes every pending occlusion into its ORM's red channel.
`tools/buildings/kit.py` re-exports both (`kit.import_tripo`); the unit and building scripts and
`tools/props/import_tripo.py` call them. A material that already has an occlusion map (an
asset of ours re-imported) is left alone, and so is everything a script makes itself.

The declaration (`spec`; a props item's or unit spec's `"materials"`, a building script's
arguments), every field optional:

    {"metal": "none" | "all" | "auto" | [names] | {rule},     default "none"
     "metalness": 1.0,
     "glossy": "none" | "all" | [names] | {rule},             default "none"
     "roughness": {"mean": 0.72, "range": [0.55, 0.95]} | "keep",    matte
     "glossyRoughness": {"mean": 0.42, "range": [0.3, 0.6]},
     "metalRoughness": {"mean": 0.45, "range": [0.3, 0.7]},
     "occlusion": {"distance": 0.06, "strength": 1.0, "samples": 64, "scale": 0.5} | false}

- names are Tripo segment (object) names (`tripo_part_3`) or material names: their faces' texels;
- a rule is a dict of tests that all hold: `parts` (names, as above), `hue` ([from, to] degrees
  of the base colour, wrapping past 360), `saturation`, `value` ([low, high], 0–1),
  `tripoMetal` (Tripo's metalness at least this), `tripoRoughness` (Tripo's roughness at most
  this: where Tripo saw a glossy surface);
- `"auto"` metal is Tripo's metalness ≥ 0.6 where the albedo looks like metal: steel (saturation
  under 0.22, value 0.3–0.85) or brass, gold and copper (hue 18–58°, saturation 0.25–0.9,
  value over 0.3). Black chitin and grey stone look like steel to it, so pieces with those and
  metal both name their metal instead.
Mask edges are cleaned of speckle (a 5-texel majority) and the glossy class never overlaps metal.
In our light a metal texel with a dark base colour renders black, so metalness fades out below a
base-colour value of 0.35 (0 at 0.15) inside every metal mask.

Run alone (measuring, or fixing an existing GLB into a copy):

    Blender -b -P tools/assets/materials.py -- measure <a.glb> [<b.glb> ...]
    Blender -b -P tools/assets/materials.py -- fix <in.glb> <out.glb> ['<declaration json>']"""
import json, os, sys, tempfile

import bpy
import numpy as np

DEFAULT = {
    'metal': 'none',
    'metalness': 1.0,
    'glossy': 'none',
    'roughness': {'mean': 0.72, 'range': [0.55, 0.95]},
    'glossyRoughness': {'mean': 0.42, 'range': [0.3, 0.6]},
    'metalRoughness': {'mean': 0.45, 'range': [0.3, 0.7]},
    'occlusion': {'distance': 0.06, 'strength': 1.0, 'samples': 64, 'scale': 0.5},
}
AUTO_METAL = {'tripoMetal': 0.6, 'metallic': True}
PENDING = 'canopyOcclusion'  # custom property on an ORM image whose occlusion is still to bake
GLTF_OUTPUT = 'glTF Material Output'


def declaration(spec=None):
    out = json.loads(json.dumps(DEFAULT))
    for k, v in (spec or {}).items():
        if k not in out:
            raise ValueError('unknown material declaration field %r' % k)
        if isinstance(out[k], dict) and isinstance(v, dict):
            out[k].update(v)
        else:
            out[k] = v
    return out


# --- Images ----------------------------------------------------------------------------

def read(img):
    w, h = img.size
    px = np.empty(w * h * 4, np.float32)
    img.pixels.foreach_get(px)
    return px.reshape(h, w, 4)


def write(img, px):
    img.pixels.foreach_set(np.ascontiguousarray(px, np.float32).ravel())
    img.update()


def store(img, px, jpeg):
    """Writes `px` into `img` and packs it; when `jpeg`, `img` is replaced everywhere by a
    packed JPEG of it (the exporters embed those bytes; a baked PNG ORM is three times the
    size). Returns the image that holds the pixels."""
    write(img, px)
    if not jpeg:
        img.pack()
        return img
    name, props = img.name, dict(img.items())
    folder = tempfile.mkdtemp()
    path = os.path.join(folder, ''.join(c if c.isalnum() or c in '-_' else '_' for c in name) + '.jpg')
    img.filepath_raw = path
    img.file_format = 'JPEG'
    img.save(filepath=path, quality=92)
    out = bpy.data.images.load(path)
    out.colorspace_settings.name = 'Non-Color'
    out.pack()
    os.remove(path)
    os.rmdir(folder)
    img.user_remap(out)
    bpy.data.images.remove(img)
    out.name = name
    for k, v in props.items():
        out[k] = v
    return out


def resample(px, w, h):
    """Nearest texel of `px` (rows bottom up, as Blender stores them) at `w` × `h`."""
    sh, sw = px.shape[:2]
    if (sw, sh) == (w, h):
        return px
    ys = np.minimum((np.arange(h) + 0.5) * sh / h, sh - 1).astype(int)
    xs = np.minimum((np.arange(w) + 0.5) * sw / w, sw - 1).astype(int)
    return px[ys[:, None], xs[None, :]]


def box_blur(a, r):
    """Mean over a (2r+1)² window, edges clamped."""
    if r <= 0:
        return a
    p = np.pad(a, r, mode='edge')
    c = np.cumsum(np.cumsum(p, axis=0), axis=1)
    c = np.pad(c, ((1, 0), (1, 0)))
    k = 2 * r + 1
    h, w = a.shape
    return (c[k:k + h, k:k + w] - c[:h, k:k + w] - c[k:k + h, :w] + c[:h, :w]) / (k * k)


def hsv(rgb):
    r, g, b = rgb[..., 0], rgb[..., 1], rgb[..., 2]
    mx, mn = rgb.max(axis=-1), rgb.min(axis=-1)
    d = mx - mn
    s = np.where(mx > 1e-6, d / np.maximum(mx, 1e-6), 0.0)
    safe = np.maximum(d, 1e-6)
    hue = np.where(mx == r, ((g - b) / safe) % 6.0, np.where(mx == g, (b - r) / safe + 2.0, (r - g) / safe + 4.0))
    return np.where(d > 1e-6, hue * 60.0, 0.0), s, mx


# --- Node graph --------------------------------------------------------------------------

def _bsdf(mat):
    if not mat or not mat.node_tree:
        return None
    return next((n for n in mat.node_tree.nodes if n.type == 'BSDF_PRINCIPLED'), None)


def _trace(socket):
    """The image node feeding `socket` through any chain (Separate Color, Math), the factor the
    chain multiplies by, and the Separate Color output it passes through."""
    factor, channel = 1.0, None
    node = socket.links[0].from_node if socket.links else None
    out_name = socket.links[0].from_socket.name if socket.links else None
    while node is not None and node.type != 'TEX_IMAGE':
        if node.type == 'SEPARATE_COLOR':
            channel = out_name
        if node.type == 'MATH' and node.operation == 'MULTIPLY':
            linked = [i for i in node.inputs[:2] if i.links]
            constant = [i for i in node.inputs[:2] if not i.links]
            factor *= constant[0].default_value if constant else 1.0
            nxt = linked[0] if linked else None
        else:
            nxt = next((i for i in node.inputs if i.links), None)
        if nxt is None:
            return None, factor, channel
        out_name = nxt.links[0].from_socket.name
        node = nxt.links[0].from_node
    return node, factor, channel


def _gltf_output(mat):
    """The material's `glTF Material Output` group node (made if missing), whose Occlusion
    input the glTF exporter writes as the occlusion texture."""
    nt = mat.node_tree
    for n in nt.nodes:
        if n.type == 'GROUP' and n.node_tree and n.node_tree.name in (GLTF_OUTPUT, 'glTF Settings'):
            return n
    group = bpy.data.node_groups.get(GLTF_OUTPUT)
    if group is None:
        group = bpy.data.node_groups.new(GLTF_OUTPUT, 'ShaderNodeTree')
        group.interface.new_socket('Occlusion', in_out='INPUT', socket_type='NodeSocketFloat')
        group.interface.new_socket('Thickness', in_out='INPUT', socket_type='NodeSocketFloat')
    node = nt.nodes.new('ShaderNodeGroup')
    node.node_tree = group
    node.name = node.label = GLTF_OUTPUT
    return node


def has_occlusion(mat):
    nt = mat.node_tree
    return any(n.type == 'GROUP' and n.node_tree and n.node_tree.name in (GLTF_OUTPUT, 'glTF Settings')
               and 'Occlusion' in n.inputs and n.inputs['Occlusion'].links for n in nt.nodes)


def _base_image(mat):
    bsdf = _bsdf(mat)
    node, _, _ = _trace(bsdf.inputs['Base Color'])
    return node.image if node is not None and node.image else None


# --- UV coverage -------------------------------------------------------------------------

def _triangles(obj, materials):
    """UVs (n, 3, 2) of `obj`'s triangles whose material is in `materials`."""
    me = obj.data
    if not me.uv_layers:
        return np.zeros((0, 3, 2), np.float32)
    me.calc_loop_triangles()
    n = len(me.loop_triangles)
    loops = np.empty(n * 3, np.int32)
    me.loop_triangles.foreach_get('loops', loops)
    mi = np.empty(n, np.int32)
    me.loop_triangles.foreach_get('material_index', mi)
    uv = np.empty(len(me.loops) * 2, np.float32)
    me.uv_layers.active.data.foreach_get('uv', uv)
    uv = uv.reshape(-1, 2)[loops].reshape(n, 3, 2)
    slots = [i for i, m in enumerate(me.materials) if m in materials]
    return uv[np.isin(mi, slots)]


def coverage(tris, w, h, grow=2):
    """Texels under the UV triangles, grown by `grow` texels (bilinear filtering reads there)."""
    mask = np.zeros((h, w), bool)
    if len(tris) == 0:
        return mask
    p = tris * np.array([w, h], np.float32)
    lo = np.floor(p.min(axis=1)).astype(int)
    hi = np.ceil(p.max(axis=1)).astype(int)
    for t, (x0, y0), (x1, y1) in zip(p, lo, hi):
        x0, y0, x1, y1 = max(x0, 0), max(y0, 0), min(x1, w), min(y1, h)
        if x1 <= x0 or y1 <= y0:
            continue
        xs, ys = np.meshgrid(np.arange(x0, x1) + 0.5, np.arange(y0, y1) + 0.5)
        (ax, ay), (bx, by), (cx, cy) = t
        area = (bx - ax) * (cy - ay) - (by - ay) * (cx - ax)
        if abs(area) < 1e-9:
            mask[y0:y1, x0:x1] |= (np.abs(xs - ax) < 1) & (np.abs(ys - ay) < 1)
            continue
        # Texel centres inside the triangle; `grow` covers its edges.
        s = np.sign(area)
        w0 = ((bx - xs) * (cy - ys) - (by - ys) * (cx - xs)) * s
        w1 = ((cx - xs) * (ay - ys) - (cy - ys) * (ax - xs)) * s
        w2 = ((ax - xs) * (by - ys) - (ay - ys) * (bx - xs)) * s
        mask[y0:y1, x0:x1] |= (w0 >= 0) & (w1 >= 0) & (w2 >= 0)
    if grow:
        mask = box_blur(mask.astype(np.float32), grow) > 0
    return mask


# --- The fix ---------------------------------------------------------------------------------

def _names_mask(names, group, objects, w, h):
    names = set(names)
    tris = [_triangles(o, group) for o in objects if o.name in names]
    tris += [_triangles(o, [m]) for o in objects for m in group if m.name in names and o.name not in names]
    tris = [t for t in tris if len(t)]
    return coverage(np.concatenate(tris), w, h) if tris else np.zeros((h, w), bool)


def _rule_mask(rule, group, objects, src_rough, src_metal, base):
    h, w = src_rough.shape
    if rule in (None, 'none', False):
        return np.zeros((h, w), bool)
    if rule in ('all', True):
        return np.ones((h, w), bool)
    if rule == 'auto':
        rule = AUTO_METAL
    if isinstance(rule, (list, tuple)):
        return _names_mask(rule, group, objects, w, h)
    mask = np.ones((h, w), bool)
    if 'parts' in rule:
        mask &= _names_mask(rule['parts'], group, objects, w, h)
    if 'tripoMetal' in rule:
        mask &= src_metal >= rule['tripoMetal']
    if 'tripoRoughness' in rule:
        mask &= src_rough <= rule['tripoRoughness']
    colour = any(k in rule for k in ('hue', 'saturation', 'value', 'metallic'))
    if colour and base is not None:
        hue, sat, val = hsv(base)
        if rule.get('metallic'):
            steel = (sat < 0.22) & (val > 0.3) & (val < 0.85)
            brass = (hue >= 18) & (hue <= 58) & (sat >= 0.25) & (sat <= 0.9) & (val > 0.3)
            mask &= steel | brass
        if 'hue' in rule:
            a, b = rule['hue']
            mask &= ((hue >= a) & (hue <= b)) if a <= b else ((hue >= a) | (hue <= b))
        if 'saturation' in rule:
            mask &= (sat >= rule['saturation'][0]) & (sat <= rule['saturation'][1])
        if 'value' in rule:
            mask &= (val >= rule['value'][0]) & (val <= rule['value'][1])
    # A 5-texel majority: no speckle of metal in stone, no pinholes in a plate.
    return box_blur(mask.astype(np.float32), 2) > 0.5


def remap(r, sel, target):
    """Roughness `r` moved to `target`'s mean and range over the texels `sel`, its variation
    kept (only narrowed when wider than the range)."""
    if target == 'keep' or not sel.any():
        return r
    v = r[sel]
    lo, hi = target['range']
    p2, p98 = np.percentile(v, [2, 98])
    k = min(1.0, (hi - lo) / max(float(p98 - p2), 1e-3))
    return np.clip(target['mean'] + (r - float(v.mean())) * k, lo, hi)


def prepare(objects, spec=None):
    """Fixes metalness and roughness of the Tripo materials on `objects` (just imported, with
    Tripo's segment names) and marks their occlusion for `bake_occlusion`. Returns the ORM
    images made."""
    decl = declaration(spec)
    meshes = [o for o in objects if o.type == 'MESH']
    mats = []
    for o in meshes:
        for m in o.data.materials:
            if m and m not in mats and _bsdf(m) is not None and not has_occlusion(m):
                mats.append(m)
    groups = {}  # source metallic-roughness image (or the material when none) -> materials
    for m in mats:
        bsdf = _bsdf(m)
        node, _, _ = _trace(bsdf.inputs['Roughness'])
        key = node.image.name if node is not None and node.image else 'material:' + m.name
        groups.setdefault(key, []).append(m)
    made = []
    for key, group in groups.items():
        mat = group[0]
        bsdf = _bsdf(mat)
        rnode, rfac, _ = _trace(bsdf.inputs['Roughness'])
        mnode, mfac, _ = _trace(bsdf.inputs['Metallic'])
        base = _base_image(mat)
        uvs = all(o.data.uv_layers for o in meshes if any(m in group for m in o.data.materials))
        if (rnode is None or not rnode.image) and (base is None or not uvs):
            # An untextured material (a script's flat colour): its values only, no map.
            metal = decl['metal'] == 'all' or (isinstance(decl['metal'], list) and mat.name in decl['metal'])
            bsdf.inputs['Metallic'].default_value = float(decl['metalness']) if metal else 0.0
            target = decl['metalRoughness'] if metal else decl['roughness']
            if target != 'keep':
                bsdf.inputs['Roughness'].default_value = target['mean']
            continue
        if rnode is not None and rnode.image:
            src = read(rnode.image)
            h, w = src.shape[:2]
            rough = src[..., 1] * rfac
            if mnode is not None and mnode.image:
                metal = resample(read(mnode.image), w, h)[..., 2] * mfac
            else:
                metal = np.full((h, w), bsdf.inputs['Metallic'].default_value, np.float32)
            name = rnode.image.name
            jpeg = rnode.image.file_format == 'JPEG'
        else:
            w, h = base.size if base is not None else (512, 512)
            rough = np.full((h, w), bsdf.inputs['Roughness'].default_value, np.float32)
            metal = np.full((h, w), bsdf.inputs['Metallic'].default_value, np.float32)
            name = mat.name
            jpeg = base is not None and base.file_format == 'JPEG'
        rgb = resample(read(base), w, h)[..., :3] if base is not None else None
        tris = [_triangles(o, group) for o in meshes]
        tris = [t for t in tris if len(t)]
        used = coverage(np.concatenate(tris), w, h) if tris else np.ones((h, w), bool)
        if not used.any():
            used[:] = True
        metal_mask = _rule_mask(decl['metal'], group, meshes, rough, metal, rgb)
        glossy_mask = _rule_mask(decl['glossy'], group, meshes, rough, metal, rgb) & ~metal_mask
        matte_mask = ~(metal_mask | glossy_mask)
        out_rough = rough.copy()
        for cls, target in ((matte_mask, decl['roughness']), (glossy_mask, decl['glossyRoughness']),
                            (metal_mask, decl['metalRoughness'])):
            out_rough = np.where(cls, remap(rough, cls & used, target), out_rough)
        orm = bpy.data.images.new(name + '-orm', w, h, alpha=False)
        orm.colorspace_settings.name = 'Non-Color'
        px = np.ones((h, w, 4), np.float32)
        px[..., 1] = out_rough
        # Metal's colour is its reflection: in our light (no sharp reflections) a metal texel
        # whose base colour is dark renders black, so dark texels in metal (grime, black paint,
        # Tripo's shadowed steel) fade to non-metal below a value of 0.35.
        bright = np.clip((hsv(rgb)[2] - 0.15) / 0.2, 0.0, 1.0) if rgb is not None else 1.0
        px[..., 2] = metal_mask * bright * float(decl['metalness'])
        orm = store(orm, px, jpeg)
        orm['canopyJpeg'] = jpeg
        if decl['occlusion']:
            orm[PENDING] = json.dumps(decl['occlusion'])
        for m in group:
            _wire(m, orm, bool(decl['occlusion']))
        made.append(orm)
        print('materials: %s  metal %.3f -> %.3f (%.1f%% metal, %.1f%% glossy), roughness %.3f -> %.3f' % (
            name, float(metal[used].mean()), float(px[..., 2][used].mean()), 100 * float(metal_mask[used].mean()),
            100 * float(glossy_mask[used].mean()), float(rough[used].mean()), float(out_rough[used].mean())))
    return made


def _wire(mat, orm, occlusion):
    """Roughness, metalness (and occlusion) straight from the ORM's channels."""
    nt = mat.node_tree
    bsdf = _bsdf(mat)
    for sock in ('Roughness', 'Metallic'):
        for link in list(bsdf.inputs[sock].links):
            nt.links.remove(link)
    for n in [n for n in nt.nodes if n.type == 'MATH' and not any(o.links for o in n.outputs)]:
        nt.nodes.remove(n)
    tex = nt.nodes.new('ShaderNodeTexImage')
    tex.image = orm
    tex.name = tex.label = 'ORM'
    base = _trace(bsdf.inputs['Base Color'])[0]
    if base is not None and base.inputs['Vector'].links:
        nt.links.new(base.inputs['Vector'].links[0].from_socket, tex.inputs['Vector'])
    sep = nt.nodes.new('ShaderNodeSeparateColor')
    nt.links.new(tex.outputs['Color'], sep.inputs['Color'])
    nt.links.new(sep.outputs['Green'], bsdf.inputs['Roughness'])
    nt.links.new(sep.outputs['Blue'], bsdf.inputs['Metallic'])
    bsdf.inputs['Roughness'].default_value = 1.0
    bsdf.inputs['Metallic'].default_value = 1.0
    if occlusion:
        nt.links.new(sep.outputs['Red'], _gltf_output(mat).inputs['Occlusion'])
    # Orphaned image nodes of the old map go, so the exporter doesn't look at them.
    for n in [n for n in nt.nodes if n.type == 'TEX_IMAGE' and n is not tex and not any(o.links for o in n.outputs)]:
        nt.nodes.remove(n)
    for n in [n for n in nt.nodes if n.type == 'SEPARATE_COLOR' and n is not sep and not any(o.links for o in n.outputs)]:
        nt.nodes.remove(n)


def import_glb(path, spec=None):
    """`bpy.ops.import_scene.gltf(filepath=path)` with the fix applied to what it brought in;
    returns the new objects."""
    before = set(bpy.data.objects)
    bpy.ops.import_scene.gltf(filepath=path)
    new = [o for o in bpy.data.objects if o not in before]
    prepare(new, spec)
    return new


# --- Occlusion ---------------------------------------------------------------------------

def _cycles(samples):
    # On the CPU: a GPU bake first compiles Cycles' Metal kernels for many minutes, and these
    # bakes take seconds.
    scene = bpy.context.scene
    scene.render.engine = 'CYCLES'
    scene.cycles.samples = samples
    scene.cycles.device = 'CPU'
    if scene.world is None:
        scene.world = bpy.data.worlds.new('bake')


def bake_occlusion():
    """Bakes every pending occlusion (ORM images `prepare` marked) on the scene as it stands:
    armatures in their rest pose, nodes at frame 0 (where every clip starts at rest). Called
    by the exporters."""
    pending = [img for img in bpy.data.images if PENDING in img]
    if not pending:
        return
    scene = bpy.context.scene
    engine, frame = scene.render.engine, scene.frame_current
    scene.frame_set(0)
    poses = {a: a.data.pose_position for a in bpy.data.objects if a.type == 'ARMATURE'}
    for a in poses:
        a.data.pose_position = 'REST'
    if bpy.context.object and bpy.context.object.mode != 'OBJECT':
        bpy.ops.object.mode_set(mode='OBJECT')
    for orm in pending:
        settings = json.loads(orm[PENDING])
        del orm[PENDING]
        _bake_one(orm, settings)
    for a, p in poses.items():
        a.data.pose_position = p
    scene.render.engine = engine
    scene.frame_set(frame)


def _uses(mat, img):
    return any(n.type == 'TEX_IMAGE' and n.image == img for n in mat.node_tree.nodes)


def _bake_one(orm, settings):
    scene = bpy.context.scene
    layer = bpy.context.view_layer
    group = [m for m in bpy.data.materials if m.node_tree and _uses(m, orm)]
    objects = [o for o in layer.objects if o.type == 'MESH' and o.visible_get()
               and any(m in group for m in o.data.materials)]
    if not objects:
        return
    _cycles(int(settings.get('samples', 64)))
    layer.update()
    depsgraph = bpy.context.evaluated_depsgraph_get()
    pts = []
    for o in objects:
        ev = o.evaluated_get(depsgraph)
        pts += [ev.matrix_world @ v.co for v in ev.to_mesh().vertices]
        ev.to_mesh_clear()
    lo = np.array([min(p[i] for p in pts) for i in range(3)])
    hi = np.array([max(p[i] for p in pts) for i in range(3)])
    size = float((hi - lo).max())
    scene.world.light_settings.distance = settings.get('distance', 0.06) * size
    w, h = orm.size
    k = settings.get('scale', 0.5)
    bw, bh = max(256, int(w * k)), max(256, int(h * k))
    target = bpy.data.images.new(orm.name + '-ao', bw, bh, alpha=False, float_buffer=True)
    target.colorspace_settings.name = 'Non-Color'
    write(target, np.ones((bh, bw, 4), np.float32))
    spare = bpy.data.images.new('ao-spare', 8, 8, alpha=False)
    added = []
    for o in objects:
        for m in o.data.materials:
            if m is None or not m.use_nodes or any(n.name == 'ao-target' for n in m.node_tree.nodes):
                continue
            node = m.node_tree.nodes.new('ShaderNodeTexImage')
            node.name = 'ao-target'
            node.image = target if m in group else spare
            m.node_tree.nodes.active = node
            added.append((m, node))
    bpy.ops.object.select_all(action='DESELECT')
    for o in objects:
        o.select_set(True)
    layer.objects.active = objects[0]
    margin = max(4, bw // 64)
    bpy.ops.object.bake(type='AO', margin=margin, margin_type='EXTEND', use_clear=False,
                        target='IMAGE_TEXTURES')
    for m, node in added:
        m.node_tree.nodes.remove(node)
    bpy.data.images.remove(spare)
    target.scale(w, h)
    ao = read(target)[..., 0]
    bpy.data.images.remove(target)
    ao = 1.0 - float(settings.get('strength', 1.0)) * (1.0 - np.clip(ao, 0.0, 1.0))
    px = read(orm)
    px[..., 0] = ao
    orm = store(orm, px, bool(orm.pop('canopyJpeg', False)))
    tris = [_triangles(o, group) for o in objects]
    used = coverage(np.concatenate([t for t in tris if len(t)]), w, h)
    print('materials: %s occlusion mean %.3f (distance %.2f m, %d² baked)' % (
        orm.name, float(ao[used].mean()) if used.any() else 1.0, scene.world.light_settings.distance, bw))


# --- Measuring and fixing GLBs ---------------------------------------------------------------

def measure(objects):
    """Per material: mean metalness, roughness and occlusion over the texels the model uses."""
    rows = []
    meshes = [o for o in objects if o.type == 'MESH']
    for mat in {m for o in meshes for m in o.data.materials if m and _bsdf(m) is not None}:
        bsdf = _bsdf(mat)
        rnode, rfac, rch = _trace(bsdf.inputs['Roughness'])
        mnode, mfac, mch = _trace(bsdf.inputs['Metallic'])
        tris = [_triangles(o, [mat]) for o in meshes]
        tris = [t for t in tris if len(t)]
        if rnode is not None and rnode.image:
            rpx = read(rnode.image)
            h, w = rpx.shape[:2]
            used = coverage(np.concatenate(tris), w, h, grow=0) if tris else np.ones((h, w), bool)
            rough = float((rpx[..., 1] * rfac)[used].mean())
        else:
            w = h = 256
            used = coverage(np.concatenate(tris), w, h, grow=0) if tris else np.ones((h, w), bool)
            rough = bsdf.inputs['Roughness'].default_value
        if mnode is not None and mnode.image:
            metal_px = resample(read(mnode.image), w, h)[..., 2] * mfac
            metal = float(metal_px[used].mean())
            share = float((metal_px[used] > 0.5).mean())
        else:
            metal = bsdf.inputs['Metallic'].default_value
            share = float(metal > 0.5)
        occ = None
        for n in mat.node_tree.nodes:
            if n.type == 'GROUP' and n.node_tree and n.node_tree.name in (GLTF_OUTPUT, 'glTF Settings') \
                    and 'Occlusion' in n.inputs and n.inputs['Occlusion'].links:
                onode, _, _ = _trace(n.inputs['Occlusion'])
                if onode is not None and onode.image:
                    opx = resample(read(onode.image), w, h)[..., 0]
                    occ = float(opx[used].mean())
        rows.append({'material': mat.name, 'metalness': round(metal, 3), 'metalShare': round(share, 3),
                     'roughness': round(rough, 3), 'occlusion': None if occ is None else round(occ, 3)})
    return rows


def export_glb(path):
    """Writes the scene as kit.export does (clips as actions, extras), images as they came."""
    bpy.ops.export_scene.gltf(
        filepath=path, export_format='GLB', export_yup=True, export_apply=True,
        export_image_format='AUTO', export_extras=True, export_animations=True,
        export_animation_mode='ACTIONS', export_force_sampling=True)


def _main(argv):
    mode = argv[0]
    if mode == 'measure':
        for path in argv[1:]:
            bpy.ops.wm.read_factory_settings(use_empty=True)
            bpy.ops.import_scene.gltf(filepath=path)
            for row in measure(list(bpy.data.objects)):
                print('measure', json.dumps({'glb': path, **row}))
    elif mode == 'fix':
        src, out = argv[1], argv[2]
        spec = json.loads(argv[3]) if len(argv) > 3 else None
        bpy.ops.wm.read_factory_settings(use_empty=True)
        import_glb(src, spec)
        bpy.context.scene.frame_set(0)
        bake_occlusion()
        os.makedirs(os.path.dirname(os.path.abspath(out)), exist_ok=True)
        export_glb(out)
    else:
        raise SystemExit(__doc__)


if __name__ == '__main__':
    _main(sys.argv[sys.argv.index('--') + 1:])
