"""Fits Tripo cliff pieces to the cliff piece contract (Charred, D125) and writes the kit, in
Blender, headless:

    /Applications/Blender.app/Contents/MacOS/Blender -b -P tools/terrain/cliff_kit.py -- \\
        fit tools/terrain/charred_kit.json <glb folder> [<piece name> ...]
    /Applications/Blender.app/Contents/MacOS/Blender -b -P tools/terrain/cliff_kit.py -- \\
        recolour tools/terrain/charred_kit.json [<piece name> ...]
    /Applications/Blender.app/Contents/MacOS/Blender -b -P tools/terrain/cliff_kit.py -- \\
        layout <out.png> tools/terrain/charred_layout_1l.json [--strata <albedo.png>] [--top]
    /Applications/Blender.app/Contents/MacOS/Blender -b -P tools/terrain/cliff_kit.py -- \\
        preview <out.png> [--strata <albedo.png>] [--top] <glb> [<glb> ...]

The contract, in the game's frame (Y up, metres; Blender's is X, −Z, Y): the origin is on the
cells' edge at the wall's top; +X runs along the wall, +Z points out over the drop. The top is
flat at y = 0 behind the lip, back to z = −2; the face drops to y = −3 (one level) or −6 (two),
and 0.3 m further; it bulges out to z ≤ +0.6 only below y = −0.8, and the lip stays at z ≤ 0.
Roles: `straight` (x 0…L), `outer` (a convex 90° corner: a half-edge along x −2…0 facing +Z
meeting one along z 0…−2 facing +X), `inner` (concave: x −2…0 facing +Z, then z 0…+2 facing
−X), and `diagonal` (a 45° turn, outer or inner, bent from a fitted straight piece: x −2…0,
then 2 m along the turned direction).

`fit` builds every piece of the spec (or the named ones), family by family (levels 1 and 2):
1. imports the Tripo GLB (tools/assets/materials.py makes its maps ours), joins and turns it
   (`turn`, degrees about the vertical, so its face looks along +Z, or a corner's apex along
   +X+Z / its opening along −X+Z);
2. scales the height so its plateau lies at y = 0 and its foot at −(3·levels + 0.3), the plan
   so its lips (the front-most top rock of each face) lie on the edge lines and it reaches
   back past z = −2;
3. keeps the lip behind the edge line and the face's bulges within the contract by soft limits,
   flattens the top behind the lip to y = 0 (its front 1.2 m keeps its chipped relief and breaks
   into stepped, tilted slabs with cracks between them, `lip_relief`),
   clamps everything at or below y = 0;
4. blends each far end of a face over its last 0.8 m to the family's mean face profile (measured
   along the inside of all its pieces' faces), so any piece joins any other;
5. cuts the far ends and the back on their planes and closes the cuts;
6. bends the `diagonal` pieces from their `from` straight piece;
7. closes the piece into a solid (`close_mesh`: welds Tripo's UV-seam splits, fills the cut
   ends, back and any hole, removes slivers, turns every face outward);
8. shrinks the textures, bakes occlusion, bakes COLOR_0 (filled faces take nearby colour) (albedo × occlusion, display values,
   per corner; the rock pass can't sample each piece's textures), and writes `<out>/<prefix><name>/` (geometry.glb,
   source.blend, asset.json) and the kit manifest (`manifest`, base/landscape/kits/<kit>.json: an
   asset folder may hold only element folders).

Kits of heaped stones (Wood Grave, `tools/terrain/wood_grave_kit.json`) add, in the spec:
- `"plateau": "grid"`: the top is measured over the whole plan (the 70th percentile of each
  cell's highest rock) and everything above it is cut off, so a tall stone or a clover tuft is
  not taken for the plateau;
- `"palette"`: the stone of tools/assets/stone.py's `palette_image`, moss included, shared with
  the biome's loose rocks (tools/props/*.json), instead of Charred's graded plate stone; its
  COLOR_0 fallback takes the palette's colours;
- `"top"`, `"face"`: copied into the manifest (the rock pass's top colour and face grade);
and per piece:
- `"span": [from, to]`: only that share of a long Tripo bank (along +X after `turn`) is the
  piece, so its stones keep their proportions when fitted to the drop (a bank generated 12 m
  long and fitted to 4 m stood its boulders three times as tall as wide); `fit` prints each
  straight's length at its own proportions;
- `"crop"`: a corner keeps only that share of its plan round the point where its arms meet.

`recolour <spec> [names]` closes the pieces already written and bakes their COLOR_0, from
their source.blend, without the Tripo exports.

`preview` renders the GLBs side by side on the neutral zinc stage (AGENTS.md), optionally
shaded by a strata albedo mapped by world height (3 m a repeat), from the RTS angle or from
directly above (`--top`)."""
import bpy, bmesh, json, math, os, sys, zlib
import mathutils
import mathutils.kdtree
import numpy as np

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(os.path.dirname(HERE))
sys.path.insert(0, os.path.join(ROOT, 'tools', 'assets'))
import materials  # noqa: E402
import stone  # noqa: E402

SLAB = False        # spec "style": "slab": the top is a rock plate standing PROUD above y = 0
CRISP = False       # piece "crisp": Tripo's fractured forms kept as they are (no remesh, no procedural
                    # plate or lip relief), shaded flat across sharp edges, coloured from its texture
PLATE_BAND = 0.55   # a crisp slab's top this deep keeps the plan's scale (its plates' true thickness)
UNDERCUT = 0.3      # a crisp slab's face stands this far behind its plates' rim above it
PROUD = 0.06        # how far a slab's plate stands above the plateau (the contract allows 0.2)
PLATE = 3.5         # how far a slab straight's plate reaches back from the edge (its `plate`)
SINK = -0.06        # the plate's inner metre ends this far below the ground, so ground paint runs over it
GRID_TOP = False    # spec or piece "plateau": "grid": the top measured over the whole plan
                    # (`plateau_of`) and everything above it cut off, for heaped tops whose
                    # highest stone is no plateau (a stone standing proud is cut at the top)
PALETTE = None      # spec "palette": the kit's stone as tools/assets/stone.py's palette (moss
                    # included), instead of Charred's graded plate stone (`grade_stone`)


DEEP = None         # spec "back": how far a heaped kit's straights reach back (metres), so the
                    # sheet behind a turn's slab stays under rock; written to the manifest as
                    # their `plate`, so the wall's top and the ground give way to them


def set_back(role, plate=None):
    """The depth the top reaches back for this role: a slab straight's deep plate (the piece's own
    `plate`, so neighbours' inner edges differ, else PLATE), a heaped kit's straight its `back`,
    else 2 m."""
    global BACK
    if SLAB and role in ('straight', 'diagonal'):
        BACK = plate or PLATE
    elif DEEP and role == 'straight':
        BACK = DEEP
    else:
        BACK = 2.0


def set_style(item, spec):
    """A piece's style (its own "style", else the spec's): "slab" pieces carry a plate; "crisp"
    pieces keep Tripo's fractured forms."""
    global SLAB, CRISP, PALETTE, GRID_TOP, DEEP
    SLAB = item.get('style', spec.get('style')) == 'slab'
    CRISP = bool(item.get('crisp', spec.get('crisp', False)))
    GRID_TOP = item.get('plateau', spec.get('plateau')) == 'grid'
    PALETTE = spec.get('palette')
    DEEP = spec.get('back')
    set_back(item['role'], item.get('plate'))


def slab_top(Y, d, surface):
    """A slab's top: the plate flattened most of the way to PROUD behind its broken front
    (keeping a little of its own steps), never above 0.2, and its inner metre sinking to SINK
    so the ground's paint covers its ragged end."""
    # The whole plate, up to its broken front, settles at PROUD (its own steps kept a little).
    w = smoothstep(0.05, 0.35, d) * smoothstep(-0.9, -0.3, Y) * surface
    Y = np.where(Y > -0.9, Y + (PROUD - Y) * 0.9 * w, Y)
    inner = smoothstep(BACK - 1.2, BACK - 0.2, d) * smoothstep(-0.9, -0.3, Y) * surface
    Y = np.where(Y > -0.9, Y + (SINK - Y) * inner, Y)
    return np.minimum(Y, 0.2)
def crisp_slab_top(Y, d, surface):
    """A crisp slab's top: Tripo's plates keep their own steps, tilts and cracks, the whole
    plate lifted so its median stands at PROUD, its relief squeezed to half and kept within
    0.03…0.2 (the ground stops at the plate's back and sinks under it, so the top must cover
    it), and its last half metre dipping to SINK, so its back rim goes under the ground."""
    top = (Y > -0.6) & (surface > 0.5) & (d > 0.3)
    mid = float(np.median(Y[top])) if top.any() else 0.0
    w = smoothstep(-1.0, -0.4, Y) * surface
    rel = (Y - mid) * 0.5
    soft = 0.2 * np.tanh(rel / 0.2)
    Y = np.where(Y > -1.0, Y + (PROUD + soft - Y) * w, Y)
    Y = np.where((w > 0.5) & (d > 0.0), np.maximum(Y, 0.03), Y)
    inner = smoothstep(BACK - 0.5, BACK - 0.05, d) * smoothstep(-0.9, -0.3, Y) * surface
    Y = np.where(Y > -0.9, Y + (SINK + 0.5 * soft - Y) * inner, Y)
    return np.minimum(Y, 0.2)


LIP_FREE = 1.2      # the lip's broken slabs may step below y = 0 this far behind the edge
BULGE = 0.6         # the face may bulge out this far over the drop...
BULGE_BELOW = -0.8  # ...below this height
BACK = 2.0          # the top reaches back this far
END_BLEND = 0.8     # metres over which a face's far end takes the family profile
BIN = 0.25          # height bins of an end profile


# --- frames ------------------------------------------------------------------------------------

def to_game(co):
    """Blender (x, y, z) → contract (X, Y up, Z out)."""
    return np.stack([co[:, 0], co[:, 2], -co[:, 1]], axis=1)


def to_blender(g):
    return np.stack([g[:, 0], -g[:, 2], g[:, 1]], axis=1)


def get(obj):
    co = np.empty(len(obj.data.vertices) * 3)
    obj.data.vertices.foreach_get('co', co)
    return to_game(co.reshape(-1, 3))


def put(obj, g):
    obj.data.vertices.foreach_set('co', to_blender(g).ravel())
    obj.data.update()


def smoothstep(a, b, x):
    t = np.clip((x - a) / (b - a), 0.0, 1.0)
    return t * t * (3 - 2 * t)


def plateau_of(X, Y, Z):
    """The height of a heaped piece's top: the 70th percentile of the highest rock in each cell
    of a 16 × 6 grid over its plan, so a stone standing proud of it does not count."""
    gx = np.clip(((X - X.min()) / max(np.ptp(X), 1e-6) * 16).astype(np.int64), 0, 15)
    gz = np.clip(((Z - Z.min()) / max(np.ptp(Z), 1e-6) * 6).astype(np.int64), 0, 5)
    key = gx * 6 + gz
    tops = [float(Y[key == k].max()) for k in np.unique(key)]
    return float(np.percentile(tops, 70))


# --- faces of each role --------------------------------------------------------------------------
# A face: its outward axis (index into X, Z of the plan: 0 = X, 1 = Z) and sign, the plan region
# whose top rock sets its lip, and its far end (axis, value, which side is inside).

def faces(role):
    if role == 'straight':
        return [{'n': (1, 1), 'region': lambda X, Z: np.ones_like(X, bool), 'ends': [(0, 0.0), (0, None)]}]
    if role == 'outer':
        return [{'n': (1, 1), 'region': lambda X, Z: X < -0.5, 'ends': [(0, -2.0)]},
                {'n': (0, 1), 'region': lambda X, Z: Z < -0.5, 'ends': [(1, -2.0)]}]
    if role == 'inner':
        return [{'n': (1, 1), 'region': lambda X, Z: X < -0.5, 'ends': [(0, -2.0)]},
                {'n': (0, -1), 'region': lambda X, Z: Z > 0.5, 'ends': [(1, 2.0)]}]
    raise ValueError(role)


def behind(role, X, Z):
    """How far a point of the plan lies behind the nearest lip line (≤ 0 over the drop)."""
    if role == 'straight':
        return -Z
    if role == 'outer':
        return np.minimum(-X, -Z)
    # inner: the drop is the quadrant X < 0, Z > 0
    d = np.where(X <= 0, -Z, np.where(Z >= 0, X, np.hypot(X, Z)))
    return d


def limit(over, lim):
    """Soft limit: `over` (distance past the edge line) eased to at most `lim`."""
    out = over.copy()
    knee = 0.6 * lim
    hi = over > knee
    span = np.maximum(lim - knee, 1e-4)
    out[hi] = knee[hi] + span[hi] * np.tanh((over[hi] - knee[hi]) / span[hi])
    hard = lim <= 1e-4
    out[hard] = np.minimum(over[hard], lim[hard])
    return out


def allowed(Y):
    """How far out over the drop the rock may reach at height Y. A slab's block stays 0.15 m
    behind its plate's front, so the plate overhangs it."""
    if SLAB:
        return -0.15 * smoothstep(-0.9, -1.2, Y)
    return BULGE * smoothstep(-0.3, BULGE_BELOW, Y)


# --- fitting -----------------------------------------------------------------------------------

def load(path, turn, item=None):
    """Imports a Tripo GLB as one mesh, turned `turn` degrees about the vertical; with the
    piece's `span` or `crop`, only that part of it (`take_part`)."""
    bpy.ops.wm.read_factory_settings(use_empty=True)
    materials.import_glb(path)
    meshes = [o for o in bpy.context.scene.objects if o.type == 'MESH']
    bpy.ops.object.select_all(action='DESELECT')
    for o in meshes:
        o.select_set(True)
    bpy.context.view_layer.objects.active = meshes[0]
    if len(meshes) > 1:
        bpy.ops.object.join()
    obj = bpy.context.view_layer.objects.active
    bpy.ops.object.parent_clear(type='CLEAR_KEEP_TRANSFORM')
    for o in list(bpy.context.scene.objects):
        if o != obj:
            bpy.data.objects.remove(o, do_unlink=True)
    bpy.ops.object.transform_apply(location=True, rotation=True, scale=True)
    if turn:
        obj.data.transform(mathutils.Matrix.Rotation(math.radians(turn), 4, 'Z'))
    if item and ('span' in item or 'crop' in item):
        take_part(obj, item)
    return obj


def take_part(obj, item):
    """One part of a long Tripo bank as a piece of its own, so its stones keep their
    proportions when it is fitted to the drop (a bank generated 12 m long fitted to 4 m stood
    its boulders three times as tall as wide):
    - `span`: [from, to], shares of a straight's length (along +X) kept;
    - `crop`: the share of a corner's plan kept round the corner where its arms meet (an outer
      corner's apex at +X +Z, an inner corner's at +X −Z), each side cut square.
    The cuts are closed with the piece (`close_mesh`)."""
    me = obj.data
    co = np.empty(len(me.vertices) * 3)
    me.vertices.foreach_get('co', co)
    co = co.reshape(-1, 3)
    lo, hi = co.min(axis=0), co.max(axis=0)
    span = hi - lo
    cuts = []  # (point, normal): what lies on the normal's side is removed (Blender axes)
    if 'span' in item:
        a, b = item['span']
        if a > 0.0:
            cuts.append(((lo[0] + a * span[0], 0, 0), (-1, 0, 0)))
        if b < 1.0:
            cuts.append(((lo[0] + b * span[0], 0, 0), (1, 0, 0)))
    if 'crop' in item:
        c = item['crop']
        cuts.append(((hi[0] - c * span[0], 0, 0), (-1, 0, 0)))
        if item['role'] == 'outer':   # game +Z is Blender −Y
            cuts.append(((0, lo[1] + c * span[1], 0), (0, 1, 0)))
        else:
            cuts.append(((0, hi[1] - c * span[1], 0), (0, -1, 0)))
    bm = bmesh.new()
    bm.from_mesh(me)
    for point, normal in cuts:
        geom = bm.verts[:] + bm.edges[:] + bm.faces[:]
        bmesh.ops.bisect_plane(bm, geom=geom, plane_co=point, plane_no=normal, clear_outer=True)
    bm.to_mesh(me)
    bm.free()
    me.update()


def fit(obj, item):
    role, levels = item['role'], item['levels']
    L = item.get('length', 4.0)
    depth = levels * 3.0 + 0.3
    g = get(obj)
    X, Y, Z = g[:, 0], g[:, 1], g[:, 2]

    # Height: the plateau (the median of the top rock) at 0, the foot at −depth.
    top, bottom = Y.max(), Y.min()
    crown = Y > top - 0.08 * (top - bottom)
    plateau = plateau_of(X, Y, Z) if GRID_TOP else float(np.median(Y[crown]))
    if SLAB and CRISP and role == 'straight':
        # The plates keep their modelled thickness (the plan's scale over the top 0.55 m),
        # only the face below stretches to the drop: a low Tripo slab would otherwise come
        # out with plates a metre thick.
        s_plan = (L + 0.4) / (X.max() - X.min())
        ub = min(PLATE_BAND / s_plan, 0.5 * (plateau - bottom))  # the plates' band, at the plan's scale
        u = plateau - Y
        t = PLATE_BAND / max(ub, 1e-6)
        k = (depth + PROUD - ub * t) / (plateau - bottom - ub)
        Y = PROUD - np.where(u <= ub, u * t, ub * t + (u - ub) * k)
    elif SLAB:
        sy = (depth + PROUD) / (plateau - bottom)
        Y = (Y - plateau) * sy + PROUD
    else:
        sy = depth / (plateau - bottom)
        Y = (Y - plateau) * sy
        if GRID_TOP:
            Y = np.minimum(Y, 0.0)

    # Plan: the same scale both ways, from the piece's footprint.
    span = np.array([X.max() - X.min(), Z.max() - Z.min()])
    if role == 'straight' and not SLAB:
        natural = span[0] * depth / max(plateau - bottom, 1e-6) - 0.4
        print('%s: %.1f m long at its own proportions (fitted to %.1f m)' % (item['name'], natural, L))
    if role == 'straight':
        s = (L + 0.4) / span[0]
        X = (X - X.min()) * s - 0.2
        Z = (Z - Z.max()) * s
    else:
        s = {'outer': 2.6, 'inner': 4.4}[role] / span.max()
        X = (X - (X.max() + X.min()) / 2) * s
        Z = (Z - (Z.max() + Z.min()) / 2) * s
    top_layer = Y > -0.3
    for f in faces(role):
        ax, sign = f['n']
        P = (X, Z)[ax] * sign
        reg = f['region'](X, Z) & top_layer
        lip = P[reg].max()
        if ax == 0:
            X = X - sign * lip
        else:
            Z = Z - sign * lip
    # Full width at every height: a piece that tapers to a point (a wedge at its foot, a lip
    # chipped short of the end) would leave V-shaped gaps between neighbours, so each far end
    # is stretched, height by height, to reach past its cut plane.
    if role == 'straight':
        lo, hi = per_height(Y, X, np.min), per_height(Y, X, np.max)
        X = -0.2 + (X - lo) / np.maximum(hi - lo, 1e-3) * (L + 0.4)
    else:
        lo = per_height(Y, X, np.min)
        X = np.where(X < 0, X * (BACK + 0.2) / np.maximum(-lo, 0.3), X)
        if role == 'outer':
            lo = per_height(Y, Z, np.min)
            Z = np.where(Z < 0, Z * (BACK + 0.2) / np.maximum(-lo, 0.3), Z)
        else:
            hi = per_height(Y, Z, np.max)
            Z = np.where(Z > 0, Z * (BACK + 0.2) / np.maximum(hi, 0.3), Z)
    # Reach back past the cut planes.
    if role == 'straight':
        if SLAB and Z.min() > -(BACK + 0.15):
            # A slab's deep plate: the front keeps its proportions (the broken edge, the face),
            # only the plain plate behind it is drawn out to the plate's depth.
            z0 = min(-1.2, 0.5 * Z.min())
            k = (-(BACK + 0.15) - z0) / (Z.min() - z0)
            Z = np.where(Z < z0, z0 + (Z - z0) * k, Z)
        elif Z.min() > -(BACK + 0.15):
            Z = np.where(Z < 0, Z * (BACK + 0.15) / -Z.min(), Z)
    elif role == 'outer':
        for ax in (0, 1):
            c = (X, Z)[ax]
            if c.min() > -(BACK + 0.15):
                c = np.where(c < 0, c * (BACK + 0.15) / -c.min(), c)
            X, Z = (c, Z) if ax == 0 else (X, c)
    else:
        if X.min() > -(BACK + 0.15):
            X = np.where(X < 0, X * (BACK + 0.15) / -X.min(), X)
        if Z.max() < BACK + 0.15:
            Z = np.where(Z > 0, Z * (BACK + 0.15) / Z.max(), Z)
        if Z.min() > -(BACK + 0.15):
            Z = np.where(Z < 0, Z * (BACK + 0.15) / -Z.min(), Z)
        if X.max() < BACK + 0.15:
            X = np.where(X > 0, X * (BACK + 0.15) / X.max(), X)

    # Over the drop: the lip stays behind the edge line, bulges within the contract.
    X, Z = clamp_drop(role, X, Y, Z)
    if SLAB and CRISP and role == 'straight':
        Z = undercut(X, Y, Z)

    # The top: flat at 0 behind the lip, its front LIP_FREE m keeping its relief; nothing above 0.
    # Only the top surface flattens (the highest rock of each 0.25 m column, not a cave's ceiling
    # under it), so an undercut stays an undercut.
    d = behind(role, X, Z)
    ix, iz = np.floor(X / 0.25).astype(np.int64), np.floor(Z / 0.25).astype(np.int64)
    key = (ix - ix.min()) * 100000 + (iz - iz.min())
    order = np.argsort(key)
    uniq, start = np.unique(key[order], return_index=True)
    colmax = np.maximum.reduceat(Y[order], start)
    top_of = np.empty_like(Y)
    top_of[order] = np.repeat(colmax, np.diff(np.append(start, len(Y))))
    surface = smoothstep(top_of - 0.35, top_of - 0.15, Y)
    w = smoothstep(LIP_FREE - 0.4, LIP_FREE, d) * smoothstep(-0.9, -0.3, Y) * surface
    if SLAB and CRISP:
        Y = crisp_slab_top(Y, d, surface)
    elif SLAB:
        Y = slab_top(Y, d, surface)
        Y = Y + plate_slabs(item, X, Y, Z, d) * surface
    elif CRISP:
        Y = np.where(Y > -0.9, Y * (1 - w), Y)
        Y = np.minimum(Y, 0.0)
    else:
        Y = np.where(Y > -0.9, Y * (1 - w), Y)
        Y = np.minimum(Y, 0.0)
        Y = Y + lip_relief(item, role, X, Y, Z, d)
    put(obj, np.stack([X, Y, Z], axis=1))


def undercut(X, Y, Z):
    """A crisp slab's face starts UNDERCUT behind its plates' rim: along the run (0.25 m bins,
    eased), the rim's front is the front-most rock in the plates' band; below the band the face
    is held that far behind it, easing in over 0.25 m, so the plates overhang and throw a shadow
    line onto the face."""
    band = Y > PROUD - PLATE_BAND
    ix = np.floor(X / 0.25).astype(np.int64)
    lo = ix.min()
    front = np.full(ix.max() - lo + 1, np.nan)
    for i in np.unique(ix[band]):
        front[i - lo] = Z[band & (ix == i)].max()
    good = ~np.isnan(front)
    if not good.any():
        return Z
    front = np.interp(np.arange(len(front)), np.flatnonzero(good), front[good])
    front = np.convolve(np.pad(front, 1, mode='edge'), np.ones(3) / 3, mode='valid')
    below = smoothstep(PROUD - PLATE_BAND, PROUD - PLATE_BAND - 0.25, Y)
    # The face moves back as a whole (its blocks keep their relief), by how far its front-most
    # rock in each bin stands past the line UNDERCUT behind the rim.
    face = Y < PROUD - PLATE_BAND - 0.25
    ffront = np.full(len(front), np.nan)
    for i in np.unique(ix[face]):
        ffront[i - lo] = Z[face & (ix == i)].max()
    ok = ~np.isnan(ffront)
    if not ok.any():
        return Z
    ffront = np.interp(np.arange(len(ffront)), np.flatnonzero(ok), ffront[ok])
    push = np.maximum(ffront - (front - UNDERCUT), 0.0)
    push = np.convolve(np.pad(push, 2, mode='edge'), np.ones(5) / 5, mode='valid')
    shift = np.interp(X / 0.25 - lo - 0.5, np.arange(len(push)), push)
    return Z - shift * below


def clamp_drop(role, X, Y, Z):
    """The lip stays behind the edge line and the face's bulges within the contract (soft)."""
    lim = allowed(Y)
    for f in faces(role):
        ax, sign = f['n']
        P = (X, Z)[ax] * sign
        if role == 'inner':
            # Each face of the concave corner only over its own half of the drop quadrant
            # (split on its diagonal), or one face's limit would squash the other face.
            mask = ((X < 0.0) & (-X >= Z)) if ax == 1 else ((Z > 0.0) & (Z > -X))
        else:
            mask = np.ones_like(P, bool)
        new = np.where(mask & (P > np.minimum(0.6 * lim, lim)), limit(P, lim), P) * sign
        if ax == 0:
            X = new
        else:
            Z = new
    return X, Z


def per_height(Y, C, reduce):
    """`reduce` of C over 0.25 m height bins, eased over neighbouring bins, read at every Y."""
    edges = np.arange(Y.min(), Y.max() + 0.25, 0.25)
    mids, vals = [], []
    for a in edges:
        sel = (Y >= a) & (Y < a + 0.25)
        if sel.sum() >= 3:
            mids.append(a + 0.125)
            vals.append(reduce(C[sel]))
    vals = np.array(vals)
    if len(vals) >= 3:
        vals = np.convolve(np.pad(vals, 1, mode='edge'), np.ones(3) / 3, mode='valid')
    return np.interp(Y, mids, vals)


def plate_slabs(item, X, Y, Z, d):
    """A slab's plate breaks into a few big slabs: wandering, slanted cracks across it every
    1.6-2.8 m and one wandering crack along it 1.4-2.4 m behind the edge, each slab a few
    centimetres higher or lower than its neighbour (2-10 cm steps), the cracks open grooves.
    Seeded by the piece's name."""
    rng = np.random.default_rng(zlib.crc32(('plate-' + item['name']).encode()))
    ph = rng.uniform(0, 2 * math.pi, 4)
    slope = rng.uniform(-0.35, 0.35)
    xw = X + slope * d + 0.22 * np.sin(1.7 * d + ph[0]) + 0.1 * np.sin(4.3 * d + ph[1])
    dw = d + 0.25 * np.sin(1.3 * X + ph[2]) + 0.1 * np.sin(3.9 * X + ph[3])
    cuts = [-1.5 + rng.uniform(0, 1.0)]
    while cuts[-1] < X.max() + 1.5:
        cuts.append(cuts[-1] + rng.uniform(1.6, 2.8))
    cuts = np.array(cuts)
    k = np.clip(np.searchsorted(cuts, xw) - 1, 0, len(cuts) - 2)
    along = rng.uniform(1.4, 2.4)
    row = (dw > along).astype(np.int64)
    steps = rng.uniform(-0.08, 0.02, (len(cuts), 2))
    dy = steps[k, row]
    gap = np.minimum(np.min(np.abs(xw[:, None] - cuts[None, 1:-1]), axis=1), np.abs(dw - along))
    dy = dy - 0.09 * smoothstep(0.09, 0.0, gap)
    return dy * smoothstep(0.1, 0.4, d) * smoothstep(-0.9, -0.3, Y)


def lip_relief(item, role, X, Y, Z, d):
    """Broken slabs along the lip, the wear of an exposed edge: the top within about a metre of
    the edge breaks into slabs 0.6–1.5 m wide, each stepped down and tilted toward the drop by
    its own amount, with a crack between neighbours. Seeded by the piece's name, so a piece is
    the same every build and no two pieces alike."""
    rng = np.random.default_rng(zlib.crc32(item['name'].encode()))
    # Position along the lip: X for the straight run, the run's arc length round a corner.
    if role == 'straight':
        u = X
    elif role == 'outer':
        u = np.where(X < Z, X, -Z)  # x −2…0 then z 0…−2 as one run
    else:
        u = np.where(Z > -X, Z, X)
    lo, hi = float(u.min()) - 0.5, float(u.max()) + 0.5
    cuts = [lo]
    while cuts[-1] < hi:
        cuts.append(cuts[-1] + rng.uniform(0.6, 1.5))
    cuts = np.array(cuts)
    n = len(cuts) - 1
    drop = rng.uniform(0.0, 0.2, n) * (rng.uniform(0, 1, n) > 0.3)
    tilt = rng.uniform(0.0, 0.1, n)
    reach = rng.uniform(0.5, 1.1, n)
    k = np.clip(np.searchsorted(cuts, u) - 1, 0, n - 1)
    e = reach[k]
    inside = smoothstep(e, e - 0.2, d)
    dy = -(drop[k] + tilt[k] * np.clip(e - d, 0.0, None)) * inside
    # A crack where two slabs meet, deepest at the edge.
    gap = np.min(np.abs(u[:, None] - cuts[None, 1:-1]), axis=1) if n > 1 else np.full_like(u, 9.0)
    dy -= 0.1 * smoothstep(0.1, 0.0, gap) * smoothstep(0.6, 0.1, d)
    return dy * smoothstep(-0.9, -0.2, Y) * (d > -0.05)


def end_profiles(obj, item):
    """The face's front envelope over height bins, in 0.4 m windows along the inside of each
    face (away from its far ends, which Tripo leaves as receding rough breaks): their mean is
    the profile every far end of the family takes, so joins look like the middle of a face."""
    g = get(obj)
    X, Y, Z = g[:, 0], g[:, 1], g[:, 2]
    depth = item['levels'] * 3.0 + 0.3
    bins = np.arange(0.0, -depth - 1e-6, -BIN)
    role, L = item['role'], item.get('length', 4.0)
    windows = {'straight': [(0, (0.8, L - 0.8))],
               'outer': [(0, (-1.6, -0.6)), (1, (-1.6, -0.6))],
               'inner': [(0, (-1.6, -0.6)), (1, (0.6, 1.6))]}[role]
    out = []
    for f, (end_ax, (a, b)) in zip(faces(role), windows):
        ax, sign = f['n']
        P = (X, Z)[ax] * sign
        U = (X, Z)[end_ax]
        for c in np.arange(a, b + 1e-6, 0.4):
            near = np.abs(U - c) < 0.2
            env = np.full(len(bins), np.nan)
            for i, top in enumerate(bins):
                sel = near & (Y <= top) & (Y > top - BIN)
                if sel.any():
                    env[i] = P[sel].max()
            out.append(env)
    return out


def blend_ends(obj, item, canon):
    g = get(obj)
    X, Y, Z = g[:, 0], g[:, 1], g[:, 2]
    depth = item['levels'] * 3.0 + 0.3
    bins = np.arange(0.0, -depth - 1e-6, -BIN)
    for f in faces(item['role']):
        ax, sign = f['n']
        for end_ax, at in f['ends']:
            at = item.get('length', 4.0) if at is None else at
            P = (X, Z)[ax] * sign
            U = (X, Z)[end_ax]
            near = np.abs(U - at) < 0.4
            env = np.full(len(bins), np.nan)
            for i, b in enumerate(bins):
                sel = near & (Y <= b) & (Y > b - BIN)
                if sel.any():
                    env[i] = P[sel].max()
            good = ~np.isnan(env)
            env = np.interp(np.arange(len(bins)), np.flatnonzero(good), env[good])
            # At most 0.4 m either way: a deep alcove at an end is filled part of the way, not
            # dragged out into stretched sheets.
            shift_bins = np.clip(canon - env, -0.4, 0.4)
            # Height bins run downwards: interpolate on −Y.
            shift = np.interp(-Y, -bins, shift_bins)
            w = smoothstep(END_BLEND, 0.0, np.abs(U - at)) * smoothstep(-1.6, -1.0, P)
            P = P + shift * w
            if ax == 0:
                X = P * sign
            else:
                Z = P * sign
    X, Z = clamp_drop(item['role'], X, Y, Z)
    Y = np.minimum(Y, 0.2 if SLAB else 0.0)
    put(obj, np.stack([X, Y, Z], axis=1))


def cut(obj, item):
    """Cuts the far ends and the back on their planes and closes the cuts."""
    role, L = item['role'], item.get('length', 4.0)
    # (game axis, value, keep side +1 = keep greater)
    planes = {
        'straight': [(2, -BACK, 1)] if CRISP else [(0, 0.0, 1), (0, L, -1), (2, -BACK, 1)],
        'outer': [(0, -BACK, 1), (2, -BACK, 1)],
        'inner': [(0, -BACK, 1), (2, BACK, -1), (2, -BACK, 1), (0, BACK, -1)],
    }[role]
    bm = bmesh.new()
    bm.from_mesh(obj.data)
    for axis, at, keep in planes:
        # Game axis → Blender: X → x, Z → −y.
        if axis == 0:
            co, no = (at, 0, 0), (keep, 0, 0)
        else:
            co, no = (0, -at, 0), (0, -keep, 0)
        geom = bm.verts[:] + bm.edges[:] + bm.faces[:]
        res = bmesh.ops.bisect_plane(bm, geom=geom, dist=1e-5, plane_co=co, plane_no=no, clear_inner=True)
        edges = [e for e in res['geom_cut'] if isinstance(e, bmesh.types.BMEdge)]
        boundary = [e for e in edges if e.is_boundary]
        if boundary:
            try:
                filled = bmesh.ops.triangle_fill(bm, edges=boundary, use_beauty=True, use_dissolve=False)
                for f in filled['geom']:
                    if isinstance(f, bmesh.types.BMFace):
                        f.smooth = False
            except Exception as e:  # a cut section too tangled to close stays open
                print('cliff_kit: could not close a cut:', e)
    bm.normal_update()
    bmesh.ops.recalc_face_normals(bm, faces=bm.faces)
    bm.to_mesh(obj.data)
    bm.free()
    obj.data.update()


def bend(obj, turn):
    """Bends a fitted straight piece (x 0…4) into a 45° turn: x −2…0, then 2 m along the turned
    direction, through an arc whose tangent points keep both ends on the run's lines."""
    g = get(obj)
    s, Y, q = g[:, 0] - 2.0, g[:, 1], g[:, 2]
    th = math.radians(45.0)
    r = max(2.5, BACK + 0.5)
    t = r * math.tan(th / 2)
    sgn = -1.0 if turn == 'outer' else 1.0  # outer turns toward the plateau (−Z)
    d2 = np.array([math.cos(th), sgn * math.sin(th)])
    n2 = np.array([-sgn * math.sin(th), math.cos(th)])
    PX = np.empty_like(s)
    PZ = np.empty_like(s)
    NX = np.empty_like(s)
    NZ = np.empty_like(s)
    a = s <= -t
    PX[a], PZ[a], NX[a], NZ[a] = s[a], 0.0, 0.0, 1.0
    b = s >= t
    PX[b], PZ[b] = s[b] * d2[0], s[b] * d2[1]
    NX[b], NZ[b] = n2[0], n2[1]
    c = ~a & ~b
    phi = th * (s[c] + t) / (2 * t)
    PX[c] = -t + r * np.sin(phi)
    PZ[c] = sgn * (r - r * np.cos(phi))
    NX[c], NZ[c] = -sgn * np.sin(phi), np.cos(phi)
    put(obj, np.stack([PX + q * NX, Y, PZ + q * NZ], axis=1))


# --- slab plates ---------------------------------------------------------------------------------

PLATE_TOP = (0.55, 0.36, 0.28)   # a slab plate: dusty warm tan, display values (measured: refs #774332-#8d574b lit)
FACE_RECESS = 0.4                # the block under the plate stands this far behind the plate's rim


def _clip(poly, a, b):
    """Sutherland-Hodgman: the part of polygon `poly` (list of (x, z)) where a·p <= b."""
    out = []
    n = len(poly)
    for i in range(n):
        p, q = poly[i], poly[(i + 1) % n]
        dp, dq = a[0] * p[0] + a[1] * p[1] - b, a[0] * q[0] + a[1] * q[1] - b
        if dp <= 0:
            out.append(p)
        if (dp < 0) != (dq < 0) and dp != dq:
            t = dp / (dp - dq)
            out.append((p[0] + (q[0] - p[0]) * t, p[1] + (q[1] - p[1]) * t))
    return out


def _area(poly):
    return 0.5 * sum(poly[i][0] * poly[(i + 1) % len(poly)][1] - poly[(i + 1) % len(poly)][0] * poly[i][1]
                     for i in range(len(poly)))


def plate_cells(item, L):
    """The plate of a slab straight as 3-5 fractured flagstones, in the plan (x along the wall,
    z out over the drop): a Voronoi split of a ragged outline whose front is a sawtooth of
    straight breaks (corners jutting 0-0.45 m), whose inner end lies 2.5-4 m back at a different
    depth per slab, and whose ends reach 0.2-0.6 m past x = 0 and x = L at angled breaks, so
    neighbours overlap like shingles. Each cell comes back shrunk by half a crack (3-8 cm gaps)."""
    rng = np.random.default_rng(zlib.crc32(('slabs-' + item['name']).encode()))
    xl, xr = -rng.uniform(0.2, 0.6), L + rng.uniform(0.2, 0.6)
    # Front: straight breaks 0.7-1.8 m long meeting at corners that jut by different amounts.
    front = [(xl, rng.uniform(-0.1, 0.25))]
    x = xl
    while True:
        x += rng.uniform(0.7, 1.8)
        if x >= xr - 0.3:
            break
        front.append((x, rng.uniform(-0.15, 0.45)))
    front.append((xr, rng.uniform(-0.1, 0.25)))
    # The inner end: a ragged line 2.6-3.8 m back, neighbouring corners at most 0.6 m apart.
    back = []
    x, depth = xr, rng.uniform(2.6, 3.8)
    while x > xl + 0.3:
        back.append((x, -depth))
        x -= rng.uniform(0.7, 1.6)
        depth = float(np.clip(depth + rng.uniform(-0.6, 0.6), 2.6, 3.8))
    back.append((xl, -depth))
    # Ends: an angled break with one kink, reaching past the piece's end.
    # Ends: a zigzag break, 2-3 straight runs at different angles, so the joint with a
    # neighbour is a ragged crack and never a line across the rim.
    right = [(xr + rng.uniform(-0.35, 0.3), -z) for z in sorted(rng.uniform(0.6, 2.4, int(rng.integers(2, 4))))]
    left = [(xl + rng.uniform(-0.3, 0.35), -z) for z in sorted(rng.uniform(0.6, 2.4, int(rng.integers(2, 4))))[::-1]]
    outline = front + right + back + left
    # Chunky chipped corners along the front: about half its corners lose a triangle.
    chipped = []
    n = len(outline)
    for i, (px, pz) in enumerate(outline):
        if pz > -0.6 and rng.uniform() < 0.5:
            (ax, az), (bx, bz) = outline[i - 1], outline[(i + 1) % n]
            for (qx, qz) in ((ax, az), (bx, bz)):
                dl = math.hypot(qx - px, qz - pz)
                t = min(rng.uniform(0.12, 0.3), 0.4 * dl) / max(dl, 1e-6)
                chipped.append((px + (qx - px) * t, pz + (qz - pz) * t))
            chipped[-2], chipped[-1] = chipped[-2], chipped[-1]
        else:
            chipped.append((px, pz))
    outline = chipped
    if _area(outline) < 0:
        outline = outline[::-1]
    seeds = []
    n_front = int(rng.integers(2, 4))
    for i in range(n_front):
        seeds.append((xl + (xr - xl) * (i + rng.uniform(0.3, 0.7)) / n_front, rng.uniform(-1.3, -0.6)))
    n_back = int(rng.integers(1, 3))
    for i in range(n_back):
        seeds.append((xl + (xr - xl) * (i + rng.uniform(0.3, 0.7)) / n_back, rng.uniform(-3.0, -2.2)))
    def voronoi(seeds):
        out = []
        for i, si in enumerate(seeds):
            cell = list(outline)
            for j, sj in enumerate(seeds):
                if i == j:
                    continue
                a = (sj[0] - si[0], sj[1] - si[1])
                b = (sj[0] ** 2 + sj[1] ** 2 - si[0] ** 2 - si[1] ** 2) / 2
                cell = _clip(cell, a, b)
                if len(cell) < 3:
                    break
            out.append(cell if len(cell) >= 3 else [])
        return out

    # Two Lloyd steps: seeds move to their cells' centres, so the slabs come out chunky
    # 5-7 sided polygons rather than splinters.
    for _ in range(2):
        cells_now = voronoi(seeds)
        seeds = [(sum(p[0] for p in c) / len(c), sum(p[1] for p in c) / len(c)) if c else sd
                 for c, sd in zip(cells_now, seeds)]
    cells = []
    for cell, si in zip(voronoi(seeds), seeds):
        if len(cell) >= 3 and abs(_area(cell)) > 0.05:
            cx = sum(p[0] for p in cell) / len(cell)
            cz = sum(p[1] for p in cell) / len(cell)
            gap = rng.uniform(0.015, 0.04)
            shrunk = []
            for px, pz in cell:
                dx, dz = cx - px, cz - pz
                dl = max(math.hypot(dx, dz), 1e-6)
                shrunk.append((px + dx / dl * gap, pz + dz / dl * gap))
            cells.append((shrunk, si[1] < -2.0))
    return cells, rng


def build_plate(item, L):
    """The slab plate of a straight as its own object: each flagstone a crisp prism, flat-shaded,
    its own plane (tilted 1-4 degrees), its own height (5-15 cm steps; back slabs dipping to just
    under the ground at their inner end), 0.28-0.4 m thick with a thin bevel, coloured per slab
    (value +-6 %, a small hue shift), lighter along its bevel, darker down its sides."""
    cells, rng = plate_cells(item, L)
    verts, faces, cols = [], [], []
    for poly, is_back in cells:
        if _area(poly) < 0:
            poly = poly[::-1]
        cx = sum(p[0] for p in poly) / len(poly)
        cz = sum(p[1] for p in poly) / len(poly)
        ang = rng.uniform(0, 2 * math.pi)
        slope = math.tan(math.radians(rng.uniform(1.0, 4.0)))
        gx, gz = slope * math.cos(ang), slope * math.sin(ang)
        h = rng.uniform(0.04, 0.17)
        if is_back:
            # The inner slabs dip to just under the ground at their back edge.
            zmin = min(p[1] for p in poly)
            gz = (h + 0.03) / max(cz - zmin, 0.3)
            gx *= 0.5
        # Never above 0.2 (the contract): a tilted slab sinks until its highest corner is there.
        peak = max(h + gx * (px - cx) + gz * (pz - cz) for px, pz in poly)
        if peak > 0.18:
            h -= peak - 0.18
        thick = rng.uniform(0.28, 0.4)
        bevel = 0.05
        top = lambda x, z: h + gx * (x - cx) + gz * (z - cz)
        inset = []
        for px, pz in poly:
            dx, dz = cx - px, cz - pz
            dl = max(math.hypot(dx, dz), 1e-6)
            inset.append((px + dx / dl * bevel, pz + dz / dl * bevel))
        tint = np.array(PLATE_TOP) * rng.uniform(0.94, 1.06) * np.array([1.0, rng.uniform(0.96, 1.04), rng.uniform(0.94, 1.06)])
        n = len(poly)

        def face(points, colour):
            base = len(verts)
            verts.extend(points)
            faces.append(list(range(base, base + len(points))))
            cols.extend([colour] * len(points))

        face([(x, top(x, z), z) for x, z in inset], tint)
        for i in range(n):
            j = (i + 1) % n
            (ax, az), (bx, bz) = poly[i], poly[j]
            (iax, iaz), (ibx, ibz) = inset[i], inset[j]
            face([(ax, top(ax, az) - bevel, az), (bx, top(bx, bz) - bevel, bz),
                  (ibx, top(ibx, ibz), ibz), (iax, top(iax, iaz), iaz)], np.minimum(tint * 1.12, 1.0))
            face([(ax, top(ax, az) - thick, az), (bx, top(bx, bz) - thick, bz),
                  (bx, top(bx, bz) - bevel, bz), (ax, top(ax, az) - bevel, az)], tint * 0.62)
        face([(x, top(x, z) - thick, z) for x, z in poly[::-1]], tint * 0.4)
    mesh = bpy.data.meshes.new('plate')
    mesh.from_pydata([tuple(v) for v in to_blender(np.array(verts, dtype=np.float64))], [], faces)
    mesh.validate()
    for poly in mesh.polygons:
        poly.use_smooth = False
    attr = mesh.color_attributes.new('COLOR_0', 'FLOAT_COLOR', 'POINT')
    rgba = np.concatenate([np.clip(np.array(cols), 0, 1), np.ones((len(cols), 1))], axis=1)
    attr.data.foreach_set('color', rgba.astype(np.float32).ravel())
    mesh.normals_split_custom_set([(0, 0, 0)] * len(mesh.loops)) if False else None
    obj = bpy.data.objects.new('plate', mesh)
    bpy.context.scene.collection.objects.link(obj)
    bm = bmesh.new()
    bm.from_mesh(mesh)
    bmesh.ops.recalc_face_normals(bm, faces=bm.faces)
    bm.to_mesh(mesh)
    bm.free()
    return obj


def slab_face(obj):
    """The block under a slab plate: its own top (Tripo's plate) cut away under the plate's
    bottom, and its face held FACE_RECESS behind the edge line, so the plate overhangs it."""
    cut_planes(obj, [(1, -0.25, -1)])  # keep y below −0.25 (axis 1: game Y)
    g = get(obj)
    X, Y, Z = g[:, 0], g[:, 1], g[:, 2]
    Z = np.minimum(Z, -FACE_RECESS + 0.12 * np.sin(1.9 * X) * smoothstep(-0.6, -1.5, Y))
    put(obj, np.stack([X, Y, Z], axis=1))


# --- output ------------------------------------------------------------------------------------

def orient_outward(bm):
    """Turns outward every face that looks into the rock. Where the fit welds two layers
    together (a plate's underside pressed against its top) the surface stops being orientable
    and `recalc_face_normals` leaves whole strips facing in; a bake then reads them as holes.
    A closed solid's face never sees open space behind it, so a face that does, and sees rock
    ahead, is turned. Returns the number of faces turned."""
    from mathutils.bvhtree import BVHTree
    bm.faces.ensure_lookup_table()
    tree = BVHTree.FromBMesh(bm)
    turn = []
    for f in bm.faces:
        c, n = f.calc_center_median(), f.normal
        if n.length_squared < 0.5:
            continue
        if tree.ray_cast(c - n * 1e-3, -n, 30.0)[0] is None and tree.ray_cast(c + n * 1e-3, n, 30.0)[0] is not None:
            turn.append(f)
    if turn:
        bmesh.ops.reverse_faces(bm, faces=turn)
    return len(turn)


def close_mesh(obj):
    """Makes the fitted piece a closed solid, so no light leaks through it: welds the vertices
    Tripo split along UV seams, fills every hole left (the cut ends and back, any gap) with
    faces marked `kit_fill`, collapses or flips sliver triangles (area under 1 % of the longest
    edge squared), and turns every face outward. Prints the open and non-manifold edges left."""
    me = obj.data
    bm = bmesh.new()
    bm.from_mesh(me)
    fill = bm.faces.layers.int.get('kit_fill') or bm.faces.layers.int.new('kit_fill')
    bmesh.ops.remove_doubles(bm, verts=bm.verts, dist=5e-4)

    def fill_holes():
        before = set(bm.faces)
        boundary = [e for e in bm.edges if e.is_boundary]
        if boundary:
            bmesh.ops.holes_fill(bm, edges=boundary, sides=0)
        # Loops holes_fill leaves (it refuses some): one face per loop, walked in order.
        remaining = [e for e in bm.edges if e.is_boundary]
        done = set()
        for start in remaining:
            if start in done:
                continue
            loop, v, e = [], start.verts[0], start
            while e is not None and e not in done:
                done.add(e)
                loop.append(v)
                v = e.other_vert(v)
                e = next((x for x in v.link_edges if x.is_boundary and x not in done), None)
            if len(loop) >= 3:
                try:
                    bm.faces.new(loop)
                except ValueError:
                    pass
        new = [f for f in bm.faces if f not in before]
        for f in new:
            f[fill] = 1
            f.smooth = False
        big = [f for f in new if len(f.verts) > 3]
        if big:
            res = bmesh.ops.triangulate(bm, faces=big, quad_method='BEAUTY', ngon_method='BEAUTY')
            for f in res['faces']:
                f[fill] = 1
                f.smooth = False

    fill_holes()
    # Slivers: a needle loses its shortest edge, a flat cap has its longest edge turned.
    for _ in range(6):
        bm.faces.ensure_lookup_table()
        needles, caps = [], []
        for f in bm.faces:
            if len(f.verts) != 3:
                continue
            lengths = sorted((e.calc_length(), i) for i, e in enumerate(f.edges))
            longest = lengths[-1][0]
            if longest <= 0 or f.calc_area() >= 0.01 * longest * longest:
                continue
            if lengths[0][0] < 0.25 * longest:
                needles.append(f.edges[lengths[0][1]])
            else:
                caps.append(f.edges[lengths[-1][1]])
        if not needles and not caps:
            break
        seen, collapse = set(), []
        for e in needles:
            if e.is_valid and not (set(e.verts) & seen):
                collapse.append(e)
                seen.update(e.verts)
        if collapse:
            bmesh.ops.collapse(bm, edges=collapse, uvs=True)
        caps = list({e for e in caps if e.is_valid and len(e.link_faces) == 2})
        if caps:
            bmesh.ops.rotate_edges(bm, edges=caps, use_ccw=False)
        bmesh.ops.dissolve_degenerate(bm, dist=1e-5, edges=bm.edges)
    # What collapsing opened or fanned: an edge with more than two faces keeps its two
    # largest, then the holes close again.
    for _ in range(3):
        bmesh.ops.remove_doubles(bm, verts=bm.verts, dist=5e-4)
        bmesh.ops.dissolve_degenerate(bm, dist=1e-5, edges=bm.edges)
        extra, known = set(), {}
        for f in bm.faces:
            # A face lying on another (the same corners): one goes; both, when they hang off
            # the surface as a fin (an edge only the two of them share).
            key = frozenset(f.verts)
            twin = known.setdefault(key, f)
            if twin is f:
                continue
            extra.add(f)
            if any(set(e.link_faces) <= {f, twin} for e in f.edges):
                extra.add(twin)
        for e in bm.edges:
            around = [f for f in e.link_faces if f not in extra]
            if len(around) > 2:
                extra.update(sorted(around, key=lambda f: f.calc_area())[:-2])
        if extra:
            bmesh.ops.delete(bm, geom=list(extra), context='FACES')
        if not extra and not any(e.is_boundary for e in bm.edges):
            break
        fill_holes()
    bmesh.ops.recalc_face_normals(bm, faces=bm.faces)
    # recalc can settle on inward normals for a shell it can't close; a solid's volume is positive.
    if bm.calc_volume(signed=True) < 0:
        bmesh.ops.reverse_faces(bm, faces=bm.faces)
    turned = orient_outward(bm)
    open_edges = sum(1 for e in bm.edges if len(e.link_faces) == 1)
    multi = sum(1 for e in bm.edges if len(e.link_faces) > 2)
    slivers = 0
    for f in bm.faces:
        longest = max(e.calc_length() for e in f.edges)
        if f.calc_area() < 0.01 * longest * longest:
            slivers += 1
    bm.to_mesh(me)
    bm.free()
    me.update()
    print('closed: %d open edges, %d non-manifold edges, %d slivers, %d faces turned outward, %d triangles' % (
        open_edges, multi, slivers, turned, sum(len(p.vertices) - 2 for p in me.polygons)))
    return open_edges + multi


def to_display(c):
    return np.where(c <= 0.0031308, c * 12.92, 1.055 * np.power(np.clip(c, 0.0, None), 1 / 2.4) - 0.055)


def sample(img, uv):
    """Bilinear, wrapping samples of `img` at loop UVs, in the image's stored values (an
    8-bit image's are its sRGB bytes; a float image's are linear and come back display-encoded
    when the image is colour, not data)."""
    px = materials.read(img)
    h, w = px.shape[:2]
    x = np.mod(uv[:, 0], 1.0) * w - 0.5
    y = np.mod(uv[:, 1], 1.0) * h - 0.5
    x0, y0 = np.floor(x).astype(np.int64), np.floor(y).astype(np.int64)
    fx, fy = (x - x0)[:, None], (y - y0)[:, None]
    x0, y0 = x0 % w, y0 % h
    x1, y1 = (x0 + 1) % w, (y0 + 1) % h
    out = (px[y0, x0] * (1 - fx) * (1 - fy) + px[y0, x1] * fx * (1 - fy)
           + px[y1, x0] * (1 - fx) * fy + px[y1, x1] * fx * fy)
    if img.is_float and img.colorspace_settings.name not in ('Non-Color', 'Raw', 'Linear Rec.709 (Non-Color)'):
        out[:, :3] = to_display(out[:, :3])
    return out


def bake_vertex_colour(obj):
    """COLOR_0 for the renderer's rock pass, which can't sample each piece's own textures
    (WebGPU's texture limit): the piece's albedo times its baked occlusion, in display (sRGB)
    values, sampled at every corner's UV, at the fitted mesh's own density. Stored as a float
    colour attribute, which the glTF exporter writes as it is."""
    me = obj.data
    uv_layer = me.uv_layers.active
    if uv_layer is None:
        return
    n = len(me.loops)
    uv = np.empty(n * 2, np.float32)
    uv_layer.data.foreach_get('uv', uv)
    uv = uv.reshape(-1, 2)
    loop_mat = np.empty(n, np.int64)
    poly_mat = np.empty(len(me.polygons), np.int64)
    me.polygons.foreach_get('material_index', poly_mat)
    starts = np.empty(len(me.polygons), np.int64)
    counts = np.empty(len(me.polygons), np.int64)
    me.polygons.foreach_get('loop_start', starts)
    me.polygons.foreach_get('loop_total', counts)
    loop_mat = np.repeat(poly_mat, counts)
    rgb = np.ones((n, 3), np.float32)
    for i, mat in enumerate(me.materials):
        sel = loop_mat == i
        if mat is None or not mat.use_nodes or not sel.any():
            continue
        base = materials._base_image(mat)
        if base is not None:
            rgb[sel] = sample(base, uv[sel])[:, :3]
        if materials.has_occlusion(mat):
            node, factor, channel = materials._trace(materials._gltf_output(mat).inputs['Occlusion'])
            if node is not None and node.image is not None:
                ao = sample(node.image, uv[sel])[:, 0]
                rgb[sel] *= np.clip(ao, 0.0, 1.0)[:, None]
    # Filled faces (cut ends, back, holes) have no real UVs: they take the colour of the
    # nearest textured corners.
    fill = me.attributes.get('kit_fill')
    if fill is not None:
        flags = np.empty(len(me.polygons), np.int32)
        fill.data.foreach_get('value', flags)
        loop_fill = np.repeat(flags, counts) == 1
        if loop_fill.any() and (~loop_fill).any():
            import mathutils.kdtree
            loop_vert = np.empty(n, np.int64)
            me.loops.foreach_get('vertex_index', loop_vert)
            co = np.empty(len(me.vertices) * 3, np.float32)
            me.vertices.foreach_get('co', co)
            co = co.reshape(-1, 3)
            known = np.flatnonzero(~loop_fill)
            tree = mathutils.kdtree.KDTree(len(known))
            for k, li in enumerate(known):
                tree.insert(co[loop_vert[li]], k)
            tree.balance()
            for li in np.flatnonzero(loop_fill):
                found = tree.find_n(co[loop_vert[li]], 8)
                w = np.array([1.0 / max(d, 1e-3) for _, _, d in found])
                c = np.array([rgb[known[k]] for _, k, _ in found])
                rgb[li] = (c * w[:, None]).sum(axis=0) / w.sum()
    for a in [a for a in me.color_attributes if a.name == 'COLOR_0']:
        me.color_attributes.remove(a)
    attr = me.color_attributes.new('COLOR_0', 'FLOAT_COLOR', 'CORNER')
    rgba = np.concatenate([np.clip(rgb, 0.0, 1.0), np.ones((n, 1), np.float32)], axis=1)
    attr.data.foreach_set('color', rgba.ravel())
    me.color_attributes.active_color = attr
    me.color_attributes.render_color_index = me.color_attributes.find('COLOR_0')
    print('vertex colour: mean %s' % np.round(rgb.mean(axis=0), 3).tolist())


def save_and_export(folder):
    os.makedirs(folder, exist_ok=True)
    textured = any(n.type == 'TEX_IMAGE' for m in bpy.data.materials if m.users and m.node_tree
                   for n in m.node_tree.nodes)
    if textured:
        materials.bake_occlusion()
    bpy.ops.wm.save_as_mainfile(filepath=os.path.join(folder, 'source.blend'))
    if os.path.exists(os.path.join(folder, 'source.blend1')):
        os.remove(os.path.join(folder, 'source.blend1'))
    bpy.ops.export_scene.gltf(filepath=os.path.join(folder, 'geometry.glb'), export_format='GLB',
                              export_yup=True, export_apply=True,
                              export_image_format='AUTO' if textured else 'JPEG',
                              export_jpeg_quality=90, export_vertex_color='ACTIVE')


# --- big forms ---------------------------------------------------------------------------------

VOXEL = 0.12          # remesh cell: chips and slivers smaller than this fuse into the mass
TRIM = 0.3            # the remesh rounds a cut; this much is trimmed off each cut and stretched back
BUDGET = {1: 2300, 2: 2900}   # triangles of a consolidated straight (corners take 1.15 of it)
# A crisp piece's triangles, by role (both families): the rim's silhouette and the big cracks are
# geometry, chips and small cracks live in its normal map. Every piece is baked per placement,
# so its vertices count as much: about 1.25 a triangle (few UV charts, few hard edges).
CRISP_BUDGET = {'straight': 2000, 'outer': 2500, 'inner': 2500, 'diagonal': 2500}
ROCK = (0.46, 0.29, 0.21)     # the kit's sandstone in display values, under its occlusion (0.8x of the first set)
SLAB_TOP = (0.28, 0.17, 0.13)  # a slab top: dusty mauve-brown, near the sand in value (target C)
SLAB_FACE = (0.12, 0.065, 0.06) # the face below the plates: near-black maroon in game
DUST = (0.25, 0.16, 0.10)      # sand settled in a plate's hollows


def remesh_smooth(obj):
    """Big forms first (Jiri: "they look super fragmented"): a voxel remesh fuses chips and
    slivers into solid volumes, a volume-keeping smooth rounds them into broad surfaces."""
    bpy.context.view_layer.objects.active = obj
    obj.select_set(True)
    mod = obj.modifiers.new('remesh', 'REMESH')
    mod.mode = 'VOXEL'
    mod.voxel_size = VOXEL
    mod.adaptivity = 0.0
    bpy.ops.object.modifier_apply(modifier=mod.name)
    mod = obj.modifiers.new('smooth', 'LAPLACIANSMOOTH')
    mod.iterations = SMOOTH
    mod.lambda_factor = 0.4
    mod.use_volume_preserve = True
    bpy.ops.object.modifier_apply(modifier=mod.name)


def retop(obj, role):
    """The top again after a remesh: flat at 0 behind the lip, nothing above it, the lip and
    face within the contract."""
    g = get(obj)
    X, Y, Z = g[:, 0], g[:, 1], g[:, 2]
    d = behind(role, X, Z)
    w = smoothstep(LIP_FREE - 0.4, LIP_FREE, d) * smoothstep(-0.9, -0.3, Y)
    if SLAB:
        Y = np.minimum(Y, 0.2)  # the plate keeps its slabs and cracks
    else:
        Y = np.where(Y > -0.9, Y * (1 - w), Y)
        Y = np.minimum(Y, 0.0)
    X, Z = clamp_drop(role, X, Y, Z)
    put(obj, np.stack([X, Y, Z], axis=1))


def to_budget(obj, item, keep_uv=False):
    """Decimates to the piece's budget and gives it one plain rock material (no textures: the
    piece shades by COLOR_0 and the strata). `keep_uv` keeps the textures for a colour bake
    (`strip_to_rock` after it)."""
    role = item['role']
    if CRISP:
        # A little under the budget: closing the reduced mesh adds a few triangles back.
        target = CRISP_BUDGET[role] * 0.97
    else:
        target = BUDGET[item['levels']] * (1.0 if role == 'straight' else 1.15)
    if CRISP:
        # Triangles go where the camera looks: what nobody sees gives its own up first.
        reduce_unseen(obj, CRISP_BUDGET[role] * UNSEEN_SHARE)
    tris = sum(len(p.vertices) - 2 for p in obj.data.polygons)
    if tris > target:
        bpy.context.view_layer.objects.active = obj
        mod = obj.modifiers.new('decimate', 'DECIMATE')
        mod.ratio = target / tris
        mod.use_collapse_triangulate = True
        bpy.ops.object.modifier_apply(modifier=mod.name)
    if keep_uv:
        return
    for p in obj.data.polygons:
        # A slab's plate is flat-shaded, a crisp slab of rock, not a soft field of gradients.
        p.use_smooth = not (SLAB and p.normal.z > 0.9)
    strip_to_rock(obj)


UNSEEN_SHARE = 0.1   # of a crisp piece's budget: the triangles left to what nobody sees


def mark_behind(obj, role):
    """Stores, per vertex, how far it lies behind its lip line (`kit_behind`, metres), while the
    piece is still straight: a bent diagonal and a corner's second arm keep the right depth for
    the reduction's weights, the charts and the stone grade."""
    g = get(obj)
    att = obj.data.attributes.get('kit_behind') or obj.data.attributes.new('kit_behind', 'FLOAT', 'POINT')
    att.data.foreach_set('value', behind(role, g[:, 0], g[:, 2]).astype(np.float32))


def behind_of(obj):
    """Per vertex: `kit_behind` (else the straight piece's depth, game −Z)."""
    att = obj.data.attributes.get('kit_behind')
    out = np.empty(len(obj.data.vertices), np.float32)
    if att is not None and att.domain == 'POINT':
        att.data.foreach_get('value', out)
        return out
    return get(obj)[:, 2].astype(np.float32) * -1.0


def unseen(obj):
    """Per vertex, whether nobody sees it: more than 1.2 m behind the edge below the plate (the
    block's back, the plate's underside behind the face; the ground and the neighbours cover
    them) or at the foot, under the lower ground."""
    g = get(obj)
    Y = g[:, 1]
    d = behind_of(obj)
    return ((Y < -0.75) & (d > 1.2)) | (Y < float(Y.min()) + 0.3)


def reduce_unseen(obj, allowance):
    """Reduces the faces nobody sees (`unseen`) to about `allowance` triangles, their border
    with the rest left as it is, so the piece's budget goes to its rim, plates and face."""
    me = obj.data
    mask = unseen(obj)
    bm = bmesh.new()
    bm.from_mesh(me)
    count = 0
    for f in bm.faces:
        f.select_set(False)
    for v in bm.verts:
        v.select_set(bool(mask[v.index]))
    bm.select_mode = {'VERT'}
    bm.select_flush_mode()
    count = sum(len(f.verts) - 2 for f in bm.faces if all(mask[v.index] for v in f.verts))
    bm.to_mesh(me)
    bm.free()
    if count <= allowance:
        return
    bpy.ops.object.select_all(action='DESELECT')
    obj.select_set(True)
    bpy.context.view_layer.objects.active = obj
    bpy.ops.object.mode_set(mode='EDIT')
    bpy.ops.mesh.select_mode(type='VERT')
    bpy.ops.mesh.decimate(ratio=allowance / count)
    bpy.ops.object.mode_set(mode='OBJECT')
    after = sum(len(p.vertices) - 2 for p in me.polygons)
    print('unseen: %d triangles of the unseen reduced, %d left in the piece' % (count, after))


def strip_to_rock(obj):
    """One plain rock material, no textures or UVs: the piece shades by COLOR_0 and the strata."""
    mat = bpy.data.materials.new('rock')
    mat.use_nodes = True
    bsdf = mat.node_tree.nodes['Principled BSDF']
    bsdf.inputs['Base Color'].default_value = (1, 1, 1, 1)
    bsdf.inputs['Roughness'].default_value = 0.85
    bsdf.inputs['Metallic'].default_value = 0.0
    obj.data.materials.clear()
    obj.data.materials.append(mat)
    for uv in list(obj.data.uv_layers):
        obj.data.uv_layers.remove(uv)


def consolidate(obj, item):
    """`remesh_smooth` for a piece already cut (from its source.blend): the remesh's rounded
    cuts are trimmed TRIM inside and stretched back to the contract's planes, then `retop`."""
    remesh_smooth(obj)
    role, L = item['role'], item.get('length', 4.0)
    planes = {
        'straight': [(0, TRIM, 1), (0, L - TRIM, -1), (2, -BACK + TRIM, 1)],
        'outer': [(0, -BACK + TRIM, 1), (2, -BACK + TRIM, 1)],
        'inner': [(0, -BACK + TRIM, 1), (2, BACK - TRIM, -1), (2, -BACK + TRIM, 1), (0, BACK - TRIM, -1)],
    }[role]
    cut_planes(obj, planes)
    g = get(obj)
    X, Y, Z = g[:, 0], g[:, 1], g[:, 2]
    k = BACK / (BACK - TRIM)
    if role == 'straight':
        X = (X - TRIM) * L / (L - 2 * TRIM)
        Z = np.where(Z < 0, Z * k, Z)
    elif role == 'outer':
        X = np.where(X < 0, X * k, X)
        Z = np.where(Z < 0, Z * k, Z)
    else:
        X = X * k
        Z = Z * k
    put(obj, np.stack([X, Y, Z], axis=1))
    retop(obj, role)
    close_mesh(obj)
    to_budget(obj, item)
    close_mesh(obj)


SMOOTH = 1


def cut_planes(obj, planes):
    """Cuts on planes (game axis, value, keep side), dropping the outside, leaving holes."""
    bm = bmesh.new()
    bm.from_mesh(obj.data)
    for axis, at, keep in planes:
        if axis == 0:
            co, no = (at, 0, 0), (keep, 0, 0)
        elif axis == 1:
            co, no = (0, 0, at), (0, 0, keep)
        else:
            co, no = (0, -at, 0), (0, -keep, 0)
        geom = bm.verts[:] + bm.edges[:] + bm.faces[:]
        bmesh.ops.bisect_plane(bm, geom=geom, dist=1e-5, plane_co=co, plane_no=no, clear_inner=True)
    bm.to_mesh(obj.data)
    bm.free()
    obj.data.update()


def vertex_texture_value(obj):
    """Per vertex: the value of the piece's base colour texture, averaged over its corners
    (1 where a vertex has none)."""
    me = obj.data
    n = len(me.loops)
    lum = np.full(n, np.nan)
    uv_layer = me.uv_layers.active
    if uv_layer is not None:
        uv = np.empty(n * 2, np.float32)
        uv_layer.data.foreach_get('uv', uv)
        uv = uv.reshape(-1, 2)
        counts = np.empty(len(me.polygons), np.int64)
        me.polygons.foreach_get('loop_total', counts)
        poly_mat = np.empty(len(me.polygons), np.int64)
        me.polygons.foreach_get('material_index', poly_mat)
        loop_mat = np.repeat(poly_mat, counts)
        for i, mat in enumerate(me.materials):
            sel = loop_mat == i
            if mat is None or not mat.use_nodes or not sel.any():
                continue
            base = materials._base_image(mat)
            if base is not None:
                lum[sel] = sample(base, uv[sel])[:, :3] @ np.array([0.30, 0.55, 0.15])
    loop_vert = np.empty(n, np.int64)
    me.loops.foreach_get('vertex_index', loop_vert)
    ok = ~np.isnan(lum)
    tot = np.bincount(loop_vert[ok], lum[ok], minlength=len(me.vertices))
    cnt = np.bincount(loop_vert[ok], minlength=len(me.vertices))
    return np.where(cnt > 0, tot / np.maximum(cnt, 1), 1.0)


def crisp_plates(obj, item):
    """A crisp slab's top as real flagstones: Tripo's top is split into plates along its deep
    cracks (dark in its texture or sunk in its form), each plate turned to its own tilt (1–4°)
    and level (a step of up to ±4 cm) with its worn relief kept (dishes, crowns, flaked steps,
    up to 7 cm), and the cracks sunk 5 cm below the plates either side, so they read as dark
    gaps, not soft grooves."""
    bm = bmesh.new()
    bm.from_mesh(obj.data)
    bmesh.ops.remove_doubles(bm, verts=bm.verts, dist=5e-4)
    bm.to_mesh(obj.data)
    bm.free()
    me = obj.data
    me.update()
    g = get(obj)
    X, Y, Z = g[:, 0], g[:, 1], g[:, 2]
    nv = len(X)
    vn = np.empty(nv * 3)
    me.vertices.foreach_get('normal', vn)
    up = vn.reshape(-1, 3)[:, 2]  # Blender Z is up
    ev = np.empty(len(me.edges) * 2, np.int64)
    me.edges.foreach_get('vertices', ev)
    ev = ev.reshape(-1, 2)
    lum = vertex_texture_value(obj)
    top = (up > 0.55) & (Y > -0.45) & (-Z > 0.05)
    # Cracks: darker than the plates around them, or sunk below them.
    nb_sum = np.bincount(ev[:, 0], lum[ev[:, 1]], nv) + np.bincount(ev[:, 1], lum[ev[:, 0]], nv)
    nb_cnt = np.bincount(ev[:, 0], minlength=nv) + np.bincount(ev[:, 1], minlength=nv)
    local = lum.copy()
    for _ in range(12):
        nb_sum = np.bincount(ev[:, 0], local[ev[:, 1]], nv) + np.bincount(ev[:, 1], local[ev[:, 0]], nv)
        local = (local + nb_sum) / (1 + nb_cnt)
    hy = Y.copy()
    for _ in range(12):
        nb_sum = np.bincount(ev[:, 0], hy[ev[:, 1]], nv) + np.bincount(ev[:, 1], hy[ev[:, 0]], nv)
        hy = (hy + nb_sum) / (1 + nb_cnt)
    crack = top & ((lum < 0.68 * local) | (Y < hy - 0.06))
    # Grow the cracks by one ring, so plates part cleanly.
    grow = crack.copy()
    a, b = ev[:, 0], ev[:, 1]
    grow[a[crack[b] & top[a]]] = True
    grow[b[crack[a] & top[b]]] = True
    crack = grow
    plate = top & ~crack
    # Plates: connected parts of the top without cracks.
    lab = np.where(plate, np.arange(nv), -1)
    both = plate[a] & plate[b]
    ea, eb = a[both], b[both]
    for _ in range(400):
        m = np.minimum(lab[ea], lab[eb])
        new = lab.copy()
        np.minimum.at(new, ea, m)
        np.minimum.at(new, eb, m)
        new[plate] = new[new[plate]]  # pointer jumping: labels are plate vertices
        if np.array_equal(new, lab):
            break
        lab = new
    ids, inverse, size = np.unique(lab[plate], return_inverse=True, return_counts=True)
    rng = np.random.default_rng(zlib.crc32(('plates-' + item['name']).encode()))
    newY = Y.copy()
    kept = 0
    plate_id = np.full(nv, -1)
    pv = np.flatnonzero(plate)
    for k, (pid, n) in enumerate(zip(ids, size)):
        sel = pv[inverse == k]
        if n < 40:
            crack[sel] = True
            continue
        kept += 1
        plate_id[sel] = kept
        A = np.stack([X[sel], Z[sel], np.ones(len(sel))], axis=1)
        coef, *_ = np.linalg.lstsq(A, Y[sel], rcond=None)
        gx, gz = coef[0], coef[1]
        slope = math.hypot(gx, gz)
        lo, hi = math.tan(math.radians(1.0)), math.tan(math.radians(4.0))
        if slope < 1e-6:
            ang = rng.uniform(0, 2 * math.pi)
            gx, gz, slope = math.cos(ang) * lo, math.sin(ang) * lo, lo
        f = min(max(slope, lo), hi) / slope
        gx, gz = gx * f, gz * f
        cx, cz = X[sel].mean(), Z[sel].mean()
        fitted = coef[0] * X[sel] + coef[1] * Z[sel] + coef[2]
        relief = np.clip(Y[sel] - fitted, -0.07, 0.07)  # dishes, crowns, flaked steps: kept
        c0 = float(np.median(Y[sel])) + rng.uniform(-0.04, 0.04)
        newY[sel] = c0 + gx * (X[sel] - cx) + gz * (Z[sel] - cz) + relief
    # Cracks: below the lowest plate next to them.
    cr = np.flatnonzero(crack)
    floor = np.where(plate_id > 0, newY, np.inf)
    for _ in range(6):
        nb_min = np.full(nv, np.inf)
        np.minimum.at(nb_min, a, floor[b])
        np.minimum.at(nb_min, b, floor[a])
        floor = np.where(plate_id > 0, newY, np.minimum(floor, nb_min))
    has = np.isfinite(floor[cr])
    newY[cr[has]] = np.minimum(Y[cr[has]], floor[cr[has]] - 0.05)
    newY = np.minimum(newY, 0.2)
    put(obj, np.stack([X, newY, Z], axis=1))
    # Each plate's id for its colour.
    att = me.attributes.get('kit_plate') or me.attributes.new('kit_plate', 'INT', 'POINT')
    att.data.foreach_set('value', plate_id.astype(np.int32))
    print('crisp plates: %d plates, %d crack vertices of %d on top' % (kept, int(crack.sum()), int(top.sum())))


TEXTURE = 1024   # kit piece textures: exactly this square (the rock pass's tile arrays)


# The kit's stone, by what a texel is: plate tops a little darker than the lit sand beside them
# and of its hue in game (the references' slabs against their sand, per linear channel about
# 0.75, 0.8, 1.05, measured under the low sun of views C and D; the masses' fallen plates take
# the same target), rims and shoulders a mid tone, the face dark; the dark lives in the cracks
# and under the rims, never on the tops. The Charred light is pink-violet and turns a dull colour
# far more than the saturated sand, so the tops' albedo sits yellower than they read. Judged in
# game under the Charred light (D130).
STONE_TOP = '#7d572e'
STONE_COOL = '#755633'   # the tops' greyer patches (the mottling drifts toward it)
STONE_EDGE = '#af884e'   # a broken edge catching the light: the bevel along rims and plate steps
STONE_RIM = '#62341e'
STONE_FACE = '#4a2520'
STONE_DUST = '#9a6833'   # the ground's sand, over a plate's back third
STONE_PALE = '#9f7a41'   # pale dust settled in hollows and drifts
STONE_VALUE = 0.342      # the tops' median luma (display values), whatever the weathering does
STONE_CONTRAST = 1.3
STONE_GRAIN = 0.06       # fine grain: texel value varies by about this much (weathered, pitted stone)


def texel_attributes(obj, size):
    """Per texel of the piece's UV layout: how far the surface faces up (the reduced piece's
    face normal Z), how far it lies behind the edge line (`kit_behind`), its position (Blender
    x, y, z; z is the height), and which texels are covered; spread a few texels past each
    island so filtering finds the same values. Returns (up, behind, position[3], cover)."""
    me = obj.data
    me.calc_loop_triangles()
    uv = np.empty(len(me.loops) * 2, np.float32)
    me.uv_layers.active.data.foreach_get('uv', uv)
    uv = uv.reshape(-1, 2) * size - 0.5
    co = np.empty(len(me.vertices) * 3, np.float32)
    me.vertices.foreach_get('co', co)
    co = co.reshape(-1, 3)
    depth = behind_of(obj)
    out = np.zeros((5, size, size), np.float32)
    cover = np.zeros((size, size), bool)
    for t in me.loop_triangles:
        a, b, c = (uv[i] for i in t.loops)
        x0, x1 = int(max(math.floor(min(a[0], b[0], c[0])), 0)), int(min(math.ceil(max(a[0], b[0], c[0])), size - 1))
        y0, y1 = int(max(math.floor(min(a[1], b[1], c[1])), 0)), int(min(math.ceil(max(a[1], b[1], c[1])), size - 1))
        den = (b[1] - c[1]) * (a[0] - c[0]) + (c[0] - b[0]) * (a[1] - c[1])
        if x1 < x0 or y1 < y0 or abs(den) < 1e-9:
            continue
        xs, ys = np.meshgrid(np.arange(x0, x1 + 1, dtype=np.float32), np.arange(y0, y1 + 1, dtype=np.float32))
        u = ((b[1] - c[1]) * (xs - c[0]) + (c[0] - b[0]) * (ys - c[1])) / den
        v = ((c[1] - a[1]) * (xs - c[0]) + (a[0] - c[0]) * (ys - c[1])) / den
        inside = (u >= -0.02) & (v >= -0.02) & (u + v <= 1.02)
        i, j, k = t.vertices
        w = 1 - u - v
        fields = (np.full(xs.shape, t.normal.z, np.float32),
                  depth[i] * u + depth[j] * v + depth[k] * w,
                  co[i][0] * u + co[j][0] * v + co[k][0] * w,
                  co[i][1] * u + co[j][1] * v + co[k][1] * w,
                  co[i][2] * u + co[j][2] * v + co[k][2] * w)
        for n, f in enumerate(fields):
            out[n, y0:y1 + 1, x0:x1 + 1][inside] = f[inside]
        cover[y0:y1 + 1, x0:x1 + 1] |= inside
    known = cover.copy()
    for _ in range(12):
        for axis, step in ((0, 1), (0, -1), (1, 1), (1, -1)):
            near_known = np.roll(known, step, axis)
            take = ~known & near_known
            for n in range(5):
                out[n][take] = np.roll(out[n], step, axis)[take]
            known |= take
    return out[0], out[1], out[2:5], cover


def _lattice(ix, iy, iz, seed):
    """A hash of integer lattice points, 0…1."""
    h = (ix * 374761393 + iy * 668265263 + iz * 2246822519 + seed * 3266489917) & 0xffffffff
    h = ((h ^ (h >> 15)) * 2246822519) & 0xffffffff
    h = ((h ^ (h >> 13)) * 3266489917) & 0xffffffff
    return ((h ^ (h >> 16)) & 0xffff) / 65535.0


def value_noise(pos, scale, seed, octaves=1):
    """Smooth noise of object-space positions `pos` (3, …), features `scale` metres across,
    −1…1; the same stone wherever a texel lies in the layout, so no chart seam shows."""
    total = np.zeros(pos.shape[1:], np.float32)
    amp, norm = 1.0, 0.0
    for o in range(octaves):
        q = pos / (scale / 2 ** o)
        i = np.floor(q).astype(np.int64)
        f = (q - i).astype(np.float32)
        f = f * f * (3 - 2 * f)
        acc = np.zeros(pos.shape[1:], np.float32)
        for dx in (0, 1):
            for dy in (0, 1):
                for dz in (0, 1):
                    wgt = (f[0] if dx else 1 - f[0]) * (f[1] if dy else 1 - f[1]) * (f[2] if dz else 1 - f[2])
                    acc += wgt * _lattice(i[0] + dx, i[1] + dy, i[2] + dz, seed + 101 * o).astype(np.float32)
        total += amp * (acc * 2 - 1)
        norm += amp
        amp *= 0.5
    return total / norm


def crack_distance(plan, cell, seed):
    """Metres from each plan position (2, …) to the nearest border of a jittered cell pattern
    `cell` metres across: the lines short secondary cracks follow."""
    q = plan / cell
    i = np.floor(q).astype(np.int64)
    d1 = np.full(plan.shape[1:], 9.0, np.float32)
    d2 = np.full(plan.shape[1:], 9.0, np.float32)
    for dx in (-1, 0, 1):
        for dy in (-1, 0, 1):
            cx, cy = i[0] + dx, i[1] + dy
            px = cx + 0.12 + 0.76 * _lattice(cx, cy, 0, seed)
            py = cy + 0.12 + 0.76 * _lattice(cx, cy, 1, seed)
            d = np.hypot(q[0] - px, q[1] - py).astype(np.float32)
            d2 = np.where(d < d1, d1, np.minimum(d2, d))
            d1 = np.minimum(d1, d)
    return (d2 - d1) * 0.5 * cell


def edge_distance(obj, pos, where, reach=0.08):
    """Metres from each texel position (3, h, w) under the mask `where` to the nearest broken
    edge of the reduced piece's top: a convex fold of more than 35° with an up-facing side,
    within the plate's thickness (the rim's line and the steps between plates). `reach`
    elsewhere and beyond."""
    bm = bmesh.new()
    bm.from_mesh(obj.data)
    bm.normal_update()
    points = []
    for e in bm.edges:
        if len(e.link_faces) != 2:
            continue
        f, g = e.link_faces
        if max(f.normal.z, g.normal.z) < 0.6 or f.normal.angle(g.normal, 0.0) < math.radians(35):
            continue
        mid = (e.verts[0].co + e.verts[1].co) / 2
        if mid.z < -0.4 or (g.calc_center_median() - f.calc_center_median()).dot(f.normal) > 0:
            continue  # below the plate, or a concave fold
        steps = max(1, int(e.calc_length() / 0.015))
        for k in range(steps + 1):
            points.append(e.verts[0].co.lerp(e.verts[1].co, k / steps))
    bm.free()
    out = np.full(pos.shape[1:], reach, np.float32)
    if not points:
        return out
    tree = mathutils.kdtree.KDTree(len(points))
    for k, pt in enumerate(points):
        tree.insert(pt, k)
    tree.balance()
    ys, xs = np.nonzero(where)
    px, py, pz = pos[0][ys, xs], pos[1][ys, xs], pos[2][ys, xs]
    dist = np.empty(len(ys), np.float32)
    for k in range(len(ys)):
        dist[k] = tree.find((px[k], py[k], pz[k]))[2]
    out[ys, xs] = np.minimum(dist, reach)
    return out


def stone_detail(obj, name, size, up_hi, missed, occlusion):
    """What the stone grade and the normal detail share, per texel: the attributes, the
    full-detail piece's facing `up_hi` (the reduced piece's where the bake `missed`), the masks
    of the plate tops' weathering and the relief (metres, negative into the stone) of its pits
    and secondary cracks."""
    up, depth, pos, cover = texel_attributes(obj, size)
    seed = zlib.crc32(name.encode()) & 0xffff
    facing = np.where(missed, up, up_hi)
    top = smoothstep(0.55, 0.85, facing)
    plan = pos[:2] + 0.1 * np.stack([value_noise(pos, 0.45, seed + 7), value_noise(pos, 0.45, seed + 8)])
    # Short secondary cracks: fragments of a cell pattern's borders, hairlines about a
    # centimetre wide.
    lines = crack_distance(plan, 0.75, seed + 9)
    keep = smoothstep(0.3, 0.6, value_noise(pos, 1.2, seed + 10, 2))
    width = 0.006 + 0.005 * (0.5 + 0.5 * value_noise(pos, 0.3, seed + 11))
    crack = (1 - smoothstep(width * 0.4, width, lines)) * keep * top
    # Pitted patches: areas most of a metre across, full of small pits.
    patch = smoothstep(0.1, 0.5, value_noise(pos, 0.8, seed + 12, 2)) * top
    # Pits of mixed sizes, irregular (two scales against each other, the plan warped first).
    warp = pos.copy()
    warp[0] += 0.04 * value_noise(pos, 0.13, seed + 15)
    warp[1] += 0.04 * value_noise(pos, 0.13, seed + 16)
    pits = smoothstep(0.45, 0.75, 0.6 * value_noise(warp, 0.045, seed + 13, 2)
                      + 0.6 * value_noise(warp, 0.11, seed + 17)) * patch
    relief = -0.006 * crack - 0.004 * pits - 0.0015 * patch * (0.5 + 0.5 * value_noise(pos, 0.08, seed + 14))
    return dict(up=up, facing=facing, top=top, behind=depth, pos=pos, cover=cover, seed=seed,
                crack=crack, patch=patch, pits=pits, relief=relief, occlusion=occlusion)


def grade_stone(img, obj, detail):
    """Regrades a baked base colour to the kit's stone by what each texel is (see STONE_*): the
    texture's own light and dark kept round each part's colour (widened by STONE_CONTRAST, its
    darkest marks, Tripo's painted cracks, kept dark but never black). The plate tops weather:
    half-metre mottling in value and toward a cooler grey, darker pitted patches, short
    secondary cracks, pale dust in hollows and drifts, a lit bevel along rims and plate steps,
    the ground's sand over their back third; their median value stays STONE_VALUE."""
    px = materials.read(img)
    h, w = px.shape[:2]
    behind_, pos, cover = detail['behind'], detail['pos'], detail['cover']
    top, seed, occ = detail['top'], detail['seed'], detail['occlusion']
    height = pos[2]
    rgb = px[..., :3]
    weights = np.array([0.2126, 0.7152, 0.0722], np.float32)
    luma = np.maximum(rgb @ weights, 1e-4)

    def colour(hex_):
        return np.array([int(hex_[i:i + 2], 16) / 255 for i in (1, 3, 5)], np.float32)

    def mix(a, b, t):
        return a * (1 - t[..., None]) + b * t[..., None]

    # Each part keeps its own light and dark round its own colour: the tops' median is the tops'
    # colour, the rest's median the rims' and face's.
    upward = cover & (top > 0.5)
    rest = cover & (top <= 0.5)
    med_top = float(np.median(luma[upward])) if upward.any() else float(np.median(luma))
    med_rest = float(np.median(luma[rest])) if rest.any() else float(np.median(luma))
    rel = np.log(luma / (med_top * top + med_rest * (1 - top)))
    rel = np.maximum(rel * STONE_CONTRAST, math.log(0.45))
    band = smoothstep(-1.2, -0.5, height)  # the rims and shoulders: the top metre of the face
    base = mix(np.broadcast_to(colour(STONE_FACE), (h, w, 3)), colour(STONE_RIM)[None, None], band)
    rng = np.random.default_rng(zlib.crc32(img.name.encode()))
    grain = rng.normal(0.0, 1.0, (h, w)).astype(np.float32)
    for _ in range(2):
        grain = (grain + np.roll(grain, 1, 0) + np.roll(grain, 1, 1) + np.roll(grain, -1, 0) + np.roll(grain, -1, 1)) / 5
    grain = 1.0 + STONE_GRAIN * 0.5 * grain / max(float(grain.std()), 1e-4)
    # The plate top: mottled half a metre across, drifting cooler and greyer in places.
    mottle = value_noise(pos, 0.5, seed + 1, 2)
    drift = value_noise(pos, 1.3, seed + 2)
    cool = 0.6 * smoothstep(-0.1, 0.6, value_noise(pos, 0.6, seed + 3, 2))
    plate = mix(np.broadcast_to(colour(STONE_TOP), (h, w, 3)), colour(STONE_COOL)[None, None], cool)
    plate = plate * np.exp(0.10 * mottle + 0.05 * drift)[..., None]
    plate = plate * ((1 - 0.12 * detail['patch']) * (1 - 0.3 * detail['pits']))[..., None]
    # The face and rim take a little of the mottling too, so no part is one flat colour.
    base = base * np.exp(0.06 * mottle)[..., None]
    # Ledges down the face take only a little of the tops' colour: they read as rock catching
    # the light, never as pale flecks of plate.
    ledge = 0.3 + 0.7 * smoothstep(-1.1, -0.6, height)
    out = mix(base, plate, top * ledge) * (np.exp(rel) * grain)[..., None]
    out = out * (1 - 0.5 * detail['crack'])[..., None]
    # Pale dust: in the tops' hollows (where the occlusion bake found a crease, but not down a
    # deep crack) and in drifts; never in a crack.
    crease = 1 - occ
    hollow = smoothstep(0.06, 0.22, crease) * (1 - smoothstep(0.45, 0.7, crease))
    drifts = smoothstep(0.25, 0.7, value_noise(pos, 0.7, seed + 4, 2)) * 0.45
    pale = np.clip(np.maximum(0.75 * hollow, drifts), 0.0, 0.8) * top * (1 - detail['crack']) \
        * smoothstep(-0.9, -0.5, height)
    out = mix(out, colour(STONE_PALE)[None, None] * grain[..., None], pale)
    # The lit bevel: where the full-detail surface turns over a broken edge near the top, and
    # along the reduced piece's own rim and plate steps.
    facing = detail['facing']
    turning = (smoothstep(0.15, 0.45, facing) * (1 - smoothstep(0.8, 0.95, facing))
               * smoothstep(-0.4, -0.12, height))
    edge = edge_distance(obj, pos, cover & (height > -0.5))
    line = (1 - smoothstep(0.0, 0.06, edge)) * smoothstep(-0.45, -0.2, height)
    bevel = np.clip(np.maximum(0.8 * turning, 0.7 * line), 0.0, 1.0) * (1 - smoothstep(0.3, 0.6, crease))
    out = mix(out, colour(STONE_EDGE)[None, None] * grain[..., None], 0.55 * bevel)
    # The tops' median value stays put, whatever the weathering did.
    flat = cover & (top > 0.9) & (behind_ < BACK * 0.5)
    if flat.any():
        now = float(np.median(out[flat] @ weights))
        out = out * (1 + (STONE_VALUE / max(now, 1e-3) - 1) * top)[..., None]
    # Sand: over the tops' back third, on up-facing texels only, so a plate grows out of the ground.
    back = smoothstep(BACK * 0.55, BACK * 0.95, behind_)
    dust = np.clip(back * 0.75, 0.0, 0.85) * top
    out = mix(out, colour(STONE_DUST)[None, None] * grain[..., None], dust)
    px[..., :3] = np.clip(out, 0.0, 1.0)
    materials.write(img, px)

    def stats(mask):
        if not mask.any():
            return '-'
        c = np.median(out[mask], axis=0)
        return '#%02x%02x%02x saturation %.2f' % (*(int(round(float(k) * 255)) for k in c),
                                                  float((c.max() - c.min()) / max(c.max(), 1e-4)))
    print('stone: top %s, face %s' % (stats(flat), stats(cover & (top < 0.1) & (band < 0.1))))


def detail_normals(img, detail, strength=0.07):
    """Weathered, pitted stone in the normal map too: a fine grain (a texel or two across) and a
    coarser pitting tilt the baked tangent normals by a few degrees, and the tops' pits and
    secondary cracks (`stone_detail`'s relief, metres) by their true slope; then renormalised."""
    px = materials.read(img)
    h, w = px.shape[:2]
    rng = np.random.default_rng(zlib.crc32(img.name.encode()))

    def field(passes):
        f = rng.normal(0.0, 1.0, (h, w)).astype(np.float32)
        for _ in range(passes):
            f = (f + np.roll(f, 1, 0) + np.roll(f, 1, 1) + np.roll(f, -1, 0) + np.roll(f, -1, 1)) / 5
        return f / max(float(f.std()), 1e-4)

    def slope(f, axis):
        return (np.roll(f, -1, axis) - np.roll(f, 1, axis)) * 0.5

    # The slope of a height field gives the tilt: fine grain plus coarser pits.
    height = field(1) + 0.6 * field(6)
    n = px[..., :3] * 2.0 - 1.0
    n[..., 0] -= strength * slope(height, 1)
    n[..., 1] -= strength * slope(height, 0)
    # The relief is in metres: its slope per texel over the metres a texel spans there.
    pos, relief = detail['pos'], detail['relief']
    for k, axis in ((0, 1), (1, 0)):
        span = np.sqrt(sum(slope(pos[c], axis) ** 2 for c in range(3)))
        tilt = slope(relief, axis) / np.clip(span, 0.002, 0.05)
        n[..., k] -= np.clip(tilt, -1.2, 1.2) * detail['cover']
    n /= np.maximum(np.linalg.norm(n, axis=2, keepdims=True), 1e-4)
    px[..., :3] = n * 0.5 + 0.5
    materials.write(img, px)


def bake_textures(obj, high, item):
    """A textured crisp piece (spec item "textured"): the reduced piece gets its own UV layout
    (the few charts `chart_seams` marked, packed with a margin, kept 16 px off the border) and
    one material whose maps are baked from the full-detail fitted piece `high` (Tripo's
    material on it): baseColor (its albedo, regraded by `grade_stone`), a tangent normal map
    (OpenGL +Y: the chipped rims, small cracks and bedding breaks the reduction loses, plus
    `detail_normals`) and an ORM (occlusion baked from `high`, roughness 0.85, metal 0), each
    exactly TEXTURE²."""
    me = obj.data
    scene, layer = bpy.context.scene, bpy.context.view_layer
    unwrap_charts(obj)
    # One material, its maps baked from the full-detail piece.
    mat = bpy.data.materials.new('rock')
    mat.use_nodes = True
    nt = mat.node_tree
    bsdf = materials._bsdf(mat)
    me.materials.clear()
    me.materials.append(mat)

    def image(name, colour, float_buffer=False):
        img = bpy.data.images.new('%s-%s' % (obj.name, name), TEXTURE, TEXTURE, alpha=False,
                                  float_buffer=float_buffer)
        if not colour:
            img.colorspace_settings.name = 'Non-Color'
        node = nt.nodes.new('ShaderNodeTexImage')
        node.image = img
        return node

    base, normal, orm = image('base', True), image('normal', False), image('orm', False)
    work = image('work', False, True)   # what the grade reads: the full-detail facing, occlusion
    # Where a bake ray misses the full-detail piece the texel keeps what it held: a mid stone and
    # a flat normal, so a miss reads as plain rock, never as a black seam.
    fill = np.ones((TEXTURE, TEXTURE, 4), np.float32)
    fill[..., :3] = (0.33, 0.2, 0.15)
    materials.write(base.image, fill)
    fill[..., :3] = (0.5, 0.5, 1.0)
    materials.write(normal.image, fill)
    materials._cycles(16)
    bpy.ops.object.select_all(action='DESELECT')
    high.select_set(True)
    obj.select_set(True)
    layer.objects.active = obj
    reach = dict(use_selected_to_active=True, cage_extrusion=0.12, max_ray_distance=0.3, margin=16,
                 margin_type='EXTEND', target='IMAGE_TEXTURES', use_clear=False)
    nt.nodes.active = base
    bpy.ops.object.bake(type='DIFFUSE', pass_filter={'COLOR'}, **reach)
    nt.nodes.active = normal
    bpy.ops.object.bake(type='NORMAL', normal_space='TANGENT', **reach)
    # The full-detail piece's facing (object space; a miss keeps the fill, and the reduced
    # piece's facing stands in) and its occlusion.
    fill[..., :3] = (0.5, 0.5, 0.5)
    materials.write(work.image, fill)
    nt.nodes.active = work
    bpy.ops.object.bake(type='NORMAL', normal_space='OBJECT', **reach)
    facing = materials.read(work.image)[..., :3] * 2.0 - 1.0
    missed = np.abs(facing).max(axis=2) < 0.05
    fill[..., :3] = (1.0, 1.0, 1.0)
    materials.write(work.image, fill)
    scene.world.light_settings.distance = 1.5
    bpy.ops.object.bake(type='AO', **reach)
    occ = np.clip(materials.read(work.image)[..., 0], 0.0, 1.0)
    detail = stone_detail(obj, obj.name, TEXTURE, facing[..., 2], missed, occ)
    print('texture: %.0f %% of the texels used' % (100.0 * float(detail['cover'].mean())))
    if PALETTE:
        # The kit's stone from the palette it shares with its biome's loose rocks (moss kept in
        # its own colour); the occlusion bake stands in for the crevice mask.
        stone.palette_image(obj, base.image, PALETTE, (occ, np.zeros_like(occ)), detail['seed'])
    else:
        grade_stone(base.image, obj, detail)
    detail_normals(normal.image, detail)
    px = np.ones((TEXTURE, TEXTURE, 4), np.float32)
    px[..., 0] = 0.35 + 0.65 * occ
    px[..., 1] = 0.85
    px[..., 2] = 0.0
    materials.write(orm.image, px)
    keep, scratch = orm.image, work.image
    # Wire: base colour, normal map, ORM (roughness, metal and glTF occlusion).
    nt.links.new(base.outputs['Color'], bsdf.inputs['Base Color'])
    bump = nt.nodes.new('ShaderNodeNormalMap')
    nt.links.new(normal.outputs['Color'], bump.inputs['Color'])
    nt.links.new(bump.outputs['Normal'], bsdf.inputs['Normal'])
    nt.nodes.remove(work)
    bpy.data.images.remove(scratch)
    nt.nodes.remove(orm)  # the bake target; _wire adds the ORM's own node
    materials._wire(mat, keep, True)
    bpy.data.objects.remove(high, do_unlink=True)
    for n in [n for n in nt.nodes if n.type == 'TEX_IMAGE' and n.image is not None]:
        n.image.pack()
    print('textures: %s' % ', '.join('%s %dx%d' % (n.image.name, *n.image.size)
                                     for n in nt.nodes if n.type == 'TEX_IMAGE' and n.image))


def sharp_edges(obj, angle=35.0, seams=False):
    """Smooth shading within a fracture plane, hard across the fractures: edges whose faces
    meet at more than `angle` degrees are sharp (the glTF export splits them). With `seams`,
    chart seams are sharp too (the export splits those vertices anyway)."""
    me = obj.data
    for p in me.polygons:
        p.use_smooth = True
    me.set_sharp_from_angle(angle=math.radians(angle))
    if seams:
        seam = np.empty(len(me.edges), bool)
        me.edges.foreach_get('use_seam', seam)
        sharp = np.empty(len(me.edges), bool)
        me.edges.foreach_get('use_edge_sharp', sharp)
        me.edges.foreach_set('use_edge_sharp', sharp | seam)
    me.update()
    # A thin face folded against its neighbours gets a smoothed normal facing away from it and
    # shades black: its edges are sharp, so it keeps its own.
    for _ in range(3):
        n = len(me.loops)
        cn = np.empty(n * 3, np.float32)
        me.corner_normals.foreach_get('vector', cn)
        fn = np.empty(len(me.polygons) * 3, np.float32)
        me.polygons.foreach_get('normal', fn)
        count = np.empty(len(me.polygons), np.int64)
        me.polygons.foreach_get('loop_total', count)
        dots = (cn.reshape(-1, 3) * np.repeat(fn.reshape(-1, 3), count, axis=0)).sum(1)
        bad = np.minimum.reduceat(dots, np.concatenate([[0], np.cumsum(count)[:-1]])) < 0.3
        if not bad.any():
            break
        sharp = np.empty(len(me.edges), bool)
        me.edges.foreach_get('use_edge_sharp', sharp)
        for p in np.nonzero(bad)[0]:
            sharp[[me.loops[i].edge_index for i in me.polygons[int(p)].loop_indices]] = True
        me.edges.foreach_set('use_edge_sharp', sharp)
        me.update()


SHARP_TEXTURED = 60.0   # a textured piece's hard folds, degrees (each one splits vertices)
CHART_TOP, CHART_FACE, CHART_HIDDEN = 0, 1, 2
CHART_MIN = 0.35     # m²: a patch smaller than this joins the chart round it
CHART_SCALE = {CHART_TOP: 1.25, CHART_FACE: 1.0, CHART_HIDDEN: 0.3}  # texel density by chart


def chart_seams(obj):
    """Marks the seams of a textured piece's few charts and stores each face's chart
    (`kit_chart`): the plate top (up-facing, within the plate's thickness), the face (rim, face
    and the ends' front), and what nobody sees (the cut back, the foot's underside, the ends
    more than 1.2 m behind the edge under the plate). Patches under CHART_MIN m² join the chart
    with which they share the longest border, so a chip or a ledge never becomes its own
    island; each seam vertex is split once in the export, so few charts mean few vertices."""
    me = obj.data
    bm = bmesh.new()
    bm.from_mesh(me)
    bm.faces.ensure_lookup_table()
    fill = bm.faces.layers.int.get('kit_fill')
    back = bm.verts.layers.float.get('kit_behind')
    foot = min(v.co.z for v in bm.verts)
    label = np.empty(len(bm.faces), np.int32)
    for f in bm.faces:
        c = f.calc_center_median()
        d = sum(v[back] for v in f.verts) / len(f.verts) if back is not None else c.y
        hidden = (fill is not None and f[fill] == 1) or (f.normal.z < -0.7 and c.z < foot + 0.3) \
            or (d > 1.2 and c.z < -0.75)
        label[f.index] = CHART_HIDDEN if hidden else (
            CHART_TOP if f.normal.z > 0.5 and c.z > -0.45 else CHART_FACE)
    area = np.array([f.calc_area() for f in bm.faces])
    for _ in range(8):
        # Connected patches of one label; the small ones take their largest neighbour's.
        patch = -np.ones(len(bm.faces), np.int64)
        sizes = []
        for f in bm.faces:
            if patch[f.index] >= 0:
                continue
            k, stack, total = len(sizes), [f], 0.0
            patch[f.index] = k
            while stack:
                g = stack.pop()
                total += area[g.index]
                for e in g.edges:
                    for o in e.link_faces:
                        if patch[o.index] < 0 and label[o.index] == label[g.index]:
                            patch[o.index] = k
                            stack.append(o)
            sizes.append(total)
        border = {}
        for e in bm.edges:
            if len(e.link_faces) != 2:
                continue
            a, b = (patch[f.index] for f in e.link_faces)
            if a != b:
                length = e.calc_length()
                border.setdefault(a, {}).setdefault(b, 0.0)
                border.setdefault(b, {}).setdefault(a, 0.0)
                border[a][b] += length
                border[b][a] += length
        first = {}
        for f in bm.faces:
            first.setdefault(patch[f.index], label[f.index])
        moved = False
        for k in np.argsort(sizes):
            if sizes[k] >= CHART_MIN or k not in border:
                continue
            # The longest border with a patch that is not about to move itself.
            near = max(border[k].items(), key=lambda kv: kv[1] * (1.0 if sizes[kv[0]] >= CHART_MIN else 0.01))[0]
            if first[near] != first[k]:
                label[patch == k] = first[near]
                moved = True
        if not moved:
            break
    seams = 0
    for e in bm.edges:
        e.seam = len(e.link_faces) == 2 and bool(label[e.link_faces[0].index] != label[e.link_faces[1].index])
        seams += int(e.seam)
    layer = bm.faces.layers.int.get('kit_chart') or bm.faces.layers.int.new('kit_chart')
    for f in bm.faces:
        f[layer] = int(label[f.index])
    bm.to_mesh(me)
    bm.free()
    me.update()
    print('charts: %d patches, %d seam edges; top %.1f m², face %.1f m², hidden %.1f m²' % (
        len(sizes), seams, *(float(area[label == k].sum()) for k in (CHART_TOP, CHART_FACE, CHART_HIDDEN))))


def unwrap_charts(obj):
    """The piece's own UVs: each chart unwrapped along the seams `chart_seams` marked, scaled
    to one texel density (the top a little finer, what nobody sees much coarser), packed, and
    kept 16 px off the border."""
    me = obj.data
    scene, layer = bpy.context.scene, bpy.context.view_layer
    for uv in list(me.uv_layers):
        me.uv_layers.remove(uv)
    me.uv_layers.new(name='UVMap')
    bpy.ops.object.select_all(action='DESELECT')
    obj.select_set(True)
    layer.objects.active = obj
    bpy.ops.object.mode_set(mode='EDIT')
    bpy.ops.mesh.select_all(action='SELECT')
    bpy.ops.uv.unwrap(method='ANGLE_BASED', fill_holes=True, correct_aspect=True, margin=0.01)
    bpy.ops.uv.select_all(action='SELECT')
    bpy.ops.uv.average_islands_scale()
    bpy.ops.object.mode_set(mode='OBJECT')
    # Density by chart (the pack moves the islands and keeps their sizes' ratios).
    chart = np.empty(len(me.polygons), np.int32)
    me.attributes['kit_chart'].data.foreach_get('value', chart)
    n = len(me.loops)
    uv = np.empty(n * 2, np.float32)
    me.uv_layers.active.data.foreach_get('uv', uv)
    uv = uv.reshape(-1, 2)
    starts = np.empty(len(me.polygons), np.int64)
    counts = np.empty(len(me.polygons), np.int64)
    me.polygons.foreach_get('loop_start', starts)
    me.polygons.foreach_get('loop_total', counts)
    loop_chart = np.repeat(chart, counts)
    for k, scale in CHART_SCALE.items():
        uv[loop_chart == k] *= scale
    me.uv_layers.active.data.foreach_set('uv', uv.ravel())
    bpy.ops.object.mode_set(mode='EDIT')
    bpy.ops.mesh.select_all(action='SELECT')
    bpy.ops.uv.select_all(action='SELECT')
    bpy.ops.uv.pack_islands(rotate=True, rotate_method='ANY', margin=0.012)
    bpy.ops.object.mode_set(mode='OBJECT')
    m = 16.0 / TEXTURE
    uv = np.empty(n * 2, np.float32)
    me.uv_layers.active.data.foreach_get('uv', uv)
    me.uv_layers.active.data.foreach_set('uv', (m + uv * (1 - 2 * m)).astype(np.float32))


def bake_crisp_colour(obj, per_vertex=False):
    """COLOR_0 for a crisp piece, per corner (per vertex, the corners' mean, when `per_vertex`:
    a textured piece's fallback must not split its vertices in the export): the kit's palette by the face's own facing (tan on
    up-facing plates, ledges and broken tops, the face's red-brown, darker low on the face),
    shaded by occlusion and concavity (`bake_form_colour`'s terms), and modulated by the Tripo
    texture's own value (its plate-to-plate differences, its dark cracks, lighter broken edges)
    relative to the piece's median, so the redraw's pattern survives in our palette."""
    from mathutils.bvhtree import BVHTree
    me = obj.data
    me.update()
    n = len(me.loops)
    # The texture's value at every corner, before the UVs go.
    lum = np.ones(n, np.float32)
    uv_layer = me.uv_layers.active
    starts = np.empty(len(me.polygons), np.int64)
    counts = np.empty(len(me.polygons), np.int64)
    me.polygons.foreach_get('loop_start', starts)
    me.polygons.foreach_get('loop_total', counts)
    poly_mat = np.empty(len(me.polygons), np.int64)
    me.polygons.foreach_get('material_index', poly_mat)
    loop_mat = np.repeat(poly_mat, counts)
    have = np.zeros(n, bool)
    if uv_layer is not None:
        uv = np.empty(n * 2, np.float32)
        uv_layer.data.foreach_get('uv', uv)
        uv = uv.reshape(-1, 2)
        for i, mat in enumerate(me.materials):
            sel = loop_mat == i
            if mat is None or not mat.use_nodes or not sel.any():
                continue
            base = materials._base_image(mat)
            if base is not None:
                c = sample(base, uv[sel])[:, :3]
                lum[sel] = c @ np.array([0.30, 0.55, 0.15])
                have[sel] = True
    fill = me.attributes.get('kit_fill')
    loop_fill = np.zeros(n, bool)
    if fill is not None:
        flags = np.empty(len(me.polygons), np.int32)
        fill.data.foreach_get('value', flags)
        loop_fill = np.repeat(flags, counts) == 1
    have &= ~loop_fill
    ratio = np.ones(n)
    if have.any():
        med = float(np.median(lum[have]))
        ratio[have] = np.clip(lum[have] / max(med, 1e-3), 0.45, 1.4) ** 1.1
    loop_vert = np.empty(n, np.int64)
    me.loops.foreach_get('vertex_index', loop_vert)
    # Filled corners take the ratio of the nearest textured ones.
    co = np.empty(len(me.vertices) * 3, np.float32)
    me.vertices.foreach_get('co', co)
    co = co.reshape(-1, 3)
    if loop_fill.any() and have.any():
        import mathutils.kdtree
        known = np.flatnonzero(have)
        tree = mathutils.kdtree.KDTree(len(known))
        for k, li in enumerate(known):
            tree.insert(co[loop_vert[li]], k)
        tree.balance()
        for li in np.flatnonzero(loop_fill):
            found = tree.find_n(co[loop_vert[li]], 6)
            ratio[li] = np.mean([ratio[known[k]] for _, k, _ in found])
    # Occlusion and concavity per vertex.
    ao, cleft, ridge = form_terms(obj)
    # The palette by each face's own facing and height (Blender Z is up).
    fno = np.empty(len(me.polygons) * 3, np.float32)
    me.polygons.foreach_get('normal', fno)
    up = np.repeat(fno.reshape(-1, 3)[:, 2], counts)
    height = co[loop_vert, 2]
    top_w = smoothstep(0.55, 0.85, up)
    rock, slab_top = ROCK, SLAB_TOP
    if PALETTE:
        # The palette's stone: its mean on the faces, a little lighter on what faces up.
        rock = tuple(float(c) for c in stone.to_display(stone.hex_linear(PALETTE['mean'])) * 0.85)
        slab_top = tuple(float(c) for c in stone.to_display(stone.hex_linear(PALETTE.get('light', PALETTE['mean']))) * 0.85)
    if SLAB:
        band = smoothstep(-1.0, -0.6, height)
        face = np.array(SLAB_FACE)[None, :] * (1 - band[:, None]) + \
            (0.8 * np.array(SLAB_TOP))[None, :] * band[:, None]
    else:
        # The wall: its red-brown, a little darker toward the foot.
        low = smoothstep(-1.5, -6.0, height)
        face = np.array(rock)[None, :] * (1.0 - 0.18 * low)[:, None]
    base = face * (1 - top_w[:, None]) + np.array(slab_top)[None, :] * top_w[:, None]
    a, c, r = ao[loop_vert], cleft[loop_vert], ridge[loop_vert]
    shade = (0.35 + 0.65 * np.clip(a, 0, 1) ** 2.0) * (1.0 - 0.4 * c) * (1.0 + 0.08 * r)
    pid = me.attributes.get('kit_plate')
    if pid is not None and pid.domain == 'POINT':
        ids = np.empty(len(me.vertices), np.int32)
        pid.data.foreach_get('value', ids)
        rng = np.random.default_rng(11)
        top_id = ids.max() + 1 if len(ids) else 1
        val = rng.uniform(0.94, 1.06, top_id + 1)
        warm = rng.uniform(-0.03, 0.03, top_id + 1)
        lid = ids[loop_vert]
        on = (lid > 0) & (top_w > 0.5)
        shade = np.where(on, shade * val[np.maximum(lid, 0)], shade)
        base = base.copy()
        base[on, 0] *= 1 + warm[lid[on]]
        base[on, 2] *= 1 - warm[lid[on]]
    if SLAB:
        # A plate's broken side (steep, in the top 0.6 m): lighter than the face, catching sun.
        side = (1 - top_w) * smoothstep(-0.75, -0.45, height) * smoothstep(0.55, 0.0, np.abs(up))
        base = base * (1 - side[:, None]) + (0.92 * np.array(SLAB_TOP))[None, :] * side[:, None]
        # On the tops: dust settles in the hollows (sand, not shadow), worn edges lighten.
        dish = top_w * c
        base = base * (1 - 0.55 * dish[:, None]) + np.array(DUST)[None, :] * (0.55 * dish)[:, None]
        shade = shade / (1.0 - 0.4 * c) * (1.0 - 0.4 * c * (1 - top_w))
        shade = shade * (1.0 + 0.1 * r * top_w)
    rgb = np.clip(base * (shade * ratio)[:, None], 0, 1)
    for att in [att for att in me.color_attributes if att.name == 'COLOR_0']:
        me.color_attributes.remove(att)
    if per_vertex:
        total = np.zeros((len(me.vertices), 3))
        np.add.at(total, loop_vert, rgb)
        mean = total / np.maximum(np.bincount(loop_vert, minlength=len(me.vertices)), 1)[:, None]
        attr = me.color_attributes.new('COLOR_0', 'FLOAT_COLOR', 'POINT')
        attr.data.foreach_set('color', np.concatenate(
            [mean, np.ones((len(mean), 1))], 1).astype(np.float32).ravel())
    else:
        attr = me.color_attributes.new('COLOR_0', 'FLOAT_COLOR', 'CORNER')
        attr.data.foreach_set('color', np.concatenate([rgb, np.ones((n, 1))], 1).astype(np.float32).ravel())
    me.color_attributes.active_color = attr
    me.color_attributes.render_color_index = me.color_attributes.find('COLOR_0')
    print('crisp colour: texture ratio %.2f…%.2f, colour mean %s' % (
        np.percentile(ratio, 5), np.percentile(ratio, 95), np.round(rgb.mean(axis=0), 3).tolist()))


def form_terms(obj):
    """Per vertex: ambient occlusion (40 cosine rays within 3 m), concavity at the scale of the
    big forms (clefts) and convexity (ridges), each eased over its neighbours."""
    from mathutils.bvhtree import BVHTree
    bm = bmesh.new()
    bm.from_mesh(obj.data)
    bm.normal_update()
    tree = BVHTree.FromBMesh(bm)
    rng = np.random.default_rng(7)
    m = 40
    u1, u2 = rng.uniform(0, 1, m), rng.uniform(0, 1, m)
    r, phi = np.sqrt(u1), 2 * math.pi * u2
    local = np.stack([r * np.cos(phi), r * np.sin(phi), np.sqrt(1 - u1)], axis=1)
    nv = len(bm.verts)
    ao = np.ones(nv)
    for v in bm.verts:
        nrm = v.normal.normalized()
        t = nrm.orthogonal().normalized()
        b = nrm.cross(t)
        origin = v.co + nrm * 0.03
        hits = 0.0
        for lx, ly, lz in local:
            d = t * lx + b * ly + nrm * lz
            loc, _, _, dist = tree.ray_cast(origin, d, 3.0)
            if loc is not None:
                hits += 1.0 - dist / 3.0 * 0.4
        ao[v.index] = 1.0 - hits / m
    nbr = [[e.other_vert(v).index for e in v.link_edges] for v in bm.verts]
    for _ in range(2):
        ao = np.array([(ao[i] * 2 + ao[nb].sum()) / (2 + len(nb)) if nb else ao[i] for i, nb in enumerate(nbr)])
    co = np.array([v.co[:] for v in bm.verts])
    no = np.array([v.normal[:] for v in bm.verts])
    ring = co.copy()
    for _ in range(4):
        ring = np.array([ring[nb].mean(axis=0) if nb else ring[i] for i, nb in enumerate(nbr)])
    cav = np.einsum('ij,ij->i', ring - co, no)
    bm.free()
    return ao, np.clip(cav / 0.1, 0.0, 1.0), np.clip(-cav / 0.1, 0.0, 1.0)


def bake_form_colour(obj):
    """COLOR_0 for consolidated pieces, smooth and from the form alone: the kit's sandstone
    darkened by ambient occlusion (ray-cast at every vertex: clefts and undercuts dark) and
    lifted on up-facing surfaces (lit tops), eased over neighbours, in display values."""
    from mathutils.bvhtree import BVHTree
    me = obj.data
    me.update()
    bm = bmesh.new()
    bm.from_mesh(me)
    bm.normal_update()
    tree = BVHTree.FromBMesh(bm)
    rng = np.random.default_rng(7)
    m = 40
    u1, u2 = rng.uniform(0, 1, m), rng.uniform(0, 1, m)
    r, phi = np.sqrt(u1), 2 * math.pi * u2
    local = np.stack([r * np.cos(phi), r * np.sin(phi), np.sqrt(1 - u1)], axis=1)  # cosine lobe
    nv = len(bm.verts)
    ao = np.ones(nv)
    up = np.zeros(nv)
    for v in bm.verts:
        n = v.normal.normalized()
        t = n.orthogonal().normalized()
        b = n.cross(t)
        origin = v.co + n * 0.03
        hits = 0.0
        for lx, ly, lz in local:
            d = t * lx + b * ly + n * lz
            loc, _, _, dist = tree.ray_cast(origin, d, 3.0)
            if loc is not None:
                hits += 1.0 - dist / 3.0 * 0.4
        ao[v.index] = 1.0 - hits / m
        up[v.index] = n.z  # Blender Z is up
    nbr = [[e.other_vert(v).index for e in v.link_edges] for v in bm.verts]
    for _ in range(2):
        ao = np.array([(ao[i] * 2 + ao[nb].sum()) / (2 + len(nb)) if nb else ao[i] for i, nb in enumerate(nbr)])
    # Concavity at the scale of the big forms: how far a vertex sits behind its neighbourhood
    # (the mean of its neighbours, widened by easing), along its normal. Clefts are concave.
    co = np.array([v.co[:] for v in bm.verts])
    no = np.array([v.normal[:] for v in bm.verts])
    ring = co.copy()
    for _ in range(6):
        ring = np.array([ring[nb].mean(axis=0) if nb else ring[i] for i, nb in enumerate(nbr)])
    cav = np.einsum('ij,ij->i', ring - co, no)  # > 0: the surroundings stand in front: a cleft
    for _ in range(2):
        cav = np.array([(cav[i] * 2 + cav[nb].sum()) / (2 + len(nb)) if nb else cav[i] for i, nb in enumerate(nbr)])
    bm.free()
    cleft = np.clip(cav / 0.12, 0.0, 1.0)
    ridge = np.clip(-cav / 0.12, 0.0, 1.0)
    shade = (0.3 + 0.7 * np.clip(ao, 0, 1) ** 2.2) * (1.0 - 0.45 * cleft) * (1.0 + 0.08 * ridge) \
        * (1.0 + 0.16 * np.clip(up, 0, 1))
    if SLAB:
        # A light plate over a dark block: the plate's top light, its thick front between, the
        # block below dark grey-brown; cracks dark in both.
        height = co[:, 2]  # Blender Z is up
        top = smoothstep(0.45, 0.75, up) * smoothstep(-1.4, -0.9, height)
        band = smoothstep(-1.0, -0.85, height)
        face = np.array(SLAB_FACE)[None, :] * (1 - band[:, None]) + \
            (0.85 * np.array(SLAB_TOP))[None, :] * band[:, None]
        base = face * (1 - top[:, None]) + np.array(SLAB_TOP)[None, :] * top[:, None]
        shade = (0.35 + 0.65 * np.clip(ao, 0, 1) ** 2.0) * (1.0 - 0.5 * cleft)
        rgb = np.clip(base * shade[:, None], 0, 1)
    else:
        rgb = np.clip(np.array(ROCK)[None, :] * shade[:, None], 0, 1)
    for a in [a for a in me.color_attributes if a.name == 'COLOR_0']:
        me.color_attributes.remove(a)
    attr = me.color_attributes.new('COLOR_0', 'FLOAT_COLOR', 'POINT')
    attr.data.foreach_set('color', np.concatenate([rgb, np.ones((nv, 1))], 1).astype(np.float32).ravel())
    me.color_attributes.active_color = attr
    me.color_attributes.render_color_index = me.color_attributes.find('COLOR_0')
    print('form colour: ao mean %.2f, clefts %.0f%%, colour mean %s' % (
        ao.mean(), 100 * (cleft > 0.5).mean(), np.round(rgb.mean(axis=0), 3).tolist()))


def run_formcolour(spec_path, only):
    """Bakes COLOR_0 from the form again (`bake_form_colour`) into the pieces already written."""
    global SLAB
    spec = json.load(open(spec_path))
    SLAB = spec.get('style') == 'slab'
    out = os.path.join(ROOT, spec['out'])
    for item in spec['pieces']:
        if only and item['name'] not in only:
            continue
        folder = os.path.join(out, spec.get('prefix', '') + item['name'])
        bpy.ops.wm.open_mainfile(filepath=os.path.join(folder, 'source.blend'))
        obj = next(o for o in bpy.context.scene.objects if o.type == 'MESH')
        bake_form_colour(obj)
        save_and_export(folder)


def run_rebuild(spec_path, only):
    """Rebuilds the kit for big forms from the pieces in the repository (their source.blend
    holds the fitted Tripo mesh): `consolidate`, the diagonals bent again from their
    consolidated straights, then COLOR_0 from the form (`bake_form_colour`)."""
    spec = json.load(open(spec_path))
    out = os.path.join(ROOT, spec['out'])
    prefix = spec.get('prefix', '')
    items = [p for p in spec['pieces'] if p['role'] != 'diagonal'] + \
            [p for p in spec['pieces'] if p['role'] == 'diagonal']
    for item in items:
        if only and item['name'] not in only:
            continue
        folder = os.path.join(out, prefix + item['name'])
        if item['role'] == 'diagonal':
            bpy.ops.wm.open_mainfile(filepath=os.path.join(out, prefix + item['from'], 'source.blend'))
            obj = next(o for o in bpy.context.scene.objects if o.type == 'MESH')
            bend(obj, item['turn'])
            close_mesh(obj)
        else:
            bpy.ops.wm.open_mainfile(filepath=os.path.join(folder, 'source.blend'))
            obj = next(o for o in bpy.context.scene.objects if o.type == 'MESH')
            consolidate(obj, item)
        bake_form_colour(obj)
        save_and_export(folder)
        g = get(obj)
        print('rebuilt %s: %d triangles, x %.2f…%.2f, y %.2f…%.2f, z %.2f…%.2f' % (
            item['name'], sum(len(p.vertices) - 2 for p in obj.data.polygons),
            g[:, 0].min(), g[:, 0].max(), g[:, 1].min(), g[:, 1].max(), g[:, 2].min(), g[:, 2].max()))


def run_recolour(spec_path, only):
    """Closes the pieces already in the repository (`close_mesh`) and bakes their COLOR_0, from
    their source.blend (the fitted mesh, its textures and baked occlusion), and exports them again:
    for when the Tripo exports `fit` starts from are gone (AGENTS.md, Disk)."""
    spec = json.load(open(spec_path))
    out = os.path.join(ROOT, spec['out'])
    for item in spec['pieces']:
        if only and item['name'] not in only:
            continue
        folder = os.path.join(out, spec.get('prefix', '') + item['name'])
        bpy.ops.wm.open_mainfile(filepath=os.path.join(folder, 'source.blend'))
        obj = next(o for o in bpy.context.scene.objects if o.type == 'MESH')
        close_mesh(obj)
        bake_vertex_colour(obj)
        save_and_export(folder)
        print('recoloured', item['name'])


def finish(obj, item, folder, asset_id, title, tags, license_):
    plated = SLAB and not CRISP and item['role'] == 'straight'
    if plated:
        slab_face(obj)
    close_mesh(obj)
    textured = CRISP and item.get('textured', False)
    if textured:
        high = obj.copy()
        high.data = obj.data.copy()
        bpy.context.scene.collection.objects.link(high)
    if CRISP:
        to_budget(obj, item, keep_uv=True)
        close_mesh(obj)
        bake_crisp_colour(obj, per_vertex=textured)
        # Hard breaks first: the normal map is baked against the shading the piece ships with
        # (a textured piece breaks only at its chart seams and big folds; its normal map
        # carries the rest).
        if textured:
            chart_seams(obj)
            sharp_edges(obj, SHARP_TEXTURED, seams=True)
            bake_textures(obj, high, item)
        else:
            sharp_edges(obj, 35.0)
            strip_to_rock(obj)
    else:
        to_budget(obj, item)
        close_mesh(obj)
        bake_form_colour(obj)
    if plated:
        plate = build_plate(item, item.get('length', 4.0))
        bpy.ops.object.select_all(action='DESELECT')
        plate.select_set(True)
        obj.select_set(True)
        bpy.context.view_layer.objects.active = obj
        plate.data.materials.append(obj.data.materials[0])
        bpy.ops.object.join()
        obj = bpy.context.view_layer.objects.active
    save_and_export(folder)
    asset = {
        'id': asset_id, 'name': title, 'kind': 'prop', 'tags': tags,
        'resources': [{'role': 'geometry', 'index': 1, 'format': 'glb'},
                      {'role': 'source', 'index': 1, 'format': 'blend'}],
        'transform': {'scale': 1, 'pivot': [0, 0, 0], 'up': 'Y', 'forward': '+Z'},
        'license': license_,
    }
    with open(os.path.join(folder, 'asset.json'), 'w') as f:
        json.dump(asset, f, indent=2, ensure_ascii=False)
        f.write('\n')
    tris = sum(len(p.vertices) - 2 for p in obj.data.polygons)
    g = get(obj)
    print('built %s: %d triangles, x %.2f…%.2f, y %.2f…%.2f, z %.2f…%.2f' % (
        asset_id, tris, g[:, 0].min(), g[:, 0].max(), g[:, 1].min(), g[:, 1].max(), g[:, 2].min(), g[:, 2].max()))
    return tris


def run_fit(spec_path, source, only):
    global SLAB
    spec = json.load(open(spec_path))
    SLAB = spec.get('style') == 'slab'
    out = os.path.join(ROOT, spec['out'])
    prefix = spec.get('prefix', '')
    tags = spec.get('tags', ['tripo'])
    license_ = spec.get('license', 'Generated with Tripo (image to 3D) from gpt-image-2 concepts for Under the Canopy; fitted by tools/terrain/cliff_kit.py.')
    pieces = spec['pieces']
    built = {}
    for levels in sorted({p['levels'] for p in pieces}):
        family = [p for p in pieces if p['levels'] == levels and p['role'] != 'diagonal']
        # Pass 1: fit every piece and measure its ends; the family's mean end is the target.
        envs = []
        for item in family:
            set_style(item, spec)
            print('measuring', item['name'])
            obj = load(os.path.join(source, item['glb']), item.get('turn', 0), item)
            fit(obj, item)
            envs += end_profiles(obj, item)
        stack = np.array(envs)
        canon = np.nanmean(stack, axis=0)
        good = ~np.isnan(canon)
        canon = np.interp(np.arange(len(canon)), np.flatnonzero(good), canon[good])
        canon = np.convolve(np.pad(canon, 2, mode='edge'), np.ones(5) / 5, mode='valid')
        print('family %d-level end profile:' % levels, np.round(canon, 2).tolist())
        # Pass 2: fit again, take the profile at the ends, cut, write.
        for item in family + [p for p in pieces if p['levels'] == levels and p['role'] == 'diagonal']:
            if only and item['name'] not in only:
                continue
            if item['role'] != 'diagonal':
                src = item
            elif 'glb' in item:
                # A diagonal with its own source: bent from that, fitted as a plain straight.
                src = {k: v for k, v in item.items() if k not in ('turn', 'style')}
                src.update(role='straight', name=item['from'])
            else:
                src = next(p for p in family if p['name'] == item['from'])
            set_style(src, spec)
            obj = load(os.path.join(source, src['glb']), src.get('turn', 0), src)
            fit(obj, src)
            blend_ends(obj, src, canon)
            # Textured pieces keep Tripo's own plates (their normal map carries the cracks);
            # untextured ones get their plates flattened along their cracks.
            if CRISP and SLAB and src['role'] == 'straight' and not item.get('textured', False):
                crisp_plates(obj, src)
            if not CRISP:
                remesh_smooth(obj)
            retop(obj, src['role'])
            cut(obj, src)
            mark_behind(obj, src['role'])
            if item['role'] == 'diagonal':
                bend(obj, item['turn'])
            name = prefix + item['name']
            title = item.get('title', name.replace('-', ' '))
            tris = finish(obj, item, os.path.join(out, name), 'asset.models.environment.' + name, title,
                          tags, license_)
            built[item['name']] = tris
    manifest = {
        'kit': spec['kit'],
        # The kit's look in the rock pass, kept from the spec (the manifest is rewritten).
        **{k: spec[k] for k in ('top', 'face') if k in spec},
        'pieces': [
            {k: v for k, v in {
                'model': 'asset.models.environment.' + prefix + p['name'],
                'role': p['role'],
                'turn': p.get('turn') if p['role'] == 'diagonal' else None,
                'levels': p['levels'],
                'length': p.get('length', 4.0),
                # How deep a slab straight's top plate reaches in (the engine keeps grass off it).
                'plate': (p.get('plate', PLATE) if p.get('style', spec.get('style')) == 'slab'
                          else spec.get('back')) if p['role'] == 'straight' else None,
            }.items() if v is not None}
            for p in pieces
        ],
    }
    manifest_path = os.path.join(ROOT, spec['manifest'])
    os.makedirs(os.path.dirname(manifest_path), exist_ok=True)
    with open(manifest_path, 'w') as f:
        json.dump(manifest, f, indent=2)
        f.write('\n')
    print('triangles', json.dumps(built))


# --- preview -----------------------------------------------------------------------------------

def hex_rgb(h):
    h = h.lstrip('#')
    return tuple((int(h[i:i + 2], 16) / 255.0) ** 2.2 for i in (0, 2, 4)) + (1.0,)


def strata_material(path):
    """World-height strata (3 m a repeat) on the sides, box-projected, and the rock-top texture
    (the `-rocktop` beside `-strata`, if there) on up-facing surfaces, multiplied with the
    model's own colour: how the renderer is meant to shade the kit (cliff piece contract)."""
    img = bpy.data.images.load(path)
    top_path = path.replace('charred-strata', 'charred-rocktop')
    top_img = bpy.data.images.load(top_path) if top_path != path and os.path.exists(top_path) else img

    def apply(mat):
        nt = mat.node_tree
        bsdf = next(n for n in nt.nodes if n.type == 'BSDF_PRINCIPLED')
        geo = nt.nodes.new('ShaderNodeNewGeometry')
        mp = nt.nodes.new('ShaderNodeMapping')
        mp.inputs['Scale'].default_value = (1 / 3.0, 1 / 3.0, 1 / 3.0)
        nt.links.new(geo.outputs['Position'], mp.inputs['Vector'])
        side = nt.nodes.new('ShaderNodeTexImage')
        side.image = img
        side.projection = 'BOX'
        side.projection_blend = 0.3
        top = nt.nodes.new('ShaderNodeTexImage')
        top.image = top_img
        top.projection = 'BOX'
        top.projection_blend = 0.3
        for t in (side, top):
            nt.links.new(mp.outputs['Vector'], t.inputs['Vector'])
        sep = nt.nodes.new('ShaderNodeSeparateXYZ')
        nt.links.new(geo.outputs['Normal'], sep.inputs['Vector'])
        rng = nt.nodes.new('ShaderNodeMapRange')
        rng.inputs['From Min'].default_value = 0.55
        rng.inputs['From Max'].default_value = 0.85
        nt.links.new(sep.outputs['Z'], rng.inputs['Value'])
        pick = nt.nodes.new('ShaderNodeMix')
        pick.data_type = 'RGBA'
        nt.links.new(rng.outputs['Result'], pick.inputs['Factor'])
        nt.links.new(side.outputs['Color'], pick.inputs['A'])
        nt.links.new(top.outputs['Color'], pick.inputs['B'])
        old = bsdf.inputs['Base Color'].links[0].from_socket if bsdf.inputs['Base Color'].links else None
        mix = nt.nodes.new('ShaderNodeMix')
        mix.data_type = 'RGBA'
        mix.blend_type = 'MULTIPLY'
        mix.inputs['Factor'].default_value = 0.6
        nt.links.new(pick.outputs['Result'], mix.inputs['A'])
        if old is not None:
            nt.links.new(old, mix.inputs['B'])
        else:
            mix.inputs['B'].default_value = (1, 1, 1, 1)
        nt.links.new(mix.outputs['Result'], bsdf.inputs['Base Color'])
    return apply


def glb_colour(path):
    """COLOR_0 of a GLB's first primitive as float RGB rows, read from the file itself (Blender's
    importer leaves colours that no material uses behind), or None."""
    import struct
    data = open(path, 'rb').read()
    size = struct.unpack_from('<I', data, 12)[0]
    doc = json.loads(data[20:20 + size])
    attrs = doc['meshes'][0]['primitives'][0]['attributes']
    if 'COLOR_0' not in attrs:
        return None
    acc = doc['accessors'][attrs['COLOR_0']]
    view = doc['bufferViews'][acc['bufferView']]
    kind = {5126: np.float32, 5123: np.uint16, 5121: np.uint8}[acc['componentType']]
    width = {'VEC3': 3, 'VEC4': 4}[acc['type']]
    start = 20 + size + 8 + view.get('byteOffset', 0) + acc.get('byteOffset', 0)
    rows = np.frombuffer(data, kind, acc['count'] * width, start).reshape(-1, width).astype(np.float32)
    if acc.get('normalized'):
        rows /= np.iinfo(kind).max
    return rows[:, :3]


def vertex_colour_material(mat):
    """Shows COLOR_0 alone (its display values decoded to light), as the rock pass reads it."""
    nt = mat.node_tree
    bsdf = next(n for n in nt.nodes if n.type == 'BSDF_PRINCIPLED')
    attr = nt.nodes.new('ShaderNodeVertexColor')
    attr.layer_name = 'COLOR_0'
    gamma = nt.nodes.new('ShaderNodeGamma')
    gamma.inputs['Gamma'].default_value = 2.2
    nt.links.new(attr.outputs['Color'], gamma.inputs['Color'])
    nt.links.new(gamma.outputs['Color'], bsdf.inputs['Base Color'])
    if bsdf.inputs['Normal'].links:
        nt.links.remove(bsdf.inputs['Normal'].links[0])


def run_preview(out, paths, strata=None, top=False, run=False, vcol=False):
    """`run`: the pieces end to end along +X on their own origins (a wall run of straight
    pieces), instead of side by side with a gap. `vcol`: shaded by COLOR_0 only."""
    bpy.ops.wm.read_factory_settings(use_empty=True)
    scene = bpy.context.scene
    apply = strata_material(strata) if strata else (vertex_colour_material if vcol else None)
    # The engine's placement for a run: pieces overlap (KIT_OVERLAP m) and turn (KIT_YAW degrees).
    spacing = 4.0 - float(os.environ.get('KIT_OVERLAP', 0))
    yaw = float(os.environ.get('KIT_YAW', 0))
    yaw_rng = np.random.default_rng(11)
    x = 0.0
    for p in paths:
        before = set(bpy.data.objects)
        bpy.ops.import_scene.gltf(filepath=p)
        new = [o for o in bpy.data.objects if o not in before]
        meshes = [o for o in new if o.type == 'MESH']
        lo = min(min((o.matrix_world @ mathutils.Vector(c)).x for c in o.bound_box) for o in meshes)
        hi = max(max((o.matrix_world @ mathutils.Vector(c)).x for c in o.bound_box) for o in meshes)
        roots = [o for o in new if o.parent is None]
        for o in roots:
            o.location.x += x if run else x - lo
            if run and yaw:
                o.rotation_euler.z += math.radians(float(yaw_rng.uniform(-yaw, yaw)))
        if vcol:
            rows = glb_colour(p)
            for o in meshes:
                if rows is not None and len(o.data.vertices) == len(rows):
                    a = o.data.color_attributes.new('COLOR_0', 'FLOAT_COLOR', 'POINT')
                    a.data.foreach_set('color', np.concatenate([rows, np.ones((len(rows), 1), np.float32)], 1).ravel())
        if apply:
            for o in meshes:
                for m in o.data.materials:
                    if m and m.use_nodes:
                        apply(m)
        else:
            # A textured piece as the rock pass draws it: its textures alone (the importer
            # multiplies COLOR_0 in, which the pass ignores when a piece has a base colour).
            for o in meshes:
                for m in o.data.materials:
                    if m and m.use_nodes:
                        textures_only(m)
        x += spacing if run else (hi - lo) + 1.5
    stage_and_render(out, top)


def textures_only(mat):
    nt = mat.node_tree
    for n in [n for n in nt.nodes if n.type == 'MIX']:
        b = n.inputs['B'].links
        a = n.inputs['A'].links
        if b and b[0].from_node.type == 'VERTEX_COLOR' and a:
            for link in list(n.outputs['Result'].links):
                nt.links.new(a[0].from_socket, link.to_socket)


def stage_and_render(out, top, floors=None):
    """The neutral zinc stage (AGENTS.md) under whatever the scene holds, framed and rendered.
    `floors`: optional zinc plates [(polygon in game x, z, height), ...] standing in for the
    plateau and the low ground of a layout; otherwise one floor under the lowest point."""
    scene = bpy.context.scene
    bpy.context.view_layer.update()
    gm = bpy.data.materials.new('ground')
    gm.use_nodes = True
    gm.node_tree.nodes['Principled BSDF'].inputs['Base Color'].default_value = hex_rgb('#27272a')
    gm.node_tree.nodes['Principled BSDF'].inputs['Roughness'].default_value = 0.9
    pieces = [o for o in bpy.data.objects if o.type == 'MESH']
    zmin = min(min((o.matrix_world @ mathutils.Vector(c)).z for c in o.bound_box) for o in pieces)
    plates = floors or [([(-200, 200), (200, 200), (200, -200), (-200, -200)], zmin - 0.01)]
    for poly, h in plates:
        mesh = bpy.data.meshes.new('floor')
        mesh.from_pydata([(x, -z, h) for x, z in poly], [], [list(range(len(poly)))])
        ob = bpy.data.objects.new('floor', mesh)
        ob.data.materials.append(gm)
        scene.collection.objects.link(ob)
    world = bpy.data.worlds.new('w')
    world.use_nodes = True
    world.node_tree.nodes['Background'].inputs['Color'].default_value = hex_rgb('#18181b')
    world.node_tree.nodes['Background'].inputs['Strength'].default_value = 1.0
    scene.world = world
    sun = bpy.data.lights.new('sun', 'SUN')
    sun.energy = 4.0
    sun.angle = math.radians(3)
    so = bpy.data.objects.new('sun', sun)
    so.rotation_euler = (math.radians(55), 0, math.radians(-70))  # raking from the front-left
    if os.environ.get('KIT_PLATEAU'):
        mesh = bpy.data.meshes.new('plateau')
        mesh.from_pydata([(-50, 0.3, 0), (200, 0.3, 0), (200, 30, 0), (-50, 30, 0)], [], [[0, 1, 2, 3]])
        ob = bpy.data.objects.new('plateau', mesh)
        ob.data.materials.append(gm)
        scene.collection.objects.link(ob)
    if os.environ.get('KIT_SUN') == 'low':
        so.rotation_euler = (math.radians(72), 0, math.radians(-100))  # low, from the side
    scene.collection.objects.link(so)
    # Frame the pieces: the camera looks 35° off vertical (the RTS angle), or straight down.
    pts = [o.matrix_world @ mathutils.Vector(c) for o in pieces for c in o.bound_box]
    lo = mathutils.Vector([min(p[i] for p in pts) for i in range(3)])
    hi = mathutils.Vector([max(p[i] for p in pts) for i in range(3)])
    centre = (lo + hi) / 2
    tilt = 0.0 if top else math.radians(float(os.environ.get('KIT_TILT', 35)))
    rot = mathutils.Euler((tilt, 0, 0))
    forward = rot.to_matrix() @ mathutils.Vector((0, 0, -1))
    up = rot.to_matrix() @ mathutils.Vector((0, 1, 0))
    aspect = 0.62 if floors else (0.35 if top else 0.45)
    tall = max(abs((p - centre).dot(up)) for p in pts) * 2
    cam = bpy.data.cameras.new('cam')
    cam.type = 'ORTHO'
    cam.ortho_scale = max(hi.x - lo.x, tall / aspect) * 1.08
    cam.clip_end = 1000
    co = bpy.data.objects.new('cam', cam)
    co.location = centre - forward * 100
    co.rotation_euler = rot
    scene.collection.objects.link(co)
    scene.camera = co
    scene.render.engine = 'CYCLES'
    scene.cycles.samples = 48
    scene.cycles.device = 'CPU'
    scene.render.resolution_x = 1800
    scene.render.resolution_y = int(1800 * aspect)
    scene.view_settings.view_transform = 'AgX' if 'AgX' in [v.identifier for v in scene.view_settings.bl_rna.properties['view_transform'].enum_items] else 'Filmic'
    scene.render.filepath = out
    bpy.ops.render.render(write_still=True)
    print('rendered', out)


def run_layout(out, layout_path, strata=None, top=False, vcol=False):
    """A layout of fitted pieces on a zinc plateau and low ground: {"plateau": [[x, z], ...],
    "low": height, "pieces": [{"glb", "x", "z", "rot" (degrees about +Y)}]} in game metres.
    `vcol`: shaded by COLOR_0 only, as the rock pass reads it."""
    layout = json.load(open(layout_path))
    bpy.ops.wm.read_factory_settings(use_empty=True)
    apply = strata_material(strata) if strata else (vertex_colour_material if vcol else None)
    for item in layout['pieces']:
        before = set(bpy.data.objects)
        path = item['glb'] if os.path.isabs(item['glb']) else os.path.join(ROOT, item['glb'])
        bpy.ops.import_scene.gltf(filepath=path)
        new = [o for o in bpy.data.objects if o not in before]
        holder = bpy.data.objects.new('piece', None)
        bpy.context.scene.collection.objects.link(holder)
        for o in new:
            if o.parent is None:
                o.parent = holder
        holder.location = (item['x'], -item['z'], 0)
        holder.rotation_euler = (0, 0, math.radians(item.get('rot', 0)))
        if vcol:
            rows = glb_colour(path)
            for o in new:
                if o.type == 'MESH' and rows is not None and len(o.data.vertices) == len(rows):
                    a = o.data.color_attributes.new('COLOR_0', 'FLOAT_COLOR', 'POINT')
                    a.data.foreach_set('color', np.concatenate([rows, np.ones((len(rows), 1), np.float32)], 1).ravel())
        if apply:
            for o in new:
                if o.type == 'MESH':
                    for m in o.data.materials:
                        if m and m.use_nodes and not any(n.type == 'TEX_IMAGE' and n.image and n.image.filepath == strata for n in m.node_tree.nodes):
                            apply(m)
    bpy.context.view_layer.update()
    poly = layout['plateau']
    xs, zs = [p[0] for p in poly], [p[1] for p in poly]
    pad = 8
    low = [(min(xs) - pad, max(zs) + pad), (max(xs) + pad, max(zs) + pad), (max(xs) + pad, min(zs) - pad), (min(xs) - pad, min(zs) - pad)]
    stage_and_render(out, top, [(poly, -0.02), (low, layout['low'])])


def main():
    argv = sys.argv[sys.argv.index('--') + 1:]
    if argv[0] == 'fit':
        run_fit(argv[1], argv[2], set(argv[3:]))
    elif argv[0] == 'recolour':
        run_recolour(argv[1], set(argv[2:]))
    elif argv[0] == 'rebuild':
        run_rebuild(argv[1], set(argv[2:]))
    elif argv[0] == 'formcolour':
        run_formcolour(argv[1], set(argv[2:]))
    elif argv[0] == 'layout':
        args = argv[3:]
        strata = None
        if '--strata' in args:
            strata = args[args.index('--strata') + 1]
        run_layout(argv[1], argv[2], strata, '--top' in args, '--vcol' in args)
    elif argv[0] == 'preview':
        args = argv[2:]
        strata = None
        top = False
        if '--strata' in args:
            i = args.index('--strata')
            strata = args[i + 1]
            del args[i:i + 2]
        if '--top' in args:
            args.remove('--top')
            top = True
        run = '--run' in args
        if run:
            args.remove('--run')
        vcol = '--vcol' in args
        if vcol:
            args.remove('--vcol')
        run_preview(argv[1], args, strata, top, run, vcol)


main()
