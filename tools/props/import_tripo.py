"""Makes a Tripo GLB game-ready in Blender, headless:

    /Applications/Blender.app/Contents/MacOS/Blender -b -P tools/props/import_tripo.py -- <spec.json> [<glb folder> [<name>...]]

spec.json: {"out": "<base/assets/environment>", "tags": [...] (optional, replaces the default
["lookdev", "tripo"]), "license": "..." (optional), "items": [{"name", "glb", "height" | "width"
(metres after scaling), "title" (optional display name), "triangles" (the class budget from
skill canopy-tripo: a cap, since a piece comes Retopo'd from Tripo and decimation here only
trims an overshoot; static rock with "detail" comes at full detail and is reduced here), "texture" (pixels, square), "tone", "saturation", "tint" ([r, g, b] multiplier),
"kind": "prop"|"foliage"|"tree"|"building", "tags": [...], "asset": {top-level asset.json fields such as
`shading` and `display`} (optional)}]}.

Optional per item, applied in this order before sizing:
- "pick": {"x": [from, to], "y": [from, to]} keeps one piece of a sheet (several objects
  generated apart in one Tripo model, sharing its texture): the loose parts whose centres lie
  in those shares of the model's width (left to right in the concept) and depth;
- "flat": true turns a flat piece (leaf, feather) that Tripo stood up at the concept's camera
  angle so it lies on the ground, its shown side up;
- "upright": true turns a tall piece Tripo leaned over so its longest axis stands vertical;
- "lay": [x, y, z] degrees, turns a standing piece over; "squash": scales its height;
- "axes": [x, y, z] scales each axis (Blender's, Z up): lengthens a branch or widens a cap;
- "stretch": {"above": share of the height, "by": factor}: lengthens only what lies above that
  height, so a trunk grows taller while its buttress roots keep their shape;
- "sink": share of the height pushed below the ground, or {"metres": m};
- "root": metres of body added under the piece's foot (its lowest band is drawn down), so a
  rock can be placed sunk and on sloping ground without its cut bottom or a gap showing;
- "weld": true merges the vertices Tripo split along its UV seams before reducing, and fills
  the holes left after it (a slit too narrow to fill is drawn shut; loose chips go and
  spikes are relaxed, tools/props/mend.py), so a piece reduced here comes out as one closed
  body; "fill": false welds without filling (a piece kept at
  Tripo's full detail, whose few slits lie across UV seams: a filled one would stretch its
  texture into a dark mark);
- "sway": metres the top of a piece with `capabilities.wind` sways (default 0.5);
- "glow": {"color": [r, g, b], "strength", "hue": "violet" | "amber" | "blue" | "cyan", "threshold"}:
  makes the texels of that hue self-lit (bioluminescent gills, a burning lantern), the rest
  stays unlit; "blue" (a painted liquid: the substance) keeps the texture's light in the
  glow's colour and turns its palest texels `core` ([r, g, b]), base colour included;
- "palette": {"mean": "#rrggbb", "dark": "#rrggbb", "light": "#rrggbb", "contrast": 1.4,
  "strength": 0.7, "top": 1.2}: regrades the base colour to one stone (or bark, or chitin)
  shared by a set of pieces, instead of "tone"/"saturation"/"tint". The mean over the surface
  becomes `mean` (display colour); texels darker than the mean lean to `dark`'s hue, lighter
  ones to `light`'s; `contrast` widens the texture's own light and dark round the mean;
  `strength` is the share of the graded colour (the rest is the texture's own, gain-matched);
  `top` brightens what faces up (and leans it to `light`), so tops and ledges read lighter;
  "strata": {"spacing": [0.15, 0.4], "value": 0.08, "relief": 0.03, "tilt": 4, "wave": 0.08,
  "broken": 0.6} lays fine bedding over the piece: beds `spacing` metres apart, tilted and
  wavy, each a share `value` lighter or darker and up to `relief` metres proud in the normal
  map, fading in and out (`broken`), so a rock's strata are banding on big forms, not steps;
  "moss": {"color", "dark", "light", "hue", "saturation", "amount", "up", "contrast"} keeps
  the moss the texture painted in a quieter colour of its own (tools/assets/stone.py);
- "flatten": {"from": 0.25, "to": 0.48, "keep": 0.1}: lays what reaches far from the trunk
  low (a giant tree's roots running onto playable ground): heights shrink towards the ground
  with the distance from the trunk's axis (the middle of its top), along a smoothstep from
  `from` to `to` (shares of the width), down to `keep` of their height;
- "sharp": degrees: edges bent more than this keep a hard shading break, so the broken planes
  of a rock stay crisp instead of shading as one soft lump;
- "smooth": degrees: drops Tripo's own normals and shades from the final mesh, smooth except
  across edges bent more than this, so a piece reshaped here (flattened, stretched) shows no
  facets or stale shading;
- "detail": true or {"reach": 0.02, "crevice": 0.025, "samples": 24}: for a piece that comes
  at Tripo's full detail and is reduced here (big rock masses: Tripo's Retopo melts their
  fractures, D119's budgets still hold). The full-detail surface is baked onto the reduced
  model: its relief as the normal map, its crevices as a mask the palette's "cracks" (0-1)
  darkens towards `dark`, and its convex broken edges as one the palette's "rims" (a gain
  such as 1.3) lightens towards `light`. `reach` and `crevice` are shares of the piece's
  largest size: how far the reduced surface may lie from the full one, and how wide a
  crevice counts;
- "sockets": {"socket_<name>": [x, y, z]}: effect sockets at metres in the finished piece
  (Blender's axes: z up, the front at -y), for a definition's `presentation.effects`;
- "id": the asset's id when it is not `asset.models.environment.<name>` (a piece replacing a
  model that content already names);
- "seed": the name its stone is seeded by when not its own (a piece renamed after it was made
  keeps its look);
- "materials": the material declaration of tools/assets/materials.py (D119), such as
  {"metal": "auto"} for a lantern of brass and steel: without it nothing is metal, roughness
  is matte and occlusion is baked.

For each item: makes Tripo's materials ours (metalness, roughness, a baked occlusion map:
tools/assets/materials.py), joins the meshes, puts the pivot at the centre of the base (lowest
point at 0), scales to the requested size, decimates to the triangle budget, shrinks every
texture, tones the base colour (darker / less saturated, as the art direction's frame asks), and writes
`<out>/<name>/` with geometry.glb (textures embedded), source.blend and asset.json."""
import bpy, json, math, os, sys
import numpy as np

sys.path.insert(0, os.path.join(os.path.dirname(os.path.dirname(os.path.abspath(__file__))), 'assets'))
import materials  # noqa: E402
import stone  # noqa: E402
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import mend  # noqa: E402

argv = sys.argv[sys.argv.index('--') + 1:]
spec = json.load(open(argv[0]))
OUT = spec['out']
# Optional: the folder relative `glb` paths are in (Tripo exports stay out of the repository),
# and the names of the items to build (default: all).
SOURCE = argv[1] if len(argv) > 1 else '.'
ONLY = set(argv[2:])


def tone_image(img, tone, saturation, tint=(1.0, 1.0, 1.0)):
    w, h = img.size
    px = np.array(img.pixels[:], dtype=np.float32).reshape(h, w, 4)
    rgb = px[:, :, :3]
    grey = rgb.mean(axis=2, keepdims=True)
    px[:, :, :3] = np.clip((grey + (rgb - grey) * saturation) * tone * np.array(tint, np.float32), 0.0, 1.0)
    img.pixels[:] = px.ravel()


def glow_image(mat, node, img, glow):
    """An emission texture from the base colour's texels of the glow's hue (before toning)."""
    w, h = img.size
    px = np.array(img.pixels[:], dtype=np.float32).reshape(h, w, 4)
    r, g, b = px[:, :, 0], px[:, :, 1], px[:, :, 2]
    colour = np.array(glow['color'], np.float32)
    if glow.get('hue') == 'amber':
        # Warm gold to amber: red leads blue by far, bright; sand and bone stay unlit.
        hue = np.clip((r - b - glow.get('threshold', 0.35)) / 0.2, 0.0, 1.0) * np.clip((r - 0.6) / 0.25, 0.0, 1.0)
    elif glow.get('hue') == 'cyan':
        # Bioluminescent cyan painted on a natural surface (gills, cap rims, freckles): green
        # and blue both lead red by far; tan caps, cream stems and moss stay unlit. The glow
        # keeps the texture's own light, so painted gill stripes stay in it.
        hue = np.clip((np.minimum(g, b) - r - glow.get('threshold', 0.3)) / 0.2, 0.0, 1.0) \
            * np.clip((b - 0.45) / 0.25, 0.0, 1.0)
        lum = 0.2126 * r + 0.7152 * g + 0.0722 * b
        top = float(np.percentile(lum[hue > 0.5], 90)) if (hue > 0.5).any() else 1.0
        colour = colour * np.clip(0.35 + 0.65 * lum / max(top, 1e-3), 0.0, 1.0)[:, :, None]
    elif glow.get('hue') == 'blue':
        # A painted blue liquid, azure to cyan with a pale core: blue leads red (green may come
        # near it). The glow keeps the texture's light (deep edges, bright middle) in the
        # glow's own colour, and its palest texels turn the `core` colour, so a cyan core
        # never reads green. The base colour there takes the same colour.
        hue = np.clip((b - r - glow.get('threshold', 0.2)) / 0.2, 0.0, 1.0) * np.clip((b - 0.3) / 0.3, 0.0, 1.0)
        core = np.clip((np.minimum(g, b) - 0.6) / 0.3, 0.0, 1.0)[:, :, None]
        # The texel's light against the liquid's brightest (its luminance over the 90th
        # percentile of the glowing texels'), so swirls and veins stay in the glow.
        lum = 0.2126 * r + 0.7152 * g + 0.0722 * b
        top = float(np.percentile(lum[hue > 0.5], 90)) if (hue > 0.5).any() else 1.0
        colour = colour * np.clip(0.25 + 0.75 * lum / max(top, 1e-3), 0.0, 1.0)[:, :, None]
        colour = colour * (1.0 - core) + core * np.array(glow.get('core', (0.8, 0.9, 1.0)), np.float32)
        px[:, :, :3] += (colour * 0.8 - px[:, :, :3]) * hue[:, :, None]
        img.pixels[:] = px.ravel()
    else:
        # Violet to blue: blue leads, red at least near green; weighted by brightness.
        # Only strongly coloured texels glow (gills, rims), not pale lilac caps.
        hue = np.clip((b - np.maximum(r, g) - glow.get('threshold', 0.16)) / 0.18, 0.0, 1.0) * np.clip((b - 0.3) / 0.3, 0.0, 1.0)
    out = np.zeros_like(px)
    out[:, :, :3] = hue[:, :, None] * colour
    out[:, :, 3] = 1.0
    em = bpy.data.images.new(img.name + '-glow', w, h)
    em.pixels[:] = out.ravel()
    em.pack()
    tex = mat.node_tree.nodes.new('ShaderNodeTexImage')
    tex.image = em
    tex.interpolation = node.interpolation
    bsdf = [l.to_node for l in node.outputs['Color'].links if l.to_socket.name == 'Base Color'][0]
    uv = node.inputs['Vector'].links[0].from_socket if node.inputs['Vector'].links else None
    if uv:
        mat.node_tree.links.new(uv, tex.inputs['Vector'])
    mat.node_tree.links.new(tex.outputs['Color'], bsdf.inputs['Emission Color'])
    bsdf.inputs['Emission Strength'].default_value = glow.get('strength', 2.0)


def close_holes(obj):
    """Closes a welded, reduced mesh: Tripo leaves a few holes in deep cracks, and the reduction a
    few flat fins and slits, chips and spikes. Holes are filled, the new faces continuing the
    UV mapping of the surface beside them (`mend.project`); a slit too narrow to fill is drawn
    shut; loose chips go and spikes sink into the surface round them (tools/props/mend.py)."""
    import bmesh
    import mathutils
    bm = bmesh.new()
    bm.from_mesh(obj.data)
    uv = bm.loops.layers.uv.active
    bmesh.ops.dissolve_degenerate(bm, edges=bm.edges, dist=1e-4)
    edges = [e for e in bm.edges if e.is_boundary]
    if edges:
        made = bmesh.ops.holes_fill(bm, edges=edges, sides=0)['faces']
        made = {f for f in made + bmesh.ops.triangulate(bm, faces=made)['faces'] if f.is_valid}
        for face in made:
            face.smooth = True
        if uv:
            mend.project(bm, uv, made)
    for _ in range(3):
        # What is still open: each loop's corners meet at their middle.
        rest = {v for e in bm.edges if e.is_boundary for v in e.verts}
        if not rest:
            break
        while rest:
            loop, front = set(), [rest.pop()]
            while front:
                v = front.pop()
                loop.add(v)
                for e in v.link_edges:
                    o = e.other_vert(v)
                    if e.is_boundary and o in rest:
                        rest.discard(o)
                        front.append(o)
            middle = sum((v.co for v in loop), mathutils.Vector()) / len(loop)
            bmesh.ops.pointmerge(bm, verts=list(loop), merge_co=middle)
        bmesh.ops.dissolve_degenerate(bm, edges=bm.edges, dist=1e-4)
    mend.drop_chips(bm)
    mend.relax_spikes(bm)
    left = sum(e.is_boundary for e in bm.edges)
    if left:
        print('warning: %s keeps %d open edges' % (obj.name, left))
    bm.to_mesh(obj.data)
    bm.free()


def pick(obj, ranges):
    """Keeps one piece of a sheet (several objects generated side by side in one Tripo model):
    the loose parts whose centres lie in the given shares of the model's extent along Blender's
    x (left to right in the concept) and y (front to back)."""
    import bmesh
    bm = bmesh.new()
    bm.from_mesh(obj.data)
    # Tripo splits vertices along UV seams: weld them first, so a part is one piece and not
    # many UV islands whose centres may stray over the next object's range.
    co = np.array([v.co[:] for v in bm.verts])
    bmesh.ops.remove_doubles(bm, verts=bm.verts, dist=float((co.max(axis=0) - co.min(axis=0)).max()) * 1e-5)
    co = np.array([v.co[:] for v in bm.verts])
    lo, hi = co.min(axis=0), co.max(axis=0)
    seen, drop = set(), []
    for start in bm.faces:
        if start in seen:
            continue
        island, front = [], [start]
        seen.add(start)
        while front:
            f = front.pop()
            island.append(f)
            for e in f.edges:
                for o in e.link_faces:
                    if o not in seen:
                        seen.add(o)
                        front.append(o)
        pts = np.array([v.co[:] for f in island for v in f.verts])
        centre = (pts.min(axis=0) + pts.max(axis=0)) / 2
        share = (centre - lo) / np.maximum(hi - lo, 1e-9)
        keep = all(r[0] <= share[a] <= r[1] for a, r in ((0, ranges.get('x')), (1, ranges.get('y'))) if r)
        if not keep:
            drop.extend(island)
    bmesh.ops.delete(bm, geom=drop, context='FACES')
    bm.to_mesh(obj.data)
    bm.free()


def process(item):
    bpy.ops.wm.read_factory_settings(use_empty=True)
    materials.import_glb(os.path.join(SOURCE, item['glb']), item.get('materials'))
    meshes = [o for o in bpy.context.scene.objects if o.type == 'MESH']
    bpy.ops.object.select_all(action='DESELECT')
    for o in meshes:
        o.select_set(True)
    bpy.context.view_layer.objects.active = meshes[0]
    if len(meshes) > 1:
        bpy.ops.object.join()
    obj = bpy.context.view_layer.objects.active
    # Clear parents (glTF import adds empties) keeping the world transform, then apply it.
    bpy.ops.object.parent_clear(type='CLEAR_KEEP_TRANSFORM')
    for o in list(bpy.context.scene.objects):
        if o != obj:
            bpy.data.objects.remove(o, do_unlink=True)
    bpy.ops.object.transform_apply(location=True, rotation=True, scale=True)
    import mathutils
    if 'pick' in item:
        pick(obj, item['pick'])
    if 'lay' in item:
        # Lay a standing piece down (degrees about X, Y, Z), then squash its height.
        rx, ry, rz = (math.radians(a) for a in item['lay'])
        obj.data.transform(mathutils.Euler((rx, ry, rz)).to_matrix().to_4x4())
    if item.get('flat'):
        # A flat piece (leaf, feather, seed wing) that Tripo stood up at the concept's camera
        # angle: turn its thinnest principal axis to vertical, keeping the side the concept
        # showed (facing the camera, front-left and above) on top.
        co = np.array([v.co[:] for v in obj.data.vertices])
        co = co - co.mean(axis=0)
        _, vecs = np.linalg.eigh(co.T @ co)
        normal = vecs[:, 0]
        if normal @ np.array([0.0, -0.57, 0.82]) < 0:
            normal = -normal
        rot = mathutils.Vector(normal.tolist()).rotation_difference(mathutils.Vector((0, 0, 1)))
        obj.data.transform(rot.to_matrix().to_4x4())
    if item.get('upright'):
        # A tall piece Tripo leaned over: turn its longest principal axis to vertical.
        co = np.array([v.co[:] for v in obj.data.vertices])
        co = co - co.mean(axis=0)
        _, vecs = np.linalg.eigh(co.T @ co)
        axis = vecs[:, 2] if vecs[2, 2] >= 0 else -vecs[:, 2]
        rot = mathutils.Vector(axis.tolist()).rotation_difference(mathutils.Vector((0, 0, 1)))
        obj.data.transform(rot.to_matrix().to_4x4())
    if 'squash' in item:
        obj.data.transform(mathutils.Matrix.Diagonal((1.0, 1.0, item['squash'], 1.0)))
    if 'axes' in item:
        obj.data.transform(mathutils.Matrix.Diagonal((*item['axes'], 1.0)))
    if 'stretch' in item:
        zs = [v.co.z for v in obj.data.vertices]
        z0, z1 = min(zs), max(zs)
        cut = z0 + (z1 - z0) * item['stretch']['above']
        by = item['stretch']['by']
        for v in obj.data.vertices:
            if v.co.z > cut:
                v.co.z = cut + (v.co.z - cut) * by
    if 'flatten' in item:
        co = np.array([v.co[:] for v in obj.data.vertices])
        z0, z1 = co[:, 2].min(), co[:, 2].max()
        axis = co[co[:, 2] > z1 - 0.1 * (z1 - z0), :2].mean(axis=0)
        width = max(np.ptp(co[:, 0]), np.ptp(co[:, 1]))
        f = item['flatten']
        t = np.clip((np.hypot(*(co[:, :2] - axis).T) / width - f['from']) / (f['to'] - f['from']), 0, 1)
        co[:, 2] = z0 + (co[:, 2] - z0) * (1 - t * t * (3 - 2 * t) * (1 - f['keep']))
        obj.data.vertices.foreach_set('co', co.ravel())

    # Pivot: centre of the footprint, lowest point on the ground (Blender is Z-up).
    co = np.array([v.co[:] for v in obj.data.vertices])
    lo, hi = co.min(axis=0), co.max(axis=0)
    centre = np.array([(lo[0] + hi[0]) / 2, (lo[1] + hi[1]) / 2, lo[2]])
    obj.data.transform(__import__('mathutils').Matrix.Translation(-__import__('mathutils').Vector(centre)))
    size = hi - lo
    if 'height' in item:
        scale = item['height'] / size[2]
    else:
        scale = item['width'] / max(size[0], size[1])
    obj.data.transform(__import__('mathutils').Matrix.Scale(scale, 4))
    sink = item.get('sink', 0.0)
    sink = sink['metres'] if isinstance(sink, dict) else sink * size[2] * scale
    if sink:
        obj.data.transform(__import__('mathutils').Matrix.Translation((0, 0, -sink)))
    if item.get('root'):
        # Draw the lowest band of the piece down, so there is body under its foot.
        tall = size[2] * scale
        band = min(max(0.1 * tall, 0.4), 0.5 * tall)
        cut = -sink + band
        by = (band + item['root']) / band
        for v in obj.data.vertices:
            if v.co.z < cut:
                v.co.z = cut - (cut - v.co.z) * by

    if item.get('weld', False):
        # Tripo splits vertices along UV seams; welding them (UVs stay per corner) keeps
        # decimation from tearing the surface into shards.
        import bmesh
        bm = bmesh.new()
        bm.from_mesh(obj.data)
        bmesh.ops.remove_doubles(bm, verts=bm.verts, dist=float(max(size) * scale) * 1e-5)
        bm.to_mesh(obj.data)
        bm.free()
    tris = sum(len(p.vertices) - 2 for p in obj.data.polygons)
    budget = item['triangles']
    high = None
    if item.get('detail') and tris > budget:
        high = obj.copy()
        high.data = obj.data.copy()
        obj.users_collection[0].objects.link(high)
    if tris > budget:
        mod = obj.modifiers.new('decimate', 'DECIMATE')
        mod.ratio = budget / tris
        mod.use_collapse_triangulate = True
        bpy.ops.object.modifier_apply(modifier=mod.name)
    if item.get('weld', False) and item.get('fill', True):
        close_holes(obj)
    for p in obj.data.polygons:
        p.use_smooth = True
    if item.get('smooth'):
        if obj.data.has_custom_normals:
            bpy.context.view_layer.objects.active = obj
            bpy.ops.mesh.customdata_custom_splitnormals_clear()
        obj.data.set_sharp_from_angle(angle=math.radians(item['smooth']))
    if item.get('sharp'):
        obj.data.set_sharp_from_angle(angle=math.radians(item['sharp']))

    px = item.get('texture', 1024)
    detail = stone.bake_detail(obj, high, px, item['detail']) if high else None
    seed = stone.name_seed(item.get('seed', item['name']))
    if item.get('palette', {}).get('strata'):
        stone.strata_relief(obj, item['palette']['strata'], seed)
    for mat in obj.data.materials:
        if not mat or not mat.use_nodes:
            continue
        mat.use_backface_culling = False
        for node in mat.node_tree.nodes:
            if node.type == 'TEX_IMAGE' and node.image:
                img = node.image
                if img.size[0] > px:
                    img.scale(px, px)
                linked = [l.to_socket.name for l in node.outputs['Color'].links]
                if 'Base Color' in linked:
                    if item.get('glow'):
                        glow_image(mat, node, img, item['glow'])
                    if item.get('palette'):
                        stone.palette_image(obj, img, item['palette'], detail, seed)
                    else:
                        tone_image(img, item.get('tone', 1.0), item.get('saturation', 1.0), item.get('tint', (1.0, 1.0, 1.0)))
                    if item.get('emissive'):
                        # Self-lit material (amber): the base colour also drives emission.
                        bsdf = [l.to_node for l in node.outputs['Color'].links if l.to_socket.name == 'Base Color'][0]
                        mat.node_tree.links.new(node.outputs['Color'], bsdf.inputs['Emission Color'])
                        bsdf.inputs['Emission Strength'].default_value = item['emissive']
                img.pack()

    wind = item.get('capabilities', {}).get('wind')
    if wind:
        # The cooker sways a model whose node carries `foliageWind` (amplitude in metres at
        # its top, before placement scale) and `plantHeight`.
        obj['foliageWind'] = {'amplitude': item.get('sway', 0.5), 'speed': wind.get('speed', 1.0)}
        obj['plantHeight'] = max(v.co.z for v in obj.data.vertices)
    for name, at in item.get('sockets', {}).items():
        # Effect sockets (`socket_*` empties) at metres in the finished piece (x right, y back,
        # z up, Blender's axes before the exporter turns them).
        e = bpy.data.objects.new(name, None)
        e.location = at
        bpy.context.scene.collection.objects.link(e)
    materials.bake_occlusion()
    folder = os.path.join(OUT, item['name'])
    os.makedirs(folder, exist_ok=True)
    bpy.ops.wm.save_as_mainfile(filepath=os.path.join(folder, 'source.blend'))
    if os.path.exists(os.path.join(folder, 'source.blend1')):
        os.remove(os.path.join(folder, 'source.blend1'))
    bpy.ops.export_scene.gltf(filepath=os.path.join(folder, 'geometry.glb'), export_format='GLB',
                              export_yup=True, export_apply=True, export_image_format='JPEG',
                              export_jpeg_quality=90, export_extras=bool(wind))
    final = sum(len(p.vertices) - 2 for p in obj.data.polygons)
    asset = {
        'id': item.get('id', 'asset.models.environment.' + item['name']), 'name': item.get('title', item['name'].replace('-', ' ')),
        'kind': item.get('kind', 'prop'), 'tags': spec.get('tags', ['lookdev', 'tripo']) + item.get('tags', []),
        'resources': [{'role': 'geometry', 'index': 1, 'format': 'glb'},
                      {'role': 'source', 'index': 1, 'format': 'blend'}],
        'transform': {'scale': 1, 'pivot': [0, 0, 0], 'up': 'Y', 'forward': '+Z'},
        'capabilities': {'groundContact': {'mode': 'pivot'}},
        'license': spec.get('license', 'Generated with Tripo (text to 3D) for Under the Canopy; decimated and toned by tools/props/import_tripo.py.'),
    }
    asset['capabilities'].update(item.get('capabilities', {}))
    # Other top-level fields as given (a building's `shading` and `display`).
    asset.update(item.get('asset', {}))
    with open(os.path.join(folder, 'asset.json'), 'w') as f:
        json.dump(asset, f, indent=2, ensure_ascii=False)
        f.write('\n')
    dims = (size * scale).round(2).tolist()
    print('built', item['name'], tris, '->', final, 'triangles, size', dims)


for item in spec['items']:
    if not ONLY or item['name'] in ONLY:
        process(item)
